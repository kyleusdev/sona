use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::audio::eq::{EQ_BAND_COUNT, EQ_FREQUENCIES};

/// Power-of-two FFT window size (~10.67 ms at 48 kHz; runs in < 50 µs with zero allocations).
pub const FFT_SIZE: usize = 512;
/// Lock-free mono PCM ring buffer capacity shared with the real-time WASAPI callback.
pub const TAP_RING_SIZE: usize = 1024;
/// Number of logarithmically spaced spectrum bars spanning 32 Hz .. 16 kHz.
pub const SPECTRUM_BAR_COUNT: usize = 32;
/// Number of real-time waveform oscilloscope points.
pub const WAVEFORM_POINTS: usize = 96;
/// Number of compact indicator bars driven by real audio (sub-bass / low-mid / high-mid / presence).
pub const MINI_BAR_COUNT: usize = 4;

/// Selectable visualization mode in the Equalizer & audio monitor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VisualizerMode {
    #[default]
    Spectrum,
    Waveform,
    Off,
}

impl VisualizerMode {
    pub const ALL: [Self; 3] = [Self::Spectrum, Self::Waveform, Self::Off];

    pub fn label(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Spectrum, false) => "Спектр",
            (Self::Waveform, false) => "Волна",
            (Self::Off, false) => "Скрыть",
            (Self::Spectrum, true) => "Spectrum",
            (Self::Waveform, true) => "Wave",
            (Self::Off, true) => "Hide",
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(false)
    }
}

/// Lock-free, zero-allocation mono PCM ring tap written inside the real-time `cpal` audio callback
/// and read non-blockingly by the UI thread for real-time FFT spectrum & waveform visualization.
#[derive(Debug)]
pub struct AudioAnalysisTap {
    samples: [AtomicU32; TAP_RING_SIZE],
    write_index: AtomicU64,
    sample_rate: AtomicU32,
}

impl Default for AudioAnalysisTap {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioAnalysisTap {
    pub fn new() -> Self {
        Self {
            samples: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            write_index: AtomicU64::new(0),
            sample_rate: AtomicU32::new(48_000),
        }
    }

    #[inline]
    pub fn set_sample_rate(&self, rate: u32) {
        self.sample_rate.store(rate.max(8_000), Ordering::Relaxed);
    }

    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed).max(8_000)
    }

    /// Pushes one mono post-EQ/post-gain sample from the real-time audio callback (O(1), lock-free).
    #[inline]
    pub fn push_sample(&self, mono: f32) {
        let idx = self.write_index.load(Ordering::Relaxed);
        let slot = (idx as usize) & (TAP_RING_SIZE - 1);
        self.samples[slot].store(mono.to_bits(), Ordering::Relaxed);
        self.write_index
            .store(idx.wrapping_add(1), Ordering::Release);
    }

    /// Zeroes out the ring cleanly on stop/flush so stale audio never lingers visually.
    pub fn clear(&self) {
        for slot in &self.samples {
            slot.store(0.0_f32.to_bits(), Ordering::Relaxed);
        }
    }

    /// Copies the most recent `out.len()` real audio samples in chronological order (`oldest..newest`).
    pub fn read_latest(&self, out: &mut [f32]) {
        let n = out.len().min(TAP_RING_SIZE);
        let head = self.write_index.load(Ordering::Acquire);
        let start = head.wrapping_sub(n as u64);
        for (i, dst) in out.iter_mut().take(n).enumerate() {
            let slot = (start.wrapping_add(i as u64) as usize) & (TAP_RING_SIZE - 1);
            *dst = f32::from_bits(self.samples[slot].load(Ordering::Relaxed));
        }
    }

    /// Current monotonic sample write counter (lets the UI detect when new audio frames arrived).
    #[inline]
    pub fn write_counter(&self) -> u64 {
        self.write_index.load(Ordering::Acquire)
    }
}

/// Pre-allocated, zero-allocation real-time audio analyzer computing logarithmic frequency bars,
/// peak hold caps, oscilloscope waveform, 4-band mini-bars, and RMS energy purely from real PCM.
#[derive(Debug, Clone)]
pub struct AudioVisualizerState {
    pub mode: VisualizerMode,
    /// Smoothed logarithmic spectrum bar heights (`0.0..=1.0`, 32 Hz .. 16 kHz).
    pub spectrum: [f32; SPECTRUM_BAR_COUNT],
    /// Slowly decaying peak-hold caps (`0.0..=1.0`).
    pub peaks: [f32; SPECTRUM_BAR_COUNT],
    /// Smoothed real-time waveform points (`-1.0..=1.0`).
    pub waveform: [f32; WAVEFORM_POINTS],
    /// 4-band real audio indicator bars (`0.0..=1.0`) replacing synthetic sine-wave animations.
    pub mini_bars: [f32; MINI_BAR_COUNT],
    /// Real-time 10-band energy aligned with the graphic equalizer frequencies (`0.0..=1.0`).
    pub eq_band_levels: [f32; EQ_BAND_COUNT],
    /// Overall real audio RMS energy (`0.0..=1.0`).
    pub rms_energy: f32,

