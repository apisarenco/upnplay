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
            "required_config": ["token"],
            "capabilities": ["album", "artist", "track"],
            "provides": {
                "album": ["art", "metadata", "tracks"],
                "artist": ["art", "metadata"],
                "track": ["album"]
            },
            "actions": {
                "album": [
                    {
                        "id": "update_album",
                        "label": "Update album from Discogs",
                        "kind": "sync_tracks",
                        "description": "Match this album against Discogs and update its title, metadata, and tracks."
                    }
                ],
                "track": [
                    {
                        "id": "find_album",
                        "label": "Find album from Discogs",
                        "kind": "find_track_album",
                        "description": "Search Discogs for each selected track to identify its canonical album."
                    }
                ]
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
        "track" => query_track(&client, payload).await,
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

    let title = detail
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let mut art_url = pick_best_image(&detail);
    let mut art_options = collect_image_options(&detail);
    let mut label = detail
        .pointer("/labels/0/name")
        .and_then(|v| v.as_str())
        .map(clean_discogs_name);
    let mut catalog_number = extract_discogs_catno(&detail);
    let mut release_country = detail
        .get("country")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let mut release_format = map_discogs_format(&detail);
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

    let mut tracks = parse_discogs_tracklist(&detail);

    // Masters don't always carry `labels`, `released`, `country`, `formats`, or `tracklist`;
    // enrich from `main_release` if helpful.
    if kind == AlbumRefKind::Master
        && (label.is_none()
            || catalog_number.is_none()
            || release_country.is_none()
            || release_format.is_none()
            || art_url.is_none()
            || tracks.is_empty())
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
        if art_options.is_empty() {
            art_options = collect_image_options(&rel);
        }
        if label.is_none() {
            label = rel
                .pointer("/labels/0/name")
                .and_then(|v| v.as_str())
                .map(clean_discogs_name);
        }
        if catalog_number.is_none() {
            catalog_number = extract_discogs_catno(&rel);
        }
        if release_country.is_none() {
            release_country = rel
                .get("country")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
        }
        if release_format.is_none() {
            release_format = map_discogs_format(&rel);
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
        if tracks.is_empty() {
            tracks = parse_discogs_tracklist(&rel);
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
        "title": title,
        "year": year,
        "art_url": art_url,
        "art_options": art_options,
        "permalink": permalink,
        "resolved_inputs": {
            "release_id": resolved_key
        },
        "metadata": {
            "description": notes,
            "label": label,
            "release_date": release_date,
            "country": release_country,
            "catalog_number": catalog_number,
            "release_format": release_format,
            "genres": genres
        },
        "tracks": tracks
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

async fn query_track(client: &reqwest::Client, payload: &Value) -> Result<Value> {
    let title = payload
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if title.is_empty() {
        return Ok(json!({ "matched": false }));
    }
    let artist = payload
        .get("artist")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|a| {
            !a.is_empty()
                && !a.eq_ignore_ascii_case("unknown artist")
                && !a.eq_ignore_ascii_case("various artists")
        });

    let extract_year = |r: &Value| -> Option<i32> {
        r.get("year")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
            })
            .filter(|&y| y > 0)
            .map(|y| y as i32)
    };
    let is_studio_album = |r: &Value| -> bool {
        let formats = r
            .get("format")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|f| f.as_str())
                    .map(|s| s.to_ascii_lowercase())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        formats.iter().any(|f| f == "album") && !formats.iter().any(|f| f == "compilation")
    };

    // Query both master and release sorted by year ascending, preferring studio albums
    // with the earliest release year.
    let mut best: Option<(bool, i32, u8, String, Option<i32>, Option<String>)> = None;

    for (type_rank, search_type) in ["master", "release"].iter().enumerate() {
        let mut url = url::Url::parse("https://api.discogs.com/database/search")?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("type", search_type);
            q.append_pair("track", title);
            if let Some(ar) = artist {
                q.append_pair("artist", ar);
            }
            q.append_pair("sort", "year");
            q.append_pair("sort_order", "asc");
            q.append_pair("per_page", "50");
        }

        let Some(body) = get_json(client, url.as_str()).await? else {
            continue;
        };
        let Some(results) = body.get("results").and_then(|v| v.as_array()) else {
            continue;
        };

        for r in results {
            let raw_title = r
                .get("title")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            let album_title = extract_album_from_discogs_search_title(raw_title);
            if album_title.is_empty() {
                continue;
            }
            let year = extract_year(r);
            let studio = is_studio_album(r);
            let permalink = r
                .get("uri")
                .and_then(|v| v.as_str())
                .map(|u| {
                    if u.starts_with("http://") || u.starts_with("https://") {
                        u.to_string()
                    } else {
                        format!("https://www.discogs.com{u}")
                    }
                });

            // Rank key (smaller is better):
            // 1. studio album (false < true negated => !studio: 0 for studio, 1 for non-studio)
            // 2. earliest known year (i32::MAX if missing)
            // 3. prefer master (0) over release (1) on ties
            let cand_key = (!studio, year.unwrap_or(i32::MAX), type_rank as u8);
            let replace = match &best {
                None => true,
                Some((b_not_studio, b_year, b_rank, _, _, _)) => {
                    cand_key < (*b_not_studio, *b_year, *b_rank)
                }
            };
            if replace {
                best = Some((
                    cand_key.0,
                    cand_key.1,
                    cand_key.2,
                    album_title,
                    year,
                    permalink,
                ));
            }
        }
    }

    if let Some((_, _, _, album_title, year, permalink)) = best {
        return Ok(json!({
            "matched": true,
            "title": album_title,
            "year": year,
            "permalink": permalink
        }));
    }

    Ok(json!({ "matched": false }))
}

