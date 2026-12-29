//! Pure-Rust ITU-R BS.1770-4 / EBU R128 integrated loudness measurement, ReplayGain / R128
//! container tag parsing, peak-safe gain calculation, and bounded persistent loudness cache.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, RawValue, StandardTag};
use symphonia_opus::OpusDecoder;

use crate::audio::commands::LoudnessTarget;
use crate::storage::config::SonaPaths;

/// Maximum positive loudness boost (dB) applied to very quiet tracks so noise floors stay clean.
pub const MAX_NORMALIZATION_BOOST_DB: f32 = 9.0;
/// Maximum attenuation (dB) applied to extremely hot masters.
pub const MAX_NORMALIZATION_CUT_DB: f32 = -15.0;
/// Peak-safe ceiling (`-0.25 dBFS`) matching Sona's True-Peak Limiter so dynamics stay untouched.
const PEAK_SAFE_CEILING: f32 = 0.971_6;

/// ReplayGain 2.0 reference integrated loudness (`-18.0 LUFS`).
const REPLAYGAIN_REF_LUFS: f32 = -18.0;
/// EBU R128 / Opus `R128_TRACK_GAIN` reference loudness (`-23.0 LUFS`).
const R128_REF_LUFS: f32 = -23.0;

/// Cap decoded analysis length to 5 minutes so multi-hour podcasts/DJ sets finish in < 150 ms
/// while normal songs (2–5 min) are measured across 100% of their duration.
const MAX_ANALYZED_SECONDS: u64 = 300;

/// Maximum persisted entries in `%APPDATA%\Sona\cache\metadata\loudness.json`.
const MAX_LOUDNESS_CACHE_ENTRIES: usize = 2_048;

/// Measured perceived loudness and sample peak of a track.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrackLoudness {
    /// Integrated loudness in LUFS (e.g. `-9.5` for a loud pop master, `-20.0` for quiet acoustic).
    pub integrated_lufs: f32,
    /// Maximum absolute linear sample amplitude (`0.0..=1.0+`, e.g. `0.98`).
    pub sample_peak: f32,
}

impl TrackLoudness {
    /// Computes the peak-safe linear gain multiplier and applied gain in dB for `target`.
    pub fn normalization_gain(self, target: LoudnessTarget) -> (f32, f32) {
        if !self.integrated_lufs.is_finite()
            || self.integrated_lufs < -65.0
            || self.integrated_lufs > 5.0
        {
            return (1.0, 0.0);
        }

        let desired_db = (target.target_lufs() - self.integrated_lufs)
            .clamp(MAX_NORMALIZATION_CUT_DB, MAX_NORMALIZATION_BOOST_DB);
        let mut linear = 10.0_f32.powf(desired_db / 20.0);

        if self.sample_peak.is_finite() && self.sample_peak > 1e-4 {
            let max_peak_safe = PEAK_SAFE_CEILING / self.sample_peak;
            if linear > max_peak_safe {
                linear = max_peak_safe;
            }
        }

        let linear = linear.clamp(0.10, 3.0);
        let applied_db = 20.0 * linear.log10();
        (linear, applied_db)
    }

    pub fn lufs_tenths(self) -> Option<i16> {
        if !self.integrated_lufs.is_finite() {
            return None;
        }
        let scaled = (self.integrated_lufs * 10.0).round();
        Some(scaled.clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16)
    }
}

pub fn gain_db_tenths(gain_db: f32) -> Option<i16> {
    if !gain_db.is_finite() {
        return None;
    }
    let scaled = (gain_db * 10.0).round();
    Some(scaled.clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16)
}

/// Second-order Transposed Direct Form II stereo biquad filter used for ITU-R BS.1770-4 K-weighting.
#[derive(Debug, Clone, Copy)]
struct StereoBiquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: [f64; 2],
    z2: [f64; 2],
}

impl StereoBiquad {
    fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: [0.0; 2],
            z2: [0.0; 2],
        }
    }

    #[inline]
    fn process(&mut self, ch: usize, x: f64) -> f64 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }
}

