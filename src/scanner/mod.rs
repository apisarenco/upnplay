pub mod codec;
pub mod hash;
pub mod merge;
pub mod placeholder;
pub mod tags;
pub mod watcher;

use crate::art::{find_folder_art, store_art_asset};
use crate::config::AppConfig;
use crate::db::Database;
use crate::db::merge::{
    merge_albums, merge_artists, normalize_album_title, normalize_artist_name,
    reconcile_duplicate_albums, verify_and_repair_references,
};
use crate::scanner::codec::{AudioFormat, compute_quality_tier_rank, compute_sort_name};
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
    let snapshot = RescanSnapshot::for_all(db).await?;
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

    let reconcile = reconcile_after_rescan(db, &snapshot).await?;
    if reconcile.preserved_albums > 0
        || reconcile.preserved_artists > 0
        || reconcile.merged_albums > 0
        || reconcile.merged_artists > 0
    {
        info!(?reconcile, "reconciled artist/album identities after full scan");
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

    let metadata_score = compute_metadata_score(parsed);

    // Two-layer latest-change-wins merge if track already exists
    let existing_track: Option<ExistingTrackRow> = sqlx::query_as(
        "SELECT id, album_id,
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

        // Resolve artist/album using effective (override-aware) post-merge values
        let eff_artist = o_artist.as_deref().unwrap_or(&c_artist);
        let eff_album = o_album.as_deref().unwrap_or(&c_album);
        let eff_album_artist = o_aa
            .as_deref()
            .or(c_aa.as_deref())
            .unwrap_or(eff_artist);
        let eff_year = o_year.or(c_year);

        let artist_id = get_or_create_artist(db, eff_artist).await?;
        let album_artist_id = get_or_create_artist(db, eff_album_artist).await?;
        let eff_norm_album = normalize_album_title(eff_album);
        let prefer_local_art = !cfg.has_full_override_plugin();
        let keep_existing_album = if let Some(cur_aid) = t.album_id {
            let matches: Option<(Option<i64>, String, i64)> = sqlx::query_as(
                "SELECT album_artist_id, normalized_title, is_compilation FROM albums WHERE id = ?",
            )
            .bind(cur_aid)
            .fetch_optional(&db.read)
            .await?;
            matches
                .filter(|(aa, norm, is_comp)| {
                    *norm == eff_norm_album && (*aa == Some(album_artist_id) || *is_comp != 0)
                })
                .map(|_| cur_aid)
        } else {
            None
        };
        let album_id = if let Some(existing_aid) = keep_existing_album {
            if art_id.is_some() || eff_year.is_some() {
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
                .bind(eff_year)
                .bind(existing_aid)
                .execute(&db.write)
                .await?;
            }
            existing_aid
        } else {
            get_or_create_album(
                db,
                album_artist_id,
                eff_album,
                eff_year,
                art_id,
                prefer_local_art,
            )
            .await?
        };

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
        .bind(&o_artist)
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

        if o_artist.is_none() && !parsed.additional_artists.is_empty() {
            sync_track_additional_artists(
                db,
                t.id,
                Some(artist_id),
                &parsed.additional_artists,
                false,
            )
            .await?;
        }
        Ok(t.id)
    } else {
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

        if !parsed.additional_artists.is_empty() {
            sync_track_additional_artists(
                db,
                track_id,
                Some(artist_id),
                &parsed.additional_artists,
                true,
            )
            .await?;
        }
        Ok(track_id)
    }
}

#[derive(sqlx::FromRow)]
struct ExistingTrackRow {
    id: i64,
    album_id: Option<i64>,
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

    // If a track row already exists for this placeholder (e.g. converted in-place by
    // deduplication pruning), preserve its existing album_id and artist_id so re-scans
    // never move a pruned placeholder out of its album (such as a compilation, variant,
    // or admin-edited album).
    let existing_track: Option<(i64, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT t.id, t.artist_id, t.album_id
         FROM tracks t
         WHERE t.media_file_id = ?",
    )
    .bind(file_id)
    .fetch_optional(&db.read)
    .await?;

