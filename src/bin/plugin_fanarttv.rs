use anyhow::{Context, Result};
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use serde_json::{Value, json};
use std::io::Read;
use std::time::Duration;

const PLUGIN_NAME: &str = "fanarttv";
const PLUGIN_VERSION: &str = "1.0.0";
const DEFAULT_USER_AGENT: &str = "UPnPlay-FanartTvPlugin/1.0 (+https://github.com/upnplay/upnplay)";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--info") {
        let info = json!({
            "name": PLUGIN_NAME,
            "display_name": "fanart.tv",
            "description": "High-resolution artist photos (thumbs), artist logos (HD & standard PNG), and album covers from fanart.tv (resolved via MusicBrainz).",
            "version": PLUGIN_VERSION,
            "required_config": ["api_key"],
            "capabilities": ["album", "artist"],
            "provides": {
                "album": ["art"],
                "artist": ["art", "logo"]
            },
            "inputs": {
                "artist": [
                    {
                        "key": "mbid",
                        "label": "MusicBrainz Artist ID / URL",
                        "kind": "id_or_url",
                        "placeholder": "e.g. a74b1b7f-71a5-4011-9441-d0b5e4122711 or https://musicbrainz.org/artist/...",
                        "help": "Optional. If omitted, MusicBrainz is searched by artist name."
                    }
                ],
                "album": [
                    {
                        "key": "release_group_mbid",
                        "label": "MusicBrainz Release Group ID / URL",
                        "kind": "id_or_url",
                        "placeholder": "e.g. b1392450-e666-3926-a536-22c65f834433 or https://musicbrainz.org/release-group/...",
                        "help": "Optional. If omitted, MusicBrainz is searched by artist and album title."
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
                eprintln!("fanarttv query error: {e:#}");
                println!("{}", json!({ "matched": false, "cacheable": false }));
            }
        }
        return;
    }

    eprintln!("Usage: upnplay-plugin-fanarttv --json (--info | --query)");
    std::process::exit(2);
}

struct FanartConfig {
    api_key: String,
    client_key: Option<String>,
}

async fn handle_query(payload: &Value) -> Result<Value> {
    let api_key = payload
        .pointer("/plugin_config/api_key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    if api_key.is_empty() {
        eprintln!(
            "fanarttv plugin skipped: set plugins.fanarttv.api_key in config.yaml (free Project API key from https://fanart.tv/get-an-api-key/)"
        );
        return Ok(json!({ "matched": false, "cacheable": false }));
    }

    let client_key = payload
        .pointer("/plugin_config/client_key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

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
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));

    let client = reqwest::Client::builder()
        .default_headers(headers)
        .timeout(Duration::from_secs(20))
        .build()
        .context("failed to build HTTP client")?;

    let cfg = FanartConfig {
        api_key,
        client_key,
    };

    let scope = payload.get("scope").and_then(|v| v.as_str()).unwrap_or("");
    match scope {
        "artist" => query_artist(&client, &cfg, payload).await,
        "album" => query_album(&client, &cfg, payload).await,
        _ => Ok(json!({ "matched": false })),
    }
}

async fn get_json(client: &reqwest::Client, url: &str) -> Result<Option<Value>> {
    let max_attempts = 3;
    for attempt in 0..max_attempts {
        match client.get(url).send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.as_u16() == 404 {
                    return Ok(None);
                }
                if (status.as_u16() == 429 || status.as_u16() == 503)
                    && attempt + 1 < max_attempts
                {
                    tokio::time::sleep(Duration::from_millis(1200 * (attempt as u64 + 1))).await;
                    continue;
                }
                if !status.is_success() {
                    anyhow::bail!("API returned HTTP {status} for {url}");
                }
                let bytes = resp.bytes().await?;
                let parsed: Value = serde_json::from_slice(&bytes)?;
                return Ok(Some(parsed));
            }
            Err(e) if attempt + 1 < max_attempts => {
                eprintln!("retrying transient request error for {url}: {e}");
                tokio::time::sleep(Duration::from_millis(800 * (attempt as u64 + 1))).await;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(None)
}

fn fanart_url(path: &str, cfg: &FanartConfig) -> Result<String> {
    let mut url = url::Url::parse(&format!("https://webservice.fanart.tv/v3/{path}"))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("api_key", &cfg.api_key);
        if let Some(ref ck) = cfg.client_key {
            q.append_pair("client_key", ck);
        }
    }
    Ok(url.into())
}