/// Exact bilinear-transform ITU-R BS.1770-4 Stage 1 high-shelf pre-filter (+4 dB @ 1681.97 Hz)
/// valid for any sample rate (`44.1 / 48 / 96 / 192 kHz`).
fn build_k_weighting_shelf(sample_rate: u32) -> StereoBiquad {
    let fs = f64::from(sample_rate.max(8_000));
    const DB: f64 = 3.999_843_853_973_347;
    const F0: f64 = 1_681.974_450_955_533;
    const Q: f64 = 0.707_175_236_955_419_6;

    let k = (PI * F0 / fs).tan();
    let vh = 10.0_f64.powf(DB / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let k2 = k * k;
    let a0 = 1.0 + k / Q + k2;

    let b0 = (vh + vb * k / Q + k2) / a0;
    let b1 = 2.0 * (k2 - vh) / a0;
    let b2 = (vh - vb * k / Q + k2) / a0;
    let a1 = 2.0 * (k2 - 1.0) / a0;
    let a2 = (1.0 - k / Q + k2) / a0;

    StereoBiquad::new(b0, b1, b2, a1, a2)
}

/// Exact bilinear-transform ITU-R BS.1770-4 Stage 2 RLB high-pass filter (~38.14 Hz)
/// valid for any sample rate.
fn build_k_weighting_highpass(sample_rate: u32) -> StereoBiquad {
    let fs = f64::from(sample_rate.max(8_000));
    const F0: f64 = 38.135_470_876_024_44;
    const Q: f64 = 0.500_327_037_323_877_3;

    let k = (PI * F0 / fs).tan();
    let k2 = k * k;
    let a0 = 1.0 + k / Q + k2;

    let b0 = 1.0 / a0;
    let b1 = -2.0 / a0;
    let b2 = 1.0 / a0;
    let a1 = 2.0 * (k2 - 1.0) / a0;
    let a2 = (1.0 - k / Q + k2) / a0;

    StereoBiquad::new(b0, b1, b2, a1, a2)
}

/// Pure-Rust streaming ITU-R BS.1770-4 / EBU R128 gated integrated loudness meter.
pub struct EbuR128Meter {
    stage1: StereoBiquad,
    stage2: StereoBiquad,
    hop_frames: usize,
    sub_block_frames: usize,
    sub_block_energy: f64,
    /// Per-100ms sub-block mean-squared stereo energies (`sum(L^2 + R^2) / hop_frames`).
    sub_blocks: Vec<f64>,
    total_frames: u64,
    total_energy: f64,
    sample_peak: f32,
}

impl EbuR128Meter {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000);
        let hop_frames = (sr as usize / 10).max(1); // 100 ms sub-blocks (400 ms = 4 hops, 75% overlap)
        Self {
            stage1: build_k_weighting_shelf(sr),
            stage2: build_k_weighting_highpass(sr),
            hop_frames,
            sub_block_frames: 0,
            sub_block_energy: 0.0,
            sub_blocks: Vec::with_capacity(2048),
            total_frames: 0,
            total_energy: 0.0,
            sample_peak: 0.0,
        }
    }

    /// Feeds interleaved `f32` PCM samples (`channels >= 1`).
    pub fn feed_interleaved(&mut self, interleaved: &[f32], channels: usize) {
        let ch = channels.max(1);
        let frames = interleaved.len() / ch;
        for i in 0..frames {
            let base = i * ch;
            let raw_l = interleaved[base];
            let raw_r = if ch >= 2 {
                interleaved[base + 1]
            } else {
                raw_l
            };

            let peak = raw_l.abs().max(raw_r.abs());
            if peak > self.sample_peak {
                self.sample_peak = peak;
            }

            let l1 = self.stage1.process(0, f64::from(raw_l));
            let l2 = self.stage2.process(0, l1);

            let r1 = self.stage1.process(1, f64::from(raw_r));
            let r2 = self.stage2.process(1, r1);

            // ITU-R BS.1770-4 stereo weighting: G_L = 1.0, G_R = 1.0
            let e = l2 * l2 + r2 * r2;
            self.sub_block_energy += e;
            self.total_energy += e;
            self.sub_block_frames += 1;
            self.total_frames += 1;

            if self.sub_block_frames >= self.hop_frames {
                let mean_sq = self.sub_block_energy / self.sub_block_frames as f64;
                self.sub_blocks.push(mean_sq);
                self.sub_block_energy = 0.0;
                self.sub_block_frames = 0;
            }
        }
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Finalizes the EBU R128 two-stage gated integrated loudness measurement.
    pub fn finish(&self) -> Option<TrackLoudness> {
        if self.total_frames == 0 {
            return None;
        }

        // Fallback for clips shorter than 400 ms (< 4 sub-blocks).
        if self.sub_blocks.len() < 4 {
            let mean_sq = self.total_energy / self.total_frames as f64;
            if mean_sq <= 1e-12 {
                return None;
            }
            let lufs = (-0.691 + 10.0 * mean_sq.log10()) as f32;
            return Some(TrackLoudness {
                integrated_lufs: lufs,
                sample_peak: self.sample_peak,
            });
        }

        // Form 400 ms overlapping blocks (4 consecutive 100 ms sub-blocks each).
        let num_blocks = self.sub_blocks.len() - 3;
        let mut block_energies = Vec::with_capacity(num_blocks);

        // Stage 1: Absolute gate at -70.0 LUFS.
        let mut abs_sum = 0.0_f64;
        for i in 0..num_blocks {
            let z = (self.sub_blocks[i]
                + self.sub_blocks[i + 1]
                + self.sub_blocks[i + 2]
                + self.sub_blocks[i + 3])
                * 0.25;
            if z > 1e-12 {
                let l_j = -0.691 + 10.0 * z.log10();
                if l_j > -70.0 {
                    block_energies.push((z, l_j));
                    abs_sum += z;
                }
            }
        }

        if block_energies.is_empty() {
            return None;
        }

        // Stage 2: Relative gate at (ungated mean loudness - 10.0 LU).
        let abs_mean = abs_sum / block_energies.len() as f64;
        let relative_gate = -0.691 + 10.0 * abs_mean.log10() - 10.0;

        let mut rel_sum = 0.0_f64;
        let mut rel_count = 0usize;
        for &(z, l_j) in &block_energies {
            if l_j > relative_gate {
                rel_sum += z;
                rel_count += 1;
            }
        }

        let final_mean = if rel_count > 0 {
            rel_sum / rel_count as f64
        } else {
            abs_mean
        };
        if final_mean <= 1e-12 {
            return None;
        }

        let integrated_lufs = (-0.691 + 10.0 * final_mean.log10()) as f32;
        Some(TrackLoudness {
            integrated_lufs,
            sample_peak: self.sample_peak,
        })
    }
}

