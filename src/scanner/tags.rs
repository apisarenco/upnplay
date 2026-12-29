use crate::scanner::codec::AudioFormat;
use anyhow::{Context, Result};
use encoding_rs::Encoding;
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag, TagExt, TagItem, ItemValue};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ParsedTags {
    pub title: String,
    pub artist: String,
    pub additional_artists: Vec<String>,
    pub album: String,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub disc_number: Option<i32>,
    pub disc_subtitle: Option<String>,
    pub track_number: Option<i32>,
    pub duration_ms: i64,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub bitrate_kbps: Option<u32>,
    pub format: AudioFormat,
    pub embedded_art: Option<(Vec<u8>, String)>,
}

#[derive(Debug, Clone)]
pub struct WriteableTags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub disc_number: Option<i32>,
    pub disc_subtitle: Option<String>,
    pub track_number: Option<i32>,
    pub art: Option<(Vec<u8>, String)>,
}

/// Re-decodes strings that were mistakenly stored as ISO-8859-1 / Latin-1 bytes
/// using a user-chosen legacy encoding (e.g., KOI8-R, windows-1251, shift_jis).
pub fn recode_legacy_string(input: &str, encoding_label: &str) -> String {
    let Some(enc) = Encoding::for_label(encoding_label.trim().as_bytes()) else {
        return input.to_string();
    };
    // Only recode if all chars fit in Latin-1 (0x00..=0xFF), which is how ID3v1/v2.3 Latin-1 frames arrive.
    if !input.chars().all(|c| (c as u32) <= 0xFF) {
        return input.to_string();
    }
    let raw_bytes: Vec<u8> = input.chars().map(|c| c as u8).collect();
    let (decoded, _, _) = enc.decode(&raw_bytes);
    decoded.into_owned()
}

fn maybe_recode(s: String, enc: Option<&str>) -> String {
    match enc {
        Some(label) if !label.trim().is_empty() => recode_legacy_string(&s, label),
        _ => s,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathFallback {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub track_number: Option<i32>,
    pub disc_number: Option<i32>,
    pub year: Option<i32>,
}

/// Returns `Some(disc_number)` if a directory name contains a standalone disc/CD marker
/// such as `CD1`, `CD 1`, `Disc 1`, `Disc1`, `Disk 1`, `Disk1`, `Disc 2 - Bonus`, etc.
fn parse_disc_dir(name: &str) -> Option<i32> {
    let lower = name.trim().to_ascii_lowercase();
    let bytes = lower.as_bytes();
    const MARKERS: &[&str] = &["disc", "disk", "cd"];

    for marker in MARKERS {
        let mlen = marker.len();
        let mut search_from = 0;
        while let Some(rel_idx) = lower[search_from..].find(marker) {
            let start = search_from + rel_idx;
            search_from = start + mlen;

            // Character before marker must not be alphanumeric
            if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
                continue;
            }

            // Skip optional separator(s) between marker and digits
            let mut i = start + mlen;
            while i < bytes.len() && matches!(bytes[i], b' ' | b'-' | b'_' | b'.') {
                i += 1;
            }

            let digit_start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let digit_len = i - digit_start;
            if digit_len == 0 || digit_len > 2 {
                continue;
            }

            // Character after digits must not be alphanumeric
            if i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                continue;
            }

            if let Ok(num) = lower[digit_start..i].parse::<i32>()
                && num > 0
            {
                return Some(num);
            }
        }
    }
    None
}

/// Extracts optional leading `YYYY - ` year prefix from an album directory name.
fn parse_album_dir(name: &str) -> (String, Option<i32>) {
    let trimmed = name.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() > 7
        && bytes[0..4].iter().all(|b| b.is_ascii_digit())
        && &trimmed[4..7] == " - "
        && let Ok(y) = trimmed[0..4].parse::<i32>()
        && (1900..=2099).contains(&y)
    {
        let rest = trimmed[7..].trim();
        if !rest.is_empty() {
            return (rest.to_string(), Some(y));
        }
    }
    (trimmed.to_string(), None)
}

