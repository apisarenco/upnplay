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

pub fn read_tags(path: &Path, encoding_override: Option<&str>) -> Result<ParsedTags> {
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

    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .to_string();

    let (
        title,
        artist,
        album,
        album_artist,
        year,
        disc_number,
        disc_subtitle,
        track_number,
        embedded_art,
    ) = if let Some(t) = tag {
        let title = t
            .title()
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_title);
        let artist = t
            .artist()
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .unwrap_or_else(|| "Unknown Artist".to_string());
        let album = t
            .album()
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .unwrap_or_else(|| "Unknown Album".to_string());
        let album_artist = t
            .get_string(&ItemKey::AlbumArtist)
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .filter(|s| !s.trim().is_empty());
        let year = t.year().map(|y| y as i32);
        let disc_number = t.disk().map(|d| d as i32);
        let disc_subtitle = t
            .get_string(&ItemKey::SetSubtitle)
            .map(|s| maybe_recode(s.to_string(), encoding_override))
            .filter(|s| !s.trim().is_empty());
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
            album,
            album_artist,
            year,
            disc_number,
            disc_subtitle,
            track_number,
            pic,
        )
    } else {
        (
            fallback_title,
            "Unknown Artist".to_string(),
            "Unknown Album".to_string(),
            None,
            None,
            None,
            None,
            None,
            None,
        )
    };

    Ok(ParsedTags {
        title,
        artist,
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
}