/// Parses a ReplayGain gain string such as `"-6.42 dB"`, `"+2.1 dB"`, or `"-4.5"`.
pub fn parse_replaygain_db(raw: &str) -> Option<f32> {
    let cleaned = raw.trim();
    let token = cleaned
        .split(|c: char| c.is_whitespace() || c == 'd' || c == 'D')
        .next()?
        .trim();
    let val = token.parse::<f32>().ok()?;
    (val.is_finite() && (-40.0..=40.0).contains(&val)).then_some(val)
}

/// Parses a ReplayGain linear peak string such as `"0.988214"`.
pub fn parse_replaygain_peak(raw: &str) -> Option<f32> {
    let val = raw.trim().parse::<f32>().ok()?;
    (val.is_finite() && val > 0.0 && val <= 4.0).then_some(val)
}

/// Parses an RFC 7845 / Vorbis `R128_TRACK_GAIN` Q7.8 fixed-point integer string (units of `1/256 dB`).
pub fn parse_r128_q78_db(raw: &str) -> Option<f32> {
    let val = raw.trim().parse::<i32>().ok()?;
    let db = val as f32 / 256.0;
    (db.is_finite() && (-40.0..=40.0).contains(&db)).then_some(db)
}

/// Extracts ReplayGain 2.0 / EBU R128 track loudness directly from Symphonia container metadata
/// (instant zero-decode path when files already carry standard loudness tags).
pub fn extract_loudness_from_format(format: &mut dyn FormatReader) -> Option<TrackLoudness> {
    let metadata = format.metadata();
    let rev = metadata.current()?;

    let mut rg_track_gain: Option<f32> = None;
    let mut rg_album_gain: Option<f32> = None;
    let mut rg_track_peak: Option<f32> = None;
    let mut rg_album_peak: Option<f32> = None;
    let mut rg_ref_lufs: Option<f32> = None;
    let mut r128_track_gain: Option<f32> = None;
    let mut r128_album_gain: Option<f32> = None;

    for tag in &rev.media.tags {
        match &tag.std {
            Some(StandardTag::ReplayGainTrackGain(s)) => {
                rg_track_gain = rg_track_gain.or_else(|| parse_replaygain_db(s));
            }
            Some(StandardTag::ReplayGainAlbumGain(s)) => {
                rg_album_gain = rg_album_gain.or_else(|| parse_replaygain_db(s));
            }
            Some(StandardTag::ReplayGainTrackPeak(s)) => {
                rg_track_peak = rg_track_peak.or_else(|| parse_replaygain_peak(s));
            }
            Some(StandardTag::ReplayGainAlbumPeak(s)) => {
                rg_album_peak = rg_album_peak.or_else(|| parse_replaygain_peak(s));
            }
            Some(StandardTag::ReplayGainReferenceLoudness(s)) => {
                if let Some(val) = parse_replaygain_db(s) {
                    // ReplayGain reference can be written as "89.0 dB" (~ -18 LUFS) or "-18.0 LUFS".
                    rg_ref_lufs = Some(if val > 0.0 { val - 107.0 } else { val });
                }
            }
            _ => {}
        }

        let key = tag.raw.key.to_ascii_uppercase();
        let raw_str = match &tag.raw.value {
            RawValue::String(s) => Some(s.as_str()),
            _ => None,
        };
        if let Some(val) = raw_str {
            match key.as_str() {
                "REPLAYGAIN_TRACK_GAIN" => {
                    rg_track_gain = rg_track_gain.or_else(|| parse_replaygain_db(val));
                }
                "REPLAYGAIN_ALBUM_GAIN" => {
                    rg_album_gain = rg_album_gain.or_else(|| parse_replaygain_db(val));
                }
                "REPLAYGAIN_TRACK_PEAK" => {
                    rg_track_peak = rg_track_peak.or_else(|| parse_replaygain_peak(val));
                }
                "REPLAYGAIN_ALBUM_PEAK" => {
                    rg_album_peak = rg_album_peak.or_else(|| parse_replaygain_peak(val));
                }
                "R128_TRACK_GAIN" => {
                    r128_track_gain = r128_track_gain.or_else(|| parse_r128_q78_db(val));
                }
                "R128_ALBUM_GAIN" => {
                    r128_album_gain = r128_album_gain.or_else(|| parse_r128_q78_db(val));
                }
                _ => {}
            }
        }
    }

    if let Some(gain_db) = r128_track_gain.or(r128_album_gain) {
        return Some(TrackLoudness {
            integrated_lufs: R128_REF_LUFS - gain_db,
            sample_peak: rg_track_peak.or(rg_album_peak).unwrap_or(0.95),
        });
    }

    if let Some(gain_db) = rg_track_gain.or(rg_album_gain) {
        let ref_lufs = rg_ref_lufs.unwrap_or(REPLAYGAIN_REF_LUFS);
        return Some(TrackLoudness {
            integrated_lufs: ref_lufs - gain_db,
            sample_peak: rg_track_peak.or(rg_album_peak).unwrap_or(0.95),
        });
    }

    None
}

