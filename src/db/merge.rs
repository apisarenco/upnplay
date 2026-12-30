use crate::db::Database;
use crate::scanner::codec::{compute_sort_name, normalize_text};
use anyhow::Result;
use sqlx::{Sqlite, Transaction};
use std::collections::{HashMap, HashSet};
use tracing::info;

#[derive(sqlx::FromRow)]
struct ArtistFullRow {
    cached_name: String,
    override_name: Option<String>,
    override_sort_name: Option<String>,
    art_id: Option<i64>,
    override_art_id: Option<i64>,
    bio: Option<String>,
    country: Option<String>,
    active_years: Option<String>,
    genres: Option<String>,
}

#[derive(sqlx::FromRow)]
struct AlbumFullRow {
    album_artist_id: Option<i64>,
    cached_title: String,
    override_title: Option<String>,
    override_sort_name: Option<String>,
    cached_year: Option<i32>,
    override_year: Option<i32>,
    is_compilation: i64,
    art_id: Option<i64>,
    override_art_id: Option<i64>,
    folder_key: Option<String>,
    description: Option<String>,
    label: Option<String>,
    override_label: Option<String>,
    release_country: Option<String>,
    catalog_number: Option<String>,
    release_format: Option<String>,
    is_variant: i64,
    release_date: Option<String>,
    genres: Option<String>,
}

fn is_protected_variant(
    is_variant: i64,
    release_country: Option<&str>,
    override_label: Option<&str>,
    catalog_number: Option<&str>,
    release_format: Option<&str>,
) -> bool {
    is_variant != 0
        || release_country.is_some_and(|s| !s.trim().is_empty())
        || override_label.is_some_and(|s| !s.trim().is_empty())
        || catalog_number.is_some_and(|s| !s.trim().is_empty())
        || release_format.is_some_and(|s| !s.trim().is_empty())
}

#[derive(sqlx::FromRow)]
struct PluginDataRow {
    plugin_name: String,
    input_json: String,
    resolved_json: String,
    permalink: Option<String>,
    metadata_json: String,
}

fn art_source_priority(source: &str) -> u8 {
    match source {
        "admin" => 4,
        "plugin" => 3,
        "folder" => 2,
        "embedded" => 1,
        _ => 0,
    }
}

async fn pick_better_art_tx(
    tx: &mut Transaction<'_, Sqlite>,
    target_art: Option<i64>,
    source_art: Option<i64>,
) -> Result<Option<i64>> {
    match (target_art, source_art) {
        (Some(t), Some(s)) if t != s => {
            let t_src: Option<String> =
                sqlx::query_scalar("SELECT source FROM art_assets WHERE id = ?")
                    .bind(t)
                    .fetch_optional(&mut **tx)
                    .await?;
            let s_src: Option<String> =
                sqlx::query_scalar("SELECT source FROM art_assets WHERE id = ?")
                    .bind(s)
                    .fetch_optional(&mut **tx)
                    .await?;
            let t_prio = t_src.as_deref().map(art_source_priority).unwrap_or(0);
            let s_prio = s_src.as_deref().map(art_source_priority).unwrap_or(0);
            if s_prio > t_prio {
                Ok(Some(s))
            } else {
                Ok(Some(t))
            }
        }
        (Some(t), _) => Ok(Some(t)),
        (None, Some(s)) => Ok(Some(s)),
        (None, None) => Ok(None),
    }
}

fn pick_more_complete_text(target: Option<&str>, source: Option<&str>) -> Option<String> {
    let t = target.map(str::trim).filter(|s| !s.is_empty());
    let s = source.map(str::trim).filter(|s| !s.is_empty());
    match (t, s) {
        (Some(tv), Some(sv)) => {
            if sv.len() > tv.len() {
                Some(sv.to_string())
            } else {
                Some(tv.to_string())
            }
        }
        (Some(tv), None) => Some(tv.to_string()),
        (None, Some(sv)) => Some(sv.to_string()),
        (None, None) => None,
    }
}

fn pick_non_empty(target: Option<&str>, source: Option<&str>) -> Option<String> {
    target
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| source.map(str::trim).filter(|s| !s.is_empty()))
        .map(str::to_string)
}

fn merge_genres_json(target: Option<&str>, source: Option<&str>) -> Option<String> {
    let mut seen = HashSet::new();
    let mut merged: Vec<String> = Vec::new();
    for raw in [target, source].into_iter().flatten() {
        if let Ok(items) = serde_json::from_str::<Vec<String>>(raw) {
            for item in items {
                let trimmed = item.trim();
                if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
                    merged.push(trimmed.to_string());
                }
            }
        }
    }
    if merged.is_empty() {
        None
    } else {
        serde_json::to_string(&merged).ok()
    }
}