/// Extracts optional leading track number (e.g. `01 - Title`, `01. Title`, `01 Title`) from a filename stem.
fn parse_track_filename(stem: &str) -> (Option<i32>, String) {
    let trimmed = stem.trim();
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i <= 3 && i < bytes.len() {
        let num = trimmed[..i].parse::<i32>().ok().filter(|n| *n > 0);
        let after_digits = &trimmed[i..];
        let rest = after_digits.trim_start();
        let cleaned = if let Some(r) = rest
            .strip_prefix('-')
            .or_else(|| rest.strip_prefix('.'))
            .or_else(|| rest.strip_prefix('_'))
        {
            r.trim()
        } else if after_digits.starts_with(char::is_whitespace) {
            rest
        } else {
            ""
        };
        if let Some(n) = num
            && !cleaned.is_empty()
        {
            return (Some(n), cleaned.to_string());
        }
    }
    (None, trimmed.to_string())
}

/// Extrapolates missing artist, album, title, track number, disc number, and year
/// from a media-folder-relative path such as:
/// - `Artist/Album/01 - Track.flac`
/// - `Artist/Album/Disc 1/01 - Track.flac`
pub fn extrapolate_from_path(rel_path: &str) -> PathFallback {
    let norm = rel_path.replace('\\', "/");
    let parts: Vec<&str> = norm
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return PathFallback::default();
    }

    let filename = parts[parts.len() - 1];
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let (track_number, parsed_title) = parse_track_filename(stem);
    let title = if parsed_title.is_empty() {
        None
    } else {
        Some(parsed_title)
    };

    let mut dirs: Vec<&str> = parts[..parts.len() - 1].to_vec();
    let mut disc_number = None;
    if let Some(&last_dir) = dirs.last()
        && let Some(dnum) = parse_disc_dir(last_dir)
    {
        disc_number = Some(dnum);
        dirs.pop();
    }

    let (artist, album, year) = match dirs.len() {
        0 => (None, None, None),
        1 => {
            let (al, yr) = parse_album_dir(dirs[0]);
            (None, (!al.is_empty()).then_some(al), yr)
        }
        n => {
            let ar = dirs[n - 2].trim();
            let (al, yr) = parse_album_dir(dirs[n - 1]);
            (
                (!ar.is_empty()).then_some(ar.to_string()),
                (!al.is_empty()).then_some(al),
                yr,
            )
        }
    };

    PathFallback {
        artist,
        album,
        title,
        track_number,
        disc_number,
        year,
    }
}

