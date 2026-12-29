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

fn sized_art_path(orig_path: &Path, hash: &str, size: ArtSize, is_png: bool) -> PathBuf {
    let dir = orig_path.parent().unwrap_or_else(|| Path::new("."));
    let ext = if is_png { "png" } else { "jpg" };
    dir.join(format!("{hash}_{}.{ext}", size.as_str()))
}

fn write_resized_variant(bytes: &[u8], dest: &Path, max_px: u32, is_png: bool) {
    if let Ok(img) = image::load_from_memory(bytes) {
        save_resized_image(&img, dest, max_px, is_png);
    }
}

fn save_resized_image(img: &image::DynamicImage, dest: &Path, max_px: u32, is_png: bool) {
    let resized = if img.width() > max_px || img.height() > max_px {
        img.thumbnail(max_px, max_px)
    } else {
        img.clone()
    };
    let ext = if is_png { "png" } else { "jpg" };
    let tmp = dest.with_extension(format!("{ext}.tmp.{}", std::process::id()));
    let res = if is_png {
        resized.to_rgba8().save_with_format(&tmp, ImageFormat::Png)
    } else {
        resized.to_rgb8().save_with_format(&tmp, ImageFormat::Jpeg)
    };
    if res.is_ok() {
        let _ = std::fs::rename(&tmp, dest);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Stores original image bytes + 3 cached sizes (tiny/medium/large) in `art_cache_dir`,
/// preserving alpha as PNG for transparent/PNG images and using JPEG for opaque photos.
/// Deduplicated by `xxhash64`, and returns the `art_assets.id`.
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

    // Reject corrupt or non-image payloads before writing files or DB rows.
    let img = image::load_from_memory(bytes).context("invalid or corrupt image data")?;
    let detected_mime = image::guess_format(bytes)
        .ok()
        .map(|f| f.to_mime_type())
        .unwrap_or(mime_type);
    let preserve_alpha =
        img.color().has_alpha() || detected_mime == "image/png" || detected_mime == "image/webp";

    let ext = match detected_mime {
        "image/png" => "png",
        "image/webp" => "webp",
        _ => "jpg",
    };
    let orig_path = art_cache_dir.join(format!("{hash}.{ext}"));

    std::fs::write(&orig_path, bytes)
        .with_context(|| format!("failed to write art asset {}", orig_path.display()))?;

    // Generate all 3 cached sizes (tiny 96px, medium 400px, large 800px)
    let tiny_path = sized_art_path(&orig_path, &hash, ArtSize::Tiny, preserve_alpha);
    let medium_path = sized_art_path(&orig_path, &hash, ArtSize::Medium, preserve_alpha);
    let large_path = sized_art_path(&orig_path, &hash, ArtSize::Large, preserve_alpha);
    for (dest, size) in [
        (&tiny_path, ArtSize::Tiny),
        (&medium_path, ArtSize::Medium),
        (&large_path, ArtSize::Large),
    ] {
        save_resized_image(&img, dest, size.max_px(), preserve_alpha);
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
    .bind(detected_mime)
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
            let th_mime = if th.ends_with(".png") {
                "image/png".to_string()
            } else {
                "image/jpeg".to_string()
            };
            (PathBuf::from(th), th_mime)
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
    let preserve_alpha =
        mime == "image/png" || mime == "image/webp" || orig.ends_with(".png") || orig.ends_with(".webp");
    let target = sized_art_path(&orig_path, &hash, size, preserve_alpha);
    if !target.exists()
        && let Ok(bytes) = std::fs::read(&orig_path)
    {
        write_resized_variant(&bytes, &target, size.max_px(), preserve_alpha);
    }

    if target.exists() {
        let out_mime = if preserve_alpha {
            "image/png".to_string()
        } else {
            "image/jpeg".to_string()
        };
        let etag = if preserve_alpha {
            format!("{hash}-{}-png", size.as_str())
        } else {
            format!("{hash}-{}", size.as_str())
        };
        return Ok(Some((target, out_mime, etag)));
    }

    if size == ArtSize::Medium && Path::new(&th).exists() {
        let th_mime = if th.ends_with(".png") {
            "image/png".to_string()
        } else {
            "image/jpeg".to_string()
        };
        return Ok(Some((
            PathBuf::from(th),
            th_mime,
            format!("{hash}-medium"),
        )));
    }

    Ok(Some((orig_path, mime, format!("{hash}-{}", size.as_str()))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn png_variant_preserves_alpha_channel() {
        let dir = tempfile::tempdir().unwrap();
        let img = ImageBuffer::from_fn(64, 64, |x, _y| {
            if x < 32 {
                Rgba([255u8, 0, 0, 0]) // fully transparent
            } else {
                Rgba([255u8, 255, 255, 255]) // opaque white
            }
        });
        let mut png_bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut png_bytes);
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut cursor, ImageFormat::Png)
            .unwrap();

        let dest = dir.path().join("test_large.png");
        write_resized_variant(&png_bytes, &dest, 800, true);
        let decoded = image::open(&dest).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0)[3], 0);
        assert_eq!(decoded.get_pixel(63, 0)[3], 255);
    }
}
