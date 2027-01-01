use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

/// Number of ISO octave bands in the graphic equalizer.
pub const EQ_BAND_COUNT: usize = 10;

/// Center frequencies (Hz) for the 10-band graphic equalizer.
pub const EQ_FREQUENCIES: [f32; EQ_BAND_COUNT] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// Compact UI labels matching each band frequency.
pub const EQ_LABELS: [&str; EQ_BAND_COUNT] = [
    "32Hz", "64Hz", "125Hz", "250Hz", "500Hz", "1kHz", "2kHz", "4kHz", "8kHz", "16kHz",
];

/// Ultra-clean frequency axis ticks matching the graphic EQ spline readout.
pub const EQ_SHORT_LABELS: [&str; EQ_BAND_COUNT] = [
    "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];

pub const EQ_MIN_DB: f32 = -12.0;
pub const EQ_MAX_DB: f32 = 12.0;
pub const EQ_PREAMP_MIN_DB: f32 = -12.0;
pub const EQ_PREAMP_MAX_DB: f32 = 12.0;

/// Smooth coefficient update cadence (every 32 samples ≈ 0.66 ms @ 48 kHz) to prevent clicks
/// while keeping CPU overhead negligible in the real-time audio callback.
const SMOOTH_BLOCK_FRAMES: u32 = 32;

/// Built-in equalizer presets plus `Custom` when manually adjusted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqPreset {
    #[default]
    Flat,
    BassBoost,
    Club,
    Vocal,
    Air,
    Custom,
}

impl EqPreset {
    pub const ALL: [Self; 6] = [
        Self::Flat,
        Self::BassBoost,
        Self::Club,
        Self::Vocal,
        Self::Air,
        Self::Custom,
    ];

    pub const BUILTIN: [Self; 5] = [
        Self::Flat,
        Self::Club,
        Self::BassBoost,
        Self::Vocal,
        Self::Air,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::BassBoost => "Bass boost",
            Self::Club => "Club",
            Self::Vocal => "Vocal",
            Self::Air => "Air",
            Self::Custom => "Custom",
        }
    }

    /// Suggested preamp headroom compensation (dB) for built-in presets.
    pub fn preamp_db(self) -> Option<f32> {
        match self {
            Self::Flat => Some(0.0),
            Self::BassBoost => Some(-2.0),
            Self::Club => Some(-1.0),
            Self::Vocal => Some(-1.0),
            Self::Air => Some(-1.0),
            Self::Custom => None,
        }
    }

    /// Returns the 10-band dB gains for built-in presets (returns `None` for `Custom`).
    pub fn bands(self) -> Option<[f32; EQ_BAND_COUNT]> {
        match self {
            Self::Flat => Some([0.0; EQ_BAND_COUNT]),
            Self::BassBoost => Some([5.5, 4.5, 3.0, 1.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0]),
            Self::Club => Some([2.0, 3.5, 2.5, 0.5, 0.0, 1.5, 2.5, 2.0, 1.5, 1.0]),
            Self::Vocal => Some([-2.0, -1.5, 0.0, 2.5, 4.0, 4.0, 3.0, 1.5, 0.0, -1.0]),
            Self::Air => Some([0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 2.0, 3.5, 4.5, 5.0]),
            Self::Custom => None,
        }
    }
}

/// User-saved custom equalizer preset (stored alongside built-in `EqPreset` so `EqPreset` remains `Copy`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomEqPreset {
    pub id: String,
    pub name: String,
    pub bands: [f32; EQ_BAND_COUNT],
    pub preamp_db: f32,
}

impl Default for CustomEqPreset {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "Preset".to_owned(),
            bands: [0.0; EQ_BAND_COUNT],
            preamp_db: 0.0,
        }
    }
}

/// Clamps preamp gain cleanly into `[-12.0, +12.0]` dB (guarding NaN/Inf).
pub fn sanitize_preamp_db(preamp_db: f32) -> f32 {
    if !preamp_db.is_finite() {
        0.0
    } else {
        preamp_db.clamp(EQ_PREAMP_MIN_DB, EQ_PREAMP_MAX_DB)
    }
}

