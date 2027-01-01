use anyhow::{Context, Result};
use base64::Engine;
use rand::Rng;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT};
use rustfft::{FftPlanner, num_complex::Complex};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use upnplay::audio_fp::decode_mono_slice;
use uuid::Uuid;

const PLUGIN_NAME: &str = "shazam";
const PLUGIN_VERSION: &str = "1.0.0";
const SAMPLE_RATE: u32 = 16_000;
const SLICE_SECS: f64 = 12.0;

const USER_AGENTS: &[&str] = &[
    "Dalvik/2.1.0 (Linux; U; Android 13; Pixel 7 Build/TQ3A.230805.001)",
    "Dalvik/2.1.0 (Linux; U; Android 12; SM-S901B Build/SP1A.210812.016)",
    "Dalvik/2.1.0 (Linux; U; Android 14; Pixel 8 Pro Build/UD1A.231105.004)",
    "Dalvik/2.1.0 (Linux; U; Android 11; Redmi Note 9 Pro Build/RKQ1.200826.002)",
];

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--info") {
        let info = json!({
            "name": PLUGIN_NAME,
            "display_name": "Shazam",
            "description": "Fast local audio signature fingerprinting against Shazam (no API key required).",
            "version": PLUGIN_VERSION,
            "required_config": [],
            "capabilities": ["track"],
            "provides": {
                "track": ["title", "artist", "album", "year"]
            },
            "actions": {
                "track": [
                    {
                        "id": "recognize_track",
                        "label": "Identify via Shazam",
                        "kind": "recognize_track",
                        "description": "Fingerprint a short audio excerpt locally and identify the song via Shazam."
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
                eprintln!("shazam query error: {e:#}");
                println!("{}", json!({ "matched": false, "cacheable": false }));
            }
        }
        return;
    }

    eprintln!("Usage: upnplay-plugin-shazam --json (--info | --query)");
    std::process::exit(2);
}

async fn handle_query(payload: &Value) -> Result<Value> {
    let file_path = payload
        .get("file_path")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("missing file_path in payload")?;

    let duration_secs = payload
        .get("duration_ms")
        .and_then(|v| v.as_i64())
        .filter(|&d| d > 0)
        .map(|d| d as f64 / 1000.0);

    let language = payload
        .pointer("/plugin_config/language")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("en");

    let country = payload
        .pointer("/plugin_config/country")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("US");

    let path = Path::new(file_path);

    // Choose up to two 12-second windows: primary at ~25% (clamped 15..45s), fallback at ~55%
    let mut windows: Vec<f64> = Vec::new();
    match duration_secs {
        Some(dur) if dur <= 20.0 => {
            windows.push(0.0);
        }
        Some(dur) if dur <= 45.0 => {
            windows.push((dur * 0.25).min((dur - SLICE_SECS).max(0.0)));
        }
        Some(dur) => {
            let w1 = (dur * 0.25).clamp(15.0, 45.0).min((dur - SLICE_SECS).max(0.0));
            let w2 = (dur * 0.55).min((dur - SLICE_SECS).max(0.0));
            windows.push(w1);
            if (w2 - w1).abs() >= 10.0 {
                windows.push(w2);
            }
        }
        None => {
            windows.push(20.0);
            windows.push(60.0);
        }
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;

    for (attempt_idx, start_secs) in windows.into_iter().enumerate() {
        let slice = match decode_mono_slice(path, SAMPLE_RATE, start_secs, SLICE_SECS) {
            Ok(s) if s.samples.len() >= SAMPLE_RATE as usize * 3 => s,
            Ok(_) if attempt_idx == 0 && start_secs > 0.0 => {
                // Short or misreported duration: retry from start
                match decode_mono_slice(path, SAMPLE_RATE, 0.0, SLICE_SECS) {
                    Ok(s) if s.samples.len() >= SAMPLE_RATE as usize => s,
                    _ => continue,
                }
            }
            _ => continue,
        };

        let sig = generate_shazam_signature(&slice.samples);
        let uri = encode_signature_uri(&sig);
        let sample_ms = ((slice.samples.len() as f64 / SAMPLE_RATE as f64) * 1000.0) as u64;

        if let Some(matched) = recognize_signature(&client, &uri, sample_ms, language, country).await? {
            return Ok(matched);
        }
    }

    Ok(json!({
        "matched": false,
        "cacheable": false
    }))
}

async fn recognize_signature(
    client: &reqwest::Client,
    uri: &str,
    sample_ms: u64,
    language: &str,
    country: &str,
) -> Result<Option<Value>> {
    let uuid1 = Uuid::new_v4().to_string().to_uppercase();
    let uuid2 = Uuid::new_v4().to_string();
    let url = format!(
        "https://amp.shazam.com/discovery/v5/{language}/{country}/android/-/tag/{uuid1}/{uuid2}\
         ?sync=true&webv3=true&sampling=true&connected=&shazamapiversion=v3&sharehub=true\
         &video=v3"
    );

    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let body = json!({
        "geolocation": {
            "altitude": 300,
            "latitude": 45,
            "longitude": 2
        },
        "signature": {
            "samplems": sample_ms,
            "timestamp": timestamp_ms,
            "uri": uri
        },
        "timestamp": timestamp_ms,
        "timezone": "Europe/Moscow"
    });

    let ua = {
        let mut rng = rand::thread_rng();
        USER_AGENTS[rng.gen_range(0..USER_AGENTS.len())]
    };

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(ua));
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    headers.insert(
        "Content-Language",
        HeaderValue::from_str(language).unwrap_or_else(|_| HeaderValue::from_static("en")),
    );

    let body_bytes = serde_json::to_vec(&body)?;

    for retry in 0..=1 {
        let resp = client
            .post(&url)
            .headers(headers.clone())
            .body(body_bytes.clone())
            .send()
            .await
            .context("shazam request failed")?;

        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS && retry == 0 {
            let jitter_ms = rand::thread_rng().gen_range(900..1800);
            tokio::time::sleep(Duration::from_millis(jitter_ms)).await;
            continue;
        }

        if !resp.status().is_success() {
            anyhow::bail!("shazam API returned HTTP {}", resp.status());
        }

        let resp_bytes = resp.bytes().await.context("failed reading shazam response")?;
        let data: Value =
            serde_json::from_slice(&resp_bytes).context("invalid JSON from shazam")?;
        return Ok(parse_shazam_response(&data));
    }

    Ok(None)
}

fn parse_shazam_response(data: &Value) -> Option<Value> {
    let track = data.get("track")?;
    let title = track
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let artist = track
        .get("subtitle")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let mut album: Option<String> = None;
    let mut year: Option<i32> = None;

    if let Some(sections) = track.get("sections").and_then(|v| v.as_array()) {
        for sec in sections {
            if let Some(meta) = sec.get("metadata").and_then(|v| v.as_array()) {
                for item in meta {
                    let key = item
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    let val = item
                        .get("text")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let Some(v) = val {
                        if key == "album" && album.is_none() {
                            album = Some(v.to_string());
                        } else if (key == "released" || key == "year") && year.is_none() {
                            year = parse_year(v);
                        }
                    }
                }
            }
        }
    }

    let permalink = track
        .get("url")
        .and_then(|v| v.as_str())
        .or_else(|| track.pointer("/share/href").and_then(|v| v.as_str()))
        .map(ToString::to_string);

    Some(json!({
        "matched": true,
        "cacheable": false,
        "title": title,
        "artist": artist,
        "album": album,
        "year": year,
        "permalink": permalink
    }))
}

fn parse_year(s: &str) -> Option<i32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() == 4 {
        digits.parse::<i32>().ok().filter(|&y| (1900..=2100).contains(&y))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Pure-Rust Shazam Landmark Signature Generator (16 kHz mono PCM -> sig blob)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct FrequencyPeak {
    fft_pass_number: u32,
    peak_magnitude: u16,
    corrected_peak_frequency_bin: u16,
}

#[derive(Debug, Clone)]
struct DecodedSignature {
    sample_rate_hz: u32,
    number_samples: u32,
    frequency_band_to_sound_peaks: BTreeMap<u32, Vec<FrequencyPeak>>,
}

struct RingBuffer<T> {
    buf: Vec<T>,
    pos: usize,
    num_written: usize,
}

impl<T: Clone> RingBuffer<T> {
    fn new(size: usize, default_val: T) -> Self {
        Self {
            buf: vec![default_val; size],
            pos: 0,
            num_written: 0,
        }
    }

    fn push(&mut self, val: T) {
        let idx = self.pos;
        self.buf[idx] = val;
        self.pos = (self.pos + 1) % self.buf.len();
        self.num_written += 1;
    }

    fn get_offset(&self, signed_offset: isize) -> &T {
        let len = self.buf.len() as isize;
        let idx = ((self.pos as isize + signed_offset).rem_euclid(len)) as usize;
        &self.buf[idx]
    }

    fn get_offset_mut(&mut self, signed_offset: isize) -> &mut T {
        let len = self.buf.len() as isize;
        let idx = ((self.pos as isize + signed_offset).rem_euclid(len)) as usize;
        &mut self.buf[idx]
    }
}

fn generate_shazam_signature(samples: &[i16]) -> DecodedSignature {
    let mut hanning = [0.0f32; 2048];
    for (i, h) in hanning.iter_mut().enumerate() {
        *h = (0.5 * (1.0 - (2.0 * PI * (i + 1) as f64 / 2049.0).cos())) as f32;
    }

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(2048);

    let mut ring_input = RingBuffer::new(2048, 0i16);
    let mut fft_outputs = RingBuffer::new(256, vec![0.0f32; 1025]);
    let mut spread_ffts = RingBuffer::new(256, vec![0.0f32; 1025]);
    let mut peaks: BTreeMap<u32, Vec<FrequencyPeak>> = BTreeMap::new();

    let mut fft_buf = vec![Complex::new(0.0f32, 0.0f32); 2048];

    for chunk in samples.chunks_exact(128) {
        for &s in chunk {
            ring_input.push(s);
        }

        // 1. Windowed 2048-point FFT
        for i in 0..2048 {
            let s = *ring_input.get_offset(i as isize) as f32;
            fft_buf[i] = Complex::new(s * hanning[i], 0.0);
        }
        fft.process(&mut fft_buf);

        let mut mag = vec![0.0f32; 1025];
        for i in 0..1025 {
            let re = fft_buf[i].re;
            let im = fft_buf[i].im;
            let v = (re * re + im * im) / (1u32 << 17) as f32;
            mag[i] = v.max(1e-10);
        }
        fft_outputs.push(mag);

        // 2. Peak spreading (frequency then time)
        let mut spread = fft_outputs.get_offset(-1).clone();
        for pos in 0..1023 {
            spread[pos] = spread[pos].max(spread[pos + 1]).max(spread[pos + 2]);
        }
        spread_ffts.push(spread.clone());

        for offset in [-2isize, -4, -7] {
            let prev = spread_ffts.get_offset_mut(offset);
            for pos in 0..1025 {
                if spread[pos] > prev[pos] {
                    prev[pos] = spread[pos];
                }
            }
        }

        // 3. Peak recognition (requires >= 46 FFT passes)
        if fft_outputs.num_written >= 46 {
            let fft_minus_46 = fft_outputs.get_offset(-46);
            let fft_minus_49 = spread_ffts.get_offset(-49);

            for bin in 10..1015 {
                let val = fft_minus_46[bin];
                if val < (1.0 / 64.0) || val < fft_minus_49[bin - 1] {
                    continue;
                }

                let mut max_nb_49 = 0.0f32;
                for nb in [-10isize, -7, -4, -3, 1, 2, 5, 8] {
                    let idx = (bin as isize + nb) as usize;
                    if fft_minus_49[idx] > max_nb_49 {
                        max_nb_49 = fft_minus_49[idx];
                    }
                }
                if val <= max_nb_49 {
                    continue;
                }

                let mut max_other = max_nb_49;
                for other_off in [
                    -53isize, -45, 165, 172, 179, 186, 193, 200, 214, 221, 228, 235, 242, 249,
                ] {
                    let other_fft = spread_ffts.get_offset(other_off);
                    let cand = other_fft[bin - 1];
                    if cand > max_other {
                        max_other = cand;
                    }
                }
                if val <= max_other {
                    continue;
                }

                let fft_number = (fft_outputs.num_written - 46) as u32;
                let peak_mag = val.ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
                let peak_mag_before = fft_minus_46[bin - 1].ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
                let peak_mag_after = fft_minus_46[bin + 1].ln().max(1.0 / 64.0) * 1477.3 + 6144.0;

                let variation_1 = peak_mag * 2.0 - peak_mag_before - peak_mag_after;
                if variation_1 <= 0.0 {
                    continue;
                }
                let variation_2 = (peak_mag_after - peak_mag_before) * 32.0 / variation_1;
                let corrected_bin = (bin as i32 * 64 + variation_2 as i32).clamp(0, u16::MAX as i32) as u16;
                let freq_hz = corrected_bin as f64 * (SAMPLE_RATE as f64 / 2.0 / 1024.0 / 64.0);

                let band = if (250.0..520.0).contains(&freq_hz) {
                    0u32
                } else if (520.0..1450.0).contains(&freq_hz) {
                    1u32
                } else if (1450.0..3500.0).contains(&freq_hz) {
                    2u32
                } else if (3500.0..=5500.0).contains(&freq_hz) {
                    3u32
                } else {
                    continue;
                };

                peaks.entry(band).or_default().push(FrequencyPeak {
                    fft_pass_number: fft_number,
                    peak_magnitude: peak_mag.clamp(0.0, u16::MAX as f32) as u16,
                    corrected_peak_frequency_bin: corrected_bin,
                });
            }
        }
    }

    DecodedSignature {
        sample_rate_hz: SAMPLE_RATE,
        number_samples: samples.len() as u32,
        frequency_band_to_sound_peaks: peaks,
    }
}

fn encode_signature_bytes(sig: &DecodedSignature) -> Vec<u8> {
    let mut inner = Vec::new();
    for (&band, band_peaks) in &sig.frequency_band_to_sound_peaks {
        if band_peaks.is_empty() {
            continue;
        }
        let mut band_buf = Vec::new();
        let mut fft_pass_number: u32 = 0;

        for p in band_peaks {
            let mut delta = p.fft_pass_number.saturating_sub(fft_pass_number);
            if delta >= 255 {
                band_buf.push(0xff);
                band_buf.extend_from_slice(&p.fft_pass_number.to_le_bytes());
                delta = 0;
            }
            band_buf.push(delta as u8);
            band_buf.extend_from_slice(&p.peak_magnitude.to_le_bytes());
            band_buf.extend_from_slice(&p.corrected_peak_frequency_bin.to_le_bytes());
            fft_pass_number = p.fft_pass_number;
        }

        let unpadded_len = band_buf.len() as u32;
        let padding = (4 - (band_buf.len() % 4)) % 4;
        band_buf.resize(band_buf.len() + padding, 0);

        inner.extend_from_slice(&(0x6003_0040u32 + band).to_le_bytes());
        inner.extend_from_slice(&unpadded_len.to_le_bytes());
        inner.extend_from_slice(&band_buf);
    }

    let size_minus_header = (8 + inner.len()) as u32;
    let mut body = Vec::with_capacity(8 + inner.len());
    body.extend_from_slice(&0x4000_0000u32.to_le_bytes());
    body.extend_from_slice(&size_minus_header.to_le_bytes());
    body.extend_from_slice(&inner);

    let shifted_sample_rate_id: u32 = match sig.sample_rate_hz {
        8_000 => 1u32 << 27,
        11_025 => 2u32 << 27,
        16_000 => 3u32 << 27,
        32_000 => 4u32 << 27,
        44_100 => 5u32 << 27,
        _ => 3u32 << 27,
    };
    let num_samples_plus = sig.number_samples + (sig.sample_rate_hz as f64 * 0.24) as u32;
    let fixed_value: u32 = (15u32 << 19) + 0x40000;

    let mut out = Vec::with_capacity(48 + body.len());
    out.extend_from_slice(&0xcafe_2580u32.to_le_bytes()); // magic1
    out.extend_from_slice(&0u32.to_le_bytes()); // crc32 placeholder
    out.extend_from_slice(&(body.len() as u32).to_le_bytes()); // size_minus_header
    out.extend_from_slice(&0x9411_9c00u32.to_le_bytes()); // magic2
    out.extend_from_slice(&[0u8; 12]); // void1
    out.extend_from_slice(&shifted_sample_rate_id.to_le_bytes());
    out.extend_from_slice(&[0u8; 8]); // void2
    out.extend_from_slice(&num_samples_plus.to_le_bytes());
    out.extend_from_slice(&fixed_value.to_le_bytes());
    out.extend_from_slice(&body);

    let crc = crc32fast::hash(&out[8..]);
    out[4..8].copy_from_slice(&crc.to_le_bytes());
    out
}

fn encode_signature_uri(sig: &DecodedSignature) -> String {
    let bytes = encode_signature_bytes(sig);
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:audio/vnd.shazam.sig;base64,{b64}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_shazam_signature_header_and_crc() {
        // Generate 4 seconds of multi-tone 16 kHz audio
        let n = SAMPLE_RATE as usize * 4;
        let mut samples = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f64 / SAMPLE_RATE as f64;
            let v = (2.0 * PI * 440.0 * t).sin() * 0.3
                + (2.0 * PI * 880.0 * t).sin() * 0.25
                + (2.0 * PI * 2100.0 * t).sin() * 0.2;
            samples.push((v * 32767.0) as i16);
        }

        let sig = generate_shazam_signature(&samples);
        assert_eq!(sig.sample_rate_hz, SAMPLE_RATE);
        let bytes = encode_signature_bytes(&sig);
        assert!(bytes.len() >= 56);
        assert_eq!(&bytes[0..4], &0xcafe_2580u32.to_le_bytes());
        let stored_crc = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        assert_eq!(stored_crc, crc32fast::hash(&bytes[8..]));
        let size_hdr = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let first_chunk_size = u32::from_le_bytes(bytes[52..56].try_into().unwrap()) as usize;
        assert_eq!(size_hdr, bytes.len() - 48);
        assert_eq!(first_chunk_size, bytes.len() - 48);
        let uri = encode_signature_uri(&sig);
        assert!(uri.starts_with("data:audio/vnd.shazam.sig;base64,"));
    }
}
