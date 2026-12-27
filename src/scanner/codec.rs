use std::path::Path;

/// Extensible audio format enum.
/// Primary supported formats are FLAC and MP3; additional formats can be added
/// without changing the scanner, quality scorer, or streaming pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioFormat {
    Flac,
    Mp3,
    Other(String),
}

impl AudioFormat {
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "flac" => Some(Self::Flac),
            "mp3" => Some(Self::Mp3),
            _ => None,
        }
    }

    pub fn from_str_code(code: &str) -> Self {
        match code.to_ascii_lowercase().as_str() {
            "flac" => Self::Flac,
            "mp3" => Self::Mp3,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
            Self::Other(s) => s.as_str(),
        }
    }

    pub fn mime_type(&self) -> &'static str {
        match self {
            Self::Flac => "audio/flac",
            Self::Mp3 => "audio/mpeg",
            Self::Other(_) => "application/octet-stream",
        }
    }

    pub fn dlna_profile(&self) -> &'static str {
        match self {
            Self::Flac => "DLNA.ORG_OP=01;DLNA.ORG_FLAGS=01700000000000000000000000000000",
            Self::Mp3 => "DLNA.ORG_PN=MP3;DLNA.ORG_OP=01;DLNA.ORG_FLAGS=01700000000000000000000000000000",
            Self::Other(_) => "DLNA.ORG_OP=01;DLNA.ORG_FLAGS=01700000000000000000000000000000",
        }
    }

    /// Maps format + audio properties to a configurable quality tier name.
    pub fn quality_tier_name(&self, sample_rate: Option<u32>, bit_depth: Option<u8>) -> &'static str {
        match self {
            Self::Flac => {
                let sr = sample_rate.unwrap_or(44_100);
                let bd = bit_depth.unwrap_or(16);
                if sr == 44_100 && bd == 16 {
                    "lossless_compressed_cd"
                } else {
                    "lossless_compressed_hires"
                }
            }
            Self::Mp3 => "lossy",
            Self::Other(s) => match s.as_str() {
                "wav" | "aiff" => "lossless_uncompressed",
                "alac" | "wv" => {
                    if sample_rate.unwrap_or(44_100) == 44_100 && bit_depth.unwrap_or(16) == 16 {
                        "lossless_compressed_cd"
                    } else {
                        "lossless_compressed_hires"
                    }
                }
                _ => "lossy",
            },
        }
    }
}

/// Computes a numeric rank (lower is better) based on the configured `quality_tiers` order.
pub fn compute_quality_tier_rank(
    format: &AudioFormat,
    sample_rate: Option<u32>,
    bit_depth: Option<u8>,
    configured_tiers: &[String],
) -> i64 {
    let tier_name = format.quality_tier_name(sample_rate, bit_depth);
    configured_tiers
        .iter()
        .position(|t| t == tier_name)
        .map(|idx| idx as i64)
        .unwrap_or(99)
}

pub fn normalize_text(input: &str) -> String {
    let lower = input.trim().to_ascii_lowercase();
    let stripped = lower.strip_prefix("the ").unwrap_or(&lower);
    stripped
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flac_cd_beats_hires_and_mp3_by_default() {
        let tiers = vec![
            "lossless_compressed_cd".into(),
            "lossless_compressed_hires".into(),
            "lossless_uncompressed".into(),
            "lossy".into(),
        ];
        let cd = compute_quality_tier_rank(&AudioFormat::Flac, Some(44_100), Some(16), &tiers);
        let hires = compute_quality_tier_rank(&AudioFormat::Flac, Some(96_000), Some(24), &tiers);
        let mp3 = compute_quality_tier_rank(&AudioFormat::Mp3, Some(44_100), None, &tiers);
        assert!(cd < hires);
        assert!(hires < mp3);
    }
}