fn extract_album_from_discogs_search_title(raw: &str) -> String {
    if let Some((_, album)) = raw.split_once(" - ") {
        clean_discogs_name(album)
    } else {
        clean_discogs_name(raw)
    }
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
    let art_options = collect_image_options(&detail);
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
        "art_options": art_options,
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

fn collect_image_options(detail: &Value) -> Vec<Value> {
    let Some(images) = detail.get("images").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut ordered: Vec<&Value> = images
        .iter()
        .filter(|img| img.get("type").and_then(|v| v.as_str()) == Some("primary"))
        .collect();
    ordered.extend(
        images
            .iter()
            .filter(|img| img.get("type").and_then(|v| v.as_str()) != Some("primary")),
    );

    ordered
        .into_iter()
        .filter_map(|img| {
            let uri = img.get("uri").and_then(|v| v.as_str())?.trim();
            if !(uri.starts_with("http://") || uri.starts_with("https://")) {
                return None;
            }
            let preview_url = img
                .get("uri150")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| s.starts_with("http://") || s.starts_with("https://"));
            let label = match img.get("type").and_then(|v| v.as_str()) {
                Some("primary") => "Primary",
                _ => "Secondary",
            };
            let width = img.get("width").and_then(|v| v.as_u64());
            let height = img.get("height").and_then(|v| v.as_u64());
            Some(json!({
                "url": uri,
                "preview_url": preview_url,
                "label": label,
                "width": width,
                "height": height,
            }))
        })
        .collect()
}

fn extract_discogs_catno(detail: &Value) -> Option<String> {
    detail
        .pointer("/labels/0/catno")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
        .map(ToString::to_string)
}

fn map_discogs_format(detail: &Value) -> Option<String> {
    let raw = detail
        .pointer("/formats/0/name")
        .and_then(|v| v.as_str())?
        .trim()
        .to_ascii_lowercase();
    if raw == "cd" || raw == "cdr" || raw.contains("compact disc") {
        Some("CD".to_string())
    } else if raw == "vinyl" || raw == "lp" || raw == "12\"" || raw == "7\"" {
        Some("LP".to_string())
    } else if raw == "file" || raw.contains("digital") {
        Some("Digital".to_string())
    } else {
        None
    }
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

fn parse_duration_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    match parts.len() {
        2 => {
            let mins: i64 = parts[0].trim().parse().ok()?;
            let secs: i64 = parts[1].trim().parse().ok()?;
            Some((mins * 60 + secs) * 1000)
        }
        3 => {
            let hrs: i64 = parts[0].trim().parse().ok()?;
            let mins: i64 = parts[1].trim().parse().ok()?;
            let secs: i64 = parts[2].trim().parse().ok()?;
            Some((hrs * 3600 + mins * 60 + secs) * 1000)
        }
        _ => None,
    }
}

