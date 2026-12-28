use crate::config::AppConfig;
use crate::db::Database;
use crate::scanner::codec::normalize_text;
use crate::scanner::placeholder::{PlaceholderFile, placeholder_path_for, write_placeholder};
use anyhow::{Context, Result};
use chrono::Utc;
use serde::Serialize;
use std::collections::HashMap;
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

/// Scans all active physical tracks and flags duplicate candidates / weak duplicates
/// based on normalized artist, duration tolerance (±N secs), and Levenshtein title similarity.
pub async fn detect_duplicates(db: &Database, cfg: &AppConfig) -> Result<usize> {
    if !cfg.features.deduplication {
        return Ok(0);
    }

    let rows: Vec<CandidateTrack> = sqlx::query_as(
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
    .await?;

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
        let mut visited = vec![false; tracks.len()];
        for i in 0..tracks.len() {
            if visited[i] {
                continue;
            }
            let mut group = vec![tracks[i].clone()];
            let mut min_sim = 1.0f64;
            let norm_i = normalize_text(&tracks[i].title);

            for j in (i + 1)..tracks.len() {
                if visited[j] {
                    continue;
                }
                if (tracks[i].duration_ms - tracks[j].duration_ms).abs() > tol_ms {
                    continue;
                }
                let norm_j = normalize_text(&tracks[j].title);
                let sim = normalized_levenshtein(&norm_i, &norm_j);
                if sim >= sim_threshold {
                    visited[j] = true;
                    min_sim = min_sim.min(sim);
                    group.push(tracks[j].clone());
                }
            }

            if group.len() >= 2 {
                visited[i] = true;
                // Check if all these tracks are already in an existing active/dismissed group
                let first_id = group[0].id;
                let existing: Option<(i64,)> = sqlx::query_as(
                    "SELECT dm.group_id FROM duplicate_members dm
                     JOIN duplicate_groups dg ON dg.id = dm.group_id
                     WHERE dm.track_id = ? AND dg.status != 'pruned'
                     LIMIT 1",
                )
                .bind(first_id)
                .fetch_optional(&db.read)
                .await?;

                if existing.is_some() {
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
    }

    info!(created_groups, "duplicate detection pass completed");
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
            let trash_exists = if m.is_placeholder {
                if let (Some(td), Some(orig_rel)) =
                    (trash_dir, m.relative_path.strip_suffix(".upnplay"))
                {
                    find_trashed_file(td, &m.media_folder_id, orig_rel).is_some()
                } else {
                    false
                }
            } else {
                false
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
                codec: m.codec,
                sample_rate: m.sample_rate,
                bit_depth: m.bit_depth,
                bitrate_kbps: m.bitrate_kbps,
                duration_ms: m.duration_ms,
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
) -> Result<usize> {
    let default_winner: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT winner_track_id FROM duplicate_groups WHERE id = ?")
            .bind(group_id)
            .fetch_optional(&db.read)
            .await?;

    let winner_track_id = override_winner_track_id
        .or_else(|| default_winner.and_then(|(w,)| w))
        .context("no winner track specified for duplicate group")?;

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
            COALESCE(t.override_artist, t.cached_artist) AS artist,
            COALESCE(t.override_album, t.cached_album) AS album,
            COALESCE(t.override_album_artist, t.cached_album_artist) AS album_artist,
            COALESCE(t.override_year, t.cached_year) AS year,
            COALESCE(t.override_disc_number, t.cached_disc_number) AS disc_number,
            COALESCE(t.override_disc_subtitle, t.cached_disc_subtitle) AS disc_subtitle,
            COALESCE(t.override_track_number, t.cached_track_number) AS track_number,
            t.stream_count
         FROM duplicate_members dm
         JOIN tracks t ON t.id = dm.track_id
         JOIN media_files mf ON mf.id = t.media_file_id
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

    for loser in members.iter().filter(|m| m.track_id != winner_track_id) {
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

    sqlx::query(
        "UPDATE duplicate_groups SET status = 'pruned', winner_track_id = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(winner.track_id)
    .bind(group_id)
    .execute(&db.write)
    .await?;

    Ok(pruned_count)
}

fn find_trashed_file(trash_dir: &Path, media_folder_id: &str, original_rel: &str) -> Option<PathBuf> {
    let base = trash_dir.join(media_folder_id).join(original_rel);
    if base.is_file() {
        return Some(base);
    }
    let parent = base.parent()?;
    let file_name = base.file_name()?.to_str()?;
    let prefix = format!("{file_name}.");
    let mut matches: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    matches.sort();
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

    sqlx::query(
        "UPDATE media_files
         SET relative_path = ?, is_placeholder = 0,
             target_file_id = NULL, target_media_folder_id = NULL,
             target_relative_path = NULL, target_xxhash64 = NULL,
             dangling = 0, size_bytes = ?, mtime_ns = ?, inode = ?,
             xxhash64 = COALESCE(?, xxhash64),
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&orig_rel)
    .bind(size_bytes)
    .bind(mtime_ns)
    .bind(inode)
    .bind(hash)
    .bind(media_file_id)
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
