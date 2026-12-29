use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia_opus::OpusDecoder;

/// Number of normalized amplitude buckets stored per track for the waveform scrubber.
pub const WAVEFORM_BUCKET_COUNT: usize = 140;

/// Maximum decoded audio length analyzed for waveform generation (30 minutes safety cap).
const MAX_ANALYZED_SECONDS: u64 = 1800;

/// Stable 64-bit FNV-1a hash for compact disk cache filenames.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn waveform_cache_path(cache_dir: &Path, track_id: &str) -> PathBuf {
    cache_dir.join(format!("{:016x}.wf", fnv1a_64(track_id.as_bytes())))
}

/// Loads cached waveform peaks from disk if available.
pub fn load_cached_waveform(cache_dir: &Path, track_id: &str) -> Option<Vec<f32>> {
    let path = waveform_cache_path(cache_dir, track_id);
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() != WAVEFORM_BUCKET_COUNT {
        return None;
    }
    Some(
        bytes
            .into_iter()
            .map(|b| (f32::from(b) / 255.0).clamp(0.05, 1.0))
            .collect(),
    )
}

/// Persists quantized waveform peaks atomically (`140` bytes per track).
pub fn save_cached_waveform(cache_dir: &Path, track_id: &str, peaks: &[f32]) {
    if peaks.len() != WAVEFORM_BUCKET_COUNT {
        return;
    }
    let _ = std::fs::create_dir_all(cache_dir);
    let path = waveform_cache_path(cache_dir, track_id);
    let tmp = path.with_extension("wf.tmp");
    let bytes: Vec<u8> = peaks
        .iter()
        .map(|&v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Loads a cached waveform for `track_id` or decodes `audio_path` in the background using
/// Symphonia + Opus into `WAVEFORM_BUCKET_COUNT` normalized peaks (`0.06..=1.0`), saving to disk.
pub fn load_or_extract_waveform(
    track_id: &str,
    audio_path: &Path,
    cache_dir: Option<&Path>,
    cancel_gen: Option<(&AtomicU64, u64)>,
) -> Option<Vec<f32>> {
    if let Some(dir) = cache_dir
        && let Some(cached) = load_cached_waveform(dir, track_id)
    {
        return Some(cached);
    }
    let peaks = extract_waveform_from_file(audio_path, cancel_gen)?;
    if let Some(dir) = cache_dir {
        save_cached_waveform(dir, track_id, &peaks);
    }
    Some(peaks)
}

/// Decodes `path` via Symphonia + Opus and reduces it to `WAVEFORM_BUCKET_COUNT` normalized peaks.
pub fn extract_waveform_from_file(
    path: &Path,
    cancel_gen: Option<(&AtomicU64, u64)>,
) -> Option<Vec<f32>> {
    let file = std::fs::File::open(path).ok()?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .ok()?;

    let track = format.default_track(TrackType::Audio)?;
    let track_id = track.id;
    let params = track.codec_params.as_ref()?.audio()?.clone();
    let sample_rate = params.sample_rate.unwrap_or(48_000).max(8_000);
    let max_frames = u64::from(sample_rate).saturating_mul(MAX_ANALYZED_SECONDS);

    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);

    let mut decoder = codecs
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .ok()?;

    // Collect fine-grained chunk amplitudes (~2048 frames per chunk) so tracks without
    // known header duration (e.g., VBR/WebM streams) still distribute evenly across 140 buckets.
    let chunk_frames = 2048usize;
    let mut chunk_peaks: Vec<f32> = Vec::with_capacity(4096);
    let mut acc_sq = 0.0_f64;
    let mut acc_peak = 0.0_f32;
    let mut acc_frames = 0usize;
    let mut total_frames = 0u64;
    let mut scratch = Vec::with_capacity(8192);
    let mut packet_count = 0u32;

    loop {
        if packet_count.is_multiple_of(32)
            && let Some((atom, expected)) = cancel_gen
            && atom.load(Ordering::Acquire) != expected
        {
            return None;
        }
        packet_count = packet_count.wrapping_add(1);

        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymphoniaError::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        if packet.track_id != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(buf) => buf,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };

        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }

        let channels = decoded.spec().channels().count().max(1);
        scratch.clear();
        decoded.copy_to_vec_interleaved::<f32>(&mut scratch);

        for frame_samples in scratch.chunks_exact(channels) {
            let mut mono = 0.0_f32;
            for &s in frame_samples {
                mono += s.abs();
            }
            mono /= channels as f32;
            acc_sq += f64::from(mono * mono);
            if mono > acc_peak {
                acc_peak = mono;
            }
            acc_frames += 1;
            if acc_frames >= chunk_frames {
                let rms = (acc_sq / acc_frames as f64).sqrt() as f32;
                // Blend RMS (musical energy) and peak (transients) for natural waveform shape.
                chunk_peaks.push(rms * 0.65 + acc_peak * 0.35);
                acc_sq = 0.0;
                acc_peak = 0.0;
                acc_frames = 0;
            }
        }

        total_frames = total_frames.saturating_add(frames as u64);
        if total_frames >= max_frames {
            break;
        }
    }

    if acc_frames > 0 {
        let rms = (acc_sq / acc_frames as f64).sqrt() as f32;
        chunk_peaks.push(rms * 0.65 + acc_peak * 0.35);
    }

    if chunk_peaks.is_empty() {
        return None;
    }

    Some(resample_and_normalize(&chunk_peaks, WAVEFORM_BUCKET_COUNT))
}