async fn query_artist(
    client: &reqwest::Client,
    cfg: &FanartConfig,
    payload: &Value,
) -> Result<Value> {
    let input_mbid = payload
        .pointer("/plugin_input/mbid")
        .and_then(|v| v.as_str())
        .and_then(extract_uuid);

    let candidates = if let Some(id) = input_mbid {
        vec![id]
    } else {
        search_mb_artists(client, payload).await?
    };

    if candidates.is_empty() {
        return Ok(json!({ "matched": false }));
    }

    for mbid in &candidates {
        let url = fanart_url(&format!("music/{mbid}"), cfg)?;
        if let Some(body) = get_json(client, &url).await? {
            let resp = build_artist_response(mbid, &body);
            if resp.get("matched").and_then(|v| v.as_bool()) == Some(true) {
                return Ok(resp);
            }
        }
    }

    Ok(json!({
        "matched": false,
        "resolved_inputs": { "mbid": candidates[0] }
    }))
}

async fn query_album(
    client: &reqwest::Client,
    cfg: &FanartConfig,
    payload: &Value,
) -> Result<Value> {
    let input_mbid = payload
        .pointer("/plugin_input/release_group_mbid")
        .and_then(|v| v.as_str())
        .and_then(extract_uuid);

    let candidates = if let Some(id) = input_mbid {
        vec![id]
    } else {
        search_mb_release_groups(client, payload).await?
    };

    if candidates.is_empty() {
        return Ok(json!({ "matched": false }));
    }

    for rg_mbid in &candidates {
        let url = fanart_url(&format!("music/albums/{rg_mbid}"), cfg)?;
        if let Some(body) = get_json(client, &url).await? {
            let resp = build_album_response(rg_mbid, &body);
            if resp.get("matched").and_then(|v| v.as_bool()) == Some(true) {
                return Ok(resp);
            }
        }
    }

    Ok(json!({
        "matched": false,
        "resolved_inputs": { "release_group_mbid": candidates[0] }
    }))
}

