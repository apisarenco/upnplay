use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PLACEHOLDER_EXT: &str = "upnplay";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaceholderFile {
    pub version: u32,
    pub target_media_folder_id: String,
    pub target_relative_path: String,
    pub target_xxhash64: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub disc_number: Option<i32>,
    pub disc_subtitle: Option<String>,
    pub track_number: Option<i32>,
}

pub fn is_placeholder_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(PLACEHOLDER_EXT))
        .unwrap_or(false)
}

/// Returns `<original_filename>.upnplay` in the same directory.
pub fn placeholder_path_for(original: &Path) -> PathBuf {
    let mut os = original.as_os_str().to_os_string();
    os.push(".");
    os.push(PLACEHOLDER_EXT);
    PathBuf::from(os)
}

pub fn read_placeholder(path: &Path) -> Result<PlaceholderFile> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read placeholder {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse placeholder JSON {}", path.display()))
}

pub fn write_placeholder(path: &Path, data: &PlaceholderFile) -> Result<()> {
    let json = serde_json::to_string_pretty(data)?;
    let tmp = path.with_extension("upnplay.tmp");
    std::fs::write(&tmp, json)
        .with_context(|| format!("failed to write temp placeholder {}", tmp.display()))?;
    std::fs::rename(&tmp, path)
        .with_context(|| format!("failed to rename placeholder to {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn round_trips_placeholder_file() {
        let dir = tempdir().unwrap();
        let orig = dir.path().join("05 - Song.mp3");
        let ph_path = placeholder_path_for(&orig);
        assert_eq!(ph_path.file_name().unwrap(), "05 - Song.mp3.upnplay");
        assert!(is_placeholder_path(&ph_path));

        let ph = PlaceholderFile {
            version: 1,
            target_media_folder_id: "main".into(),
            target_relative_path: "Studio/03 - Song.flac".into(),
            target_xxhash64: "0123456789abcdef".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Greatest Hits".into(),
            album_artist: Some("Artist".into()),
            year: Some(2005),
            disc_number: Some(2),
            disc_subtitle: Some("Music for Loving".into()),
            track_number: Some(5),
        };
        write_placeholder(&ph_path, &ph).unwrap();
        let loaded = read_placeholder(&ph_path).unwrap();
        assert_eq!(loaded, ph);
    }
}
