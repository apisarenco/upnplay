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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtSize {
    Tiny,
    Medium,
    Large,
}

impl ArtSize {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn max_px(self) -> u32 {
        match self {
            Self::Tiny => 96,
            Self::Medium => 400,
            Self::Large => 800,
        }
    }

    pub fn from_query(size: Option<&str>, thumb: Option<&str>) -> Self {
        match size.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("tiny") | Some("small") | Some("xs") => Self::Tiny,
            Some("medium") | Some("med") | Some("thumb") | Some("md") => Self::Medium,
            Some("large") | Some("lg") | Some("full") => Self::Large,
            _ => {
                let is_thumb = thumb
                    .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
                if is_thumb {
                    Self::Medium
                } else {
                    Self::Large
                }
            }
        }
    }
}

fn sized_art_path(orig_path: &Path, hash: &str, size: ArtSize) -> PathBuf {
    let dir = orig_path.parent().unwrap_or_else(|| Path::new("."));
    dir.join(format!("{hash}_{}.jpg", size.as_str()))
}

fn write_resized_jpeg(bytes: &[u8], dest: &Path, max_px: u32) {
    if let Ok(img) = image::load_from_memory(bytes) {
        let resized = img.thumbnail(max_px, max_px).to_rgb8();
        let tmp = dest.with_extension(format!("jpg.tmp.{}", std::process::id()));
        if resized.save_with_format(&tmp, ImageFormat::Jpeg).is_ok() {
            let _ = std::fs::rename(&tmp, dest);
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    } else if !dest.exists() {
        let _ = std::fs::write(dest, bytes);
    }
}

/// Stores original image bytes + 3 cached JPEG sizes (tiny/medium/large) in `art_cache_dir`,
/// deduplicated by `xxhash64`, and returns the `art_assets.id`.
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

    std::fs::write(&orig_path, bytes)
        .with_context(|| format!("failed to write art asset {}", orig_path.display()))?;

    // Generate all 3 cached sizes (tiny 96px, medium 400px, large 800px)
    let tiny_path = sized_art_path(&orig_path, &hash, ArtSize::Tiny);
    let medium_path = sized_art_path(&orig_path, &hash, ArtSize::Medium);
    let large_path = sized_art_path(&orig_path, &hash, ArtSize::Large);
    if let Ok(img) = image::load_from_memory(bytes) {
        for (dest, size) in [
            (&tiny_path, ArtSize::Tiny),
            (&medium_path, ArtSize::Medium),
            (&large_path, ArtSize::Large),
        ] {
            let resized = img.thumbnail(size.max_px(), size.max_px()).to_rgb8();
            let tmp = dest.with_extension(format!("jpg.tmp.{}", std::process::id()));
            if resized.save_with_format(&tmp, ImageFormat::Jpeg).is_ok() {
                let _ = std::fs::rename(&tmp, dest);
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    } else {
        let _ = std::fs::write(&tiny_path, bytes);
        let _ = std::fs::write(&medium_path, bytes);
        let _ = std::fs::write(&large_path, bytes);
    }

    let orig_str = orig_path.to_string_lossy().to_string();
    let thumb_str = medium_path.to_string_lossy().to_string();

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
    let row = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT original_path, thumb_path, mime_type, xxhash64 FROM art_assets WHERE id = ?",
    )
    .bind(art_id)
    .fetch_optional(&db.read)
    .await?;

    Ok(row.map(|(orig, th, mime, _)| {
        if thumb && Path::new(&th).exists() {
            (PathBuf::from(th), "image/jpeg".to_string())
        } else {
            (PathBuf::from(orig), mime)
        }
    }))
}

pub async fn get_art_asset_sized(
    db: &Database,
    art_id: i64,
    size: ArtSize,
) -> Result<Option<(PathBuf, String, String)>> {
    let row = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT original_path, thumb_path, mime_type, xxhash64 FROM art_assets WHERE id = ?",
    )
    .bind(art_id)
    .fetch_optional(&db.read)
    .await?;

    let Some((orig, th, mime, hash)) = row else {
        return Ok(None);
    };

    let orig_path = PathBuf::from(&orig);
    let target = sized_art_path(&orig_path, &hash, size);
    if !target.exists()
        && let Ok(bytes) = std::fs::read(&orig_path)
    {
        write_resized_jpeg(&bytes, &target, size.max_px());
    }

    if target.exists() {
        return Ok(Some((
            target,
            "image/jpeg".to_string(),
            format!("{hash}-{}", size.as_str()),
        )));
    }

    if size == ArtSize::Medium && Path::new(&th).exists() {
        return Ok(Some((
            PathBuf::from(th),
            "image/jpeg".to_string(),
            format!("{hash}-medium"),
        )));
    }

    Ok(Some((orig_path, mime, format!("{hash}-{}", size.as_str()))))
}
