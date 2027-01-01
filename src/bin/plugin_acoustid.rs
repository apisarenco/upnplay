use anyhow::{Context, Result};
use base64::Engine;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT};
use rusty_chromaprint::{Configuration, Fingerprinter};
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use std::time::Duration;
use upnplay::audio_fp::decode_mono_slice;

const PLUGIN_NAME: &str = "acoustid";
const PLUGIN_VERSION: &str = "1.0.0";
const DEFAULT_USER_AGENT: &str = "UPnPlay-AcoustIDPlugin/1.0 (+https://github.com/upnplay/upnplay)";
const TARGET_SAMPLE_RATE: u32 = 11_025;
const MAX_FINGERPRINT_SECS: f64 = 120.0;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--info") {
        let info = json!({
            "name": PLUGIN_NAME,
            "display_name": "AcoustID",
            "description": "Open-source Chromaprint audio fingerprinting against AcoustID and MusicBrainz.",
            "version": PLUGIN_VERSION,
            "required_config": ["api_key"],
            "capabilities": ["track"],
            "provides": {
                "track": ["title", "artist", "album", "year"]
            },
            "actions": {
                "track": [
                    {
                        "id": "recognize_track",
                        "label": "Identify via AcoustID",
                        "kind": "recognize_track",
                        "description": "Compute a local Chromaprint fingerprint and look it up on AcoustID / MusicBrainz."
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
                eprintln!("acoustid query error: {e:#}");
                println!("{}", json!({ "matched": false, "cacheable": false }));
            }
        }
        return;
    }

    eprintln!("Usage: upnplay-plugin-acoustid --json (--info | --query)");
    std::process::exit(2);
}

async fn handle_query(payload: &Value) -> Result<Value> {
    let api_key = payload
        .pointer("/plugin_config/api_key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");

    if api_key.is_empty() {
        eprintln!(
            "acoustid plugin skipped: set plugins.acoustid.api_key in config.yaml (free key from https://acoustid.org/new-application)"
        );
        return Ok(json!({ "matched": false, "cacheable": false }));
    }

    let file_path = payload
        .get("file_path")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("missing file_path in payload")?;

    let slice = decode_mono_slice(
        Path::new(file_path),
        TARGET_SAMPLE_RATE,
        0.0,
        MAX_FINGERPRINT_SECS,
    )?;

    if slice.samples.len() < TARGET_SAMPLE_RATE as usize * 3 {
        return Ok(json!({ "matched": false, "cacheable": false }));
    }

    let duration_secs = payload
        .get("duration_ms")
        .and_then(|v| v.as_i64())
        .filter(|&d| d > 0)
        .map(|d| (d as f64 / 1000.0).round() as u32)
        .or_else(|| slice.total_duration_secs.map(|d| d.round() as u32))
        .unwrap_or_else(|| (slice.samples.len() as f64 / TARGET_SAMPLE_RATE as f64).round() as u32)
        .max(1);

    let fingerprint = compute_chromaprint(&slice.samples, slice.sample_rate)?;

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .default_headers(headers)
        .build()?;

    let form_body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client", api_key)
        .append_pair("duration", &duration_secs.to_string())
        .append_pair("fingerprint", &fingerprint)
        .append_pair("meta", "recordings releasegroups releases tracks")
        .finish();

    for retry in 0..=1 {
        let resp = client
            .post("https://api.acoustid.org/v2/lookup")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(form_body.clone())
            .send()
            .await
            .context("acoustid lookup request failed")?;

        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS && retry == 0 {
            tokio::time::sleep(Duration::from_millis(800)).await;
            continue;
        }
        if !resp.status().is_success() {
            anyhow::bail!("acoustid API returned HTTP {}", resp.status());
        }

        let resp_bytes = resp.bytes().await.context("failed reading acoustid response")?;
        let data: Value =
            serde_json::from_slice(&resp_bytes).context("invalid JSON from acoustid")?;
        if data.get("status").and_then(|v| v.as_str()) != Some("ok") {
            let msg = data
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown error");
            anyhow::bail!("acoustid error: {msg}");
        }

        if let Some(best) = pick_best_match(&data) {
            return Ok(best);
        }
        break;
    }

    Ok(json!({
        "matched": false,
        "cacheable": false
    }))
}

fn compute_chromaprint(samples: &[i16], sample_rate: u32) -> Result<String> {
    let config = Configuration::preset_test2();
    let mut printer = Fingerprinter::new(&config);
    printer
        .start(sample_rate, 1)
        .map_err(|e| anyhow::anyhow!("chromaprint start failed: {e:?}"))?;
    printer.consume(samples);
    printer.finish();

    let raw = printer.fingerprint();
    Ok(compress_chromaprint_fingerprint(raw, 1))
}

/// Encodes raw Chromaprint 32-bit subfingerprints into the standard AcoustID
/// URL-safe base64 compressed fingerprint string (matching `chromaprint_encode_fingerprint`).
fn compress_chromaprint_fingerprint(raw: &[u32], algorithm: u8) -> String {
    const MAX_NORMAL_VALUE: u8 = 7; // 3-bit normal values: 0..=7, 7 signals exception

    let mut normal_bits: Vec<u8> = Vec::with_capacity(raw.len() * 8);
    let mut exceptional_bits: Vec<u8> = Vec::new();

    for (i, &val) in raw.iter().enumerate() {
        let mut x = if i == 0 { val } else { val ^ raw[i - 1] };
        let mut bit: u32 = 1;
        let mut last_bit: u32 = 0;
        while x != 0 {
            if (x & 1) != 0 {
                let delta = (bit - last_bit) as u8;
                if delta >= MAX_NORMAL_VALUE {
                    normal_bits.push(MAX_NORMAL_VALUE);
                    exceptional_bits.push(delta - MAX_NORMAL_VALUE);
                } else {
                    normal_bits.push(delta);
                }
                last_bit = bit;
            }
            x >>= 1;
            bit += 1;
        }
        normal_bits.push(0);
    }

    let len = raw.len() as u32;
    let mut bytes = Vec::with_capacity(4 + (normal_bits.len() * 3).div_ceil(8) + (exceptional_bits.len() * 5).div_ceil(8));
    bytes.push(algorithm);
    bytes.push(((len >> 16) & 0xff) as u8);
    bytes.push(((len >> 8) & 0xff) as u8);
    bytes.push((len & 0xff) as u8);

    pack_bits(&normal_bits, 3, &mut bytes);
    pack_bits(&exceptional_bits, 5, &mut bytes);

    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn pack_bits(values: &[u8], bit_width: u32, out: &mut Vec<u8>) {
    let mut buf: u32 = 0;
    let mut buf_bits: u32 = 0;
    for &v in values {
        buf |= (v as u32) << buf_bits;
        buf_bits += bit_width;
        while buf_bits >= 8 {
            out.push((buf & 0xff) as u8);
            buf >>= 8;
            buf_bits -= 8;
        }
    }
    if buf_bits > 0 {
        out.push((buf & 0xff) as u8);
    }
}

fn pick_best_match(data: &Value) -> Option<Value> {
    let results = data.get("results").and_then(|v| v.as_array())?;

    let mut best_score = -1.0f64;
    let mut best_candidate: Option<Value> = None;

    for res in results {
        let score = res.get("score").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if score < 0.35 {
            continue;
        }
        let Some(recordings) = res.get("recordings").and_then(|v| v.as_array()) else {
            continue;
        };

        for rec in recordings {
            let Some(title) = rec
                .get("title")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };

            let artist = rec
                .get("artists")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| a.get("name").and_then(|n| n.as_str()).map(str::trim))
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty());

            let (album, year, track_number) = pick_best_release(rec);
            let mbid = rec.get("id").and_then(|v| v.as_str());
            let permalink = mbid.map(|id| format!("https://musicbrainz.org/recording/{id}"));

            // Slightly prefer recordings that have artist + album metadata at the same AcoustID score
            let bonus = (if artist.is_some() { 0.02 } else { 0.0 })
                + (if album.is_some() { 0.02 } else { 0.0 });
            let rank = score + bonus;

            if rank > best_score {
                best_score = rank;
                best_candidate = Some(json!({
                    "matched": true,
                    "cacheable": false,
                    "title": title,
                    "artist": artist,
                    "album": album,
                    "year": year,
                    "track_number": track_number,
                    "confidence": score,
                    "permalink": permalink
                }));
            }
        }
    }

    best_candidate
}