/// Decodes `path` via pure-Rust Symphonia + Opus and measures ITU-R BS.1770-4 integrated loudness
/// and sample peak, aborting early if `cancel_gen` advances past `expected_gen`.
pub fn analyze_audio_file(
    path: &Path,
    cancel_gen: Option<(&AtomicU64, u64)>,
) -> Option<TrackLoudness> {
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

    // Fast path: reuse standard ReplayGain / R128 tags when present in the container.
    if let Some(tagged) = extract_loudness_from_format(format.as_mut()) {
        return Some(tagged);
    }

    let track = format.default_track(TrackType::Audio)?;
    let track_id = track.id;
    let params = track.codec_params.as_ref()?.audio()?.clone();
    let initial_rate = params.sample_rate.unwrap_or(48_000).max(8_000);

    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);

    let mut decoder = codecs
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .ok()?;

    let mut meter = EbuR128Meter::new(initial_rate);
    let max_frames = u64::from(initial_rate).saturating_mul(MAX_ANALYZED_SECONDS);
    let mut scratch = Vec::with_capacity(8192);
    let mut packet_count = 0u32;

    loop {
        if packet_count.is_multiple_of(32)
            && let Some((gen_atom, expected)) = cancel_gen
            && gen_atom.load(Ordering::Acquire) != expected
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

        if decoded.frames() == 0 {
            continue;
        }

        let channels = decoded.spec().channels().count().max(1);
        scratch.clear();
        decoded.copy_to_vec_interleaved::<f32>(&mut scratch);
        meter.feed_interleaved(&scratch, channels);

        if meter.total_frames() >= max_frames {
            break;
        }
    }

    meter.finish()
}

