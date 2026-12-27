pub mod codec;
pub mod hash;
pub mod merge;
pub mod placeholder;
pub mod tags;
pub mod watcher;

use crate::art::{find_folder_art, store_art_asset};
use crate::config::AppConfig;
use crate::db::Database;
use crate::scanner::codec::{AudioFormat, compute_quality_tier_rank, normalize_text};
use crate::scanner::hash::{stat_file, xxhash64_file};
use crate::scanner::merge::{merge_field, merge_opt_field};
use crate::scanner::placeholder::{
    PlaceholderFile, is_placeholder_path, read_placeholder, write_placeholder,
};
use crate::scanner::tags::{WriteableTags, read_tags, write_tags_utf8};
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn};
use walkdir::WalkDir;

#[derive(Debug, Default, Clone)]
pub struct ScanStats {
    pub scanned_files: usize,
    pub skipped_unchanged: usize,
    pub updated_files: usize,
    pub placeholders_resolved: usize,
    pub missing_marked: usize,
    pub errors: usize,
}

/// Runs a full reconciliation scan across all configured media folders.
pub async fn scan_all_folders(db: &Database, cfg: &AppConfig) -> Result<ScanStats> {
    let mut stats = ScanStats::default();
    let mut seen_keys: HashSet<(String, String)> = HashSet::new();
    let mut placeholder_paths: Vec<(String, String, PathBuf)> = Vec::new();

    for folder in &cfg.paths.media_folders {
        if !folder.path.exists() {
            warn!(
                folder_id = %folder.id,
                path = %folder.path.display(),
                "configured media folder does not exist; skipping"
            );
            continue;
        }
        for entry in WalkDir::new(&folder.path)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                e.depth() == 0
                    || e.file_name()
                        .to_str()
                        .is_none_or(|name| !is_ignored_component(name))
            })
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let abs = entry.path();
            let Ok(rel) = abs.strip_prefix(&folder.path) else {
                continue;
            };
            if is_ignored_path(rel) {
                continue;
            }
            let rel_str = rel.to_string_lossy().replace('\\', "/");

            if is_placeholder_path(abs) {
                seen_keys.insert((folder.id.clone(), rel_str.clone()));
                placeholder_paths.push((folder.id.clone(), rel_str, abs.to_path_buf()));
                continue;
            }

            if AudioFormat::from_path(abs).is_none() {
                continue;
            }

            seen_keys.insert((folder.id.clone(), rel_str.clone()));
            match scan_single_audio_file(db, cfg, &folder.id, &rel_str, abs, false).await {
                Ok(SingleScanOutcome::Skipped) => stats.skipped_unchanged += 1,
                Ok(SingleScanOutcome::Updated) => stats.updated_files += 1,
                Err(e) => {
                    warn!(path = %abs.display(), error = %e, "failed to scan audio file");
                    stats.errors += 1;
                }
            }
            stats.scanned_files += 1;
        }
    }

    // Second pass: ingest & resolve .upnplay placeholder files (so targets exist first)
    for (folder_id, rel_str, abs) in placeholder_paths {
        match scan_placeholder_file(db, &folder_id, &rel_str, &abs).await {
            Ok(_) => stats.placeholders_resolved += 1,
            Err(e) => {
                warn!(path = %abs.display(), error = %e, "failed to scan .upnplay placeholder");
                stats.errors += 1;
            }
        }
    }

    // Mark files not seen during full scan as missing
    let existing: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, media_folder_id, relative_path FROM media_files WHERE missing = 0")
            .fetch_all(&db.read)
            .await?;

    for (id, folder_id, rel_path) in existing {
        if !seen_keys.contains(&(folder_id, rel_path)) {
            sqlx::query("UPDATE media_files SET missing = 1, updated_at = datetime('now') WHERE id = ?")
                .bind(id)
                .execute(&db.write)
                .await?;
            stats.missing_marked += 1;
        }
    }

    let merged_albums = reconcile_albums_by_tags(db).await?;
    if merged_albums > 0 {
        info!(merged_albums, "merged duplicate album rows by tags");
    }

    info!(?stats, "full library scan completed");
    Ok(stats)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingleScanOutcome {
    Skipped,
    Updated,
}