fn pick_best_release(rec: &Value) -> (Option<String>, Option<i32>, Option<i32>) {
    let Some(rgs) = rec.get("releasegroups").and_then(|v| v.as_array()) else {
        return (None, None, None);
    };

    let mut best: Option<(i32, i32, String, Option<i32>, Option<i32>)> = None;

    for rg in rgs {
        let rg_type = rg
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let secondary_compilation = rg
            .get("secondarytypes")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| {
                arr.iter().any(|v| {
                    v.as_str().is_some_and(|s| {
                        let low = s.to_ascii_lowercase();
                        low == "compilation" || low == "live" || low == "remix"
                    })
                })
            });

        // Lower tier is better: 0 = studio album, 1 = EP/Single, 2 = compilation/other
        let tier = if rg_type == "album" && !secondary_compilation {
            0
        } else if (rg_type == "ep" || rg_type == "single") && !secondary_compilation {
            1
        } else {
            2
        };

        let rg_title = rg
            .get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let releases = rg.get("releases").and_then(|v| v.as_array());
        let mut earliest_year: Option<i32> = None;
        let mut chosen_track_num: Option<i32> = None;
        let mut chosen_title = rg_title.map(ToString::to_string);

        if let Some(rels) = releases {
            for rel in rels {
                let rel_year = rel
                    .pointer("/date/year")
                    .and_then(|v| v.as_i64())
                    .map(|y| y as i32)
                    .filter(|&y| (1900..=2100).contains(&y));

                let rel_track_num = rel
                    .get("mediums")
                    .and_then(|v| v.as_array())
                    .and_then(|meds| meds.first())
                    .and_then(|m| m.get("tracks"))
                    .and_then(|v| v.as_array())
                    .and_then(|trs| trs.first())
                    .and_then(|t| t.get("position"))
                    .and_then(|v| v.as_i64())
                    .map(|p| p as i32);

                let rel_title = rel
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                let better_year = match (earliest_year, rel_year) {
                    (None, Some(_)) => true,
                    (Some(cur), Some(cand)) => cand < cur,
                    _ => false,
                };
                if better_year {
                    earliest_year = rel_year;
                    if rel_track_num.is_some() {
                        chosen_track_num = rel_track_num;
                    }
                    if chosen_title.is_none() {
                        chosen_title = rel_title.map(ToString::to_string);
                    }
                } else if chosen_track_num.is_none() && rel_track_num.is_some() {
                    chosen_track_num = rel_track_num;
                }
            }
        }

        let Some(title) = chosen_title else {
            continue;
        };
        let year_key = earliest_year.unwrap_or(9999);
        let replace = match &best {
            None => true,
            Some((bt, by, _, _, _)) => (tier, year_key) < (*bt, *by),
        };
        if replace {
            best = Some((tier, year_key, title, earliest_year, chosen_track_num));
        }
    }

    match best {
        Some((_, _, title, year, track_num)) => (Some(title), year, track_num),
        None => (None, None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_chromaprint_fingerprint() {
        let n = TARGET_SAMPLE_RATE as usize * 15;
        let mut samples = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f64 / TARGET_SAMPLE_RATE as f64;
            let freq = 220.0 + (t * 40.0).sin() * 110.0;
            let v = (2.0 * std::f64::consts::PI * freq * t).sin() * 0.4;
            samples.push((v * 32767.0) as i16);
        }
        let fp = compute_chromaprint(&samples, TARGET_SAMPLE_RATE).unwrap();
        assert!(!fp.is_empty());
    }
}
