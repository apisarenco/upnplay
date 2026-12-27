use anyhow::{Context, Result};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde_json::{Value, json};
use std::io::Read;
use std::time::Duration;

const PLUGIN_NAME: &str = "discogs";
const PLUGIN_VERSION: &str = "1.0.0";
const DEFAULT_USER_AGENT: &str = "UPnPlay-DiscogsPlugin/1.0 (+https://github.com/upnplay/upnplay)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlbumRefKind {
    Master,
    Release,
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--info") {
        let info = json!({
            "name": PLUGIN_NAME,
            "display_name": "Discogs",
            "description": "Curated album cover art, artist photos, record labels, genres/styles, and artist biographies from Discogs.",
            "version": PLUGIN_VERSION,
            "capabilities": ["album", "artist"],
            "provides": {
                "album": ["art", "metadata"],
                "artist": ["art", "metadata"]
            },
            "inputs": {
                "album": [
                    {
                        "key": "release_id",
                        "label": "Discogs Release or Master ID / URL",
                        "kind": "id_or_url",
                        "placeholder": "e.g. master/96559, 249504, or https://www.discogs.com/master/96559",
                        "help": "Optional. If omitted, Discogs is searched by artist and album title."
                    }
                ],
                "artist": [
                    {
                        "key": "artist_id",
                        "label": "Discogs Artist ID / URL",
                        "kind": "id_or_url",
                        "placeholder": "e.g. 108713 or https://www.discogs.com/artist/108713",
                        "help": "Optional. If omitted, Discogs is searched by artist name."
                    }
                ]
            }
        });
        println!("{}", info);
        return;
    }

    if args.iter().any(|a| a == "--query") {
        let mut raw = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut raw) {
            eprintln!("failed to read stdin: {e}");
            std::process::exit(1);
        }
        let payload: Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("invalid JSON on stdin: {e}");
                std::process::exit(1);
            }
        };

        match handle_query(&payload).await {
            Ok(resp) => println!("{}", resp),
            Err(e) => {
                eprintln!("discogs query error: {e:#}");
                println!("{}", json!({ "matched": false, "cacheable": false }));
            }
        }
        return;
    }

    eprintln!("Usage: upnplay-plugin-discogs --json (--info | --query)");
    std::process::exit(2);
}

async fn handle_query(payload: &Value) -> Result<Value> {
    let token = payload
        .pointer("/plugin_config/token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");

    if token.is_empty() {
        eprintln!(
            "discogs plugin skipped: set plugins.discogs.token in config.yaml (free Personal Access Token from https://www.discogs.com/settings/developers)"
        );
        return Ok(json!({ "matched": false, "cacheable": false }));
    }

    let ua = payload
        .pointer("/plugin_config/user_agent")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);

    let mut headers = HeaderMap::new();
    headers.insert(
        USER_AGENT,
        HeaderValue::from_str(ua).unwrap_or(HeaderValue::from_static(DEFAULT_USER_AGENT)),
    );
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Discogs token={token}"))
            .context("invalid Discogs token header")?,
    );

    let client = reqwest::Client::builder()
        .default_headers(headers)
        .timeout(Duration::from_secs(20))
        .build()?;

    let scope = payload
        .get("scope")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    match scope {
        "album" => query_album(&client, payload).await,
        "artist" => query_artist(&client, payload).await,
        _ => Ok(json!({ "matched": false })),
    }
}

async fn get_json(client: &reqwest::Client, url: &str) -> Result<Option<Value>> {
    let resp = client.get(url).send().await?;
    let status = resp.status();
    if status.as_u16() == 429 {
        anyhow::bail!("Discogs API rate limit exceeded (HTTP 429)");
    }
    if status.as_u16() == 404 {
        return Ok(None);
    }
    if !status.is_success() {
        anyhow::bail!("Discogs API returned HTTP {status} for {url}");
    }
    let bytes = resp.bytes().await?;
    let parsed: Value = serde_json::from_slice(&bytes)?;
    Ok(Some(parsed))
}