fn merge_json_objects(target_raw: &str, source_raw: &str) -> String {
    let mut target_map = serde_json::from_str::<serde_json::Value>(target_raw)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let source_map = serde_json::from_str::<serde_json::Value>(source_raw)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    for (k, v) in source_map {
        let missing_or_empty = match target_map.get(&k) {
            None => true,
            Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::String(s)) if s.trim().is_empty() => true,
            _ => false,
        };
        if missing_or_empty {
            target_map.insert(k, v);
        }
    }
    serde_json::to_string(&serde_json::Value::Object(target_map))
        .unwrap_or_else(|_| "{}".to_string())
}

async fn migrate_favorites_tx(
    tx: &mut Transaction<'_, Sqlite>,
    entity_type: &str,
    source_id: i64,
    target_id: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO favorites (username, entity_type, entity_id, created_at)
         SELECT username, ?, ?, created_at
         FROM favorites
         WHERE entity_type = ? AND entity_id = ?",
    )
    .bind(entity_type)
    .bind(target_id)
    .bind(entity_type)
    .bind(source_id)
    .execute(&mut **tx)
    .await?;

    sqlx::query("DELETE FROM favorites WHERE entity_type = ? AND entity_id = ?")
        .bind(entity_type)
        .bind(source_id)
        .execute(&mut **tx)
        .await?;

    Ok(())
}

async fn migrate_plugin_data_tx(
    tx: &mut Transaction<'_, Sqlite>,
    entity_type: &str,
    source_id: i64,
    target_id: i64,
) -> Result<()> {
    let source_rows: Vec<PluginDataRow> = sqlx::query_as(
        "SELECT plugin_name, input_json, resolved_json, permalink, metadata_json
         FROM entity_plugin_data
         WHERE entity_type = ? AND entity_id = ?",
    )
    .bind(entity_type)
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await?;

    for src in source_rows {
        let existing: Option<PluginDataRow> = sqlx::query_as(
            "SELECT plugin_name, input_json, resolved_json, permalink, metadata_json
             FROM entity_plugin_data
             WHERE entity_type = ? AND entity_id = ? AND plugin_name = ?",
        )
        .bind(entity_type)
        .bind(target_id)
        .bind(&src.plugin_name)
        .fetch_optional(&mut **tx)
        .await?;

        if let Some(tgt) = existing {
            let input_json = merge_json_objects(&tgt.input_json, &src.input_json);
            let resolved_json = merge_json_objects(&tgt.resolved_json, &src.resolved_json);
            let metadata_json = merge_json_objects(&tgt.metadata_json, &src.metadata_json);
            let permalink = pick_non_empty(tgt.permalink.as_deref(), src.permalink.as_deref());

            sqlx::query(
                "UPDATE entity_plugin_data
                 SET input_json = ?, resolved_json = ?, permalink = ?, metadata_json = ?,
                     updated_at = datetime('now')
                 WHERE entity_type = ? AND entity_id = ? AND plugin_name = ?",
            )
            .bind(&input_json)
            .bind(&resolved_json)
            .bind(&permalink)
            .bind(&metadata_json)
            .bind(entity_type)
            .bind(target_id)
            .bind(&src.plugin_name)
            .execute(&mut **tx)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO entity_plugin_data
                    (entity_type, entity_id, plugin_name, input_json, resolved_json, permalink, metadata_json)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(entity_type)
            .bind(target_id)
            .bind(&src.plugin_name)
            .bind(&src.input_json)
            .bind(&src.resolved_json)
            .bind(&src.permalink)
            .bind(&src.metadata_json)
            .execute(&mut **tx)
            .await?;
        }
    }

    sqlx::query("DELETE FROM entity_plugin_data WHERE entity_type = ? AND entity_id = ?")
        .bind(entity_type)
        .bind(source_id)
        .execute(&mut **tx)
        .await?;

    sqlx::query(
        "INSERT OR IGNORE INTO plugin_cache
            (entity_type, entity_id, plugin_name, plugin_version, input_hash, result_json, updated_at)
         SELECT entity_type, ?, plugin_name, plugin_version, input_hash, result_json, updated_at
         FROM plugin_cache
         WHERE entity_type = ? AND entity_id = ?",
    )
    .bind(target_id)
    .bind(entity_type)
    .bind(source_id)
    .execute(&mut **tx)
    .await?;

    sqlx::query("DELETE FROM plugin_cache WHERE entity_type = ? AND entity_id = ?")
        .bind(entity_type)
        .bind(source_id)
        .execute(&mut **tx)
        .await?;

    Ok(())
}

/// Computes normalized album title with `"unknown album"` fallback.
pub fn normalize_album_title(title: &str) -> String {
    let norm = normalize_text(title);
    if norm.is_empty() {
        "unknown album".to_string()
    } else {
        norm
    }
}

/// Computes normalized artist name with `"unknown artist"` fallback.
pub fn normalize_artist_name(name: &str) -> String {
    let norm = normalize_text(name);
    if norm.is_empty() {
        "unknown artist".to_string()
    } else {
        norm
    }
}

