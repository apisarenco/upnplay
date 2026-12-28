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
    pub artist: String,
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
        #[derive(sqlx::FromRow)]
        struct MRow {
            track_id: i64,
            title: String,
            artist: String,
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
        }
        let members: Vec<MRow> = sqlx::query_as(
            "SELECT
                t.id AS track_id,
                COALESCE(t.override_title, t.cached_title) AS title,
                COALESCE(t.override_artist, t.cached_artist) AS artist,
                COALESCE(t.override_album, t.cached_album) AS album,
                mf.relative_path,
                mf.media_folder_id,
                mf.codec,
                mf.sample_rate,
                mf.bit_depth,
                mf.bitrate_kbps,
                mf.duration_ms,
                t.quality_tier,
                t.metadata_score,
                t.plugin_match_count
             FROM duplicate_members dm
             JOIN tracks t ON t.id = dm.track_id
             JOIN media_files mf ON mf.id = t.media_file_id
             WHERE dm.group_id = ? AND mf.missing = 0",
        )
        .bind(id)
        .fetch_all(&db.read)
        .await?;

        out.push(DuplicateGroupDto {
            id,
            status,
            winner_track_id,
            similarity_score,
            members: members
                .into_iter()
                .map(|m| DuplicateMemberDto {
                    track_id: m.track_id,
                    title: m.title,
                    artist: m.artist,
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
                })
                .collect(),
        });
    }
    Ok(out)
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