async fn query_album(client: &reqwest::Client, payload: &Value) -> Result<Value> {
    let input_ref = payload
        .pointer("/plugin_input/release_id")
        .and_then(|v| v.as_str())
        .and_then(parse_discogs_album_ref);

    let target = if let Some(r) = input_ref {
        Some(r)
    } else {
        search_album(client, payload).await?
    };

    let Some((kind, id)) = target else {
        return Ok(json!({ "matched": false }));
    };

    let detail_url = match kind {
        AlbumRefKind::Master => format!("https://api.discogs.com/masters/{id}"),
        AlbumRefKind::Release => format!("https://api.discogs.com/releases/{id}"),
    };

    let Some(detail) = get_json(client, &detail_url).await? else {
        return Ok(json!({ "matched": false }));
    };

    let mut art_url = pick_best_image(&detail);
    let mut label = detail
        .pointer("/labels/0/name")
        .and_then(|v| v.as_str())
        .map(clean_discogs_name);
    let mut release_date = detail
        .get("released")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string);
    let mut notes = detail
        .get("notes")
        .and_then(|v| v.as_str())
        .map(clean_discogs_text)
        .filter(|s| !s.is_empty());

    // Masters don't always carry `labels` or `released`; enrich from `main_release` if helpful.
    if kind == AlbumRefKind::Master
        && (label.is_none() || art_url.is_none())
        && let Some(main_rel_id) = detail.get("main_release").and_then(|v| v.as_u64())
        && let Ok(Some(rel)) = get_json(
            client,
            &format!("https://api.discogs.com/releases/{main_rel_id}"),
        )
        .await
    {
        if art_url.is_none() {
            art_url = pick_best_image(&rel);
        }
        if label.is_none() {
            label = rel
                .pointer("/labels/0/name")
                .and_then(|v| v.as_str())
                .map(clean_discogs_name);
        }
        if release_date.is_none() {
            release_date = rel
                .get("released")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(ToString::to_string);
        }
        if notes.is_none() {
            notes = rel
                .get("notes")
                .and_then(|v| v.as_str())
                .map(clean_discogs_text)
                .filter(|s| !s.is_empty());
        }
    }

    let year = detail
        .get("year")
        .and_then(|v| v.as_i64())
        .filter(|&y| y > 0)
        .map(|y| y as i32);

    if release_date.is_none()
        && let Some(y) = year
    {
        release_date = Some(y.to_string());
    }

    let genres = collect_genres_and_styles(&detail);
    let permalink = detail
        .get("uri")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| match kind {
            AlbumRefKind::Master => format!("https://www.discogs.com/master/{id}"),
            AlbumRefKind::Release => format!("https://www.discogs.com/release/{id}"),
        });

    let resolved_key = match kind {
        AlbumRefKind::Master => format!("master/{id}"),
        AlbumRefKind::Release => format!("release/{id}"),
    };

    Ok(json!({
        "matched": true,
        "year": year,
        "art_url": art_url,
        "permalink": permalink,
        "resolved_inputs": {
            "release_id": resolved_key
        },
        "metadata": {
            "description": notes,
            "label": label,
            "release_date": release_date,
            "genres": genres
        }
    }))
}