/// Merges `source_id` album into `target_id` album inside a single transaction,
/// preserving the most complete metadata from both and migrating all track,
/// per-user favorite, and plugin references.
pub async fn merge_albums(db: &Database, source_id: i64, target_id: i64) -> Result<()> {
    if source_id == target_id {
        return Ok(());
    }
    let mut tx = db.write.begin().await?;
    merge_albums_tx(&mut tx, source_id, target_id).await?;
    tx.commit().await?;
    Ok(())
}

/// Merges multiple `source_ids` albums into `target_id` in a single transaction.
/// When `mark_as_compilation` is true, marks `target_id` as a compilation with
/// `album_artist_id = NULL` (displayed as "Various Artists") while preserving each
/// individual track's artist.
pub async fn merge_albums_into_target(
    db: &Database,
    target_id: i64,
    source_ids: &[i64],
    mark_as_compilation: bool,
) -> Result<usize> {
    let mut tx = db.write.begin().await?;
    let mut merged = 0usize;
    let mut seen = HashSet::new();
    seen.insert(target_id);

    for &src_id in source_ids {
        if !seen.insert(src_id) {
            continue;
        }
        merge_albums_tx(&mut tx, src_id, target_id).await?;
        merged += 1;
    }

    if mark_as_compilation {
        sqlx::query(
            "UPDATE albums
             SET is_compilation = 1,
                 album_artist_id = NULL,
                 updated_at = datetime('now')
             WHERE id = ?",
        )
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(merged)
}

pub(crate) async fn merge_albums_tx(
    tx: &mut Transaction<'_, Sqlite>,
    source_id: i64,
    target_id: i64,
) -> Result<()> {
    if source_id == target_id {
        return Ok(());
    }

    let source: Option<AlbumFullRow> = sqlx::query_as(
        "SELECT album_artist_id, cached_title, override_title, override_sort_name,
                cached_year, override_year, is_compilation, art_id, override_art_id,
                folder_key, description, label, override_label, release_country,
                catalog_number, release_format, is_variant, release_date, genres
         FROM albums WHERE id = ?",
    )
    .bind(source_id)
    .fetch_optional(&mut **tx)
    .await?;

    let target: Option<AlbumFullRow> = sqlx::query_as(
        "SELECT album_artist_id, cached_title, override_title, override_sort_name,
                cached_year, override_year, is_compilation, art_id, override_art_id,
                folder_key, description, label, override_label, release_country,
                catalog_number, release_format, is_variant, release_date, genres
         FROM albums WHERE id = ?",
    )
    .bind(target_id)
    .fetch_optional(&mut **tx)
    .await?;

    let (Some(src), Some(tgt)) = (source, target) else {
        return Ok(());
    };

    let merged_artist_id = tgt.album_artist_id.or(src.album_artist_id);
    let effective_title = tgt
        .override_title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&tgt.cached_title)
        .to_string();
    let merged_norm_title = normalize_album_title(&effective_title);
    let merged_sort_name = compute_sort_name(&effective_title);
    let merged_override_sort_name = pick_non_empty(
        tgt.override_sort_name.as_deref(),
        src.override_sort_name.as_deref(),
    );
    let merged_override_title = tgt.override_title.or_else(|| {
        // Ensure tracks merged from a differently-titled source album display the target's title
        if src.cached_title != tgt.cached_title {
            Some(tgt.cached_title.clone())
        } else {
            None
        }
    });
    let merged_cached_year = tgt.cached_year.or(src.cached_year);
    let merged_override_year = tgt.override_year.or(src.override_year);
    let merged_compilation = tgt.is_compilation.max(src.is_compilation);
    let merged_art_id = pick_better_art_tx(tx, tgt.art_id, src.art_id).await?;
    let merged_override_art_id = pick_better_art_tx(tx, tgt.override_art_id, src.override_art_id).await?;
    let merged_folder_key = pick_non_empty(tgt.folder_key.as_deref(), src.folder_key.as_deref());
    let merged_description = pick_more_complete_text(tgt.description.as_deref(), src.description.as_deref());
    let merged_label = pick_non_empty(tgt.label.as_deref(), src.label.as_deref());
    let merged_override_label = pick_non_empty(tgt.override_label.as_deref(), src.override_label.as_deref());
    let merged_release_country = pick_non_empty(tgt.release_country.as_deref(), src.release_country.as_deref());
    let merged_catalog_number = pick_non_empty(tgt.catalog_number.as_deref(), src.catalog_number.as_deref());
    let merged_release_format = pick_non_empty(tgt.release_format.as_deref(), src.release_format.as_deref());
    let merged_is_variant = tgt.is_variant.max(src.is_variant);
    let merged_release_date = pick_non_empty(tgt.release_date.as_deref(), src.release_date.as_deref());
    let merged_genres = merge_genres_json(tgt.genres.as_deref(), src.genres.as_deref());

    sqlx::query(
        "UPDATE albums
         SET album_artist_id = ?,
             override_title = ?,
             normalized_title = ?,
             sort_name = ?,
             override_sort_name = ?,
             cached_year = ?,
             override_year = ?,
             is_compilation = ?,
             art_id = ?,
             override_art_id = ?,
             folder_key = ?,
             description = ?,
             label = ?,
             override_label = ?,
             release_country = ?,
             catalog_number = ?,
             release_format = ?,
             is_variant = ?,
             release_date = ?,
             genres = ?,
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(merged_artist_id)
    .bind(&merged_override_title)
    .bind(&merged_norm_title)
    .bind(&merged_sort_name)
    .bind(&merged_override_sort_name)
    .bind(merged_cached_year)
    .bind(merged_override_year)
    .bind(merged_compilation)
    .bind(merged_art_id)
    .bind(merged_override_art_id)
    .bind(&merged_folder_key)
    .bind(&merged_description)
    .bind(&merged_label)
    .bind(&merged_override_label)
    .bind(&merged_release_country)
    .bind(&merged_catalog_number)
    .bind(&merged_release_format)
    .bind(merged_is_variant)
    .bind(&merged_release_date)
    .bind(&merged_genres)
    .bind(target_id)
    .execute(&mut **tx)
    .await?;

    // Re-point tracks to target album and clear stale override_album pointing at the old album title
    let src_eff_title = src
        .override_title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&src.cached_title);
    sqlx::query(
        "UPDATE tracks
         SET album_id = ?,
             override_album = CASE
                 WHEN override_album IS NOT NULL AND (override_album = ? OR override_album = ?) THEN NULL
                 ELSE override_album
             END,
             updated_at = datetime('now')
         WHERE album_id = ?",
    )
    .bind(target_id)
    .bind(&src.cached_title)
    .bind(src_eff_title)
    .bind(source_id)
    .execute(&mut **tx)
    .await?;

    migrate_favorites_tx(tx, "album", source_id, target_id).await?;
    migrate_plugin_data_tx(tx, "album", source_id, target_id).await?;

    sqlx::query("DELETE FROM albums WHERE id = ?")
        .bind(source_id)
        .execute(&mut **tx)
        .await?;

    Ok(())
}