    if let Some((existing_tid, existing_artist_id, existing_album_id)) = existing_track {
        let keep_album = if let Some(aid) = existing_album_id {
            sqlx::query_scalar::<_, i64>("SELECT id FROM albums WHERE id = ?")
                .bind(aid)
                .fetch_optional(&db.read)
                .await?
        } else {
            None
        };
        let keep_artist = if let Some(arid) = existing_artist_id {
            sqlx::query_scalar::<_, i64>("SELECT id FROM artists WHERE id = ?")
                .bind(arid)
                .fetch_optional(&db.read)
                .await?
        } else {
            None
        };

        let artist_id = match keep_artist {
            Some(id) => id,
            None => get_or_create_artist(db, &ph.artist).await?,
        };
        let album_id = match keep_album {
            Some(id) => id,
            None => {
                let aa_name = ph.album_artist.as_deref().unwrap_or(&ph.artist);
                let album_artist_id = get_or_create_artist(db, aa_name).await?;
                get_or_create_album(db, album_artist_id, &ph.album, ph.year, None, true).await?
            }
        };

        sqlx::query(
            "UPDATE tracks SET
                artist_id = ?,
                album_id = ?,
                cached_title = ?,
                cached_artist = ?,
                cached_album = ?,
                cached_album_artist = ?,
                cached_year = ?,
                cached_disc_number = ?,
                cached_disc_subtitle = ?,
                cached_track_number = ?,
                updated_at = datetime('now')
             WHERE id = ?",
        )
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
        .bind(existing_tid)
        .execute(&db.write)
        .await?;

        return Ok(existing_tid);
    }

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

pub async fn sync_track_additional_artists(
    db: &Database,
    track_id: i64,
    primary_artist_id: Option<i64>,
    names: &[String],
    replace_existing: bool,
) -> Result<()> {
    if replace_existing {
        sqlx::query("DELETE FROM track_artists WHERE track_id = ?")
            .bind(track_id)
            .execute(&db.write)
            .await?;
    }

    let mut seen_ids: HashSet<i64> = HashSet::new();
    if let Some(pid) = primary_artist_id {
        seen_ids.insert(pid);
    }

    let mut pos: i64 = if replace_existing {
        0
    } else {
        sqlx::query_scalar::<_, i64>(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM track_artists WHERE track_id = ?",
        )
        .bind(track_id)
        .fetch_one(&db.read)
        .await?
    };

    for raw in names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let aid = get_or_create_artist(db, trimmed).await?;
        if !seen_ids.insert(aid) {
            continue;
        }
        sqlx::query(
            "INSERT OR IGNORE INTO track_artists (track_id, artist_id, position) VALUES (?, ?, ?)",
        )
        .bind(track_id)
        .bind(aid)
        .bind(pos)
        .execute(&db.write)
        .await?;
        pos += 1;
    }

    Ok(())
}

pub async fn get_or_create_artist(db: &Database, name: &str) -> Result<i64> {
    let trimmed = if name.trim().is_empty() {
        "Unknown Artist"
    } else {
        name.trim()
    };
    let norm = normalize_artist_name(trimmed);
    let sort_name = compute_sort_name(trimmed);

    if let Some((id,)) =
        sqlx::query_as::<_, (i64,)>("SELECT id FROM artists WHERE normalized_name = ?")
            .bind(&norm)
            .fetch_optional(&db.read)
            .await?
    {
        return Ok(id);
    }

    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO artists (cached_name, normalized_name, sort_name) VALUES (?, ?, ?)
         ON CONFLICT(normalized_name) DO UPDATE SET updated_at = datetime('now')
         RETURNING id",
    )
    .bind(trimmed)
    .bind(&norm)
    .bind(&sort_name)
    .fetch_one(&db.write)
    .await?;
    Ok(id)
}