/// Parses a Discogs heading string such as `"CD 2 - Bonus"` or `"Disc 1: Music for Loving"`
/// into `(optional disc number, optional disc subtitle)`.
fn parse_heading_disc(heading: &str) -> (Option<i32>, Option<String>) {
    let trimmed = heading.trim();
    let lower = trimmed.to_ascii_lowercase();
    for marker in ["cd", "disc", "disk", "dvd"] {
        if let Some(rest) = lower.strip_prefix(marker) {
            let after_marker = rest.trim_start_matches([' ', '-', '_', '.', '#']);
            let digits: String = after_marker.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty()
                && let Ok(num) = digits.parse::<i32>()
                && num > 0
            {
                // Extract optional subtitle after `:`, `-`, or `–`
                let sub = trimmed
                    .find([':', '-', '–'])
                    .map(|idx| trimmed[idx + 1..].trim())
                    .filter(|s| !s.is_empty() && !s.chars().all(|c| c.is_ascii_digit()))
                    .map(ToString::to_string);
                return (Some(num), sub);
            }
        }
    }
    (None, None)
}

/// Parses Discogs position strings into `(Option<disc_number>, Option<track_number>, is_vinyl)`.
fn parse_discogs_position(pos: &str) -> (Option<i32>, Option<i32>, bool) {
    let s = pos.trim();
    if s.is_empty() {
        return (None, None, false);
    }

    // 1. Explicit disc-track separator: "1-1", "2-12", "1.03", "CD1-01", "Disc 2-3"
    for sep in ['-', '.'] {
        if let Some((left, right)) = s.split_once(sep) {
            let l_digits: String = left.chars().filter(|c| c.is_ascii_digit()).collect();
            let r_digits: String = right.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !l_digits.is_empty()
                && !r_digits.is_empty()
                && let (Ok(d), Ok(t)) = (l_digits.parse::<i32>(), r_digits.parse::<i32>())
                && d > 0
                && t > 0
            {
                return (Some(d), Some(t), false);
            }
        }
    }

    // 2. Plain numeric: "1", "02", "12"
    if s.chars().all(|c| c.is_ascii_digit())
        && let Ok(t) = s.parse::<i32>()
        && t > 0
    {
        return (None, Some(t), false);
    }

    // 3. Vinyl sides: "A1", "B2", "C1", "D3", "AA1"
    let upper = s.to_ascii_uppercase();
    let letters: String = upper.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let rest = &upper[letters.len()..];
    if !letters.is_empty() && letters.len() <= 2 && rest.chars().all(|c| c.is_ascii_digit()) {
        let first = letters.as_bytes()[0];
        if first.is_ascii_uppercase() {
            let side_idx = (first - b'A') as i32; // A=0, B=1, C=2, D=3...
            let disc = (side_idx / 2) + 1;
            return (Some(disc), None, true);
        }
    }

    (None, None, false)
}

