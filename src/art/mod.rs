pub mod collage;

use crate::db::Database;
use crate::scanner::hash::xxhash64_bytes;
use anyhow::{Context, Result};
use image::ImageFormat;
use std::path::{Path, PathBuf};

const FOLDER_ART_CANDIDATES: &[&str] = &[
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "cover.webp",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
    "front.jpg",
    "front.png",
];

/// Searches a track's parent directory for standard folder art files.
pub fn find_folder_art(dir: &Path) -> Option<(Vec<u8>, String)> {
    for name in FOLDER_ART_CANDIDATES {
        let p = dir.join(name);
        if p.is_file()
            && let Ok(bytes) = std::fs::read(&p)
        {
            let mime = mime_guess::from_path(&p)
                .first_or_octet_stream()
                .essence_str()
                .to_string();
            return Some((bytes, mime));
        }
    }
    None
}

/// Stores original image bytes + 400x400 thumbnail in `art_cache_dir`, deduplicated by `xxhash64`,
/// and returns the `art_assets.id`.
pub async fn store_art_asset(
    db: &Database,
    art_cache_dir: &Path,
    bytes: &[u8],
    mime_type: &str,
    source: &str,
) -> Result<i64> {
    std::fs::create_dir_all(art_cache_dir)?;
    let hash = xxhash64_bytes(bytes);

    if let Some((existing_id,)) =
        sqlx::query_as::<_, (i64,)>("SELECT id FROM art_assets WHERE xxhash64 = ?")
            .bind(&hash)
            .fetch_optional(&db.read)
            .await?
    {
        return Ok(existing_id);
    }

    let ext = match mime_type {
        "image/png" => "png",
        "image/webp" => "webp",
        _ => "jpg",
    };
    let orig_path = art_cache_dir.join(format!("{hash}.{ext}"));
    let thumb_path = art_cache_dir.join(format!("{hash}_thumb.jpg"));

    std::fs::write(&orig_path, bytes)
        .with_context(|| format!("failed to write art asset {}", orig_path.display()))?;

    // Generate resized thumbnail (max 400x400) for fast mobile 2-col grids
    if let Ok(img) = image::load_from_memory(bytes) {
        let thumb = img.thumbnail(400, 400).to_rgb8();
        let _ = thumb.save_with_format(&thumb_path, ImageFormat::Jpeg);
    } else {
        // Fallback: copy original if image decoding fails
        let _ = std::fs::write(&thumb_path, bytes);
    }

    let orig_str = orig_path.to_string_lossy().to_string();
    let thumb_str = thumb_path.to_string_lossy().to_string();

    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO art_assets (xxhash64, mime_type, source, original_path, thumb_path)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(xxhash64) DO UPDATE SET source = excluded.source
         RETURNING id",
    )
    .bind(&hash)
    .bind(mime_type)
    .bind(source)
    .bind(&orig_str)
    .bind(&thumb_str)
    .fetch_one(&db.write)
    .await?;

    Ok(id)
}

pub async fn get_art_path(db: &Database, art_id: i64, thumb: bool) -> Result<Option<(PathBuf, String)>> {
    Ok(get_art_asset(db, art_id, thumb)
        .await?
        .map(|(path, mime, _)| (path, mime)))
}

pub async fn get_art_asset(
    db: &Database,
    art_id: i64,
    thumb: bool,
) -> Result<Option<(PathBuf, String, String)>> {
    let row = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT original_path, thumb_path, mime_type, xxhash64 FROM art_assets WHERE id = ?",
    )
    .bind(art_id)
    .fetch_optional(&db.read)
    .await?;

    Ok(row.map(|(orig, th, mime, hash)| {
        if thumb && Path::new(&th).exists() {
            (PathBuf::from(th), "image/jpeg".to_string(), format!("{hash}-thumb"))
        } else {
            (PathBuf::from(orig), mime, hash)
        }
    }))
}