/// Merges `source_id` artist into `target_id` artist inside a single transaction,
/// preserving the most complete metadata from both, migrating all tracks, albums,
/// per-user favorites, and plugin data, and cascade-merging any albums under
/// `target_id` that now share the same normalized title.
pub async fn merge_artists(db: &Database, source_id: i64, target_id: i64) -> Result<()> {
    if source_id == target_id {
        return Ok(());
    }
    let mut tx = db.write.begin().await?;
    merge_artists_tx(&mut tx, source_id, target_id).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn merge_artists_tx(
    tx: &mut Transaction<'_, Sqlite>,
    source_id: i64,
    target_id: i64,
) -> Result<()> {
    if source_id == target_id {
        return Ok(());
    }

    let source: Option<ArtistFullRow> = sqlx::query_as(
        "SELECT cached_name, override_name, override_sort_name, art_id, override_art_id,
                bio, country, active_years, genres
         FROM artists WHERE id = ?",
    )
    .bind(source_id)
    .fetch_optional(&mut **tx)
    .await?;

    let target: Option<ArtistFullRow> = sqlx::query_as(
        "SELECT cached_name, override_name, override_sort_name, art_id, override_art_id,
                bio, country, active_years, genres
         FROM artists WHERE id = ?",
    )
    .bind(target_id)
    .fetch_optional(&mut **tx)
    .await?;

    let (Some(src), Some(tgt)) = (source, target) else {
        return Ok(());
    };

    let tgt_eff_name = tgt
        .override_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&tgt.cached_name)
        .to_string();
    let src_eff_name = src
        .override_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&src.cached_name)
        .to_string();

    let merged_override_name = tgt.override_name.clone().or_else(|| {
        // Ensure tracks merged from a differently-named source artist display the target's name
        if src.cached_name != tgt.cached_name {
            Some(tgt.cached_name.clone())
        } else {
            None
        }
    });
    let merged_sort_name = compute_sort_name(&tgt_eff_name);
    let merged_override_sort_name = pick_non_empty(
        tgt.override_sort_name.as_deref(),
        src.override_sort_name.as_deref(),
    );
    let merged_art_id = pick_better_art_tx(tx, tgt.art_id, src.art_id).await?;
    let merged_override_art_id = pick_better_art_tx(tx, tgt.override_art_id, src.override_art_id).await?;
    let merged_bio = pick_more_complete_text(tgt.bio.as_deref(), src.bio.as_deref());
    let merged_country = pick_non_empty(tgt.country.as_deref(), src.country.as_deref());
    let merged_active_years = pick_non_empty(tgt.active_years.as_deref(), src.active_years.as_deref());
    let merged_genres = merge_genres_json(tgt.genres.as_deref(), src.genres.as_deref());

    // Re-point tracks & clear stale override_artist matching the old source artist name
    sqlx::query(
        "UPDATE tracks
         SET artist_id = ?,
             override_artist = CASE
                 WHEN override_artist IS NOT NULL AND (override_artist = ? OR override_artist = ?) THEN NULL
                 ELSE override_artist
             END,
             override_album_artist = CASE
                 WHEN override_album_artist IS NOT NULL AND (override_album_artist = ? OR override_album_artist = ?) THEN ?
                 ELSE override_album_artist
             END,
             updated_at = datetime('now')
         WHERE artist_id = ?",
    )
    .bind(target_id)
    .bind(&src.cached_name)
    .bind(&src_eff_name)
    .bind(&src.cached_name)
    .bind(&src_eff_name)
    .bind(&tgt_eff_name)
    .bind(source_id)
    .execute(&mut **tx)
    .await?;

    // Re-point contributing track_artists from source_id to target_id, avoiding duplicates & self-links
    sqlx::query(
        "INSERT OR IGNORE INTO track_artists (track_id, artist_id, position)
         SELECT ta.track_id, ?, ta.position
         FROM track_artists ta
         JOIN tracks t ON t.id = ta.track_id
         WHERE ta.artist_id = ? AND (t.artist_id IS NULL OR t.artist_id != ?)",
    )
    .bind(target_id)
    .bind(source_id)
    .bind(target_id)
    .execute(&mut **tx)
    .await?;

    sqlx::query("DELETE FROM track_artists WHERE artist_id = ?")
        .bind(source_id)
        .execute(&mut **tx)
        .await?;

    sqlx::query(
        "DELETE FROM track_artists
         WHERE artist_id = ?
           AND EXISTS (SELECT 1 FROM tracks t WHERE t.id = track_artists.track_id AND t.artist_id = ?)",
    )
    .bind(target_id)
    .bind(target_id)
    .execute(&mut **tx)
    .await?;

    // Re-point albums owned by source_id to target_id
    sqlx::query(
        "UPDATE albums
         SET album_artist_id = ?, updated_at = datetime('now')
         WHERE album_artist_id = ?",
    )
    .bind(target_id)
    .bind(source_id)
    .execute(&mut **tx)
    .await?;

    migrate_favorites_tx(tx, "artist", source_id, target_id).await?;
    migrate_plugin_data_tx(tx, "artist", source_id, target_id).await?;

    // Delete source BEFORE updating target's normalized_name (avoids UNIQUE collision if norms match)
    sqlx::query("DELETE FROM artists WHERE id = ?")
        .bind(source_id)
        .execute(&mut **tx)
        .await?;

    let target_norm = normalize_artist_name(&tgt_eff_name);
    sqlx::query(
        "UPDATE artists
         SET override_name = ?,
             normalized_name = ?,
             sort_name = ?,
             override_sort_name = ?,
             art_id = ?,
             override_art_id = ?,
             bio = ?,
             country = ?,
             active_years = ?,
             genres = ?,
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&merged_override_name)
    .bind(&target_norm)
    .bind(&merged_sort_name)
    .bind(&merged_override_sort_name)
    .bind(merged_art_id)
    .bind(merged_override_art_id)
    .bind(&merged_bio)
    .bind(&merged_country)
    .bind(&merged_active_years)
    .bind(&merged_genres)
    .bind(target_id)
    .execute(&mut **tx)
    .await?;

    // Cascade-merge any duplicate non-variant albums under target_id that now share the same normalized title
    #[derive(sqlx::FromRow)]
    struct ArtistAlbumRow {
        id: i64,
        cached_title: String,
        override_title: Option<String>,
        normalized_title: String,
        is_variant: i64,
        release_country: Option<String>,
        override_label: Option<String>,
        catalog_number: Option<String>,
        release_format: Option<String>,
    }

    let albums: Vec<ArtistAlbumRow> = sqlx::query_as(
        "SELECT id, cached_title, override_title, normalized_title,
                is_variant, release_country, override_label, catalog_number, release_format
         FROM albums
         WHERE album_artist_id = ?
         ORDER BY id ASC",
    )
    .bind(target_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut by_norm: HashMap<String, Vec<i64>> = HashMap::new();
    for al in albums {
        if is_protected_variant(
            al.is_variant,
            al.release_country.as_deref(),
            al.override_label.as_deref(),
            al.catalog_number.as_deref(),
            al.release_format.as_deref(),
        ) {
            continue;
        }
        let norm = if !al.normalized_title.is_empty() {
            al.normalized_title
        } else {
            let eff = al
                .override_title
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&al.cached_title);
            normalize_album_title(eff)
        };
        by_norm.entry(norm).or_default().push(al.id);
    }

    for (_norm, ids) in by_norm {
        if ids.len() <= 1 {
            continue;
        }
        let canon = ids[0];
        for &dup in &ids[1..] {
            merge_albums_tx(tx, dup, canon).await?;
        }
    }

    Ok(())
}

