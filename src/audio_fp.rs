use anyhow::{Context, Result, anyhow};
use std::fs::File;
use std::path::Path;
use std::process::Command;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

#[derive(Debug, Clone)]
pub struct DecodedSlice {
    pub samples: Vec<i16>,
    pub sample_rate: u32,
    pub total_duration_secs: Option<f64>,
}

/// Decodes a mono `i16` PCM slice of at most `max_duration_secs` starting at `start_secs`,
/// resampled to `target_sample_rate`.
///
/// Uses pure-Rust `symphonia` with fast seeking; falls back to `ffmpeg` if present on `PATH`
/// for codecs not supported by `symphonia` (e.g. WMA/APE).
pub fn decode_mono_slice(
    path: &Path,
    target_sample_rate: u32,
    start_secs: f64,
    max_duration_secs: f64,
) -> Result<DecodedSlice> {
    match decode_with_symphonia(path, target_sample_rate, start_secs, max_duration_secs) {
        Ok(slice) if !slice.samples.is_empty() => Ok(slice),
        sym_err => {
            if let Ok(slice) =
                decode_with_ffmpeg(path, target_sample_rate, start_secs, max_duration_secs)
                && !slice.samples.is_empty()
            {
                return Ok(slice);
            }
            sym_err
        }
    }
}

fn decode_with_symphonia(
    path: &Path,
    target_sample_rate: u32,
    start_secs: f64,
    max_duration_secs: f64,
) -> Result<DecodedSlice> {
    let file = File::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .with_context(|| format!("unsupported audio format: {}", path.display()))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| anyhow!("no supported audio track in {}", path.display()))?;

    let track_id = track.id;
    let codec_params = track.codec_params.clone();
    let total_duration_secs = match (codec_params.n_frames, codec_params.sample_rate) {
        (Some(frames), Some(sr)) if sr > 0 => Some(frames as f64 / sr as f64),
        _ => None,
    };

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .with_context(|| format!("failed to create decoder for {}", path.display()))?;

    let mut skip_secs = start_secs.max(0.0);
    if skip_secs > 0.0 {
        let seek_time = Time::from(skip_secs);
        if format
            .seek(
                SeekMode::Coarse,
                SeekTo::Time {
                    time: seek_time,
                    track_id: Some(track_id),
                },
            )
            .is_ok()
        {
            decoder.reset();
            skip_secs = 0.0;
        }
    }

    let target_len = ((max_duration_secs.max(0.1)) * target_sample_rate as f64).ceil() as usize;
    let mut out = Vec::with_capacity(target_len.min(target_sample_rate as usize * 130));
    let mut skipped_frames: u64 = 0;
    let mut src_pos: f64 = 0.0;
    let mut prev_sample: f32 = 0.0;
    let mut has_prev = false;
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    while out.len() < target_len {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(_)) => break,
            Err(_) => break,
        };

        let spec = *decoded.spec();
        let src_rate = spec.rate;
        let channels = spec.channels.count();
        if src_rate == 0 || channels == 0 {
            continue;
        }

        let frame_count = decoded.frames();
        if frame_count == 0 {
            continue;
        }

        let buf = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if buf.capacity() < decoded.capacity() * channels {
            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let interleaved = buf.samples();

        let frames_to_skip_total = (skip_secs * src_rate as f64) as u64;
        let mut frame_start = 0usize;
        if skipped_frames < frames_to_skip_total {
            let remaining = (frames_to_skip_total - skipped_frames) as usize;
            if remaining >= frame_count {
                skipped_frames += frame_count as u64;
                continue;
            }
            skipped_frames += remaining as u64;
            frame_start = remaining;
        }

        // Fast-path: no resampling needed when sample rates match
        if src_rate == target_sample_rate {
            for f in frame_start..frame_count {
                if out.len() >= target_len {
                    break;
                }
                let mono = mix_frame_mono(interleaved, f, channels);
                out.push(f32_to_i16(mono));
            }
            continue;
        }

        // Streaming linear resampler preserving phase across packets
        let step = src_rate as f64 / target_sample_rate as f64;
        let n_mono = frame_count - frame_start;
        let mut mono_frames = Vec::with_capacity(n_mono);
        for f in frame_start..frame_count {
            mono_frames.push(mix_frame_mono(interleaved, f, channels));
        }

        if !has_prev && !mono_frames.is_empty() {
            prev_sample = mono_frames[0];
            has_prev = true;
        }

        while src_pos < n_mono as f64 && out.len() < target_len {
            let idx = src_pos.floor() as isize;
            let frac = (src_pos - idx as f64) as f32;
            let s0 = if idx < 0 {
                prev_sample
            } else {
                mono_frames[idx as usize]
            };
            let s1 = if (idx + 1) < n_mono as isize {
                mono_frames[(idx + 1).max(0) as usize]
            } else {
                *mono_frames.last().unwrap_or(&s0)
            };
            let interp = s0 + (s1 - s0) * frac;
            out.push(f32_to_i16(interp));
            src_pos += step;
        }

        if let Some(&last) = mono_frames.last() {
            prev_sample = last;
            has_prev = true;
        }
        src_pos -= n_mono as f64;
    }

    Ok(DecodedSlice {
        samples: out,
        sample_rate: target_sample_rate,
        total_duration_secs,
    })
}

