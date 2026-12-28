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
    let lower = input.trim().to_lowercase();
    let stripped = lower.strip_prefix("the ").unwrap_or(&lower);
    let mut out = String::with_capacity(stripped.len());
    for c in stripped.chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '`' | '"') {
            // Strip quotes/apostrophes without splitting words (e.g. "Don't" -> "dont")
        } else if c.is_whitespace()
            || c.is_ascii_punctuation()
            || matches!(c, '–' | '—' | '‐' | '‑')
        {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Computes a sortable name for artists and albums by lowercasing (Unicode-aware),
/// stripping leading punctuation/quotes, neglecting leading English articles
/// (`The`, `A`, `An`), and normalizing whitespace.
///
/// Examples:
/// - `"The Beatles"` -> `"beatles"`
/// - `"A Perfect Circle"` -> `"perfect circle"`
/// - `"An Officer and a Gentleman"` -> `"officer and a gentleman"`
/// - `"...And Justice for All"` -> `"and justice for all"`
/// - `"ЗЕМФИРА"` -> `"земфира"`
pub fn compute_sort_name(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_lowercase();
    // Strip leading punctuation/quotes/brackets (e.g. "...", "\"", "(", "[", "¡", "¿")
    let stripped_punct = lower
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim_start();

    let base = if stripped_punct.is_empty() {
        lower.as_str()
    } else {
        stripped_punct
    };

    // Neglect leading articles ("the ", "a ", "an ") only when followed by remaining text
    let without_article = ["the ", "a ", "an "]
        .iter()
        .find_map(|article| {
            base.strip_prefix(article)
                .map(str::trim_start)
                .filter(|rest| !rest.is_empty())
        })
        .unwrap_or(base);

    // Normalize internal whitespace and strip stray quotes/apostrophes for consistent sorting
    let mut out = String::with_capacity(without_article.len());
    for c in without_article.chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '`' | '"') {
            // Omit apostrophes/quotes
        } else if c.is_whitespace()
            || c.is_ascii_punctuation()
            || matches!(c, '–' | '—' | '‐' | '‑')
        {
            out.push(' ');
        }
    }
    let normalized = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        lower
    } else {
        normalized
    }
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

    #[test]
    fn normalize_text_handles_unicode_and_separators() {
        assert_eq!(normalize_text("Земфира"), normalize_text("ЗЕМФИРА"));
        assert_eq!(normalize_text("Земфира"), "земфира");
        assert_eq!(normalize_text("Artist-A"), normalize_text("Artist A"));
        assert_eq!(normalize_text("Artist_A"), normalize_text("Artist A"));
        assert_eq!(normalize_text("Artist — A"), normalize_text("Artist A"));
        assert_eq!(normalize_text("The Beatles"), "beatles");
        assert_eq!(normalize_text("Guns N' Roses"), "guns n roses");
        assert_eq!(normalize_text("Don't Stop"), "dont stop");
    }

    #[test]
    fn compute_sort_name_neglects_articles_and_leading_punctuation() {
        assert_eq!(compute_sort_name("The Beatles"), "beatles");
        assert_eq!(compute_sort_name("A Perfect Circle"), "perfect circle");
        assert_eq!(compute_sort_name("An Officer"), "officer");
        assert_eq!(compute_sort_name("Thelma Houston"), "thelma houston");
        assert_eq!(compute_sort_name("Always"), "always");
        assert_eq!(compute_sort_name("The"), "the");
        assert_eq!(compute_sort_name("...And Justice for All"), "and justice for all");
        assert_eq!(compute_sort_name("\"The Wall\""), "wall");
        assert_eq!(compute_sort_name("ЗЕМФИРА"), "земфира");
    }
}