/// Merges any duplicate non-variant album rows that share the same `(album_artist_id, normalized_title)`.
pub async fn reconcile_duplicate_albums(db: &Database) -> Result<usize> {
    #[derive(sqlx::FromRow)]
    struct ReconcileAlbumRow {
        id: i64,
        album_artist_id: Option<i64>,
        cached_title: String,
        override_title: Option<String>,
        normalized_title: String,
        sort_name: String,
        is_variant: i64,
        release_country: Option<String>,
        override_label: Option<String>,
        catalog_number: Option<String>,
        release_format: Option<String>,
    }

    let albums: Vec<ReconcileAlbumRow> = sqlx::query_as(
        "SELECT id, album_artist_id, cached_title, override_title, normalized_title, sort_name,
                is_variant, release_country, override_label, catalog_number, release_format
         FROM albums
         ORDER BY id ASC",
    )
    .fetch_all(&db.read)
    .await?;

    let mut groups: HashMap<(Option<i64>, String), Vec<i64>> = HashMap::new();
    for al in albums {
        let eff = al
            .override_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&al.cached_title);
        let norm = normalize_album_title(eff);
        let sort = compute_sort_name(eff);
        if al.normalized_title != norm || al.sort_name != sort {
            sqlx::query("UPDATE albums SET normalized_title = ?, sort_name = ? WHERE id = ?")
                .bind(&norm)
                .bind(&sort)
                .bind(al.id)
                .execute(&db.write)
                .await?;
        }
        if !is_protected_variant(
            al.is_variant,
            al.release_country.as_deref(),
            al.override_label.as_deref(),
            al.catalog_number.as_deref(),
            al.release_format.as_deref(),
        ) {
            groups.entry((al.album_artist_id, norm)).or_default().push(al.id);
        }
    }

    let mut merged_count = 0usize;
    for (_key, ids) in groups {
        if ids.len() <= 1 {
            continue;
        }
        let canon = ids[0];
        for &dup in &ids[1..] {
            merge_albums(db, dup, canon).await?;
            merged_count += 1;
        }
    }
    Ok(merged_count)
}