fn resample_and_normalize(chunks: &[f32], bucket_count: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; bucket_count];
    let n = chunks.len();
    for (i, slot) in out.iter_mut().enumerate() {
        let start = (i * n) / bucket_count;
        let end = (((i + 1) * n) / bucket_count).max(start + 1).min(n);
        let mut sum = 0.0_f32;
        let mut peak = 0.0_f32;
        for &v in &chunks[start..end] {
            sum += v;
            if v > peak {
                peak = v;
            }
        }
        let avg = sum / (end - start).max(1) as f32;
        *slot = avg * 0.55 + peak * 0.45;
    }

    // Normalize by 97th percentile so a single stray click doesn't flatten the entire song.
    let mut sorted = out.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p97 = sorted[((sorted.len() as f32 * 0.97) as usize).min(sorted.len() - 1)];
    let ref_max = p97.max(0.001);

    for v in &mut out {
        let norm = (*v / ref_max).clamp(0.0, 1.0);
        // Gentle perceptual curve so quiet passages remain gracefully visible.
        *v = (0.08 + norm.powf(0.78) * 0.92).clamp(0.08, 1.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_caches_waveform_from_wav_file() {
        let dir = std::env::temp_dir().join(format!("sona_wf_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let wav_path = dir.join("tone.wav");

        // Write a tiny valid 44.1kHz mono 16-bit PCM WAV with rising amplitude envelope.
        let sr = 44_100u32;
        let num_samples = sr as usize; // 1.0s
        let data_bytes = (num_samples * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&sr.to_le_bytes());
        wav.extend_from_slice(&(sr * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..num_samples {
            let env = (i as f32 / num_samples as f32).clamp(0.05, 1.0);
            let s = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin() * env;
            let q = (s * 30_000.0) as i16;
            wav.extend_from_slice(&q.to_le_bytes());
        }
        std::fs::write(&wav_path, &wav).expect("write test wav");

        let peaks = load_or_extract_waveform("test_track_1", &wav_path, Some(&dir), None)
            .expect("waveform extraction should succeed");
        assert_eq!(peaks.len(), WAVEFORM_BUCKET_COUNT);
        // Rising envelope: end buckets should be significantly taller than start buckets.
        let head_avg: f32 = peaks[..10].iter().sum::<f32>() / 10.0;
        let tail_avg: f32 = peaks[WAVEFORM_BUCKET_COUNT - 10..].iter().sum::<f32>() / 10.0;
        assert!(
            tail_avg > head_avg + 0.35,
            "tail={tail_avg} head={head_avg}"
        );

        // Second call loads straight from disk cache even if WAV is removed.
        let _ = std::fs::remove_file(&wav_path);
        let cached = load_or_extract_waveform("test_track_1", &wav_path, Some(&dir), None)
            .expect("disk cache hit");
        assert_eq!(cached.len(), WAVEFORM_BUCKET_COUNT);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