fn parse_discogs_tracklist(detail: &Value) -> Vec<Value> {
    let Some(list) = detail.get("tracklist").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut out: Vec<Value> = Vec::new();
    let mut current_disc: i32 = 1;
    let mut current_disc_subtitle: Option<String> = None;
    let mut last_track_num_on_disc: i32 = 0;
    let mut vinyl_counter_on_disc: i32 = 0;

    let mut push_track = |item: &Value,
                          current_disc: &mut i32,
                          current_disc_subtitle: &Option<String>,
                          last_track_num_on_disc: &mut i32,
                          vinyl_counter_on_disc: &mut i32| {
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        if title.is_empty() {
            return;
        }
        let pos_raw = item.get("position").and_then(|v| v.as_str()).unwrap_or("");
        let (parsed_disc, parsed_track, is_vinyl) = parse_discogs_position(pos_raw);

        let (disc_num, track_num) = if is_vinyl {
            let d = parsed_disc.unwrap_or(*current_disc);
            if d != *current_disc {
                *current_disc = d;
                *vinyl_counter_on_disc = 0;
            }
            *vinyl_counter_on_disc += 1;
            (d, *vinyl_counter_on_disc)
        } else if let Some(d) = parsed_disc {
            if d != *current_disc {
                *current_disc = d;
                *last_track_num_on_disc = 0;
            }
            let t = parsed_track.unwrap_or(*last_track_num_on_disc + 1);
            *last_track_num_on_disc = t;
            (d, t)
        } else if let Some(t) = parsed_track {
            if t <= *last_track_num_on_disc && *last_track_num_on_disc > 0 {
                *current_disc += 1;
            }
            *last_track_num_on_disc = t;
            (*current_disc, t)
        } else {
            *last_track_num_on_disc += 1;
            (*current_disc, *last_track_num_on_disc)
        };

        let duration_ms = item
            .get("duration")
            .and_then(|v| v.as_str())
            .and_then(parse_duration_ms);

        out.push(json!({
            "title": title,
            "disc_number": disc_num,
            "track_number": track_num,
            "disc_subtitle": current_disc_subtitle,
            "duration_ms": duration_ms,
        }));
    };

    for item in list {
        let kind = item.get("type_").and_then(|v| v.as_str()).unwrap_or("track");
        match kind {
            "heading" => {
                if let Some(heading) = item.get("title").and_then(|v| v.as_str()) {
                    let (disc_opt, sub_opt) = parse_heading_disc(heading);
                    if let Some(d) = disc_opt {
                        if d != current_disc {
                            current_disc = d;
                            last_track_num_on_disc = 0;
                            vinyl_counter_on_disc = 0;
                        }
                        current_disc_subtitle = sub_opt;
                    }
                }
            }
            "index" => {
                if let Some(subs) = item.get("sub_tracks").and_then(|v| v.as_array())
                    && !subs.is_empty()
                {
                    for sub in subs {
                        push_track(
                            sub,
                            &mut current_disc,
                            &current_disc_subtitle,
                            &mut last_track_num_on_disc,
                            &mut vinyl_counter_on_disc,
                        );
                    }
                } else {
                    push_track(
                        item,
                        &mut current_disc,
                        &current_disc_subtitle,
                        &mut last_track_num_on_disc,
                        &mut vinyl_counter_on_disc,
                    );
                }
            }
            _ => {
                push_track(
                    item,
                    &mut current_disc,
                    &current_disc_subtitle,
                    &mut last_track_num_on_disc,
                    &mut vinyl_counter_on_disc,
                );
            }
        }
    }

    out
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

    #[test]
    fn parses_discogs_tracklists_multi_cd_vinyl_and_headings() {
        let multi_cd = json!({
            "tracklist": [
                { "type_": "heading", "title": "CD 1: For Loving", "position": "" },
                { "type_": "track", "title": "Careless Whisper", "position": "1-1", "duration": "5:02" },
                { "type_": "track", "title": "Father Figure", "position": "1-2", "duration": "5:38" },
                { "type_": "heading", "title": "CD 2: For Living", "position": "" },
                { "type_": "track", "title": "Freedom! '90", "position": "2-1", "duration": "6:30" }
            ]
        });
        let tracks = parse_discogs_tracklist(&multi_cd);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0]["disc_number"], 1);
        assert_eq!(tracks[0]["track_number"], 1);
        assert_eq!(tracks[0]["disc_subtitle"], "For Loving");
        assert_eq!(tracks[0]["duration_ms"], 302_000);
        assert_eq!(tracks[2]["disc_number"], 2);
        assert_eq!(tracks[2]["track_number"], 1);
        assert_eq!(tracks[2]["disc_subtitle"], "For Living");

        let vinyl = json!({
            "tracklist": [
                { "type_": "track", "title": "Bad Boys Running Wild", "position": "A1", "duration": "3:56" },
                { "type_": "track", "title": "Rock You Like A Hurricane", "position": "A2", "duration": "4:12" },
                { "type_": "track", "title": "Still Loving You", "position": "B4", "duration": "6:26" },
                { "type_": "track", "title": "Bonus Live", "position": "C1", "duration": "4:00" }
            ]
        });
        let vtracks = parse_discogs_tracklist(&vinyl);
        assert_eq!(vtracks.len(), 4);
        assert_eq!(vtracks[0]["disc_number"], 1);
        assert_eq!(vtracks[0]["track_number"], 1);
        assert_eq!(vtracks[2]["disc_number"], 1);
        assert_eq!(vtracks[2]["track_number"], 3);
        assert_eq!(vtracks[3]["disc_number"], 2);
        assert_eq!(vtracks[3]["track_number"], 1);
    }
}