pub fn read_tags(
    path: &Path,
    rel_path: Option<&str>,
    encoding_override: Option<&str>,
) -> Result<ParsedTags> {
    let format = AudioFormat::from_path(path).unwrap_or_else(|| AudioFormat::Other("unknown".into()));
    let tagged_file = Probe::open(path)
        .with_context(|| format!("failed to open audio file {}", path.display()))?
        .read()
        .with_context(|| format!("failed to read tags from {}", path.display()))?;

    let props = tagged_file.properties();
    let duration_ms = props.duration().as_millis() as i64;
    let sample_rate = props.sample_rate();
    let bit_depth = props.bit_depth();
    let bitrate_kbps = props.audio_bitrate();

    let tag = tagged_file.primary_tag().or_else(|| tagged_file.first_tag());

    let path_fb = rel_path
        .map(extrapolate_from_path)
        .unwrap_or_default();

    let fallback_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Track")
        .to_string();

    let (
        raw_title,
        raw_artist,
        additional_artists,
        raw_album,
        album_artist,
        raw_year,
        raw_disc_number,
        disc_subtitle,
        raw_track_number,
        embedded_art,
    ) = if let Some(t) = tag {
        let title = t
            .title()
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let mut parsed_artists: Vec<String> = Vec::new();
        let mut seen_artists: std::collections::HashSet<String> = std::collections::HashSet::new();
        for raw_val in t.get_strings(&ItemKey::TrackArtist) {
            let decoded = maybe_recode(raw_val.to_string(), encoding_override);
            for part in decoded.split(';') {
                let trimmed = part.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let norm = crate::scanner::codec::normalize_text(trimmed);
                if seen_artists.insert(norm) {
                    parsed_artists.push(trimmed.to_string());
                }
            }
        }
        if parsed_artists.is_empty()
            && let Some(a) = t
                .artist()
                .map(|s| maybe_recode(s.to_string(), encoding_override))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        {
            parsed_artists.push(a);
        }
        let artist = parsed_artists.first().cloned();
        let extra_artists = if parsed_artists.len() > 1 {
            parsed_artists[1..].to_vec()
        } else {
            Vec::new()
        };
        let album = t
            .album()
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let album_artist = t
            .get_string(&ItemKey::AlbumArtist)
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let year = t.year().map(|y| y as i32);
        let disc_number = t.disk().map(|d| d as i32);
        let disc_subtitle = t
            .get_string(&ItemKey::SetSubtitle)
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let track_number = t.track().map(|n| n as i32);

        let pic = t
            .pictures()
            .iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .or_else(|| t.pictures().first())
            .map(|p| {
                let mime = p
                    .mime_type()
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_else(|| "image/jpeg".to_string());
                (p.data().to_vec(), mime)
            });

        (
            title,
            artist,
            extra_artists,
            album,
            album_artist,
            year,
            disc_number,
            disc_subtitle,
            track_number,
            pic,
        )
    } else {
        (None, None, Vec::new(), None, None, None, None, None, None, None)
    };

    let title = raw_title
        .or(path_fb.title)
        .unwrap_or(fallback_stem);
    let artist = raw_artist
        .or_else(|| album_artist.clone())
        .or(path_fb.artist)
        .unwrap_or_else(|| "Unknown Artist".to_string());
    let album = raw_album
        .or(path_fb.album)
        .unwrap_or_else(|| "Unknown Album".to_string());
    let year = raw_year.or(path_fb.year);
    let disc_number = raw_disc_number.or(path_fb.disc_number);
    let track_number = raw_track_number.or(path_fb.track_number);

    Ok(ParsedTags {
        title,
        artist,
        additional_artists,
        album,
        album_artist,
        year,
        disc_number,
        disc_subtitle,
        track_number,
        duration_ms,
        sample_rate,
        bit_depth,
        bitrate_kbps,
        format,
        embedded_art,
    })
}