#[inline]
fn mix_frame_mono(interleaved: &[f32], frame: usize, channels: usize) -> f32 {
    let base = frame * channels;
    if channels == 1 {
        interleaved[base]
    } else if channels == 2 {
        0.5 * (interleaved[base] + interleaved[base + 1])
    } else {
        let mut sum = 0.0f32;
        for c in 0..channels {
            sum += interleaved[base + c];
        }
        sum / channels as f32
    }
}

#[inline]
fn f32_to_i16(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn decode_with_ffmpeg(
    path: &Path,
    target_sample_rate: u32,
    start_secs: f64,
    max_duration_secs: f64,
) -> Result<DecodedSlice> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    if start_secs > 0.0 {
        cmd.args(["-ss", &format!("{start_secs:.3}")]);
    }
    cmd.args([
        "-t",
        &format!("{max_duration_secs:.3}"),
        "-i",
        &path.to_string_lossy(),
        "-vn",
        "-ac",
        "1",
        "-ar",
        &target_sample_rate.to_string(),
        "-f",
        "s16le",
        "pipe:1",
    ]);

    let output = cmd.output().context("failed to execute ffmpeg")?;
    if !output.status.success() {
        anyhow::bail!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    let samples: Vec<i16> = output
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();

    Ok(DecodedSlice {
        samples,
        sample_rate: target_sample_rate,
        total_duration_secs: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_test_wav(path: &Path, sample_rate: u32, duration_secs: f64) {
        let num_samples = (sample_rate as f64 * duration_secs) as u32;
        let data_size = num_samples * 2;
        let mut f = File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_size).to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
        f.write_all(&1u16.to_le_bytes()).unwrap(); // mono
        f.write_all(&sample_rate.to_le_bytes()).unwrap();
        f.write_all(&(sample_rate * 2).to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_size.to_le_bytes()).unwrap();
        for i in 0..num_samples {
            let t = i as f64 / sample_rate as f64;
            let s = (2.0 * std::f64::consts::PI * 440.0 * t).sin() * 0.5;
            let val = (s * 32767.0) as i16;
            f.write_all(&val.to_le_bytes()).unwrap();
        }
    }

    #[test]
    fn decodes_and_resamples_wav_slice() {
        let dir = tempfile::tempdir().unwrap();
        let wav_path = dir.path().join("tone.wav");
        write_test_wav(&wav_path, 44100, 3.0);

        let slice = decode_mono_slice(&wav_path, 16000, 0.5, 1.5).unwrap();
        assert_eq!(slice.sample_rate, 16000);
        // 1.5 seconds at 16 kHz = 24,000 samples
        assert!(slice.samples.len() >= 23000 && slice.samples.len() <= 24000);
        assert!(slice.samples.iter().any(|&s| s.abs() > 5000));
    }
}