async fn search_album(
    client: &reqwest::Client,
    payload: &Value,
) -> Result<Option<(AlbumRefKind, u64)>> {
    let title = payload
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if title.is_empty() {
        return Ok(None);
    }
    let artist = payload
        .get("artist")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case("unknown artist") && !a.eq_ignore_ascii_case("various artists"));
    let target_year = payload.get("year").and_then(|v| v.as_i64());

    for search_type in ["master", "release"] {
        let mut url = url::Url::parse("https://api.discogs.com/database/search")?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("type", search_type);
            q.append_pair("release_title", title);
            if let Some(ar) = artist {
                q.append_pair("artist", ar);
            }
            q.append_pair("per_page", "5");
        }
        if let Some(body) = get_json(client, url.as_str()).await?
            && let Some(results) = body.get("results").and_then(|v| v.as_array())
            && !results.is_empty()
        {
            // Prefer a result matching the album year if available.
            let chosen = if let Some(ty) = target_year {
                let ty_s = ty.to_string();
                results
                    .iter()
                    .find(|r| {
                        r.get("year")
                            .and_then(|v| v.as_str().map(ToString::to_string).or_else(|| v.as_i64().map(|n| n.to_string())))
                            .as_deref()
                            == Some(ty_s.as_str())
                    })
                    .unwrap_or(&results[0])
            } else {
                &results[0]
            };

            if let Some(id) = chosen.get("id").and_then(|v| v.as_u64()) {
                let kind = if search_type == "master" {
                    AlbumRefKind::Master
                } else {
                    AlbumRefKind::Release
                };
                return Ok(Some((kind, id)));
            }
        }
    }

    Ok(None)
}

async fn query_artist(client: &reqwest::Client, payload: &Value) -> Result<Value> {
    let input_id = payload
        .pointer("/plugin_input/artist_id")
        .and_then(|v| v.as_str())
        .and_then(parse_discogs_artist_ref);

    let artist_id = if let Some(id) = input_id {
        Some(id)
    } else {
        search_artist(client, payload).await?
    };

    let Some(id) = artist_id else {
        return Ok(json!({ "matched": false }));
    };

    let Some(detail) = get_json(client, &format!("https://api.discogs.com/artists/{id}")).await?
    else {
        return Ok(json!({ "matched": false }));
    };

    let art_url = pick_best_image(&detail);
    let bio = detail
        .get("profile")
        .and_then(|v| v.as_str())
        .map(clean_discogs_text)
        .filter(|s| !s.is_empty());
    let permalink = detail
        .get("uri")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("https://www.discogs.com/artist/{id}"));

    Ok(json!({
        "matched": true,
        "art_url": art_url,
        "permalink": permalink,
        "resolved_inputs": {
            "artist_id": id.to_string()
        },
        "metadata": {
            "bio": bio
        }
    }))
}

async fn search_artist(client: &reqwest::Client, payload: &Value) -> Result<Option<u64>> {
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if name.is_empty() || name.eq_ignore_ascii_case("unknown artist") || name.eq_ignore_ascii_case("various artists") {
        return Ok(None);
    }

    let mut url = url::Url::parse("https://api.discogs.com/database/search")?;
    url.query_pairs_mut()
        .append_pair("type", "artist")
        .append_pair("q", name)
        .append_pair("per_page", "5");

    let Some(body) = get_json(client, url.as_str()).await? else {
        return Ok(None);
    };
    let Some(results) = body.get("results").and_then(|v| v.as_array()) else {
        return Ok(None);
    };
    if results.is_empty() {
        return Ok(None);
    }

    let target_lower = name.to_lowercase();
    let chosen = results
        .iter()
        .find(|r| {
            r.get("title")
                .and_then(|v| v.as_str())
                .map(|t| clean_discogs_name(t).to_lowercase() == target_lower)
                .unwrap_or(false)
        })
        .unwrap_or(&results[0]);

    Ok(chosen.get("id").and_then(|v| v.as_u64()))
}

fn pick_best_image(detail: &Value) -> Option<String> {
    let images = detail.get("images")?.as_array()?;
    let primary = images
        .iter()
        .find(|img| img.get("type").and_then(|v| v.as_str()) == Some("primary"))
        .or_else(|| images.first())?;
    primary
        .get("uri")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn collect_genres_and_styles(detail: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["genres", "styles"] {
        if let Some(arr) = detail.get(key).and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed)) {
                        out.push(trimmed.to_string());
                    }
                }
            }
        }
    }
    out.truncate(8);
    out
}