/// Groups albums strictly by tags: `(album_artist_id, normalized_title)` (Unicode case-folded
/// and separator-normalized), independent of directory layout.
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
    let norm_title = normalize_album_title(trimmed);
    let sort_name = compute_sort_name(trimmed);

    if let Some((id,)) = sqlx::query_as::<_, (i64,)>(
        "SELECT id FROM albums
         WHERE (album_artist_id = ? AND normalized_title = ?)
            OR (is_compilation != 0 AND normalized_title = ?)
         ORDER BY CASE WHEN album_artist_id = ? THEN 0 ELSE 1 END ASC
         LIMIT 1",
    )
    .bind(album_artist_id)
    .bind(&norm_title)
    .bind(&norm_title)
    .bind(album_artist_id)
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
        "INSERT INTO albums (album_artist_id, cached_title, normalized_title, sort_name, cached_year, art_id)
         VALUES (?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(album_artist_id)
    .bind(trimmed)
    .bind(&norm_title)
    .bind(&sort_name)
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

/// Captures entity identities before a re-scan so that IDs can be preserved in-place
/// (when all tracks of an album/artist move to a newly created row) or losslessly merged
/// (when tracks converge onto an already-existing album/artist).
#[derive(Debug, Default)]
pub struct RescanSnapshot {
    pub pre_artist_ids: HashSet<i64>,
    pub pre_album_ids: HashSet<i64>,
    pub track_links: Vec<(i64, Option<i64>, Option<i64>)>,
    pub album_artists: HashMap<i64, Option<i64>>,
}

#[derive(Debug, Default)]
pub struct ReconcileOutcome {
    pub artist_redirects: HashMap<i64, i64>,
    pub album_redirects: HashMap<i64, i64>,
    pub preserved_artists: usize,
    pub preserved_albums: usize,
    pub merged_artists: usize,
    pub merged_albums: usize,
}

impl RescanSnapshot {
    pub async fn for_all(db: &Database) -> Result<Self> {
        let pre_artist_ids: HashSet<i64> =
            sqlx::query_scalar::<_, i64>("SELECT id FROM artists")
                .fetch_all(&db.read)
                .await?
                .into_iter()
                .collect();
        let pre_album_ids: HashSet<i64> =
            sqlx::query_scalar::<_, i64>("SELECT id FROM albums")
                .fetch_all(&db.read)
                .await?
                .into_iter()
                .collect();
        let track_links: Vec<(i64, Option<i64>, Option<i64>)> =
            sqlx::query_as("SELECT id, artist_id, album_id FROM tracks")
                .fetch_all(&db.read)
                .await?;
        let album_artists: HashMap<i64, Option<i64>> =
            sqlx::query_as::<_, (i64, Option<i64>)>("SELECT id, album_artist_id FROM albums")
                .fetch_all(&db.read)
                .await?
                .into_iter()
                .collect();

        Ok(Self {
            pre_artist_ids,
            pre_album_ids,
            track_links,
            album_artists,
        })
    }

    pub async fn for_tracks(db: &Database, track_ids: &[i64]) -> Result<Self> {
        if track_ids.is_empty() {
            return Ok(Self::default());
        }
        let pre_artist_ids: HashSet<i64> =
            sqlx::query_scalar::<_, i64>("SELECT id FROM artists")
                .fetch_all(&db.read)
                .await?
                .into_iter()
                .collect();
        let pre_album_ids: HashSet<i64> =
            sqlx::query_scalar::<_, i64>("SELECT id FROM albums")
                .fetch_all(&db.read)
                .await?
                .into_iter()
                .collect();

        let mut track_links = Vec::with_capacity(track_ids.len());
        let mut album_ids = HashSet::new();
        for &tid in track_ids {
            if let Some(row) = sqlx::query_as::<_, (i64, Option<i64>, Option<i64>)>(
                "SELECT id, artist_id, album_id FROM tracks WHERE id = ?",
            )
            .bind(tid)
            .fetch_optional(&db.read)
            .await?
            {
                if let Some(aid) = row.2 {
                    album_ids.insert(aid);
                }
                track_links.push(row);
            }
        }

        let mut album_artists = HashMap::new();
        for aid in album_ids {
            if let Some((aa,)) = sqlx::query_as::<_, (Option<i64>,)>(
                "SELECT album_artist_id FROM albums WHERE id = ?",
            )
            .bind(aid)
            .fetch_optional(&db.read)
            .await?
            {
                album_artists.insert(aid, aa);
            }
        }

        Ok(Self {
            pre_artist_ids,
            pre_album_ids,
            track_links,
            album_artists,
        })
    }
}

/// Reconciles artist and album IDs after a re-scan so that:
/// 1. When all tracks of an album/artist move to a newly created row (e.g. after encoding fix),
///    the original ID is preserved in-place (keeping favorites, art, overrides, plugin data).
/// 2. When all tracks of an album/artist move to a pre-existing row, the old row is losslessly
///    merged into the existing row.
/// 3. Any remaining duplicate albums are merged and dangling references are verified.
pub async fn reconcile_after_rescan(
    db: &Database,
    snapshot: &RescanSnapshot,
) -> Result<ReconcileOutcome> {
    let mut outcome = ReconcileOutcome::default();

    // Group snapshot tracks by old album_id and old artist_id
    let mut tracks_by_old_album: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut tracks_by_old_artist: HashMap<i64, Vec<i64>> = HashMap::new();
    for &(tid, old_ar, old_al) in &snapshot.track_links {
        if let Some(al) = old_al {
            tracks_by_old_album.entry(al).or_default().push(tid);
        }
        if let Some(ar) = old_ar {
            tracks_by_old_artist.entry(ar).or_default().push(tid);
        }
    }

    // 1. Reconcile albums that lost all their tracks
    for (old_aid, tids) in &tracks_by_old_album {
        let remaining: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM tracks WHERE album_id = ?")
                .bind(old_aid)
                .fetch_one(&db.read)
                .await?;
        if remaining > 0 {
            continue;
        }

        let mut new_aids: HashSet<i64> = HashSet::new();
        for &tid in tids {
            if let Some(Some(cur_aid)) =
                sqlx::query_scalar::<_, Option<i64>>("SELECT album_id FROM tracks WHERE id = ?")
                    .bind(tid)
                    .fetch_optional(&db.read)
                    .await?
                && cur_aid != *old_aid
            {
                new_aids.insert(cur_aid);
            }
        }

        if new_aids.len() == 1 {
            let new_aid = *new_aids.iter().next().unwrap();
            if !snapshot.pre_album_ids.contains(&new_aid) {
                // Newly created album during this scan: preserve old_aid in-place!
                let new_row: Option<(Option<i64>, String, String, Option<i32>, Option<i64>)> =
                    sqlx::query_as(
                        "SELECT album_artist_id, cached_title, normalized_title, cached_year, art_id
                         FROM albums WHERE id = ?",
                    )
                    .bind(new_aid)
                    .fetch_optional(&db.read)
                    .await?;

                if let Some((new_aa, new_title, new_norm, new_year, new_art)) = new_row {
                    let old_ovr_title: Option<String> = sqlx::query_scalar(
                        "SELECT override_title FROM albums WHERE id = ?",
                    )
                    .bind(old_aid)
                    .fetch_optional(&db.read)
                    .await?
                    .flatten();
                    let eff_title = old_ovr_title
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&new_title);
                    let final_norm = normalize_album_title(eff_title);
                    let final_sort = compute_sort_name(eff_title);
                    let _ = new_norm;

                    let mut tx = db.write.begin().await?;
                    sqlx::query(
                        "UPDATE albums
                         SET album_artist_id = ?,
                             cached_title = ?,
                             normalized_title = ?,
                             sort_name = ?,
                             cached_year = COALESCE(?, cached_year),
                             art_id = COALESCE(?, art_id),
                             updated_at = datetime('now')
                         WHERE id = ?",
                    )
                    .bind(new_aa)
                    .bind(&new_title)
                    .bind(&final_norm)
                    .bind(&final_sort)
                    .bind(new_year)
                    .bind(new_art)
                    .bind(old_aid)
                    .execute(&mut *tx)
                    .await?;

                    sqlx::query("UPDATE tracks SET album_id = ? WHERE album_id = ?")
                        .bind(old_aid)
                        .bind(new_aid)
                        .execute(&mut *tx)
                        .await?;

                    sqlx::query("DELETE FROM albums WHERE id = ?")
                        .bind(new_aid)
                        .execute(&mut *tx)
                        .await?;

                    tx.commit().await?;
                    outcome.preserved_albums += 1;
                }
            } else {
                // Pre-existing album: merge old_aid into new_aid losslessly
                merge_albums(db, *old_aid, new_aid).await?;
                outcome.album_redirects.insert(*old_aid, new_aid);
                outcome.merged_albums += 1;
            }
        }
    }

    // 2. Reconcile artists that lost all their tracks and albums
    let mut candidate_old_artists: HashSet<i64> = tracks_by_old_artist.keys().copied().collect();
    for aa in snapshot.album_artists.values().flatten() {
        candidate_old_artists.insert(*aa);
    }

    for old_arid in candidate_old_artists {
        let remaining_tracks: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM tracks WHERE artist_id = ?")
                .bind(old_arid)
                .fetch_one(&db.read)
                .await?;
        let remaining_albums: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM albums WHERE album_artist_id = ?")
                .bind(old_arid)
                .fetch_one(&db.read)
                .await?;
        let remaining_contributing: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM track_artists WHERE artist_id = ?")
                .bind(old_arid)
                .fetch_one(&db.read)
                .await?;
        if remaining_tracks > 0 || remaining_albums > 0 || remaining_contributing > 0 {
            continue;
        }

        let mut new_arids: HashSet<i64> = HashSet::new();
        if let Some(tids) = tracks_by_old_artist.get(&old_arid) {
            for &tid in tids {
                if let Some(Some(cur_arid)) = sqlx::query_scalar::<_, Option<i64>>(
                    "SELECT artist_id FROM tracks WHERE id = ?",
                )
                .bind(tid)
                .fetch_optional(&db.read)
                .await?
                    && cur_arid != old_arid
                {
                    new_arids.insert(cur_arid);
                }
            }
        }
        for (&al_id, &orig_aa) in &snapshot.album_artists {
            if orig_aa == Some(old_arid) {
                let effective_al_id = outcome.album_redirects.get(&al_id).copied().unwrap_or(al_id);
                if let Some(Some(cur_aa)) = sqlx::query_scalar::<_, Option<i64>>(
                    "SELECT album_artist_id FROM albums WHERE id = ?",
                )
                .bind(effective_al_id)
                .fetch_optional(&db.read)
                .await?
                    && cur_aa != old_arid
                {
                    new_arids.insert(cur_aa);
                }
            }
        }

        if new_arids.len() == 1 {
            let new_arid = *new_arids.iter().next().unwrap();
            if !snapshot.pre_artist_ids.contains(&new_arid) {
                // Newly created artist during this scan: preserve old_arid in-place!
                let new_row: Option<(String, String, Option<i64>)> = sqlx::query_as(
                    "SELECT cached_name, normalized_name, art_id FROM artists WHERE id = ?",
                )
                .bind(new_arid)
                .fetch_optional(&db.read)
                .await?;

                if let Some((new_name, new_norm, new_art)) = new_row {
                    let old_ovr_name: Option<String> = sqlx::query_scalar(
                        "SELECT override_name FROM artists WHERE id = ?",
                    )
                    .bind(old_arid)
                    .fetch_optional(&db.read)
                    .await?
                    .flatten();
                    let eff_name = old_ovr_name
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&new_name);
                    let final_norm = normalize_artist_name(eff_name);
                    let final_sort = compute_sort_name(eff_name);
                    let _ = new_norm;

                    // Ensure final_norm doesn't collide with another existing artist
                    let collision: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM artists WHERE normalized_name = ? AND id != ? AND id != ?",
                    )
                    .bind(&final_norm)
                    .bind(old_arid)
                    .bind(new_arid)
                    .fetch_optional(&db.read)
                    .await?;

                    if let Some(existing_id) = collision {
                        merge_artists(db, new_arid, existing_id).await?;
                        merge_artists(db, old_arid, existing_id).await?;
                        outcome.artist_redirects.insert(old_arid, existing_id);
                        outcome.merged_artists += 1;
                    } else {
                        let mut tx = db.write.begin().await?;
                        sqlx::query("UPDATE tracks SET artist_id = ? WHERE artist_id = ?")
                            .bind(old_arid)
                            .bind(new_arid)
                            .execute(&mut *tx)
                            .await?;
                        sqlx::query("UPDATE albums SET album_artist_id = ? WHERE album_artist_id = ?")
                            .bind(old_arid)
                            .bind(new_arid)
                            .execute(&mut *tx)
                            .await?;
                        // Delete temporary new_arid BEFORE updating old_arid.normalized_name (UNIQUE)
                        sqlx::query("DELETE FROM artists WHERE id = ?")
                            .bind(new_arid)
                            .execute(&mut *tx)
                            .await?;
                        sqlx::query(
                            "UPDATE artists
                             SET cached_name = ?,
                                 normalized_name = ?,
                                 sort_name = ?,
                                 art_id = COALESCE(art_id, ?),
                                 updated_at = datetime('now')
                             WHERE id = ?",
                        )
                        .bind(&new_name)
                        .bind(&final_norm)
                        .bind(&final_sort)
                        .bind(new_art)
                        .bind(old_arid)
                        .execute(&mut *tx)
                        .await?;
                        tx.commit().await?;
                        outcome.preserved_artists += 1;
                    }
                }
            } else {
                // Pre-existing artist: merge old_arid into new_arid losslessly
                merge_artists(db, old_arid, new_arid).await?;
                outcome.artist_redirects.insert(old_arid, new_arid);
                outcome.merged_artists += 1;
            }
        }
    }

    outcome.merged_albums += reconcile_duplicate_albums(db).await?;
    let _ = verify_and_repair_references(db).await?;

    Ok(outcome)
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