/// Idempotent startup pass that backfills/updates Unicode + separator normalized keys
/// and sortable names on `artists` and `albums`, losslessly merging any existing rows
/// that now normalize to the same identity (e.g. `Земфира` + `ЗЕМФИРА`, `Artist-A` + `Artist A`).
pub async fn reconcile_normalization_on_startup(db: &Database) -> Result<()> {
    let artists: Vec<(i64, String, Option<String>, String, String)> = sqlx::query_as(
        "SELECT id, cached_name, override_name, normalized_name, sort_name
         FROM artists
         ORDER BY id ASC",
    )
    .fetch_all(&db.read)
    .await?;

    let mut canonical_by_norm: HashMap<String, i64> = HashMap::new();
    let mut merged_artists = 0usize;

    for (id, cached, ovr, old_norm, old_sort) in artists {
        let eff = ovr
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&cached);
        let new_norm = normalize_artist_name(eff);
        let new_sort = compute_sort_name(eff);

        if let Some(&canon_id) = canonical_by_norm.get(&new_norm) {
            if canon_id != id {
                merge_artists(db, id, canon_id).await?;
                merged_artists += 1;
            }
            continue;
        }

        if old_norm != new_norm {
            // Check if a later unvisited row currently holds `new_norm` in the UNIQUE index
            let holder: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM artists WHERE normalized_name = ? AND id != ?",
            )
            .bind(&new_norm)
            .bind(id)
            .fetch_optional(&db.read)
            .await?;

            if let Some(holder_id) = holder {
                // Merge this row into the holder (which already has `new_norm`) so UNIQUE is never violated
                merge_artists(db, id, holder_id).await?;
                canonical_by_norm.insert(new_norm, holder_id);
                merged_artists += 1;
                continue;
            }

            sqlx::query(
                "UPDATE artists SET normalized_name = ?, sort_name = ?, updated_at = datetime('now') WHERE id = ?",
            )
            .bind(&new_norm)
            .bind(&new_sort)
            .bind(id)
            .execute(&db.write)
            .await?;
        } else if old_sort != new_sort {
            sqlx::query("UPDATE artists SET sort_name = ? WHERE id = ?")
                .bind(&new_sort)
                .bind(id)
                .execute(&db.write)
                .await?;
        }

        canonical_by_norm.insert(new_norm, id);
    }

    let merged_albums = reconcile_duplicate_albums(db).await?;
    if merged_artists > 0 || merged_albums > 0 {
        info!(
            merged_artists,
            merged_albums,
            "reconciled entity normalization on startup"
        );
    }

    Ok(())
}