/// Strips trailing Discogs disambiguation numbers like `"Epica (2)"` -> `"Epica"`.
fn clean_discogs_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(idx) = trimmed.rfind(" (")
        && trimmed.ends_with(')')
    {
        let inside = &trimmed[idx + 2..trimmed.len() - 1];
        if !inside.is_empty() && inside.chars().all(|c| c.is_ascii_digit()) {
            return trimmed[..idx].trim().to_string();
        }
    }
    trimmed.to_string()
}

/// Strips common Discogs BBCode markup (`[a=Name]`, `[l=Label]`, `[b]`, `[i]`, `[url=...]`, etc.).
fn clean_discogs_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(end_rel) = raw[i..].find(']')
        {
            let tag = &raw[i + 1..i + end_rel];
            if let Some(val) = tag
                .strip_prefix("a=")
                .or_else(|| tag.strip_prefix("l="))
                .or_else(|| tag.strip_prefix("r="))
                .or_else(|| tag.strip_prefix("m="))
            {
                out.push_str(&clean_discogs_name(val));
            }
            i += end_rel + 1;
            continue;
        }
        if let Some(ch) = raw[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    let cleaned = out.trim().to_string();
    if cleaned.chars().count() > 1200 {
        let mut s: String = cleaned.chars().take(1197).collect();
        s.push_str("...");
        s
    } else {
        cleaned
    }
}

fn extract_leading_digits(s: &str) -> Option<u64> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

fn parse_discogs_album_ref(raw: &str) -> Option<(AlbumRefKind, u64)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if let Some(pos) = lower.find("/master/") {
        return extract_leading_digits(&s[pos + 8..]).map(|id| (AlbumRefKind::Master, id));
    }
    if let Some(pos) = lower.find("/release/") {
        return extract_leading_digits(&s[pos + 9..]).map(|id| (AlbumRefKind::Release, id));
    }
    for prefix in ["master/", "master:", "m/", "m:"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return extract_leading_digits(rest).map(|id| (AlbumRefKind::Master, id));
        }
    }
    for prefix in ["release/", "release:", "r/", "r:"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return extract_leading_digits(rest).map(|id| (AlbumRefKind::Release, id));
        }
    }
    extract_leading_digits(s).map(|id| (AlbumRefKind::Release, id))
}

fn parse_discogs_artist_ref(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if let Some(pos) = lower.find("/artist/") {
        return extract_leading_digits(&s[pos + 8..]);
    }
    for prefix in ["artist/", "artist:", "a/", "a:"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return extract_leading_digits(rest);
        }
    }
    extract_leading_digits(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_discogs_album_and_artist_refs() {
        assert_eq!(
            parse_discogs_album_ref("https://www.discogs.com/master/96559-System-Of-A-Down-Toxicity"),
            Some((AlbumRefKind::Master, 96559))
        );
        assert_eq!(
            parse_discogs_album_ref("https://www.discogs.com/release/249504-Rick-Astley"),
            Some((AlbumRefKind::Release, 249504))
        );
        assert_eq!(parse_discogs_album_ref("m/96559"), Some((AlbumRefKind::Master, 96559)));
        assert_eq!(parse_discogs_album_ref("249504"), Some((AlbumRefKind::Release, 249504)));
        assert_eq!(
            parse_discogs_artist_ref("https://www.discogs.com/artist/108713-System-Of-A-Down"),
            Some(108713)
        );
        assert_eq!(parse_discogs_artist_ref("108713"), Some(108713));
    }

    #[test]
    fn cleans_discogs_bbcode_and_disambiguation_numbers() {
        assert_eq!(clean_discogs_name("Epica (2)"), "Epica");
        assert_eq!(
            clean_discogs_text("Formed by [a=Mark Jansen (2)] on [l=Nuclear Blast]. [b]Symphonic metal[/b]"),
            "Formed by Mark Jansen on Nuclear Blast. Symphonic metal"
        );
    }
}