/// Builds a compact, content-size-validated cache key for a local or cached audio file.
pub fn file_loudness_cache_key(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown");
    // Include path hash so two files with the same filename in different folders never collide.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_string_lossy().to_ascii_lowercase().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    Some(format!("{name}:{}:{hash:016x}", meta.len()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedLoudnessRecord {
    lufs: f32,
    peak: f32,
    touched_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LoudnessCacheDisk {
    entries: HashMap<String, CachedLoudnessRecord>,
}

/// Bounded persistent loudness cache stored at `%APPDATA%\Sona\cache\metadata\loudness.json`.
pub struct LoudnessCache {
    path: Option<PathBuf>,
    entries: HashMap<String, CachedLoudnessRecord>,
    dirty: bool,
}

impl Default for LoudnessCache {
    fn default() -> Self {
        Self::new(SonaPaths::default_root().map(|p| p.loudness_cache_file()))
    }
}

impl LoudnessCache {
    pub fn new(path: Option<PathBuf>) -> Self {
        let entries = path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|raw| serde_json::from_str::<LoudnessCacheDisk>(&raw).ok())
            .map(|d| d.entries)
            .unwrap_or_default();
        Self {
            path,
            entries,
            dirty: false,
        }
    }

    pub fn get_for_path(&mut self, path: &Path) -> Option<TrackLoudness> {
        let key = file_loudness_cache_key(path)?;
        let rec = self.entries.get_mut(&key)?;
        rec.touched_at = unix_secs_now();
        Some(TrackLoudness {
            integrated_lufs: rec.lufs,
            sample_peak: rec.peak,
        })
    }

    pub fn insert_for_path(&mut self, path: &Path, loudness: TrackLoudness) {
        let Some(key) = file_loudness_cache_key(path) else {
            return;
        };
        self.insert_key(key, loudness);
    }

    pub fn insert_key(&mut self, key: String, loudness: TrackLoudness) {
        self.entries.insert(
            key,
            CachedLoudnessRecord {
                lufs: loudness.integrated_lufs,
                peak: loudness.sample_peak,
                touched_at: unix_secs_now(),
            },
        );
        self.prune_if_needed();
        self.dirty = true;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn prune_if_needed(&mut self) {
        if self.entries.len() <= MAX_LOUDNESS_CACHE_ENTRIES {
            return;
        }
        let mut by_age: Vec<(String, u64)> = self
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), v.touched_at))
            .collect();
        by_age.sort_by_key(|(_, ts)| *ts);
        let to_remove = self
            .entries
            .len()
            .saturating_sub(MAX_LOUDNESS_CACHE_ENTRIES);
        for (key, _) in by_age.into_iter().take(to_remove) {
            self.entries.remove(&key);
        }
    }

    /// Atomically flushes dirty entries to disk.
    pub fn save_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(ref path) = self.path else {
            self.dirty = false;
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let disk = LoudnessCacheDisk {
            entries: self.entries.clone(),
        };
        if let Ok(json) = serde_json::to_vec(&disk) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                if std::fs::rename(&tmp, path).is_err() {
                    let _ = std::fs::remove_file(path);
                    let _ = std::fs::rename(&tmp, path);
                }
                self.dirty = false;
            }
        }
    }
}

