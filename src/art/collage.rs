use anyhow::Result;
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgb, imageops};
use std::io::Cursor;
use std::path::Path;

/// Compiles a 600x600 playlist collage from up to 7 distinct source images:
/// - 0 images -> None
/// - 1 image  -> full 600x600 square
/// - 2..=4    -> 2x2 grid (300x300 each, wrapping if 2 or 3)
/// - 5..=7    -> 2x2 grid where positions 0..3 hold the top 3 arts (300x300),
///               and position 3 (bottom-right) is a nested 2x2 grid (150x150 each)
///               holding the next 4 arts (repeating from the 4th if only 5 or 6 exist).
pub fn build_playlist_collage(paths: &[&Path]) -> Result<Option<Vec<u8>>> {
    let mut imgs: Vec<DynamicImage> = Vec::new();
    for p in paths.iter().take(7) {
        if let Ok(img) = image::open(p) {
            imgs.push(img);
        }
    }
    if imgs.is_empty() {
        return Ok(None);
    }

    let size = 600u32;
    let half = size / 2;
    let quarter = size / 4;
    let mut canvas: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_pixel(size, size, Rgb([35, 31, 27]));

    match imgs.len() {
        1 => {
            let resized = imgs[0].resize_to_fill(size, size, imageops::FilterType::Triangle).to_rgb8();
            imageops::overlay(&mut canvas, &resized, 0, 0);
        }
        2..=4 => {
            let positions = [(0, 0), (half as i64, 0), (0, half as i64), (half as i64, half as i64)];
            for (i, (x, y)) in positions.iter().enumerate() {
                let src = &imgs[i % imgs.len()];
                let tile = src.resize_to_fill(half, half, imageops::FilterType::Triangle).to_rgb8();
                imageops::overlay(&mut canvas, &tile, *x, *y);
            }
        }
        _ => {
            // Top 3 in positions 0, 1, 2
            let main_pos = [(0, 0), (half as i64, 0), (0, half as i64)];
            for (i, (x, y)) in main_pos.iter().enumerate() {
                let tile = imgs[i].resize_to_fill(half, half, imageops::FilterType::Triangle).to_rgb8();
                imageops::overlay(&mut canvas, &tile, *x, *y);
            }
            // Next 4 in nested 2x2 at bottom-right
            let rest = &imgs[3..];
            let sub_pos = [
                (half as i64, half as i64),
                ((half + quarter) as i64, half as i64),
                (half as i64, (half + quarter) as i64),
                ((half + quarter) as i64, (half + quarter) as i64),
            ];
            for (i, (x, y)) in sub_pos.iter().enumerate() {
                let src = &rest[i % rest.len()];
                let tile = src.resize_to_fill(quarter, quarter, imageops::FilterType::Triangle).to_rgb8();
                imageops::overlay(&mut canvas, &tile, *x, *y);
            }
        }
    }

    let mut out = Cursor::new(Vec::new());
    canvas.write_to(&mut out, ImageFormat::Jpeg)?;
    Ok(Some(out.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn builds_collage_for_1_3_and_7_images() {
        let dir = tempdir().unwrap();
        let mut paths = Vec::new();
        for i in 0..7u8 {
            let p = dir.path().join(format!("{i}.png"));
            let img: ImageBuffer<Rgb<u8>, Vec<u8>> =
                ImageBuffer::from_pixel(64, 64, Rgb([i * 30, 100, 200 - i * 20]));
            img.save(&p).unwrap();
            paths.push(p);
        }
        let refs: Vec<&Path> = paths.iter().map(|p| p.as_path()).collect();
        assert!(build_playlist_collage(&refs[..0]).unwrap().is_none());
        assert!(build_playlist_collage(&refs[..1]).unwrap().unwrap().len() > 100);
        assert!(build_playlist_collage(&refs[..3]).unwrap().unwrap().len() > 100);
        assert!(build_playlist_collage(&refs[..7]).unwrap().unwrap().len() > 100);
    }
}