/// Clamps all 10 band gains cleanly into `[-12.0, +12.0]` dB (guarding NaN/Inf).
pub fn sanitize_eq_bands(bands: &mut [f32; EQ_BAND_COUNT]) {
    for g in bands.iter_mut() {
        if !g.is_finite() {
            *g = 0.0;
        } else {
            *g = g.clamp(EQ_MIN_DB, EQ_MAX_DB);
        }
    }
}

/// Returns normalized logarithmic horizontal position (`0.0..=1.0`) for `freq_hz` across `32..=16000 Hz`.
pub fn log_freq_position(freq_hz: f32) -> f32 {
    let min_log = EQ_FREQUENCIES[0].log2();
    let max_log = EQ_FREQUENCIES[EQ_BAND_COUNT - 1].log2();
    ((freq_hz
        .clamp(EQ_FREQUENCIES[0], EQ_FREQUENCIES[EQ_BAND_COUNT - 1])
        .log2()
        - min_log)
        / (max_log - min_log))
        .clamp(0.0, 1.0)
}

/// Single stereo RBJ Peaking EQ biquad filter using Transposed Direct Form II in `f64`
/// with smooth gain slewing to eliminate audible clicks on parameter changes.
#[derive(Debug, Clone, Copy)]
struct StereoPeakingBiquad {
    active: bool,
    current_gain_db: f64,
    target_gain_db: f64,
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: [f64; 2],
    z2: [f64; 2],
}

impl Default for StereoPeakingBiquad {
    fn default() -> Self {
        Self {
            active: false,
            current_gain_db: 0.0,
            target_gain_db: 0.0,
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: [0.0; 2],
            z2: [0.0; 2],
        }
    }
}

impl StereoPeakingBiquad {
    fn set_target_gain(&mut self, gain_db: f64) {
        self.target_gain_db = gain_db;
    }

    /// Advances `current_gain_db` smoothly toward `target_gain_db` and updates RBJ coefficients
    /// when changed. Returns `true` while still slewing.
    fn step_smoothing(&mut self, sample_rate: f64, center_hz: f64, max_step_db: f64) -> bool {
        let diff = self.target_gain_db - self.current_gain_db;
        if diff.abs() < 0.01 {
            if (self.current_gain_db - self.target_gain_db).abs() > 0.0 {
                self.current_gain_db = self.target_gain_db;
                self.recompute_coeffs(sample_rate, center_hz, self.current_gain_db);
            }
            return false;
        }
        let step = diff.clamp(-max_step_db, max_step_db);
        self.current_gain_db += step;
        self.recompute_coeffs(sample_rate, center_hz, self.current_gain_db);
        true
    }

    fn recompute_coeffs(&mut self, sample_rate: f64, center_hz: f64, gain_db: f64) {
        if gain_db.abs() < 0.05 || sample_rate <= 0.0 {
            self.active = false;
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }

        let fc = center_hz.clamp(20.0, sample_rate * 0.45);
        let q = std::f64::consts::SQRT_2; // 1-octave spacing
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
        self.active = true;
    }

    #[inline]
    fn process_sample(&mut self, channel: usize, input: f64) -> f64 {
        let x = if input.is_finite() { input } else { 0.0 };
        if !self.active {
            return x;
        }
        let ch = channel.min(1);
        let out = self.b0 * x + self.z1[ch];
        if !out.is_finite() {
            self.z1[ch] = 0.0;
            self.z2[ch] = 0.0;
            return 0.0;
        }
        self.z1[ch] = self.b1 * x - self.a1 * out + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * out;
        out
    }

    fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }
}

/// Zero-allocation real-time 10-band stereo biquad equalizer with click-free parameter smoothing,
/// suitable for execution directly inside the `cpal` WASAPI audio callback.
#[derive(Debug, Clone)]
pub struct TenBandEq {
    sample_rate: f64,
    enabled: bool,
    slewing: bool,
    frames_since_smooth: u32,
    current_preamp_db: f64,
    target_preamp_db: f64,
    preamp_linear: f64,
    filters: [StereoPeakingBiquad; EQ_BAND_COUNT],
}

