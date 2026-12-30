use crate::config::AppConfig;
use crate::db::Database;
use crate::scanner::codec::normalize_text;
use crate::scanner::placeholder::{PlaceholderFile, placeholder_path_for, write_placeholder};
use anyhow::{Context, Result};
use chrono::Utc;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use strsim::normalized_levenshtein;
use tracing::info;

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateMemberDto {
    pub track_id: i64,
    pub title: String,
    pub artist_id: Option<i64>,
    pub artist: String,
    pub album_id: Option<i64>,
    pub album: String,
    pub relative_path: String,
    pub media_folder_id: String,
    pub codec: String,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate_kbps: Option<i64>,
    pub duration_ms: i64,
    pub quality_tier: i64,
    pub metadata_score: i64,
    pub plugin_match_count: i64,
    pub art_id: Option<i64>,
    pub is_placeholder: bool,
    pub trash_exists: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateGroupDto {
    pub id: i64,
    pub status: String,
    pub winner_track_id: Option<i64>,
    pub similarity_score: f64,
    pub members: Vec<DuplicateMemberDto>,
}

#[derive(sqlx::FromRow, Clone)]
struct CandidateTrack {
    id: i64,
    title: String,
    artist_norm: String,
    duration_ms: i64,
    quality_tier: i64,
    bitrate_kbps: Option<i64>,
    plugin_match_count: i64,
    metadata_score: i64,
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

fn canonical_pair(a: i64, b: i64) -> (i64, i64) {
    if a < b { (a, b) } else { (b, a) }
}

/// Records all track pairs in `group_id` into `duplicate_ignores` so future
/// re-scans respect the user's decision that these tracks are not duplicates.
pub async fn record_group_ignores(db: &Database, group_id: i64) -> Result<()> {
    let member_ids: Vec<i64> =
        sqlx::query_scalar("SELECT track_id FROM duplicate_members WHERE group_id = ? ORDER BY track_id")
            .bind(group_id)
            .fetch_all(&db.read)
            .await?;

    for i in 0..member_ids.len() {
        for j in (i + 1)..member_ids.len() {
            let (a, b) = canonical_pair(member_ids[i], member_ids[j]);
            sqlx::query(
                "INSERT OR IGNORE INTO duplicate_ignores (track_a_id, track_b_id) VALUES (?, ?)",
            )
            .bind(a)
            .bind(b)
            .execute(&db.write)
            .await?;
        }
    }
    Ok(())
}

/// Merges overlapping duplicate groups, removes missing tracks and <2-member groups,
/// and synchronizes each group's status with actual on-disk placeholder state.
pub async fn reconcile_duplicate_groups(db: &Database) -> Result<usize> {
    // 1. Remove members pointing to missing media files
    sqlx::query(
        "DELETE FROM duplicate_members
         WHERE track_id IN (
             SELECT t.id FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE mf.missing = 1
         )",
    )
    .execute(&db.write)
    .await?;

    // 2. Delete groups with < 2 members
    sqlx::query(
        "DELETE FROM duplicate_groups
         WHERE (SELECT COUNT(*) FROM duplicate_members dm WHERE dm.group_id = duplicate_groups.id) < 2",
    )
    .execute(&db.write)
    .await?;

    // 3. Merge any overlapping groups (sharing at least one track_id)
    let edges: Vec<(i64, i64)> =
        sqlx::query_as("SELECT group_id, track_id FROM duplicate_members ORDER BY group_id, track_id")
            .fetch_all(&db.read)
            .await?;

    let mut merged = 0usize;
    if !edges.is_empty() {
        let mut group_ids: Vec<i64> = edges.iter().map(|(g, _)| *g).collect();
        group_ids.sort_unstable();
        group_ids.dedup();
        let gid_to_idx: HashMap<i64, usize> = group_ids
            .iter()
            .enumerate()
            .map(|(idx, &g)| (g, idx))
            .collect();

        let mut uf = UnionFind::new(group_ids.len());
        let mut track_first_group: HashMap<i64, usize> = HashMap::new();
        for &(gid, tid) in &edges {
            let gidx = gid_to_idx[&gid];
            if let Some(&prev_idx) = track_first_group.get(&tid) {
                uf.union(prev_idx, gidx);
            } else {
                track_first_group.insert(tid, gidx);
            }
        }

        let mut components: HashMap<usize, Vec<i64>> = HashMap::new();
        for (idx, &gid) in group_ids.iter().enumerate() {
            let root = uf.find(idx);
            components.entry(root).or_default().push(gid);
        }

        for (_root, mut gids) in components {
            if gids.len() < 2 {
                continue;
            }
            gids.sort_unstable();
            let keep_gid = gids[0];
            for &drop_gid in &gids[1..] {
                sqlx::query(
                    "INSERT OR IGNORE INTO duplicate_members (group_id, track_id)
                     SELECT ?, track_id FROM duplicate_members WHERE group_id = ?",
                )
                .bind(keep_gid)
                .bind(drop_gid)
                .execute(&db.write)
                .await?;
                sqlx::query("DELETE FROM duplicate_groups WHERE id = ?")
                    .bind(drop_gid)
                    .execute(&db.write)
                    .await?;
                merged += 1;
            }
        }
    }

    // 4. Sync group statuses with actual physical vs placeholder state
    let groups: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, status FROM duplicate_groups")
            .fetch_all(&db.read)
            .await?;

    for (gid, status) in groups {
        sync_group_status(db, gid, &status).await?;
    }

    Ok(merged)
}

/// Fast, track-scoped reconciliation called when opening the Track Duplicates modal.
pub async fn reconcile_for_track(db: &Database, track_id: i64) -> Result<()> {
    let gids: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT group_id FROM duplicate_members WHERE track_id = ? ORDER BY group_id",
    )
    .bind(track_id)
    .fetch_all(&db.read)
    .await?;

    if gids.len() > 1 {
        let keep_gid = gids[0];
        for &drop_gid in &gids[1..] {
            sqlx::query(
                "INSERT OR IGNORE INTO duplicate_members (group_id, track_id)
                 SELECT ?, track_id FROM duplicate_members WHERE group_id = ?",
            )
            .bind(keep_gid)
            .bind(drop_gid)
            .execute(&db.write)
            .await?;
            sqlx::query("DELETE FROM duplicate_groups WHERE id = ?")
                .bind(drop_gid)
                .execute(&db.write)
                .await?;
        }
    }

    if let Some(&gid) = gids.first() {
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM duplicate_groups WHERE id = ?")
                .bind(gid)
                .fetch_optional(&db.read)
                .await?;
        if let Some(st) = status {
            sync_group_status(db, gid, &st).await?;
        }
    }
    Ok(())
}

async fn sync_group_status(db: &Database, group_id: i64, current_status: &str) -> Result<()> {
    let members: Vec<(i64, bool)> = sqlx::query_as(
        "SELECT dm.track_id, (mf.is_placeholder != 0)
         FROM duplicate_members dm
         JOIN tracks t ON t.id = dm.track_id
         JOIN media_files mf ON mf.id = t.media_file_id
         WHERE dm.group_id = ? AND mf.missing = 0",
    )
    .bind(group_id)
    .fetch_all(&db.read)
    .await?;

    if members.len() < 2 {
        sqlx::query("DELETE FROM duplicate_groups WHERE id = ?")
            .bind(group_id)
            .execute(&db.write)
            .await?;
        return Ok(());
    }

    let physical: Vec<i64> = members
        .iter()
        .filter(|(_, is_ph)| !is_ph)
        .map(|(tid, _)| *tid)
        .collect();
    let placeholder_count = members.len() - physical.len();

    if current_status != "dismissed" {
        if physical.len() == 1 && placeholder_count >= 1 {
            if current_status != "pruned" {
                sqlx::query(
                    "UPDATE duplicate_groups
                     SET status = 'pruned', winner_track_id = ?, updated_at = datetime('now')
                     WHERE id = ?",
                )
                .bind(physical[0])
                .bind(group_id)
                .execute(&db.write)
                .await?;
            }
        } else if physical.len() >= 2 && current_status == "pruned" {
            sqlx::query(
                "UPDATE duplicate_groups
                 SET status = 'weak', updated_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(group_id)
            .execute(&db.write)
            .await?;
        }
    }

    Ok(())
}

/// Scans all active physical tracks and flags duplicate candidates / weak duplicates
/// based on normalized artist, duration tolerance (±N secs), and Levenshtein title similarity.
pub async fn detect_duplicates(db: &Database, cfg: &AppConfig) -> Result<usize> {
    detect_duplicates_scoped(db, cfg, None).await
}

/// Lightweight micro-deduplication scoped to a single artist (triggered on metadata edits).
pub async fn detect_duplicates_for_artist(
    db: &Database,
    cfg: &AppConfig,
    artist_id: i64,
) -> Result<usize> {
    detect_duplicates_scoped(db, cfg, Some(artist_id)).await
}

/// Full re-scan of duplicates: preserves all `duplicate_ignores` pairs and `'pruned'`
/// placeholder groups, clears stale active groups, and re-evaluates & reconciles everything.
pub async fn rescan_duplicates(db: &Database, cfg: &AppConfig) -> Result<usize> {
    if !cfg.features.deduplication {
        return Ok(0);
    }

    // Backfill any dismissed groups into duplicate_ignores before clearing non-pruned groups
    let dismissed_gids: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM duplicate_groups WHERE status = 'dismissed'")
            .fetch_all(&db.read)
            .await?;
    for gid in dismissed_gids {
        record_group_ignores(db, gid).await?;
    }

    sqlx::query(
        "DELETE FROM duplicate_groups WHERE status IN ('candidate', 'weak', 'strong')",
    )
    .execute(&db.write)
    .await?;

    detect_duplicates_scoped(db, cfg, None).await
}

async fn detect_duplicates_scoped(
    db: &Database,
    cfg: &AppConfig,
    artist_filter: Option<i64>,
) -> Result<usize> {
    if !cfg.features.deduplication {
        return Ok(0);
    }

    let rows: Vec<CandidateTrack> = if let Some(aid) = artist_filter {
        sqlx::query_as(
            "SELECT
                t.id,
                COALESCE(t.override_title, t.cached_title) AS title,
                COALESCE(ar.normalized_name, '') AS artist_norm,
                mf.duration_ms,
                t.quality_tier,
                mf.bitrate_kbps,
                t.plugin_match_count,
                t.metadata_score
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             LEFT JOIN artists ar ON ar.id = t.artist_id
             WHERE mf.missing = 0 AND mf.is_placeholder = 0 AND mf.duration_ms > 0
               AND t.artist_id = ?",
        )
        .bind(aid)
        .fetch_all(&db.read)
        .await?
    } else {
        sqlx::query_as(
            "SELECT
                t.id,
                COALESCE(t.override_title, t.cached_title) AS title,
                COALESCE(ar.normalized_name, '') AS artist_norm,
                mf.duration_ms,
                t.quality_tier,
                mf.bitrate_kbps,
                t.plugin_match_count,
                t.metadata_score
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             LEFT JOIN artists ar ON ar.id = t.artist_id
             WHERE mf.missing = 0 AND mf.is_placeholder = 0 AND mf.duration_ms > 0",
        )
        .fetch_all(&db.read)
        .await?
    };

    let ignored_pairs: HashSet<(i64, i64)> = sqlx::query_as::<_, (i64, i64)>(
        "SELECT track_a_id, track_b_id FROM duplicate_ignores",
    )
    .fetch_all(&db.read)
    .await?
    .into_iter()
    .collect();

    let mut by_artist: HashMap<String, Vec<CandidateTrack>> = HashMap::new();
    for r in rows {
        if !r.artist_norm.is_empty() {
            by_artist.entry(r.artist_norm.clone()).or_default().push(r);
        }
    }

    let tol_ms = (cfg.deduplication.duration_tolerance_secs as i64) * 1000;
    let sim_threshold = cfg.deduplication.title_similarity_threshold;
    let mut created_groups = 0usize;

    for (_artist, tracks) in by_artist {
        if tracks.len() < 2 {
            continue;
        }
        let norms: Vec<String> = tracks.iter().map(|t| normalize_text(&t.title)).collect();
        let mut uf = UnionFind::new(tracks.len());
        let mut pair_min_sim: HashMap<usize, f64> = HashMap::new();

        for i in 0..tracks.len() {
            for j in (i + 1)..tracks.len() {
                if ignored_pairs.contains(&canonical_pair(tracks[i].id, tracks[j].id)) {
                    continue;
                }
                if (tracks[i].duration_ms - tracks[j].duration_ms).abs() > tol_ms {
                    continue;
                }
                let sim = normalized_levenshtein(&norms[i], &norms[j]);
                if sim >= sim_threshold {
                    uf.union(i, j);
                    let r = uf.find(i);
                    let entry = pair_min_sim.entry(r).or_insert(1.0);
                    *entry = entry.min(sim);
                }
            }
        }

        let mut components: HashMap<usize, Vec<CandidateTrack>> = HashMap::new();
        for (idx, tr) in tracks.into_iter().enumerate() {
            let root = uf.find(idx);
            components.entry(root).or_default().push(tr);
        }

        for (root, group) in components {
            if group.len() < 2 {
                continue;
            }
            let min_sim = *pair_min_sim.get(&root).unwrap_or(&1.0);

            // Find ALL existing groups (any status) that already contain ANY member
            let mut existing_gids: Vec<i64> = Vec::new();
            for m in &group {
                let gids: Vec<i64> = sqlx::query_scalar(
                    "SELECT group_id FROM duplicate_members WHERE track_id = ?",
                )
                .bind(m.id)
                .fetch_all(&db.read)
                .await?;
                for g in gids {
                    if !existing_gids.contains(&g) {
                        existing_gids.push(g);
                    }
                }
            }

            if !existing_gids.is_empty() {
                existing_gids.sort_unstable();
                let keep_gid = existing_gids[0];
                for &drop_gid in &existing_gids[1..] {
                    sqlx::query(
                        "INSERT OR IGNORE INTO duplicate_members (group_id, track_id)
                         SELECT ?, track_id FROM duplicate_members WHERE group_id = ?",
                    )
                    .bind(keep_gid)
                    .bind(drop_gid)
                    .execute(&db.write)
                    .await?;
                    sqlx::query("DELETE FROM duplicate_groups WHERE id = ?")
                        .bind(drop_gid)
                        .execute(&db.write)
                        .await?;
                }
                for m in &group {
                    sqlx::query(
                        "INSERT OR IGNORE INTO duplicate_members (group_id, track_id) VALUES (?, ?)",
                    )
                    .bind(keep_gid)
                    .bind(m.id)
                    .execute(&db.write)
                    .await?;
                }
                let st: Option<String> =
                    sqlx::query_scalar("SELECT status FROM duplicate_groups WHERE id = ?")
                        .bind(keep_gid)
                        .fetch_optional(&db.read)
                        .await?;
                if let Some(st) = st {
                    sync_group_status(db, keep_gid, &st).await?;
                }
                continue;
            }

            let winner = pick_winner(&group);
            let group_id = sqlx::query_scalar::<_, i64>(
                "INSERT INTO duplicate_groups (status, winner_track_id, similarity_score)
                 VALUES ('weak', ?, ?)
                 RETURNING id",
            )
            .bind(winner.id)
            .bind(min_sim)
            .fetch_one(&db.write)
            .await?;

            for m in &group {
                sqlx::query(
                    "INSERT OR IGNORE INTO duplicate_members (group_id, track_id) VALUES (?, ?)",
                )
                .bind(group_id)
                .bind(m.id)
                .execute(&db.write)
                .await?;
            }
            created_groups += 1;
        }
    }

    if artist_filter.is_none() {
        let _ = reconcile_duplicate_groups(db).await;
    }

    info!(created_groups, ?artist_filter, "duplicate detection pass completed");
    Ok(created_groups)
}

fn pick_winner(members: &[CandidateTrack]) -> &CandidateTrack {
    members
        .iter()
        .min_by(|a, b| {
            a.quality_tier
                .cmp(&b.quality_tier)
                .then_with(|| b.bitrate_kbps.unwrap_or(0).cmp(&a.bitrate_kbps.unwrap_or(0)))
                .then_with(|| b.plugin_match_count.cmp(&a.plugin_match_count))
                .then_with(|| b.metadata_score.cmp(&a.metadata_score))
                .then_with(|| a.id.cmp(&b.id))
        })
        .expect("duplicate group has >= 2 members")
}

pub async fn list_duplicate_groups(db: &Database) -> Result<Vec<DuplicateGroupDto>> {
    let groups: Vec<(i64, String, Option<i64>, f64)> = sqlx::query_as(
        "SELECT id, status, winner_track_id, similarity_score
         FROM duplicate_groups
         WHERE status IN ('candidate', 'weak', 'strong')
         ORDER BY id DESC",
    )
    .fetch_all(&db.read)
    .await?;

    let mut out = Vec::with_capacity(groups.len());
    for (id, status, winner_track_id, similarity_score) in groups {
        let members = fetch_group_members(db, None, id).await?;
        out.push(DuplicateGroupDto {
            id,
            status,
            winner_track_id,
            similarity_score,
            members,
        });
    }
    Ok(out)
}

pub async fn get_track_duplicates(
    db: &Database,
    cfg: &AppConfig,
    track_id: i64,
) -> Result<Vec<DuplicateGroupDto>> {
    let _ = reconcile_for_track(db, track_id).await;
    let groups: Vec<(i64, String, Option<i64>, f64)> = sqlx::query_as(
        "SELECT DISTINCT dg.id, dg.status, dg.winner_track_id, dg.similarity_score
         FROM duplicate_groups dg
         JOIN duplicate_members dm ON dm.group_id = dg.id
         WHERE dm.track_id = ?
         ORDER BY CASE WHEN dg.status IN ('weak', 'strong', 'candidate') THEN 0 ELSE 1 END, dg.id DESC",
    )
    .bind(track_id)
    .fetch_all(&db.read)
    .await?;

    let mut out = Vec::with_capacity(groups.len());
    for (id, status, winner_track_id, similarity_score) in groups {
        let members = fetch_group_members(db, Some(&cfg.paths.trash_dir), id).await?;
        out.push(DuplicateGroupDto {
            id,
            status,
            winner_track_id,
            similarity_score,
            members,
        });
    }
    Ok(out)
}

async fn fetch_group_members(
    db: &Database,
    trash_dir: Option<&Path>,
    group_id: i64,
) -> Result<Vec<DuplicateMemberDto>> {
    #[derive(sqlx::FromRow)]
    struct MRow {
        track_id: i64,
        title: String,
        artist_id: Option<i64>,
        artist: String,
        album_id: Option<i64>,
        album: String,
        relative_path: String,
        media_folder_id: String,
        codec: String,
        sample_rate: Option<i64>,
        bit_depth: Option<i64>,
        bitrate_kbps: Option<i64>,
        duration_ms: i64,
        quality_tier: i64,
        metadata_score: i64,
        plugin_match_count: i64,
        art_id: Option<i64>,
        is_placeholder: bool,
    }
    let members: Vec<MRow> = sqlx::query_as(
        "SELECT
            t.id AS track_id,
            COALESCE(t.override_title, t.cached_title) AS title,
            t.artist_id,
            COALESCE(t.override_artist, ar.override_name, t.cached_artist) AS artist,
            t.album_id,
            COALESCE(t.override_album, al.override_title, t.cached_album) AS album,
            mf.relative_path,
            mf.media_folder_id,
            mf.codec,
            mf.sample_rate,
            mf.bit_depth,
            mf.bitrate_kbps,
            mf.duration_ms,
            t.quality_tier,
            t.metadata_score,
            t.plugin_match_count,
            COALESCE(t.override_art_id, t.art_id, al.override_art_id, al.art_id) AS art_id,
            (mf.is_placeholder != 0) AS is_placeholder
         FROM duplicate_members dm
         JOIN tracks t ON t.id = dm.track_id
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         WHERE dm.group_id = ? AND mf.missing = 0
         ORDER BY mf.is_placeholder ASC, t.quality_tier ASC, t.metadata_score DESC, t.id ASC",
    )
    .bind(group_id)
    .fetch_all(&db.read)
    .await?;

    Ok(members
        .into_iter()
        .map(|m| {
            let trashed_path = if m.is_placeholder {
                if let (Some(td), Some(orig_rel)) =
                    (trash_dir, m.relative_path.strip_suffix(".upnplay"))
                {
                    find_trashed_file(td, &m.media_folder_id, orig_rel)
                } else {
                    None
                }
            } else {
                None
            };
            let trash_exists = trashed_path.is_some();

            // For trashed placeholders, display the trashed original file's own format/bitrate/etc.
            // rather than the canonical target's technical metadata.
            let (codec, sample_rate, bit_depth, bitrate_kbps, duration_ms) =
                if let Some(ref tp) = trashed_path {
                    let orig_rel = m
                        .relative_path
                        .strip_suffix(".upnplay")
                        .unwrap_or(&m.relative_path);
                    let fallback_codec = crate::scanner::codec::AudioFormat::from_path(
                        Path::new(orig_rel),
                    )
                    .map(|f| f.as_str().to_string())
                    .unwrap_or_else(|| m.codec.clone());

                    if let Ok(probed) = crate::scanner::tags::read_tags(tp, Some(orig_rel), None) {
                        (
                            probed.format.as_str().to_string(),
                            probed.sample_rate.map(i64::from),
                            probed.bit_depth.map(i64::from),
                            probed.bitrate_kbps.map(i64::from),
                            probed.duration_ms,
                        )
                    } else {
                        (
                            fallback_codec,
                            m.sample_rate,
                            m.bit_depth,
                            m.bitrate_kbps,
                            m.duration_ms,
                        )
                    }
                } else {
                    (
                        m.codec,
                        m.sample_rate,
                        m.bit_depth,
                        m.bitrate_kbps,
                        m.duration_ms,
                    )
                };

            DuplicateMemberDto {
                track_id: m.track_id,
                title: m.title,
                artist_id: m.artist_id,
                artist: m.artist,
                album_id: m.album_id,
                album: m.album,
                relative_path: m.relative_path,
                media_folder_id: m.media_folder_id,
                codec,
                sample_rate,
                bit_depth,
                bitrate_kbps,
                duration_ms,
                quality_tier: m.quality_tier,
                metadata_score: m.metadata_score,
                plugin_match_count: m.plugin_match_count,
                art_id: m.art_id,
                is_placeholder: m.is_placeholder,
                trash_exists,
            }
        })
        .collect())
}

/// Prunes a duplicate group:
/// 1. Moves each losing audio file to `<trash_dir>/<media_folder_id>/<original_relative_path>`
///    (with timestamp suffix on collision and EXDEV copy+fsync+unlink fallback).
/// 2. Writes `<original_filename>.upnplay` placeholder preserving album/CD tracklist metadata.
/// 3. Migrates playlist/favorite/stream references to the winner and converts the DB record to a placeholder.
pub async fn prune_duplicate_group(
    db: &Database,
    cfg: &AppConfig,
    group_id: i64,
    override_winner_track_id: Option<i64>,
    exclude_track_ids: &[i64],
) -> Result<usize> {
    let exclude_set: HashSet<i64> = exclude_track_ids.iter().copied().collect();
    let default_winner: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT winner_track_id FROM duplicate_groups WHERE id = ?")
            .bind(group_id)
            .fetch_optional(&db.read)
            .await?;

    let winner_track_id = override_winner_track_id
        .or_else(|| default_winner.and_then(|(w,)| w))
        .context("no winner track specified for duplicate group")?;
    if exclude_set.contains(&winner_track_id) {
        anyhow::bail!("winner track cannot also be excluded");
    }

    #[derive(sqlx::FromRow)]
    struct FileTrackInfo {
        track_id: i64,
        media_file_id: i64,
        media_folder_id: String,
        relative_path: String,
        xxhash64: String,
        title: String,
        artist: String,
        album: String,
        album_artist: Option<String>,
        year: Option<i32>,
        disc_number: Option<i32>,
        disc_subtitle: Option<String>,
        track_number: Option<i32>,
        stream_count: i64,
    }

    let members: Vec<FileTrackInfo> = sqlx::query_as(
        "SELECT
            t.id AS track_id,
            mf.id AS media_file_id,
            mf.media_folder_id,
            mf.relative_path,
            mf.xxhash64,
            COALESCE(t.override_title, t.cached_title) AS title,
            COALESCE(t.override_artist, ar.override_name, ar.cached_name, t.cached_artist) AS artist,
            COALESCE(al.override_title, al.cached_title, t.override_album, t.cached_album) AS album,
            CASE
                WHEN al.is_compilation != 0 AND al.album_artist_id IS NULL THEN NULL
                ELSE COALESCE(al_ar.override_name, al_ar.cached_name, t.override_album_artist, t.cached_album_artist)
            END AS album_artist,
            COALESCE(t.override_year, al.override_year, al.cached_year, t.cached_year) AS year,
            COALESCE(t.override_disc_number, t.cached_disc_number) AS disc_number,
            COALESCE(t.override_disc_subtitle, t.cached_disc_subtitle) AS disc_subtitle,
            COALESCE(t.override_track_number, t.cached_track_number) AS track_number,
            t.stream_count
         FROM duplicate_members dm
         JOIN tracks t ON t.id = dm.track_id
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         LEFT JOIN artists al_ar ON al_ar.id = al.album_artist_id
         WHERE dm.group_id = ? AND mf.is_placeholder = 0 AND mf.missing = 0",
    )
    .bind(group_id)
    .fetch_all(&db.read)
    .await?;

    let winner = members
        .iter()
        .find(|m| m.track_id == winner_track_id)
        .context("winner track is not an active member of this duplicate group")?;

    let mut pruned_count = 0usize;

    for loser in members
        .iter()
        .filter(|m| m.track_id != winner_track_id && !exclude_set.contains(&m.track_id))
    {
        let folder = cfg
            .paths
            .media_folders
            .iter()
            .find(|f| f.id == loser.media_folder_id)
            .with_context(|| format!("unknown media_folder_id {}", loser.media_folder_id))?;
        let src_abs = folder.path.join(&loser.relative_path);

        // 1. Move to Trash
        let trash_dest = compute_trash_path(
            &cfg.paths.trash_dir,
            &loser.media_folder_id,
            &loser.relative_path,
        );
        if src_abs.exists() {
            move_to_trash(&src_abs, &trash_dest)?;
        }

        // 2. Write `<original_filename>.upnplay` placeholder
        let ph_abs = placeholder_path_for(&src_abs);
        let ph_rel = format!("{}.upnplay", loser.relative_path);
        let ph = PlaceholderFile {
            version: 1,
            target_media_folder_id: winner.media_folder_id.clone(),
            target_relative_path: winner.relative_path.clone(),
            target_xxhash64: winner.xxhash64.clone(),
            title: loser.title.clone(),
            artist: loser.artist.clone(),
            album: loser.album.clone(),
            album_artist: loser.album_artist.clone(),
            year: loser.year,
            disc_number: loser.disc_number,
            disc_subtitle: loser.disc_subtitle.clone(),
            track_number: loser.track_number,
        };
        write_placeholder(&ph_abs, &ph)?;

        // 3. Migrate DB references (playlists, favorites, stream counts) & convert media_files row to placeholder
        sqlx::query("UPDATE playlist_tracks SET track_id = ? WHERE track_id = ?")
            .bind(winner.track_id)
            .bind(loser.track_id)
            .execute(&db.write)
            .await?;

        sqlx::query(
            "INSERT OR IGNORE INTO favorites (username, entity_type, entity_id, created_at)
             SELECT username, 'track', ?, created_at FROM favorites WHERE entity_type = 'track' AND entity_id = ?",
        )
        .bind(winner.track_id)
        .bind(loser.track_id)
        .execute(&db.write)
        .await?;
        sqlx::query("DELETE FROM favorites WHERE entity_type = 'track' AND entity_id = ?")
            .bind(loser.track_id)
            .execute(&db.write)
            .await?;

        if loser.stream_count > 0 {
            sqlx::query("UPDATE tracks SET stream_count = stream_count + ? WHERE id = ?")
                .bind(loser.stream_count)
                .bind(winner.track_id)
                .execute(&db.write)
                .await?;
        }

        sqlx::query(
            "UPDATE media_files
             SET relative_path = ?, is_placeholder = 1, target_file_id = ?,
                 target_media_folder_id = ?, target_relative_path = ?, target_xxhash64 = ?,
                 dangling = 0, updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(&ph_rel)
        .bind(winner.media_file_id)
        .bind(&winner.media_folder_id)
        .bind(&winner.relative_path)
        .bind(&winner.xxhash64)
        .bind(loser.media_file_id)
        .execute(&db.write)
        .await?;

        pruned_count += 1;
    }

    let remaining_physical = members
        .iter()
        .filter(|m| m.track_id == winner_track_id || exclude_set.contains(&m.track_id))
        .count();
    let next_status = if remaining_physical <= 1 {
        "pruned"
    } else {
        "weak"
    };

    sqlx::query(
        "UPDATE duplicate_groups SET status = ?, winner_track_id = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(next_status)
    .bind(winner.track_id)
    .bind(group_id)
    .execute(&db.write)
    .await?;

    Ok(pruned_count)
}

pub fn find_trashed_file(
    trash_dir: &Path,
    media_folder_id: &str,
    original_rel: &str,
) -> Option<PathBuf> {
    let base = trash_dir.join(media_folder_id).join(original_rel);
    let mut matches: Vec<PathBuf> = Vec::new();
    if base.is_file() {
        matches.push(base.clone());
    }
    if let (Some(parent), Some(file_name)) = (base.parent(), base.file_name().and_then(|n| n.to_str()))
    {
        let prefix = format!("{file_name}.");
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(&prefix))
                {
                    matches.push(p);
                }
            }
        }
    }
    // Prefer the most recently modified trashed copy (breaking ties by filename descending)
    matches.sort_by(|a, b| {
        let ma = std::fs::metadata(a).and_then(|m| m.modified()).ok();
        let mb = std::fs::metadata(b).and_then(|m| m.modified()).ok();
        ma.cmp(&mb).then_with(|| a.cmp(b))
    });
    matches.pop()
}

/// Restores a pruned placeholder member from Trash back to its original path.
pub async fn restore_duplicate_member(
    db: &Database,
    cfg: &AppConfig,
    group_id: i64,
    track_id: i64,
) -> Result<()> {
    let row: Option<(i64, String, String, bool)> = sqlx::query_as(
        "SELECT mf.id, mf.media_folder_id, mf.relative_path, (mf.is_placeholder != 0)
         FROM duplicate_members dm
         JOIN tracks t ON t.id = dm.track_id
         JOIN media_files mf ON mf.id = t.media_file_id
         WHERE dm.group_id = ? AND t.id = ?",
    )
    .bind(group_id)
    .bind(track_id)
    .fetch_optional(&db.read)
    .await?;

    let (media_file_id, media_folder_id, ph_rel, is_placeholder) =
        row.context("duplicate member not found")?;
    anyhow::ensure!(is_placeholder, "member is not a placeholder");

    let orig_rel = ph_rel
        .strip_suffix(".upnplay")
        .context("placeholder path does not end with .upnplay")?
        .to_string();

    let trash_src = find_trashed_file(&cfg.paths.trash_dir, &media_folder_id, &orig_rel)
        .context("trashed file no longer exists")?;

    let folder = cfg
        .paths
        .media_folders
        .iter()
        .find(|f| f.id == media_folder_id)
        .with_context(|| format!("unknown media_folder_id {media_folder_id}"))?;
    let dest_abs = folder.path.join(&orig_rel);
    let ph_abs = folder.path.join(&ph_rel);

    move_to_trash(&trash_src, &dest_abs)?;
    let _ = std::fs::remove_file(&ph_abs);

    let (size_bytes, mtime_ns, inode) = crate::scanner::hash::stat_file(&dest_abs)
        .map(|s| (s.size_bytes, s.mtime_ns, s.inode))
        .unwrap_or((0, 0, 0));
    let hash = crate::scanner::hash::xxhash64_file(&dest_abs).ok();

    // Re-probe the restored audio file so codec, bitrate, sample_rate, bit_depth,
    // duration_ms, and quality_tier reflect the actual restored file rather than
    // the canonical target's technical metadata.
    let probed = crate::scanner::tags::read_tags(&dest_abs, Some(&orig_rel), None).ok();
    let codec = probed
        .as_ref()
        .map(|p| p.format.as_str().to_string())
        .or_else(|| {
            crate::scanner::codec::AudioFormat::from_path(&dest_abs)
                .map(|f| f.as_str().to_string())
        });
    let sample_rate = probed.as_ref().and_then(|p| p.sample_rate.map(i64::from));
    let bit_depth = probed.as_ref().and_then(|p| p.bit_depth.map(i64::from));
    let bitrate_kbps = probed.as_ref().and_then(|p| p.bitrate_kbps.map(i64::from));
    let duration_ms = probed.as_ref().map(|p| p.duration_ms);

    sqlx::query(
        "UPDATE media_files
         SET relative_path = ?, is_placeholder = 0,
             target_file_id = NULL, target_media_folder_id = NULL,
             target_relative_path = NULL, target_xxhash64 = NULL,
             dangling = 0, size_bytes = ?, mtime_ns = ?, inode = ?,
             xxhash64 = COALESCE(?, xxhash64),
             codec = COALESCE(?, codec),
             sample_rate = CASE WHEN ? THEN ? ELSE sample_rate END,
             bit_depth = CASE WHEN ? THEN ? ELSE bit_depth END,
             bitrate_kbps = CASE WHEN ? THEN ? ELSE bitrate_kbps END,
             duration_ms = COALESCE(?, duration_ms),
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&orig_rel)
    .bind(size_bytes)
    .bind(mtime_ns)
    .bind(inode)
    .bind(hash)
    .bind(&codec)
    .bind(probed.is_some())
    .bind(sample_rate)
    .bind(probed.is_some())
    .bind(bit_depth)
    .bind(probed.is_some())
    .bind(bitrate_kbps)
    .bind(duration_ms)
    .bind(media_file_id)
    .execute(&db.write)
    .await?;

    if let Some(ref p) = probed {
        let quality_tier = crate::scanner::codec::compute_quality_tier_rank(
            &p.format,
            p.sample_rate,
            p.bit_depth,
            &cfg.deduplication.quality_tiers,
        );
        sqlx::query(
            "UPDATE tracks
             SET quality_tier = ?, updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(quality_tier)
        .bind(track_id)
        .execute(&db.write)
        .await?;
    }

    // Re-open the duplicate group as active ('weak') when >=2 physical copies now exist,
    // so the user can immediately choose the restored copy as canonical if desired.
    let active_physical: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)
         FROM duplicate_members dm
         JOIN tracks t ON t.id = dm.track_id
         JOIN media_files mf ON mf.id = t.media_file_id
         WHERE dm.group_id = ? AND mf.is_placeholder = 0 AND mf.missing = 0",
    )
    .bind(group_id)
    .fetch_one(&db.read)
    .await?;
    let next_status = if active_physical >= 2 { "weak" } else { "dismissed" };

    sqlx::query(
        "UPDATE duplicate_groups SET status = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(next_status)
    .bind(group_id)
    .execute(&db.write)
    .await?;

    Ok(())
}

/// Copies the canonical file in place of a pruned placeholder member when the trashed file is gone.
pub async fn copy_canonical_to_member(
    db: &Database,
    cfg: &AppConfig,
    group_id: i64,
    track_id: i64,
) -> Result<()> {
    #[derive(sqlx::FromRow)]
    struct TargetRow {
        media_file_id: i64,
        media_folder_id: String,
        ph_rel: String,
        target_media_folder_id: Option<String>,
        target_relative_path: Option<String>,
        winner_track_id: Option<i64>,
    }

    let target: TargetRow = sqlx::query_as(
        "SELECT
            mf.id AS media_file_id,
            mf.media_folder_id,
            mf.relative_path AS ph_rel,
            mf.target_media_folder_id,
            mf.target_relative_path,
            dg.winner_track_id
         FROM duplicate_members dm
         JOIN duplicate_groups dg ON dg.id = dm.group_id
         JOIN tracks t ON t.id = dm.track_id
         JOIN media_files mf ON mf.id = t.media_file_id
         WHERE dm.group_id = ? AND t.id = ? AND mf.is_placeholder != 0",
    )
    .bind(group_id)
    .bind(track_id)
    .fetch_optional(&db.read)
    .await?
    .context("placeholder duplicate member not found")?;

    #[derive(sqlx::FromRow)]
    struct CanonicalRow {
        media_folder_id: String,
        relative_path: String,
        codec: String,
        duration_ms: i64,
        sample_rate: Option<i64>,
        bit_depth: Option<i64>,
        bitrate_kbps: Option<i64>,
        size_bytes: i64,
        xxhash64: String,
        quality_tier: i64,
        metadata_score: i64,
    }

    let canonical: CanonicalRow = if let (Some(tf), Some(tr)) = (
        target.target_media_folder_id.as_deref(),
        target.target_relative_path.as_deref(),
    ) {
        sqlx::query_as(
            "SELECT mf.media_folder_id, mf.relative_path, mf.codec,
                    mf.duration_ms, mf.sample_rate, mf.bit_depth, mf.bitrate_kbps,
                    mf.size_bytes, mf.xxhash64, t.quality_tier, t.metadata_score
             FROM media_files mf
             JOIN tracks t ON t.media_file_id = mf.id
             WHERE mf.media_folder_id = ? AND mf.relative_path = ? AND mf.is_placeholder = 0
             LIMIT 1",
        )
        .bind(tf)
        .bind(tr)
        .fetch_optional(&db.read)
        .await?
        .context("canonical file not found")?
    } else if let Some(wid) = target.winner_track_id {
        sqlx::query_as(
            "SELECT mf.media_folder_id, mf.relative_path, mf.codec,
                    mf.duration_ms, mf.sample_rate, mf.bit_depth, mf.bitrate_kbps,
                    mf.size_bytes, mf.xxhash64, t.quality_tier, t.metadata_score
             FROM tracks t
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE t.id = ? AND mf.is_placeholder = 0
             LIMIT 1",
        )
        .bind(wid)
        .fetch_optional(&db.read)
        .await?
        .context("canonical track not found")?
    } else {
        anyhow::bail!("no canonical target found for placeholder");
    };

    let src_folder = cfg
        .paths
        .media_folders
        .iter()
        .find(|f| f.id == canonical.media_folder_id)
        .with_context(|| format!("unknown media_folder_id {}", canonical.media_folder_id))?;
    let src_abs = src_folder.path.join(&canonical.relative_path);
    anyhow::ensure!(src_abs.is_file(), "canonical audio file missing on disk");

    let dest_folder = cfg
        .paths
        .media_folders
        .iter()
        .find(|f| f.id == target.media_folder_id)
        .with_context(|| format!("unknown media_folder_id {}", target.media_folder_id))?;

    let orig_rel = target
        .ph_rel
        .strip_suffix(".upnplay")
        .context("placeholder path does not end with .upnplay")?;
    let canon_ext = Path::new(&canonical.relative_path)
        .extension()
        .and_then(|e| e.to_str());
    let dest_rel = if let Some(ext) = canon_ext {
        let mut p = PathBuf::from(orig_rel);
        p.set_extension(ext);
        p.to_string_lossy().replace('\\', "/")
    } else {
        orig_rel.to_string()
    };

    let dest_abs = dest_folder.path.join(&dest_rel);
    if let Some(parent) = dest_abs.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(&src_abs, &dest_abs)?;
    if let Ok(f) = std::fs::File::open(&dest_abs) {
        let _ = f.sync_all();
    }
    let _ = std::fs::remove_file(dest_folder.path.join(&target.ph_rel));

    let (size_bytes, mtime_ns, inode) = crate::scanner::hash::stat_file(&dest_abs)
        .map(|s| (s.size_bytes, s.mtime_ns, s.inode))
        .unwrap_or((canonical.size_bytes, 0, 0));

    sqlx::query(
        "UPDATE media_files
         SET relative_path = ?, is_placeholder = 0,
             target_file_id = NULL, target_media_folder_id = NULL,
             target_relative_path = NULL, target_xxhash64 = NULL,
             dangling = 0, codec = ?, duration_ms = ?,
             sample_rate = ?, bit_depth = ?, bitrate_kbps = ?,
             size_bytes = ?, mtime_ns = ?, inode = ?, xxhash64 = ?,
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&dest_rel)
    .bind(&canonical.codec)
    .bind(canonical.duration_ms)
    .bind(canonical.sample_rate)
    .bind(canonical.bit_depth)
    .bind(canonical.bitrate_kbps)
    .bind(size_bytes)
    .bind(mtime_ns)
    .bind(inode)
    .bind(&canonical.xxhash64)
    .bind(target.media_file_id)
    .execute(&db.write)
    .await?;

    sqlx::query(
        "UPDATE tracks SET quality_tier = ?, metadata_score = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(canonical.quality_tier)
    .bind(canonical.metadata_score)
    .bind(track_id)
    .execute(&db.write)
    .await?;

    sqlx::query(
        "UPDATE duplicate_groups SET status = 'dismissed', updated_at = datetime('now') WHERE id = ?",
    )
    .bind(group_id)
    .execute(&db.write)
    .await?;

    Ok(())
}

fn compute_trash_path(trash_dir: &Path, media_folder_id: &str, relative_path: &str) -> PathBuf {
    let base = trash_dir.join(media_folder_id).join(relative_path);
    if !base.exists() {
        return base;
    }
    let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
    let mut os = base.into_os_string();
    os.push(format!(".{ts}"));
    PathBuf::from(os)
}

fn move_to_trash(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            // Cross-filesystem (EXDEV) fallback: copy + fsync + unlink
            std::fs::copy(src, dst).with_context(|| {
                format!(
                    "failed to copy {} to trash {}",
                    src.display(),
                    dst.display()
                )
            })?;
            if let Ok(f) = std::fs::File::open(dst) {
                let _ = f.sync_all();
            }
            std::fs::remove_file(src)?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn trash_move_handles_collisions() {
        let dir = tempdir().unwrap();
        let trash = dir.path().join("trash");
        let f1 = dir.path().join("song.mp3");
        let f2 = dir.path().join("song2.mp3");
        std::fs::write(&f1, b"first").unwrap();
        std::fs::write(&f2, b"second").unwrap();

        let p1 = compute_trash_path(&trash, "main", "album/song.mp3");
        move_to_trash(&f1, &p1).unwrap();
        assert!(p1.exists());
        assert!(!f1.exists());

        let p2 = compute_trash_path(&trash, "main", "album/song.mp3");
        assert_ne!(p1, p2);
        move_to_trash(&f2, &p2).unwrap();
        assert!(p2.exists());
    }
}