/// Writes all known display metadata + art into the audio file's embedded tags as UTF-8.
pub fn write_tags_utf8(path: &Path, data: &WriteableTags) -> Result<()> {
    let mut tagged_file = Probe::open(path)
        .with_context(|| format!("failed to open {} for writing tags", path.display()))?
        .read()
        .with_context(|| format!("failed to probe {} for writing tags", path.display()))?;

    let tag_type = tagged_file.primary_tag_type();
    if tagged_file.primary_tag_mut().is_none() {
        tagged_file.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged_file
        .primary_tag_mut()
        .context("failed to obtain mutable tag")?;

    tag.set_title(data.title.clone());
    tag.set_artist(data.artist.clone());
    tag.set_album(data.album.clone());

    if let Some(ref aa) = data.album_artist {
        tag.insert(TagItem::new(
            ItemKey::AlbumArtist,
            ItemValue::Text(aa.clone()),
        ));
    } else {
        tag.remove_key(&ItemKey::AlbumArtist);
    }

    if let Some(y) = data.year
        && y > 0
    {
        tag.set_year(y as u32);
    } else {
        tag.remove_year();
    }

    if let Some(d) = data.disc_number
        && d > 0
    {
        tag.set_disk(d as u32);
    } else {
        tag.remove_disk();
    }

    if let Some(ref sub) = data.disc_subtitle {
        tag.insert(TagItem::new(
            ItemKey::SetSubtitle,
            ItemValue::Text(sub.clone()),
        ));
    } else {
        tag.remove_key(&ItemKey::SetSubtitle);
    }

    if let Some(n) = data.track_number
        && n > 0
    {
        tag.set_track(n as u32);
    } else {
        tag.remove_track();
    }

    if let Some((ref bytes, ref mime)) = data.art {
        let mime_type = match mime.as_str() {
            "image/png" => MimeType::Png,
            "image/webp" => MimeType::Unknown("image/webp".to_string()),
            _ => MimeType::Jpeg,
        };
        let pic = Picture::new_unchecked(PictureType::CoverFront, Some(mime_type), None, bytes.clone());
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(pic);
    }

    tag.save_to_path(path, WriteOptions::default())
        .with_context(|| format!("failed to save UTF-8 tags to {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recodes_koi8_r_latin1_bytes_to_utf8() {
        // "Привет" in KOI8-R bytes: 0xF0 0xD2 0xC9 0xD7 0xC5 0xD4
        let koi8_bytes = [0xF0u8, 0xD2, 0xC9, 0xD7, 0xC5, 0xD4];
        let latin1_str: String = koi8_bytes.iter().map(|&b| b as char).collect();
        let decoded = recode_legacy_string(&latin1_str, "koi8-r");
        assert_eq!(decoded, "Привет");
    }

    #[test]
    fn extrapolates_artist_album_title_from_standard_path() {
        let fb = extrapolate_from_path("System of a Down/Toxicity/01 - Prison Song.flac");
        assert_eq!(fb.artist.as_deref(), Some("System of a Down"));
        assert_eq!(fb.album.as_deref(), Some("Toxicity"));
        assert_eq!(fb.title.as_deref(), Some("Prison Song"));
        assert_eq!(fb.track_number, Some(1));
        assert_eq!(fb.disc_number, None);
    }

    #[test]
    fn extrapolates_through_disc_subdirectories() {
        for dir in ["CD1", "CD 1", "Disk1", "Disk 1", "Disc 2", "Disc 2 - Bonus"] {
            let path = format!("Epica/Design Your Universe/{dir}/03. Martyr of the Free Word.flac");
            let fb = extrapolate_from_path(&path);
            assert_eq!(fb.artist.as_deref(), Some("Epica"), "dir={dir}");
            assert_eq!(fb.album.as_deref(), Some("Design Your Universe"), "dir={dir}");
            assert_eq!(fb.title.as_deref(), Some("Martyr of the Free Word"), "dir={dir}");
            assert_eq!(fb.track_number, Some(3), "dir={dir}");
            assert!(fb.disc_number.is_some(), "dir={dir}");
        }
    }

    #[test]
    fn does_not_misclassify_normal_album_names_as_disc_dirs() {
        let fb = extrapolate_from_path("Daft Punk/Discovery/01 One More Time.flac");
        assert_eq!(fb.artist.as_deref(), Some("Daft Punk"));
        assert_eq!(fb.album.as_deref(), Some("Discovery"));
        assert_eq!(fb.title.as_deref(), Some("One More Time"));
        assert_eq!(fb.track_number, Some(1));
        assert_eq!(fb.disc_number, None);
    }

    #[test]
    fn extrapolates_year_prefix_and_handles_extra_parent_dirs() {
        let fb = extrapolate_from_path("wife/Guns N' Roses/1988 - G N' R Lies/04. Mama Kin.flac");
        assert_eq!(fb.artist.as_deref(), Some("Guns N' Roses"));
        assert_eq!(fb.album.as_deref(), Some("G N' R Lies"));
        assert_eq!(fb.year, Some(1988));
        assert_eq!(fb.title.as_deref(), Some("Mama Kin"));
        assert_eq!(fb.track_number, Some(4));
    }
}