impl TenBandEq {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate.max(8_000)),
            enabled: false,
            slewing: false,
            frames_since_smooth: 0,
            current_preamp_db: 0.0,
            target_preamp_db: 0.0,
            preamp_linear: 1.0,
            filters: [StereoPeakingBiquad::default(); EQ_BAND_COUNT],
        }
    }

    /// Sets new target EQ state & band gains (0 dB preamp). Smooths smoothly to target over ~15 ms
    /// to avoid clicks when dragging sliders, changing presets, or toggling Enable/Disable.
    pub fn configure(&mut self, enabled: bool, bands: &[f32; EQ_BAND_COUNT]) {
        self.configure_with_preamp(enabled, bands, 0.0);
    }

    /// Sets new target EQ state, 10 band gains, and preamp gain (dB) with click-free smoothing.
    pub fn configure_with_preamp(
        &mut self,
        enabled: bool,
        bands: &[f32; EQ_BAND_COUNT],
        preamp_db: f32,
    ) {
        self.enabled = enabled;
        self.target_preamp_db = if enabled {
            f64::from(sanitize_preamp_db(preamp_db))
        } else {
            0.0
        };
        for (idx, filter) in self.filters.iter_mut().enumerate() {
            let target = if enabled && bands[idx].is_finite() {
                f64::from(bands[idx].clamp(EQ_MIN_DB, EQ_MAX_DB))
            } else {
                0.0
            };
            filter.set_target_gain(target);
        }
        self.slewing = true;
        self.frames_since_smooth = SMOOTH_BLOCK_FRAMES;
    }

    pub fn reset(&mut self) {
        for f in &mut self.filters {
            f.reset();
        }
    }

    #[inline]
    fn maybe_smooth(&mut self) {
        if !self.slewing {
            return;
        }
        self.frames_since_smooth = self.frames_since_smooth.saturating_add(1);
        if self.frames_since_smooth < SMOOTH_BLOCK_FRAMES {
            return;
        }
        self.frames_since_smooth = 0;

        // ~15 ms full-scale ramp (24 dB / 15 ms -> ~1.06 dB per 32-sample block at 48 kHz).
        let block_secs = f64::from(SMOOTH_BLOCK_FRAMES) / self.sample_rate;
        let max_step_db = (24.0 / 0.015) * block_secs;

        let mut still_slewing = false;
        let preamp_diff = self.target_preamp_db - self.current_preamp_db;
        if preamp_diff.abs() < 0.01 {
            self.current_preamp_db = self.target_preamp_db;
        } else {
            self.current_preamp_db += preamp_diff.clamp(-max_step_db, max_step_db);
            still_slewing = true;
        }
        self.preamp_linear = if self.current_preamp_db.abs() < 0.01 {
            1.0
        } else {
            10.0_f64.powf(self.current_preamp_db / 20.0)
        };

        for (idx, filter) in self.filters.iter_mut().enumerate() {
            if filter.step_smoothing(
                self.sample_rate,
                f64::from(EQ_FREQUENCIES[idx]),
                max_step_db,
            ) {
                still_slewing = true;
            }
        }
        self.slewing = still_slewing;
        if !self.enabled && !self.slewing {
            self.reset();
        }
    }

    /// Processes a single sample in full `f64` headroom without internal soft-clipping, intended
    /// to feed directly into the stereo-linked [`crate::audio::dsp::TruePeakLimiter`].
    #[inline]
    pub fn process_sample_f64(&mut self, channel: usize, sample: f64) -> f64 {
        if channel == 0 {
            self.maybe_smooth();
        }
        if !self.enabled && !self.slewing {
            return sample;
        }
        let mut x = sample * self.preamp_linear;
        for f in &mut self.filters {
            x = f.process_sample(channel, x);
        }
        x
    }

    #[inline]
    pub fn process_sample(&mut self, channel: usize, sample: f32) -> f32 {
        let mut x = self.process_sample_f64(channel, f64::from(sample));
        // Gentle soft-limiter above 0.96 protects against harsh digital clipping on heavy boosts.
        if x.abs() > 0.96 {
            x = x.signum() * (0.96 + 0.04 * ((x.abs() - 0.96) / 0.04).tanh());
        }
        x as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure_sine_rms(eq: &mut TenBandEq, freq_hz: f32, sample_rate: u32) -> f32 {
        eq.reset();
        let total_samples = sample_rate as usize / 2; // 0.5s
        let skip = sample_rate as usize / 8; // skip transient + 15ms smoothing settle
        let mut sum_sq = 0.0_f64;
        let mut count = 0usize;

        for n in 0..total_samples {
            let t = n as f32 / sample_rate as f32;
            let input = 0.25 * (2.0 * std::f32::consts::PI * freq_hz * t).sin();
            let out = eq.process_sample(0, input);
            if n >= skip {
                sum_sq += f64::from(out) * f64::from(out);
                count += 1;
            }
        }
        (sum_sq / count as f64).sqrt() as f32
    }

    #[test]
    fn flat_and_disabled_eq_are_transparent() {
        let mut eq = TenBandEq::new(48_000);
        eq.configure(true, &[0.0; EQ_BAND_COUNT]);
        for i in 0..256 {
            let s = ((i as f32) * 0.1).sin() * 0.5;
            assert!((eq.process_sample(0, s) - s).abs() < 1e-6);
        }

        eq.configure(false, &[12.0; EQ_BAND_COUNT]);
        assert!((eq.process_sample(0, 0.42) - 0.42).abs() < 1e-6);
    }

    #[test]
    fn peaking_biquad_boosts_and_cuts_target_band_accurately() {
        let sr = 48_000;
        let mut eq = TenBandEq::new(sr);

        eq.configure(true, &[0.0; EQ_BAND_COUNT]);
        let flat_rms = measure_sine_rms(&mut eq, 1000.0, sr);

        let mut boosted = [0.0; EQ_BAND_COUNT];
        boosted[5] = 6.0;
        eq.configure(true, &boosted);
        let boost_rms = measure_sine_rms(&mut eq, 1000.0, sr);
        let boost_ratio = boost_rms / flat_rms;
        assert!(
            boost_ratio > 1.85 && boost_ratio < 2.15,
            "expected ~2.0x (+6 dB) at 1kHz, got {boost_ratio:.3}"
        );

        let mut cut = [0.0; EQ_BAND_COUNT];
        cut[5] = -6.0;
        eq.configure(true, &cut);
        let cut_rms = measure_sine_rms(&mut eq, 1000.0, sr);
        let cut_ratio = cut_rms / flat_rms;
        assert!(
            cut_ratio > 0.45 && cut_ratio < 0.55,
            "expected ~0.5x (-6 dB) at 1kHz, got {cut_ratio:.3}"
        );
    }

    #[test]
    fn rapid_eq_step_change_has_no_click_discontinuity() {
        let sr = 48_000;
        let mut eq = TenBandEq::new(sr);
        eq.configure(true, &[0.0; EQ_BAND_COUNT]);

        let mut prev = 0.0_f32;
        let mut max_delta = 0.0_f32;
        for n in 0..4000 {
            if n == 500 {
                let mut heavy = [0.0; EQ_BAND_COUNT];
                heavy[5] = 12.0;
                eq.configure(true, &heavy);
            }
            let t = n as f32 / sr as f32;
            let input = 0.2 * (2.0 * std::f32::consts::PI * 440.0 * t).sin();
            let out = eq.process_sample(0, input);
            if n > 500 {
                max_delta = max_delta.max((out - prev).abs());
            }
            prev = out;
        }
        // Smooth transition keeps adjacent sample delta well below an audible step click (< 0.15).
        assert!(
            max_delta < 0.15,
            "unexpected discontinuity spike during EQ transition: {max_delta:.4}"
        );
    }
}