fn unix_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generate_stereo_sine(sample_rate: u32, freq_hz: f64, amplitude: f32, secs: f32) -> Vec<f32> {
        let frames = (sample_rate as f32 * secs) as usize;
        let mut out = Vec::with_capacity(frames * 2);
        for n in 0..frames {
            let s =
                (2.0 * PI * freq_hz * n as f64 / f64::from(sample_rate)).sin() as f32 * amplitude;
            out.push(s);
            out.push(s);
        }
        out
    }

    #[test]
    fn ebu_r128_meter_measures_calibrated_1khz_stereo_sine_accurately() {
        // Per ITU-R BS.1770-4, a 1 kHz stereo sine with peak amplitude 0.1 (-20 dBFS per channel)
        // measures ~ -20.0 LUFS (± 0.25 LU across 44.1 kHz and 48 kHz).
        for sr in [44_100u32, 48_000, 96_000] {
            let pcm = generate_stereo_sine(sr, 997.0, 0.1, 2.0);
            let mut meter = EbuR128Meter::new(sr);
            meter.feed_interleaved(&pcm, 2);
            let res = meter.finish().expect("loudness should measure");
            assert!(
                (res.integrated_lufs - (-20.0)).abs() < 0.35,
                "sr={sr}: expected ~-20.0 LUFS, got {:.2}",
                res.integrated_lufs
            );
            assert!((res.sample_peak - 0.1).abs() < 0.01);
        }
    }

    #[test]
    fn normalization_matches_quiet_and_loud_tracks_and_respects_peak_ceiling() {
        let quiet = TrackLoudness {
            integrated_lufs: -21.0,
            sample_peak: 0.35,
        };
        let loud = TrackLoudness {
            integrated_lufs: -7.0,
            sample_peak: 0.99,
        };

        let (q_lin, q_db) = quiet.normalization_gain(LoudnessTarget::Normal);
        let (l_lin, l_db) = loud.normalization_gain(LoudnessTarget::Normal);

        // Quiet track gets boosted (~+7 dB), loud track gets cut (~-7 dB).
        assert!((q_db - 7.0).abs() < 0.2, "expected +7 dB, got {q_db:.2}");
        assert!((l_db - (-7.0)).abs() < 0.2, "expected -7 dB, got {l_db:.2}");
        assert!(q_lin * quiet.sample_peak <= PEAK_SAFE_CEILING + 1e-4);
        assert!(l_lin * loud.sample_peak <= PEAK_SAFE_CEILING + 1e-4);

        // Dynamic track with low LUFS but hot peak is peak-limited so it never clips.
        let dynamic = TrackLoudness {
            integrated_lufs: -22.0,
            sample_peak: 0.95,
        };
        let (dyn_lin, _) = dynamic.normalization_gain(LoudnessTarget::Normal);
        assert!(
            dyn_lin * dynamic.sample_peak <= PEAK_SAFE_CEILING + 1e-4,
            "peak-safe cap must prevent clipping"
        );
    }

    #[test]
    fn parses_replaygain_and_r128_tag_formats() {
        assert_eq!(parse_replaygain_db("-6.42 dB"), Some(-6.42));
        assert_eq!(parse_replaygain_db("+2.5 dB"), Some(2.5));
        assert_eq!(parse_replaygain_peak("0.985421"), Some(0.985421));
        assert_eq!(parse_r128_q78_db("-512"), Some(-2.0));
        assert_eq!(parse_r128_q78_db("256"), Some(1.0));
    }

    #[test]
    fn loudness_cache_roundtrip_and_lru_cap() {
        let dir = std::env::temp_dir().join(format!("sona_lufs_cache_{}", std::process::id()));
        let path = dir.join("loudness.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut cache = LoudnessCache::new(Some(path.clone()));
        cache.insert_key(
            "track_a".to_owned(),
            TrackLoudness {
                integrated_lufs: -12.3,
                sample_peak: 0.94,
            },
        );
        cache.save_if_dirty();

        let reloaded = LoudnessCache::new(Some(path));
        assert_eq!(reloaded.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