    // Pre-allocated scratch buffers (never heap-allocated on frame ticks).
    hann_window: [f32; FFT_SIZE],
    raw_pcm: [f32; FFT_SIZE],
    fft_re: [f32; FFT_SIZE],
    fft_im: [f32; FFT_SIZE],
    last_write_counter: u64,
}

impl Default for AudioVisualizerState {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioVisualizerState {
    pub fn new() -> Self {
        let mut hann_window = [0.0_f32; FFT_SIZE];
        let denom = (FFT_SIZE - 1) as f32;
        for (i, w) in hann_window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (TAU * i as f32 / denom).cos());
        }

        Self {
            mode: VisualizerMode::Spectrum,
            spectrum: [0.0; SPECTRUM_BAR_COUNT],
            peaks: [0.0; SPECTRUM_BAR_COUNT],
            waveform: [0.0; WAVEFORM_POINTS],
            mini_bars: [0.0; MINI_BAR_COUNT],
            eq_band_levels: [0.0; EQ_BAND_COUNT],
            rms_energy: 0.0,
            hann_window,
            raw_pcm: [0.0; FFT_SIZE],
            fft_re: [0.0; FFT_SIZE],
            fft_im: [0.0; FFT_SIZE],
            last_write_counter: 0,
        }
    }

    /// Returns `true` when all bars, peak caps, and waveform levels have naturally decayed to rest.
    pub fn is_settled(&self) -> bool {
        self.rms_energy < 0.002
            && self.spectrum.iter().all(|&v| v < 0.002)
            && self.peaks.iter().all(|&v| v < 0.002)
            && self.mini_bars.iter().all(|&v| v < 0.002)
            && self.waveform.iter().all(|&v| v.abs() < 0.002)
    }

    /// Updates spectrum, peaks, waveform, mini-bars, and RMS from real audio tap samples (when
    /// playing) or applies natural smooth decay toward silence (when paused/stopped/silent).
    pub fn update_from_tap(&mut self, tap: Option<&AudioAnalysisTap>, is_playing: bool, dt: f32) {
        let dt = dt.clamp(0.001, 0.05);

        let Some(tap) = tap.filter(|_| is_playing) else {
            self.decay_to_silence(dt);
            return;
        };

        let cur_counter = tap.write_counter();
        if cur_counter == self.last_write_counter {
            // Audio callback has not pushed fresh frames yet (e.g. buffering/underrun) — decay smoothly.
            self.decay_to_silence(dt);
            return;
        }
        self.last_write_counter = cur_counter;

        let sample_rate = tap.sample_rate() as f32;
        tap.read_latest(&mut self.raw_pcm);
        self.process_pcm_block(sample_rate, dt);
    }

    /// Analyzes `self.raw_pcm` directly (also used by deterministic unit tests with synthetic PCM).
    pub fn analyze_samples(&mut self, samples: &[f32; FFT_SIZE], sample_rate: f32, dt: f32) {
        self.raw_pcm = *samples;
        self.process_pcm_block(sample_rate.max(8_000.0), dt.clamp(0.001, 0.05));
    }

    fn process_pcm_block(&mut self, sample_rate: f32, dt: f32) {
        // 1. Compute real RMS energy & apply Hann window into pre-allocated FFT buffers.
        let mut sum_sq = 0.0_f32;
        for i in 0..FFT_SIZE {
            let s = if self.raw_pcm[i].is_finite() {
                self.raw_pcm[i]
            } else {
                0.0
            };
            sum_sq += s * s;
            self.fft_re[i] = s * self.hann_window[i];
            self.fft_im[i] = 0.0;
        }
        let instant_rms = (sum_sq / FFT_SIZE as f32).sqrt();
        // Perceptual compression mapping typical mastered audio RMS (~0.02..0.45) cleanly into 0..1.
        let target_rms = if instant_rms.is_finite() {
            (instant_rms * 2.8).powf(0.75).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if !self.rms_energy.is_finite() {
            self.rms_energy = 0.0;
        }
        self.rms_energy = smooth_attack_decay(self.rms_energy, target_rms, 22.0, 8.0, dt);

        // 2. Downsample real PCM into smoothed oscilloscope waveform points.
        let wf_alpha = 1.0 - (-dt * 32.0).exp();
        let stride = FFT_SIZE as f32 / WAVEFORM_POINTS as f32;
        for i in 0..WAVEFORM_POINTS {
            let idx = ((i as f32 * stride) as usize).min(FFT_SIZE - 1);
            let sample = if self.raw_pcm[idx].is_finite() {
                self.raw_pcm[idx]
            } else {
                0.0
            };
            let target = (sample * 1.45).clamp(-1.0, 1.0);
            if !self.waveform[i].is_finite() {
                self.waveform[i] = 0.0;
            }
            self.waveform[i] += (target - self.waveform[i]) * wf_alpha;
        }

        // 3. In-place radix-2 Cooley-Tukey FFT (zero allocations).
        fft_in_place(&mut self.fft_re, &mut self.fft_im);

        // 4. Map positive FFT bins (`1 .. FFT_SIZE/2`) onto 32 logarithmic frequency bars
        // spanning `32 Hz .. 16,000 Hz` aligned cleanly with the 10-band EQ horizontal axis.
        let nyquist = sample_rate * 0.5;
        let max_bin = FFT_SIZE / 2 - 1;
        let f_min = 32.0_f32;
        let f_max = 16_000.0_f32.min(nyquist * 0.95);
        let log_min = f_min.log2();
        let log_max = f_max.log2();
        let norm_scale = 2.0 / (FFT_SIZE as f32 * 0.5); // Hann coherent gain compensation

        for bar in 0..SPECTRUM_BAR_COUNT {
            let u0 = bar as f32 / SPECTRUM_BAR_COUNT as f32;
            let u1 = (bar + 1) as f32 / SPECTRUM_BAR_COUNT as f32;
            let hz0 = 2.0_f32.powf(log_min + (log_max - log_min) * u0);
            let hz1 = 2.0_f32.powf(log_min + (log_max - log_min) * u1);

            let bin0 = ((hz0 * FFT_SIZE as f32 / sample_rate).floor() as usize).clamp(1, max_bin);
            let bin1 = ((hz1 * FFT_SIZE as f32 / sample_rate).ceil() as usize).clamp(bin0, max_bin);

            let mut peak_mag = 0.0_f32;
            let mut sum_mag = 0.0_f32;
            let count = (bin1 - bin0 + 1) as f32;
            for bin in bin0..=bin1 {
                let re = self.fft_re[bin];
                let im = self.fft_im[bin];
                let mag = (re * re + im * im).sqrt() * norm_scale;
                peak_mag = peak_mag.max(mag);
                sum_mag += mag;
            }
            let avg_mag = sum_mag / count.max(1.0);
            let combined_mag = peak_mag * 0.65 + avg_mag * 0.35;

            // Gentle pink-noise tilt compensation (+3 dB/oct toward high frequencies so hi-hats
            // remain balanced alongside bass kicks) + dB floor at -58 dB.
            let tilt = 1.0 + u0 * 1.35;
            let db = 20.0 * (combined_mag * tilt + 1e-6).log10();
            let target = ((db + 58.0) / 56.0).clamp(0.0, 1.0);

            self.spectrum[bar] = smooth_attack_decay(self.spectrum[bar], target, 30.0, 8.5, dt);

            // Peak-hold cap rises immediately and falls smoothly with natural decay.
            if self.spectrum[bar] >= self.peaks[bar] {
                self.peaks[bar] = self.spectrum[bar];
            } else {
                let drop = (self.peaks[bar] - self.spectrum[bar]) * (1.0 - (-dt * 2.8).exp());
                self.peaks[bar] = (self.peaks[bar] - drop - dt * 0.14).max(self.spectrum[bar]);
            }
        }

        // 5. Update 10-band EQ-aligned levels directly from spectrum bars.
        for (eq_idx, &hz) in EQ_FREQUENCIES.iter().enumerate() {
            let pos = ((hz.log2() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
            let bar_idx = ((pos * (SPECTRUM_BAR_COUNT - 1) as f32).round() as usize)
                .min(SPECTRUM_BAR_COUNT - 1);
            self.eq_band_levels[eq_idx] = self.spectrum[bar_idx];
        }

        // 6. Collapse real 32-band spectrum into 4 balanced mini-bars (sub/bass, low-mid, upper-mid, treble).
        let ranges: [(usize, usize); MINI_BAR_COUNT] = [(0, 6), (6, 14), (14, 23), (23, 32)];
        for (i, (lo, hi)) in ranges.into_iter().enumerate() {
            let slice = &self.spectrum[lo..hi];
            let avg = slice.iter().sum::<f32>() / slice.len().max(1) as f32;
            let peak = slice.iter().copied().fold(0.0_f32, f32::max);
            let target = (avg * 0.45 + peak * 0.55).clamp(0.0, 1.0);
            self.mini_bars[i] = smooth_attack_decay(self.mini_bars[i], target, 28.0, 9.0, dt);
        }
    }

    fn decay_to_silence(&mut self, dt: f32) {
        let decay = (-dt * 7.5).exp();
        let peak_decay = (-dt * 4.0).exp();
        let wf_decay = (-dt * 14.0).exp();

        self.rms_energy *= decay;
        if self.rms_energy < 0.001 {
            self.rms_energy = 0.0;
        }
        for i in 0..SPECTRUM_BAR_COUNT {
            self.spectrum[i] *= decay;
            if self.spectrum[i] < 0.001 {
                self.spectrum[i] = 0.0;
            }
            self.peaks[i] = (self.peaks[i] * peak_decay - dt * 0.10).max(0.0);
            if self.peaks[i] < 0.001 {
                self.peaks[i] = 0.0;
            }
        }
        for v in &mut self.waveform {
            *v *= wf_decay;
            if v.abs() < 0.001 {
                *v = 0.0;
            }
        }
        for v in &mut self.mini_bars {
            *v *= decay;
            if *v < 0.001 {
                *v = 0.0;
            }
        }
        for v in &mut self.eq_band_levels {
            *v *= decay;
            if *v < 0.001 {
                *v = 0.0;
            }
        }
    }
}

#[inline]
fn smooth_attack_decay(
    current: f32,
    target: f32,
    attack_rate: f32,
    decay_rate: f32,
    dt: f32,
) -> f32 {
    let rate = if target >= current {
        attack_rate
    } else {
        decay_rate
    };
    let alpha = 1.0 - (-rate * dt).exp();
    current + (target - current) * alpha
}

/// Zero-allocation in-place iterative radix-2 Cooley-Tukey FFT (`N` must be a power of 2).
fn fft_in_place(re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
    let n = FFT_SIZE;
    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Butterfly stages
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * PI / len as f32;
        let w_len_re = angle.cos();
        let w_len_im = angle.sin();

        let mut i = 0usize;
        while i < n {
            let mut w_re = 1.0_f32;
            let mut w_im = 0.0_f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let vr = re[i + k + half];
                let vi = im[i + k + half];
                let v_re = vr * w_re - vi * w_im;
                let v_im = vr * w_im + vi * w_re;

                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;

                let next_w_re = w_re * w_len_re - w_im * w_len_im;
                w_im = w_re * w_len_im + w_im * w_len_re;
                w_re = next_w_re;
            }
            i += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_real_audio_frequency_and_decays_on_silence() {
        let mut vis = AudioVisualizerState::new();
        let sr = 48_000.0_f32;

        // Synthesize a pure 1000 Hz sine wave (real PCM signal).
        let mut tone_1k = [0.0_f32; FFT_SIZE];
        for (n, s) in tone_1k.iter_mut().enumerate() {
            *s = 0.5 * (TAU * 1000.0 * n as f32 / sr).sin();
        }
        for _ in 0..10 {
            vis.analyze_samples(&tone_1k, sr, 1.0 / 60.0);
        }

        // Peak spectrum bar must correspond to ~1 kHz (middle of log 32..16000 Hz ≈ bar 17-18).
        let (peak_bar, &peak_val) = vis
            .spectrum
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert!(
            (15..=20).contains(&peak_bar),
            "expected 1 kHz peak around bar 17, got bar {peak_bar} (val={peak_val:.3})"
        );
        assert!(
            peak_val > 0.65,
            "expected strong 1 kHz response, got {peak_val:.3}"
        );
        assert!(vis.rms_energy > 0.35);
        assert!(
            vis.spectrum[0] < 0.15,
            "32 Hz sub-bass should be near zero for a 1 kHz tone"
        );

        // Now feed silence -> all bars must naturally decay to 0 without random noise!
        for _ in 0..120 {
            vis.update_from_tap(None, false, 1.0 / 60.0);
        }
        assert!(
            vis.is_settled(),
            "visualizer must smoothly settle to zero on silence"
        );
    }

    #[test]
    fn analysis_tap_ring_preserves_latest_chronological_pcm() {
        let tap = AudioAnalysisTap::new();
        for i in 0..1500u32 {
            tap.push_sample(i as f32);
        }
        let mut out = [0.0_f32; FFT_SIZE];
        tap.read_latest(&mut out);
        assert_eq!(out[0], (1500 - FFT_SIZE) as f32);
        assert_eq!(out[FFT_SIZE - 1], 1499.0);
    }
}