/// Scans a single physical audio file with early-exit `(mtime, size)` -> `xxhash64` check
/// and field-level latest-change-wins tag merge.
pub async fn scan_single_audio_file(
    db: &Database,
    cfg: &AppConfig,
    folder_id: &str,
    rel_path: &str,
    abs_path: &Path,
    force_reparse: bool,
) -> Result<SingleScanOutcome> {
    let stat = stat_file(abs_path)?;

    let existing: Option<(i64, i64, i64, String, Option<String>)> = sqlx::query_as(
        "SELECT id, size_bytes, mtime_ns, xxhash64, encoding_override
         FROM media_files
         WHERE media_folder_id = ? AND relative_path = ?",
    )
    .bind(folder_id)
    .bind(rel_path)
    .fetch_optional(&db.read)
    .await?;

    // Fast early-exit: mtime & size unchanged
    if let Some((file_id, old_size, old_mtime, ref old_hash, ref enc_ovr)) = existing {
        if !force_reparse && old_size == stat.size_bytes && old_mtime == stat.mtime_ns {
            sqlx::query("UPDATE media_files SET missing = 0 WHERE id = ? AND missing = 1")
                .bind(file_id)
                .execute(&db.write)
                .await?;
            return Ok(SingleScanOutcome::Skipped);
        }

        let new_hash = {
            let abs = abs_path.to_path_buf();
            tokio::task::spawn_blocking(move || xxhash64_file(&abs)).await??
        };
        if !force_reparse && new_hash == *old_hash {
            sqlx::query(
                "UPDATE media_files SET mtime_ns = ?, inode = ?, missing = 0, updated_at = datetime('now') WHERE id = ?",
            )
            .bind(stat.mtime_ns)
            .bind(stat.inode)
            .bind(file_id)
            .execute(&db.write)
            .await?;
            return Ok(SingleScanOutcome::Skipped);
        }

        let parsed = {
            let abs = abs_path.to_path_buf();
            let rel = rel_path.to_string();
            let enc = enc_ovr.clone();
            tokio::task::spawn_blocking(move || read_tags(&abs, Some(&rel), enc.as_deref())).await??
        };
        upsert_media_and_track(
            db,
            cfg,
            Some(file_id),
            folder_id,
            rel_path,
            abs_path,
            stat,
            &new_hash,
            &parsed,
        )
        .await?;
        return Ok(SingleScanOutcome::Updated);
    }

    // New path: compute xxhash64 and check if this is an offline move/rename of a missing file
    let new_hash = xxhash64_file(abs_path)?;
    let moved_from: Option<(i64, Option<String>)> = sqlx::query_as(
        "SELECT id, encoding_override FROM media_files
         WHERE xxhash64 = ? AND is_placeholder = 0 AND missing = 1
         LIMIT 1",
    )
    .bind(&new_hash)
    .fetch_optional(&db.read)
    .await?;

    if let Some((old_id, enc_ovr)) = moved_from {
        debug!(old_id, rel_path, "matched moved/renamed file via xxhash64");
        sqlx::query(
            "UPDATE media_files
             SET media_folder_id = ?, relative_path = ?, size_bytes = ?, mtime_ns = ?, inode = ?, missing = 0, updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(folder_id)
        .bind(rel_path)
        .bind(stat.size_bytes)
        .bind(stat.mtime_ns)
        .bind(stat.inode)
        .bind(old_id)
        .execute(&db.write)
        .await?;

        if force_reparse {
            let parsed = {
                let abs = abs_path.to_path_buf();
                let rel = rel_path.to_string();
                let enc = enc_ovr.clone();
                tokio::task::spawn_blocking(move || read_tags(&abs, Some(&rel), enc.as_deref()))
                    .await??
            };
            upsert_media_and_track(
                db,
                cfg,
                Some(old_id),
                folder_id,
                rel_path,
                abs_path,
                stat,
                &new_hash,
                &parsed,
            )
            .await?;
        }
        return Ok(SingleScanOutcome::Updated);
    }

    let parsed_tags = {
        let abs = abs_path.to_path_buf();
        let rel = rel_path.to_string();
        tokio::task::spawn_blocking(move || read_tags(&abs, Some(&rel), None)).await??
    };
    upsert_media_and_track(
        db,
        cfg,
        None,
        folder_id,
        rel_path,
        abs_path,
        stat,
        &new_hash,
        &parsed_tags,
    )
    .await?;
    Ok(SingleScanOutcome::Updated)
}

#[allow(clippy::too_many_arguments)]
async fn upsert_media_and_track(
    db: &Database,
    cfg: &AppConfig,
    existing_file_id: Option<i64>,
    folder_id: &str,
    rel_path: &str,
    abs_path: &Path,
    stat: hash::FileStat,
    xxhash64: &str,
    parsed: &tags::ParsedTags,
) -> Result<i64> {
    let quality_tier = compute_quality_tier_rank(
        &parsed.format,
        parsed.sample_rate,
        parsed.bit_depth,
        &cfg.deduplication.quality_tiers,
    );

    let file_id = if let Some(id) = existing_file_id {
        sqlx::query(
            "UPDATE media_files
             SET size_bytes = ?, mtime_ns = ?, inode = ?, xxhash64 = ?, codec = ?,
                 sample_rate = ?, bit_depth = ?, bitrate_kbps = ?, duration_ms = ?,
                 missing = 0, updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(stat.size_bytes)
        .bind(stat.mtime_ns)
        .bind(stat.inode)
        .bind(xxhash64)
        .bind(parsed.format.as_str())
        .bind(parsed.sample_rate.map(|v| v as i64))
        .bind(parsed.bit_depth.map(|v| v as i64))
        .bind(parsed.bitrate_kbps.map(|v| v as i64))
        .bind(parsed.duration_ms)
        .bind(id)
        .execute(&db.write)
        .await?;
        id
    } else {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO media_files (
                media_folder_id, relative_path, is_placeholder, size_bytes, mtime_ns, inode,
                xxhash64, codec, sample_rate, bit_depth, bitrate_kbps, duration_ms, missing
             ) VALUES (?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
             RETURNING id",
        )
        .bind(folder_id)
        .bind(rel_path)
        .bind(stat.size_bytes)
        .bind(stat.mtime_ns)
        .bind(stat.inode)
        .bind(xxhash64)
        .bind(parsed.format.as_str())
        .bind(parsed.sample_rate.map(|v| v as i64))
        .bind(parsed.bit_depth.map(|v| v as i64))
        .bind(parsed.bitrate_kbps.map(|v| v as i64))
        .bind(parsed.duration_ms)
        .fetch_one(&db.write)
        .await?
    };

    // Resolve art (folder art > embedded art; admin & plugin art live in override/higher precedence)
    let mut art_id: Option<i64> = None;
    if let Some(parent) = abs_path.parent()
        && let Some((bytes, mime)) = find_folder_art(parent)
        && let Ok(id) = store_art_asset(db, &cfg.paths.art_cache_dir, &bytes, &mime, "folder").await
    {
        art_id = Some(id);
    }
    if art_id.is_none()
        && let Some((ref bytes, ref mime)) = parsed.embedded_art
        && let Ok(id) = store_art_asset(db, &cfg.paths.art_cache_dir, bytes, mime, "embedded").await
    {
        art_id = Some(id);
    }

    let artist_id = get_or_create_artist(db, &parsed.artist).await?;
    let album_artist_name = parsed
        .album_artist
        .as_deref()
        .unwrap_or(&parsed.artist);
    let album_artist_id = get_or_create_artist(db, album_artist_name).await?;
    let album_id = get_or_create_album(
        db,
        album_artist_id,
        &parsed.album,
        parsed.year,
        art_id,
        !cfg.has_full_override_plugin(),
    )
    .await?;

    let metadata_score = compute_metadata_score(parsed);

    // Two-layer latest-change-wins merge if track already exists
    let existing_track: Option<ExistingTrackRow> = sqlx::query_as(
        "SELECT id,
                cached_title, override_title,
                cached_artist, override_artist,
                cached_album, override_album,
                cached_album_artist, override_album_artist,
                cached_year, override_year,
                cached_disc_number, override_disc_number,
                cached_disc_subtitle, override_disc_subtitle,
                cached_track_number, override_track_number
         FROM tracks WHERE media_file_id = ?",
    )
    .bind(file_id)
    .fetch_optional(&db.read)
    .await?;

    if let Some(t) = existing_track {
        let (c_title, o_title) = merge_field(&t.cached_title, &t.override_title, &parsed.title);
        let (c_artist, o_artist) = merge_field(&t.cached_artist, &t.override_artist, &parsed.artist);
        let (c_album, o_album) = merge_field(&t.cached_album, &t.override_album, &parsed.album);
        let (c_aa, o_aa) = merge_opt_field(&t.cached_album_artist, &t.override_album_artist, &parsed.album_artist);
        let (c_year, o_year) = merge_opt_field(&t.cached_year, &t.override_year, &parsed.year);
        let (c_disc, o_disc) = merge_opt_field(&t.cached_disc_number, &t.override_disc_number, &parsed.disc_number);
        let (c_dsub, o_dsub) = merge_opt_field(&t.cached_disc_subtitle, &t.override_disc_subtitle, &parsed.disc_subtitle);
        let (c_tnum, o_tnum) = merge_opt_field(&t.cached_track_number, &t.override_track_number, &parsed.track_number);

        sqlx::query(
            "UPDATE tracks SET
                artist_id = ?, album_id = ?,
                cached_title = ?, override_title = ?,
                cached_artist = ?, override_artist = ?,
                cached_album = ?, override_album = ?,
                cached_album_artist = ?, override_album_artist = ?,
                cached_year = ?, override_year = ?,
                cached_disc_number = ?, override_disc_number = ?,
                cached_disc_subtitle = ?, override_disc_subtitle = ?,
                cached_track_number = ?, override_track_number = ?,
                art_id = COALESCE(?, art_id),
                quality_tier = ?, metadata_score = ?,
                updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(artist_id)
        .bind(album_id)
        .bind(c_title)
        .bind(o_title)
        .bind(c_artist)
        .bind(o_artist)
        .bind(c_album)
        .bind(o_album)
        .bind(c_aa)
        .bind(o_aa)
        .bind(c_year)
        .bind(o_year)
        .bind(c_disc)
        .bind(o_disc)
        .bind(c_dsub)
        .bind(o_dsub)
        .bind(c_tnum)
        .bind(o_tnum)
        .bind(art_id)
        .bind(quality_tier)
        .bind(metadata_score)
        .bind(t.id)
        .execute(&db.write)
        .await?;
        Ok(t.id)
    } else {
        let track_id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO tracks (
                media_file_id, artist_id, album_id,
                cached_title, cached_artist, cached_album, cached_album_artist,
                cached_year, cached_disc_number, cached_disc_subtitle, cached_track_number,
                art_id, quality_tier, metadata_score
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             RETURNING id",
        )
        .bind(file_id)
        .bind(artist_id)
        .bind(album_id)
        .bind(&parsed.title)
        .bind(&parsed.artist)
        .bind(&parsed.album)
        .bind(&parsed.album_artist)
        .bind(parsed.year)
        .bind(parsed.disc_number)
        .bind(&parsed.disc_subtitle)
        .bind(parsed.track_number)
        .bind(art_id)
        .bind(quality_tier)
        .bind(metadata_score)
        .fetch_one(&db.write)
        .await?;
        Ok(track_id)
    }
}

#[derive(sqlx::FromRow)]
struct ExistingTrackRow {
    id: i64,
    cached_title: String,
    override_title: Option<String>,
    cached_artist: String,
    override_artist: Option<String>,
    cached_album: String,
    override_album: Option<String>,
    cached_album_artist: Option<String>,
    override_album_artist: Option<String>,
    cached_year: Option<i32>,
    override_year: Option<i32>,
    cached_disc_number: Option<i32>,
    override_disc_number: Option<i32>,
    cached_disc_subtitle: Option<String>,
    override_disc_subtitle: Option<String>,
    cached_track_number: Option<i32>,
    override_track_number: Option<i32>,
}

/// Ingests a `.upnplay` placeholder symlink, resolving its audio properties from the target file
/// while preserving the original album/CD tracklist metadata.
pub async fn scan_placeholder_file(
    db: &Database,
    folder_id: &str,
    rel_path: &str,
    abs_path: &Path,
) -> Result<i64> {
    let ph = read_placeholder(abs_path)?;
    let stat = stat_file(abs_path)?;

    // Resolve target file by (folder_id, relative_path), falling back to target_xxhash64
    let target: Option<(i64, String, Option<i64>, Option<i64>, Option<i64>, i64)> = sqlx::query_as(
        "SELECT id, codec, sample_rate, bit_depth, bitrate_kbps, duration_ms
         FROM media_files
         WHERE is_placeholder = 0 AND missing = 0
           AND ((media_folder_id = ? AND relative_path = ?) OR xxhash64 = ?)
         LIMIT 1",
    )
    .bind(&ph.target_media_folder_id)
    .bind(&ph.target_relative_path)
    .bind(&ph.target_xxhash64)
    .fetch_optional(&db.read)
    .await?;

    let (target_id, dangling, codec, sr, bd, br, dur) = match target {
        Some((tid, c, sr, bd, br, d)) => (Some(tid), 0i64, c, sr, bd, br, d),
        None => (None, 1i64, "unknown".to_string(), None, None, None, 0i64),
    };

    let file_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO media_files (
            media_folder_id, relative_path, is_placeholder, target_file_id,
            target_media_folder_id, target_relative_path, target_xxhash64, dangling,
            size_bytes, mtime_ns, inode, xxhash64, codec, sample_rate, bit_depth, bitrate_kbps, duration_ms, missing
         ) VALUES (?, ?, 1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
         ON CONFLICT(media_folder_id, relative_path) DO UPDATE SET
            target_file_id = excluded.target_file_id,
            target_media_folder_id = excluded.target_media_folder_id,
            target_relative_path = excluded.target_relative_path,
            target_xxhash64 = excluded.target_xxhash64,
            dangling = excluded.dangling,
            size_bytes = excluded.size_bytes,
            mtime_ns = excluded.mtime_ns,
            codec = excluded.codec,
            sample_rate = excluded.sample_rate,
            bit_depth = excluded.bit_depth,
            bitrate_kbps = excluded.bitrate_kbps,
            duration_ms = excluded.duration_ms,
            missing = 0,
            updated_at = datetime('now')
         RETURNING id",
    )
    .bind(folder_id)
    .bind(rel_path)
    .bind(target_id)
    .bind(&ph.target_media_folder_id)
    .bind(&ph.target_relative_path)
    .bind(&ph.target_xxhash64)
    .bind(dangling)
    .bind(stat.size_bytes)
    .bind(stat.mtime_ns)
    .bind(stat.inode)
    .bind(&ph.target_xxhash64)
    .bind(&codec)
    .bind(sr)
    .bind(bd)
    .bind(br)
    .bind(dur)
    .fetch_one(&db.write)
    .await?;

    let artist_id = get_or_create_artist(db, &ph.artist).await?;
    let aa_name = ph.album_artist.as_deref().unwrap_or(&ph.artist);
    let album_artist_id = get_or_create_artist(db, aa_name).await?;
    let album_id =
        get_or_create_album(db, album_artist_id, &ph.album, ph.year, None, true).await?;

    let track_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO tracks (
            media_file_id, artist_id, album_id,
            cached_title, cached_artist, cached_album, cached_album_artist,
            cached_year, cached_disc_number, cached_disc_subtitle, cached_track_number
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(media_file_id) DO UPDATE SET
            artist_id = excluded.artist_id,
            album_id = excluded.album_id,
            cached_title = excluded.cached_title,
            cached_artist = excluded.cached_artist,
            cached_album = excluded.cached_album,
            cached_album_artist = excluded.cached_album_artist,
            cached_year = excluded.cached_year,
            cached_disc_number = excluded.cached_disc_number,
            cached_disc_subtitle = excluded.cached_disc_subtitle,
            cached_track_number = excluded.cached_track_number,
            updated_at = datetime('now')
         RETURNING id",
    )
    .bind(file_id)
    .bind(artist_id)
    .bind(album_id)
    .bind(&ph.title)
    .bind(&ph.artist)
    .bind(&ph.album)
    .bind(&ph.album_artist)
    .bind(ph.year)
    .bind(ph.disc_number)
    .bind(&ph.disc_subtitle)
    .bind(ph.track_number)
    .fetch_one(&db.write)
    .await?;

    Ok(track_id)
}

/// Writes the effective displayed metadata + art of a track back to disk as UTF-8 tags
/// (or updates the `.upnplay` JSON if it is a placeholder), then syncs SQLite `cached_*`,
/// clears synced `override_*`, and updates `mtime`, `size`, and `xxhash64`.
pub async fn write_displayed_tags_for_track(
    db: &Database,
    cfg: &AppConfig,
    track_id: i64,
) -> Result<()> {
    #[derive(sqlx::FromRow)]
    struct TrackWriteRow {
        media_file_id: i64,
        media_folder_id: String,
        relative_path: String,
        is_placeholder: i64,
        title: String,
        artist: String,
        album: String,
        album_artist: Option<String>,
        year: Option<i32>,
        disc_number: Option<i32>,
        disc_subtitle: Option<String>,
        track_number: Option<i32>,
        effective_art_id: Option<i64>,
    }

    let row: TrackWriteRow = sqlx::query_as(
        "SELECT
            mf.id AS media_file_id,
            mf.media_folder_id,
            mf.relative_path,
            mf.is_placeholder,
            COALESCE(t.override_title, t.cached_title) AS title,
            COALESCE(t.override_artist, ar.override_name, t.cached_artist) AS artist,
            COALESCE(t.override_album, al.override_title, t.cached_album) AS album,
            COALESCE(t.override_album_artist, t.cached_album_artist) AS album_artist,
            COALESCE(t.override_year, al.override_year, t.cached_year) AS year,
            COALESCE(t.override_disc_number, t.cached_disc_number) AS disc_number,
            COALESCE(t.override_disc_subtitle, t.cached_disc_subtitle) AS disc_subtitle,
            COALESCE(t.override_track_number, t.cached_track_number) AS track_number,
            COALESCE(t.override_art_id, t.art_id, al.override_art_id, al.art_id) AS effective_art_id
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         WHERE t.id = ?",
    )
    .bind(track_id)
    .fetch_one(&db.read)
    .await
    .context("track not found for tag write-back")?;

    let folder = cfg
        .paths
        .media_folders
        .iter()
        .find(|f| f.id == row.media_folder_id)
        .with_context(|| format!("unknown media_folder_id {}", row.media_folder_id))?;
    let abs_path = folder.path.join(&row.relative_path);

    if row.is_placeholder != 0 {
        let mut ph: PlaceholderFile = read_placeholder(&abs_path)?;
        ph.title = row.title.clone();
        ph.artist = row.artist.clone();
        ph.album = row.album.clone();
        ph.album_artist = row.album_artist.clone();
        ph.year = row.year;
        ph.disc_number = row.disc_number;
        ph.disc_subtitle = row.disc_subtitle.clone();
        ph.track_number = row.track_number;
        write_placeholder(&abs_path, &ph)?;
    } else {
        let art = if let Some(aid) = row.effective_art_id {
            if let Some((art_path, mime)) = crate::art::get_art_path(db, aid, false).await? {
                std::fs::read(&art_path).ok().map(|b| (b, mime))
            } else {
                None
            }
        } else {
            None
        };

        // Write art as `cover.<ext>` in the album directory if the directory only contains
        // tracks from a single album; embed into audio file tags only if the directory
        // contains songs from multiple albums.
        let embed_art = if let Some((bytes, mime)) = art {
            let multi_album_dir = is_multi_album_directory(db, &row.media_folder_id, &row.relative_path).await?;
            if multi_album_dir {
                Some((bytes, mime))
            } else {
                if let Some(parent) = abs_path.parent() {
                    let ext = match mime.as_str() {
                        "image/png" => "png",
                        "image/webp" => "webp",
                        _ => "jpg",
                    };
                    let cover_path = parent.join(format!("cover.{ext}"));
                    let already_same = std::fs::read(&cover_path)
                        .map(|existing| existing == bytes)
                        .unwrap_or(false);
                    if !already_same {
                        let _ = std::fs::write(&cover_path, &bytes);
                    }
                }
                None
            }
        } else {
            None
        };

        let writeable = WriteableTags {
            title: row.title.clone(),
            artist: row.artist.clone(),
            album: row.album.clone(),
            album_artist: row.album_artist.clone(),
            year: row.year,
            disc_number: row.disc_number,
            disc_subtitle: row.disc_subtitle.clone(),
            track_number: row.track_number,
            art: embed_art,
        };
        write_tags_utf8(&abs_path, &writeable)?;
    }

    let stat = stat_file(&abs_path)?;
    let new_hash = if row.is_placeholder == 0 {
        xxhash64_file(&abs_path)?
    } else {
        String::new()
    };

    if row.is_placeholder == 0 {
        sqlx::query(
            "UPDATE media_files
             SET size_bytes = ?, mtime_ns = ?, inode = ?, xxhash64 = ?, encoding_override = NULL, updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(stat.size_bytes)
        .bind(stat.mtime_ns)
        .bind(stat.inode)
        .bind(&new_hash)
        .bind(row.media_file_id)
        .execute(&db.write)
        .await?;
    } else {
        sqlx::query(
            "UPDATE media_files SET size_bytes = ?, mtime_ns = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(stat.size_bytes)
        .bind(stat.mtime_ns)
        .bind(row.media_file_id)
        .execute(&db.write)
        .await?;
    }

    // Sync cached_* to written values and clear now-synced override_*
    sqlx::query(
        "UPDATE tracks SET
            cached_title = ?, override_title = NULL,
            cached_artist = ?, override_artist = NULL,
            cached_album = ?, override_album = NULL,
            cached_album_artist = ?, override_album_artist = NULL,
            cached_year = ?, override_year = NULL,
            cached_disc_number = ?, override_disc_number = NULL,
            cached_disc_subtitle = ?, override_disc_subtitle = NULL,
            cached_track_number = ?, override_track_number = NULL,
            updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&row.title)
    .bind(&row.artist)
    .bind(&row.album)
    .bind(&row.album_artist)
    .bind(row.year)
    .bind(row.disc_number)
    .bind(&row.disc_subtitle)
    .bind(row.track_number)
    .bind(track_id)
    .execute(&db.write)
    .await?;

    Ok(())
}

/// Returns true if the exact parent directory of `relative_path` contains non-missing tracks
/// belonging to more than one distinct album.
async fn is_multi_album_directory(
    db: &Database,
    media_folder_id: &str,
    relative_path: &str,
) -> Result<bool> {
    let target_dir = Path::new(relative_path)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    let like_pattern = if target_dir.is_empty() {
        "%".to_string()
    } else {
        format!("{target_dir}/%")
    };

    let rows: Vec<(Option<i64>, String)> = sqlx::query_as(
        "SELECT t.album_id, mf.relative_path
         FROM tracks t
         JOIN media_files mf ON mf.id = t.media_file_id
         WHERE mf.media_folder_id = ? AND mf.missing = 0 AND mf.relative_path LIKE ?",
    )
    .bind(media_folder_id)
    .bind(&like_pattern)
    .fetch_all(&db.read)
    .await?;

    let mut distinct_albums = std::collections::HashSet::new();
    for (album_id, rel) in rows {
        let dir = Path::new(&rel)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if dir == target_dir
            && let Some(aid) = album_id
        {
            distinct_albums.insert(aid);
            if distinct_albums.len() > 1 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub async fn get_or_create_artist(db: &Database, name: &str) -> Result<i64> {
    let trimmed = if name.trim().is_empty() {
        "Unknown Artist"
    } else {
        name.trim()
    };
    let norm = normalize_text(trimmed);
    let norm = if norm.is_empty() {
        "unknown artist".to_string()
    } else {
        norm
    };

    if let Some((id,)) =
        sqlx::query_as::<_, (i64,)>("SELECT id FROM artists WHERE normalized_name = ?")
            .bind(&norm)
            .fetch_optional(&db.read)
            .await?
    {
        return Ok(id);
    }

    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO artists (cached_name, normalized_name) VALUES (?, ?)
         ON CONFLICT(normalized_name) DO UPDATE SET updated_at = datetime('now')
         RETURNING id",
    )
    .bind(trimmed)
    .bind(&norm)
    .fetch_one(&db.write)
    .await?;
    Ok(id)
}

/// Groups albums strictly by tags: `(album_artist_id, album_title)` (case-insensitive),
/// independent of directory layout.
pub async fn get_or_create_album(
    db: &Database,
    album_artist_id: i64,
    title: &str,
    year: Option<i32>,
    art_id: Option<i64>,
    prefer_local_art: bool,
) -> Result<i64> {
    let trimmed = if title.trim().is_empty() {
        "Unknown Album"
    } else {
        title.trim()
    };

    if let Some((id,)) = sqlx::query_as::<_, (i64,)>(
        "SELECT id FROM albums
         WHERE album_artist_id = ? AND cached_title = ? COLLATE NOCASE
         LIMIT 1",
    )
    .bind(album_artist_id)
    .bind(trimmed)
    .fetch_optional(&db.read)
    .await?
    {
        if art_id.is_some() || year.is_some() {
            sqlx::query(
                "UPDATE albums
                 SET art_id = CASE
                         WHEN ? IS NOT NULL AND (
                             art_id IS NULL
                             OR (? != 0 AND EXISTS (SELECT 1 FROM art_assets aa WHERE aa.id = albums.art_id AND aa.source = 'plugin'))
                         ) THEN ?
                         ELSE art_id
                     END,
                     cached_year = COALESCE(cached_year, ?),
                     updated_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(art_id)
            .bind(if prefer_local_art { 1 } else { 0 })
            .bind(art_id)
            .bind(year)
            .bind(id)
            .execute(&db.write)
            .await?;
        }
        return Ok(id);
    }

    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO albums (album_artist_id, cached_title, cached_year, art_id)
         VALUES (?, ?, ?, ?)
         RETURNING id",
    )
    .bind(album_artist_id)
    .bind(trimmed)
    .bind(year)
    .bind(art_id)
    .fetch_one(&db.write)
    .await?;
    Ok(id)
}

fn compute_metadata_score(p: &tags::ParsedTags) -> i64 {
    let mut score = 0i64;
    if !p.title.is_empty() {
        score += 1;
    }
    if p.artist != "Unknown Artist" {
        score += 1;
    }
    if p.album != "Unknown Album" {
        score += 1;
    }
    if p.album_artist.is_some() {
        score += 1;
    }
    if p.year.is_some() {
        score += 1;
    }
    if p.track_number.is_some() {
        score += 1;
    }
    if p.disc_number.is_some() {
        score += 1;
    }
    if p.disc_subtitle.is_some() {
        score += 1;
    }
    if p.embedded_art.is_some() {
        score += 1;
    }
    score
}

/// Merges any duplicate album rows that share the same `(album_artist_id, cached_title)`
/// (case-insensitive), e.g. albums previously split across different directories.
async fn reconcile_albums_by_tags(db: &Database) -> Result<usize> {
    #[derive(sqlx::FromRow)]
    struct AlbumRow {
        id: i64,
        album_artist_id: Option<i64>,
        cached_title: String,
        cached_year: Option<i32>,
        art_id: Option<i64>,
        override_art_id: Option<i64>,
    }

    let albums: Vec<AlbumRow> = sqlx::query_as(
        "SELECT id, album_artist_id, cached_title, cached_year, art_id, override_art_id
         FROM albums
         ORDER BY id ASC",
    )
    .fetch_all(&db.read)
    .await?;

    let mut groups: HashMap<(Option<i64>, String), Vec<AlbumRow>> = HashMap::new();
    for row in albums {
        let key = (row.album_artist_id, row.cached_title.trim().to_ascii_lowercase());
        groups.entry(key).or_default().push(row);
    }

    let mut merged_count = 0usize;
    for (_key, entries) in groups {
        if entries.len() <= 1 {
            continue;
        }

        let canon_id = entries[0].id;
        let canon_art = entries.iter().find_map(|e| e.art_id);
        let canon_ovr_art = entries.iter().find_map(|e| e.override_art_id);
        let canon_year = entries.iter().find_map(|e| e.cached_year);

        sqlx::query(
            "UPDATE albums
             SET cached_year = COALESCE(cached_year, ?),
                 art_id = COALESCE(art_id, ?),
                 override_art_id = COALESCE(override_art_id, ?),
                 updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(canon_year)
        .bind(canon_art)
        .bind(canon_ovr_art)
        .bind(canon_id)
        .execute(&db.write)
        .await?;

        for dup in &entries[1..] {
            sqlx::query("UPDATE tracks SET album_id = ?, updated_at = datetime('now') WHERE album_id = ?")
                .bind(canon_id)
                .bind(dup.id)
                .execute(&db.write)
                .await?;

            sqlx::query(
                "INSERT OR IGNORE INTO favorites (entity_type, entity_id)
                 SELECT 'album', ? FROM favorites WHERE entity_type = 'album' AND entity_id = ?",
            )
            .bind(canon_id)
            .bind(dup.id)
            .execute(&db.write)
            .await?;

            sqlx::query("DELETE FROM favorites WHERE entity_type = 'album' AND entity_id = ?")
                .bind(dup.id)
                .execute(&db.write)
                .await?;

            sqlx::query("DELETE FROM albums WHERE id = ?")
                .bind(dup.id)
                .execute(&db.write)
                .await?;

            merged_count += 1;
        }
    }

    Ok(merged_count)
}

/// Returns true for OS/NAS metadata files and directories (such as macOS AppleDouble `._*`
/// sidecar files, `__MACOSX`, `.AppleDouble`, trash folders, and Synology `@eaDir`) that
/// should never be scanned as media.
pub fn is_ignored_path(rel_path: &Path) -> bool {
    for comp in rel_path.components() {
        let std::path::Component::Normal(os) = comp else {
            continue;
        };
        let Some(name) = os.to_str() else {
            continue;
        };
        if is_ignored_component(name) {
            return true;
        }
    }
    false
}

fn is_ignored_component(name: &str) -> bool {
    name.starts_with("._")
        || name.starts_with(".Trash")
        || matches!(
            name,
            ".AppleDouble"
                | ".DS_Store"
                | ".Spotlight-V100"
                | ".TemporaryItems"
                | ".DocumentRevisions-V100"
                | ".fseventsd"
                | "__MACOSX"
                | "@eaDir"
                | "#recycle"
                | "$RECYCLE.BIN"
                | "System Volume Information"
                | "lost+found"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_macos_appledouble_and_os_metadata() {
        assert!(is_ignored_path(Path::new(
            "Guns N' Roses/1988 - G N' R Lies/._4. Mama Kin.flac"
        )));
        assert!(is_ignored_path(Path::new(
            "Guns N' Roses/1988 - G N' R Lies/._1. Reckless Life.flac"
        )));
        assert!(is_ignored_path(Path::new("__MACOSX/Album/01.flac")));
        assert!(is_ignored_path(Path::new(".AppleDouble/01.flac")));
        assert!(is_ignored_path(Path::new(".Trash-1000/files/01.flac")));
        assert!(is_ignored_path(Path::new(".Trashes/501/01.flac")));
        assert!(is_ignored_path(Path::new("Album/@eaDir/01.flac")));
    }

    #[test]
    fn keeps_legitimate_dot_prefixed_music_names() {
        assert!(!is_ignored_path(Path::new(
            "Guns N' Roses/1988 - G N' R Lies/4. Mama Kin.flac"
        )));
        assert!(!is_ignored_path(Path::new(
            "...And You Will Know Us by the Trail of Dead/01.flac"
        )));
        assert!(!is_ignored_path(Path::new(
            "Slipknot/.5 - The Gray Chapter/01 - XIX.flac"
        )));
        assert!(!is_ignored_path(Path::new(
            "Britney Spears/...Baby One More Time.flac"
        )));
    }
}