/// Removes any genuinely dangling favorites rows whose referenced entity no longer exists.
pub async fn verify_and_repair_references(db: &Database) -> Result<usize> {
    let mut cleaned = 0usize;
    let queries = [
        "DELETE FROM favorites WHERE entity_type = 'track' AND NOT EXISTS (SELECT 1 FROM tracks WHERE id = favorites.entity_id)",
        "DELETE FROM favorites WHERE entity_type = 'album' AND NOT EXISTS (SELECT 1 FROM albums WHERE id = favorites.entity_id)",
        "DELETE FROM favorites WHERE entity_type = 'artist' AND NOT EXISTS (SELECT 1 FROM artists WHERE id = favorites.entity_id)",
        "DELETE FROM favorites WHERE entity_type = 'playlist' AND NOT EXISTS (SELECT 1 FROM playlists WHERE id = favorites.entity_id)",
    ];
    for q in queries {
        let res = sqlx::query(q).execute(&db.write).await?;
        cleaned += res.rows_affected() as usize;
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn merge_artists_preserves_metadata_favorites_plugins_and_cascades_albums() {
        let dir = tempdir().unwrap();
        let db = Database::connect(&dir.path().join("merge_test.sqlite"))
            .await
            .unwrap();

        // Create two artists: "Zemfira" (source) and "Земфира" (target)
        let src_ar: i64 = sqlx::query_scalar(
            "INSERT INTO artists (cached_name, normalized_name, bio, country, genres)
             VALUES ('Zemfira', 'zemfira', 'Longer detailed biography for Zemfira', 'RU', '[\"Rock\", \"Indie\"]')
             RETURNING id",
        )
        .fetch_one(&db.write)
        .await
        .unwrap();

        let tgt_ar: i64 = sqlx::query_scalar(
            "INSERT INTO artists (cached_name, normalized_name, bio, active_years, genres)
             VALUES ('Земфира', 'земфира', 'Short bio', '1998-present', '[\"rock\", \"Pop\"]')
             RETURNING id",
        )
        .fetch_one(&db.write)
        .await
        .unwrap();

        // Both have an album with the same normalized title
        let src_al: i64 = sqlx::query_scalar(
            "INSERT INTO albums (album_artist_id, cached_title, normalized_title, cached_year, label)
             VALUES (?, 'Прости меня моя любовь', 'прости меня моя любовь', 2000, 'Real Records')
             RETURNING id",
        )
        .bind(src_ar)
        .fetch_one(&db.write)
        .await
        .unwrap();

        let tgt_al: i64 = sqlx::query_scalar(
            "INSERT INTO albums (album_artist_id, cached_title, normalized_title, description)
             VALUES (?, 'ПРОСТИ МЕНЯ МОЯ ЛЮБОВЬ', 'прости меня моя любовь', 'Classic second album')
             RETURNING id",
        )
        .bind(tgt_ar)
        .fetch_one(&db.write)
        .await
        .unwrap();

        // Create media files & tracks on both albums
        let mf1: i64 = sqlx::query_scalar(
            "INSERT INTO media_files (media_folder_id, relative_path) VALUES ('main', 'a/01.flac') RETURNING id",
        )
        .fetch_one(&db.write)
        .await
        .unwrap();
        let mf2: i64 = sqlx::query_scalar(
            "INSERT INTO media_files (media_folder_id, relative_path) VALUES ('main', 'b/02.flac') RETURNING id",
        )
        .fetch_one(&db.write)
        .await
        .unwrap();

        let tr1: i64 = sqlx::query_scalar(
            "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
             VALUES (?, ?, ?, 'Шкаф', 'Zemfira', 'Прости меня моя любовь') RETURNING id",
        )
        .bind(mf1)
        .bind(src_ar)
        .bind(src_al)
        .fetch_one(&db.write)
        .await
        .unwrap();

        let tr2: i64 = sqlx::query_scalar(
            "INSERT INTO tracks (media_file_id, artist_id, album_id, cached_title, cached_artist, cached_album)
             VALUES (?, ?, ?, 'Искала', 'Земфира', 'ПРОСТИ МЕНЯ МОЯ ЛЮБОВЬ') RETURNING id",
        )
        .bind(mf2)
        .bind(tgt_ar)
        .bind(tgt_al)
        .fetch_one(&db.write)
        .await
        .unwrap();

        // Multi-user favorites on source artist & source album
        sqlx::query(
            "INSERT INTO favorites (username, entity_type, entity_id) VALUES
             ('alice', 'artist', ?),
             ('bob', 'artist', ?),
             ('alice', 'album', ?)",
        )
        .bind(src_ar)
        .bind(tgt_ar)
        .bind(src_al)
        .execute(&db.write)
        .await
        .unwrap();

        // Playlist referencing tr1
        let pl_id: i64 = sqlx::query_scalar("INSERT INTO playlists (title) VALUES ('Mix') RETURNING id")
            .fetch_one(&db.write)
            .await
            .unwrap();
        sqlx::query("INSERT INTO playlist_tracks (playlist_id, track_id, position) VALUES (?, ?, 0)")
            .bind(pl_id)
            .bind(tr1)
            .execute(&db.write)
            .await
            .unwrap();

        // Plugin data on source artist
        sqlx::query(
            "INSERT INTO entity_plugin_data (entity_type, entity_id, plugin_name, permalink, input_json)
             VALUES ('artist', ?, 'discogs', 'https://discogs.com/artist/1', '{\"artist_id\":\"1\"}')",
        )
        .bind(src_ar)
        .execute(&db.write)
        .await
        .unwrap();

        // Execute merge
        merge_artists(&db, src_ar, tgt_ar).await.unwrap();

        // Source artist is deleted
        let src_exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM artists WHERE id = ?")
                .bind(src_ar)
                .fetch_optional(&db.read)
                .await
                .unwrap();
        assert!(src_exists.is_none());

        // Most complete metadata merged onto target artist
        let (bio, country, active_years, genres): (Option<String>, Option<String>, Option<String>, Option<String>) =
            sqlx::query_as("SELECT bio, country, active_years, genres FROM artists WHERE id = ?")
                .bind(tgt_ar)
                .fetch_one(&db.read)
                .await
                .unwrap();
        assert_eq!(bio.as_deref(), Some("Longer detailed biography for Zemfira"));
        assert_eq!(country.as_deref(), Some("RU"));
        assert_eq!(active_years.as_deref(), Some("1998-present"));
        let g: Vec<String> = serde_json::from_str(genres.as_deref().unwrap()).unwrap();
        assert_eq!(g.len(), 3); // rock, Pop, Indie

        // Both tracks point to tgt_ar and the single surviving merged album
        let track_rows: Vec<(i64, Option<i64>, Option<i64>)> =
            sqlx::query_as("SELECT id, artist_id, album_id FROM tracks ORDER BY id ASC")
                .fetch_all(&db.read)
                .await
                .unwrap();
        assert_eq!(track_rows.len(), 2);
        assert_eq!(track_rows[0].1, Some(tgt_ar));
        assert_eq!(track_rows[1].1, Some(tgt_ar));
        assert_eq!(track_rows[0].2, track_rows[1].2);
        let surviving_album_id = track_rows[0].2.unwrap();

        // Album metadata merged (year + label from src, description from tgt)
        let (yr, lbl, desc): (Option<i32>, Option<String>, Option<String>) =
            sqlx::query_as("SELECT cached_year, label, description FROM albums WHERE id = ?")
                .bind(surviving_album_id)
                .fetch_one(&db.read)
                .await
                .unwrap();
        assert_eq!(yr, Some(2000));
        assert_eq!(lbl.as_deref(), Some("Real Records"));
        assert_eq!(desc.as_deref(), Some("Classic second album"));

        // Per-user favorites preserved for both alice and bob!
        let artist_fav_users: Vec<String> = sqlx::query_scalar(
            "SELECT username FROM favorites WHERE entity_type = 'artist' AND entity_id = ? ORDER BY username",
        )
        .bind(tgt_ar)
        .fetch_all(&db.read)
        .await
        .unwrap();
        assert_eq!(artist_fav_users, vec!["alice", "bob"]);

        let album_fav_users: Vec<String> = sqlx::query_scalar(
            "SELECT username FROM favorites WHERE entity_type = 'album' AND entity_id = ?",
        )
        .bind(surviving_album_id)
        .fetch_all(&db.read)
        .await
        .unwrap();
        assert_eq!(album_fav_users, vec!["alice"]);

        // Playlist track intact
        let pl_tracks: Vec<i64> =
            sqlx::query_scalar("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?")
                .bind(pl_id)
                .fetch_all(&db.read)
                .await
                .unwrap();
        assert_eq!(pl_tracks, vec![tr1]);
        assert_ne!(tr1, tr2);

        // Plugin data migrated
        let permalink: Option<String> = sqlx::query_scalar(
            "SELECT permalink FROM entity_plugin_data WHERE entity_type = 'artist' AND entity_id = ? AND plugin_name = 'discogs'",
        )
        .bind(tgt_ar)
        .fetch_optional(&db.read)
        .await
        .unwrap()
        .flatten();
        assert_eq!(permalink.as_deref(), Some("https://discogs.com/artist/1"));
    }

    #[tokio::test]
    async fn startup_reconciliation_merges_case_and_separator_variants() {
        let dir = tempdir().unwrap();
        let db = Database::connect(&dir.path().join("startup_reconcile.sqlite"))
            .await
            .unwrap();

        // Simulate legacy rows created before Unicode/separator normalization
        sqlx::query(
            "INSERT INTO artists (cached_name, normalized_name) VALUES
             ('Земфира', 'Земфира'),
             ('ЗЕМФИРА', 'ЗЕМФИРА'),
             ('Artist-A', 'artista'),
             ('Artist A', 'artist a')",
        )
        .execute(&db.write)
        .await
        .unwrap();

        reconcile_normalization_on_startup(&db).await.unwrap();

        let norms: Vec<String> =
            sqlx::query_scalar("SELECT normalized_name FROM artists ORDER BY normalized_name")
                .fetch_all(&db.read)
                .await
                .unwrap();
        assert_eq!(norms, vec!["artist a", "земфира"]);
    }
}