async fn search_mb_artists(client: &reqwest::Client, payload: &Value) -> Result<Vec<String>> {
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if name.is_empty()
        || name.eq_ignore_ascii_case("unknown artist")
        || name.eq_ignore_ascii_case("various artists")
    {
        return Ok(Vec::new());
    }

    let query = format!("artist:\"{}\"", escape_lucene(name));
    let mut url = url::Url::parse("https://musicbrainz.org/ws/2/artist")?;
    url.query_pairs_mut()
        .append_pair("query", &query)
        .append_pair("fmt", "json")
        .append_pair("limit", "5");

    let Some(body) = get_json(client, url.as_str()).await? else {
        return Ok(Vec::new());
    };
    let Some(artists) = body.get("artists").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    if artists.is_empty() {
        return Ok(Vec::new());
    }

    let target = name.to_lowercase();
    let mut ordered: Vec<&Value> = artists
        .iter()
        .filter(|a| {
            a.get("name")
                .and_then(|v| v.as_str())
                .map(|n| n.trim().to_lowercase() == target)
                .unwrap_or(false)
        })
        .collect();
    for a in artists {
        if !ordered.iter().any(|x| std::ptr::eq(*x, a)) {
            ordered.push(a);
        }
    }

    let mut out = Vec::new();
    for a in ordered.into_iter().take(3) {
        if let Some(id) = a.get("id").and_then(|v| v.as_str()).and_then(extract_uuid)
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    Ok(out)
}

async fn search_mb_release_groups(
    client: &reqwest::Client,
    payload: &Value,
) -> Result<Vec<String>> {
    let title = payload
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if title.is_empty() {
        return Ok(Vec::new());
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

    let query = if let Some(ar) = artist {
        format!(
            "releasegroup:\"{}\" AND artist:\"{}\"",
            escape_lucene(title),
            escape_lucene(ar)
        )
    } else {
        format!("releasegroup:\"{}\"", escape_lucene(title))
    };

    let mut url = url::Url::parse("https://musicbrainz.org/ws/2/release-group")?;
    url.query_pairs_mut()
        .append_pair("query", &query)
        .append_pair("fmt", "json")
        .append_pair("limit", "10");

    let Some(body) = get_json(client, url.as_str()).await? else {
        return Ok(Vec::new());
    };
    let Some(groups) = body.get("release-groups").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    if groups.is_empty() {
        return Ok(Vec::new());
    }

    let target_title = title.to_lowercase();
    let mut scored: Vec<(u8, &Value)> = groups
        .iter()
        .map(|g| {
            let title_match = g
                .get("title")
                .and_then(|v| v.as_str())
                .map(|t| t.trim().to_lowercase() == target_title)
                .unwrap_or(false);
            let is_album = g
                .get("primary-type")
                .and_then(|v| v.as_str())
                .map(|t| t.eq_ignore_ascii_case("Album"))
                .unwrap_or(false);
            let rank = match (title_match, is_album) {
                (true, true) => 0,
                (false, true) => 1,
                (true, false) => 2,
                (false, false) => 3,
            };
            (rank, g)
        })
        .collect();
    scored.sort_by_key(|(r, _)| *r);

    let mut out = Vec::new();
    for (_, g) in scored.into_iter().take(3) {
        if let Some(id) = g.get("id").and_then(|v| v.as_str()).and_then(extract_uuid)
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    Ok(out)
}

fn build_artist_response(mbid: &str, body: &Value) -> Value {
    let art_options = parse_fanart_list(body.get("artistthumb"), "Artist Thumb", Some((1000, 1000)));

    let mut logo_options = parse_fanart_list(body.get("hdmusiclogo"), "HD Logo", Some((800, 310)));
    logo_options.extend(parse_fanart_list(
        body.get("musiclogo"),
        "Logo",
        Some((400, 155)),
    ));

    let art_url = art_options
        .first()
        .and_then(|v| v.get("url"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let logo_url = logo_options
        .first()
        .and_then(|v| v.get("url"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    let matched = art_url.is_some() || logo_url.is_some();
    json!({
        "matched": matched,
        "art_url": art_url,
        "art_options": art_options,
        "logo_url": logo_url,
        "logo_options": logo_options,
        "permalink": format!("https://fanart.tv/artist/{mbid}"),
        "resolved_inputs": {
            "mbid": mbid
        }
    })
}

fn build_album_response(rg_mbid: &str, body: &Value) -> Value {
    let mut covers: Vec<Value> = Vec::new();
    if let Some(albums_obj) = body.get("albums").and_then(|v| v.as_object()) {
        if let Some(entry) = albums_obj.get(rg_mbid) {
            covers.extend(parse_fanart_list(
                entry.get("albumcover"),
                "Album Cover",
                Some((1000, 1000)),
            ));
        } else {
            for entry in albums_obj.values() {
                covers.extend(parse_fanart_list(
                    entry.get("albumcover"),
                    "Album Cover",
                    Some((1000, 1000)),
                ));
            }
        }
    }

    let art_url = covers
        .first()
        .and_then(|v| v.get("url"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    let permalink = body
        .get("mbid_id")
        .and_then(|v| v.as_str())
        .and_then(extract_uuid)
        .map(|artist_mbid| format!("https://fanart.tv/artist/{artist_mbid}"))
        .unwrap_or_else(|| format!("https://musicbrainz.org/release-group/{rg_mbid}"));

    json!({
        "matched": art_url.is_some(),
        "art_url": art_url,
        "art_options": covers,
        "permalink": permalink,
        "resolved_inputs": {
            "release_group_mbid": rg_mbid
        }
    })
}

fn parse_fanart_list(
    arr: Option<&Value>,
    label: &str,
    default_dims: Option<(u32, u32)>,
) -> Vec<Value> {
    let Some(items) = arr.and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut entries: Vec<(i64, String)> = items
        .iter()
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.trim();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return None;
            }
            let likes = item
                .get("likes")
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                })
                .unwrap_or(0);
            Some((likes, url.to_string()))
        })
        .collect();

    entries.sort_by(|a, b| b.0.cmp(&a.0));

    entries
        .into_iter()
        .map(|(likes, url)| {
            let mut obj = json!({
                "url": url,
                "label": label,
                "likes": likes,
            });
            if let Some((w, h)) = default_dims
                && let Some(map) = obj.as_object_mut()
            {
                map.insert("width".to_string(), json!(w));
                map.insert("height".to_string(), json!(h));
            }
            obj
        })
        .collect()
}

fn escape_lucene(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '+' | '-' | '&' | '|' | '!' | '(' | ')' | '{' | '}' | '[' | ']' | '^' | '"' | '~' | '*' | '?' | ':' | '\\' | '/'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn extract_uuid(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() < 36 {
        return None;
    }
    for start in 0..=(bytes.len() - 36) {
        let slice = &bytes[start..start + 36];
        if is_uuid_bytes(slice) {
            return std::str::from_utf8(slice).ok().map(|s| s.to_ascii_lowercase());
        }
    }
    None
}

fn is_uuid_bytes(b: &[u8]) -> bool {
    if b.len() != 36 {
        return false;
    }
    for (idx, &ch) in b.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_uuid_from_raw_and_urls() {
        let id = "a74b1b7f-71a5-4011-9441-d0b5e4122711";
        assert_eq!(extract_uuid(id).as_deref(), Some(id));
        assert_eq!(
            extract_uuid("https://musicbrainz.org/artist/A74B1B7F-71A5-4011-9441-D0B5E4122711").as_deref(),
            Some(id)
        );
        assert_eq!(
            extract_uuid("https://fanart.tv/artist/a74b1b7f-71a5-4011-9441-d0b5e4122711/radiohead").as_deref(),
            Some(id)
        );
        assert_eq!(extract_uuid("not-a-uuid"), None);
    }

    #[test]
    fn artist_response_sorts_by_likes_and_prefers_hd_logos() {
        let body = json!({
            "name": "Radiohead",
            "mbid_id": "a74b1b7f-71a5-4011-9441-d0b5e4122711",
            "artistthumb": [
                { "id": "1", "url": "https://assets.fanart.tv/fanart/music/a/artistthumb/low.jpg", "likes": "2" },
                { "id": "2", "url": "https://assets.fanart.tv/fanart/music/a/artistthumb/top.jpg", "likes": "15" }
            ],
            "hdmusiclogo": [
                { "id": "3", "url": "https://assets.fanart.tv/fanart/music/a/hdmusiclogo/hd.png", "likes": "4" }
            ],
            "musiclogo": [
                { "id": "4", "url": "https://assets.fanart.tv/fanart/music/a/musiclogo/sd.png", "likes": "20" }
            ]
        });

        let resp = build_artist_response("a74b1b7f-71a5-4011-9441-d0b5e4122711", &body);
        assert_eq!(resp["matched"], true);
        assert_eq!(
            resp["art_url"],
            "https://assets.fanart.tv/fanart/music/a/artistthumb/top.jpg"
        );
        assert_eq!(resp["art_options"].as_array().unwrap().len(), 2);
        assert_eq!(
            resp["logo_url"],
            "https://assets.fanart.tv/fanart/music/a/hdmusiclogo/hd.png"
        );
        assert_eq!(resp["logo_options"].as_array().unwrap().len(), 2);
        assert_eq!(resp["logo_options"][0]["label"], "HD Logo");
        assert_eq!(resp["logo_options"][1]["label"], "Logo");
    }

    #[test]
    fn album_response_collects_and_sorts_covers() {
        let rg = "b1392450-e666-3926-a536-22c65f834433";
        let body = json!({
            "mbid_id": "a74b1b7f-71a5-4011-9441-d0b5e4122711",
            "albums": {
                "b1392450-e666-3926-a536-22c65f834433": {
                    "albumcover": [
                        { "id": "10", "url": "https://assets.fanart.tv/fanart/music/a/albumcover/c1.jpg", "likes": "1" },
                        { "id": "11", "url": "https://assets.fanart.tv/fanart/music/a/albumcover/c2.jpg", "likes": "9" }
                    ]
                }
            }
        });

        let resp = build_album_response(rg, &body);
        assert_eq!(resp["matched"], true);
        assert_eq!(
            resp["art_url"],
            "https://assets.fanart.tv/fanart/music/a/albumcover/c2.jpg"
        );
        assert_eq!(resp["art_options"].as_array().unwrap().len(), 2);
        assert_eq!(
            resp["permalink"],
            "https://fanart.tv/artist/a74b1b7f-71a5-4011-9441-d0b5e4122711"
        );
    }
}
