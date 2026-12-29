use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::audio::eq::EQ_BAND_COUNT;
use crate::audio::visualizer::AudioAnalysisTap;
use crate::ytm::models::Track;

/// Minimum & maximum supported playback speed multiplier.
pub const MIN_PLAYBACK_SPEED: f32 = 0.5;
pub const MAX_PLAYBACK_SPEED: f32 = 2.0;

/// Supported quick-select playback speed presets in the UI.
pub const PLAYBACK_SPEED_PRESETS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

/// Clamps playback speed cleanly into `[0.5, 2.0]`, guarding against NaN/Inf.
pub fn sanitize_playback_speed(speed: f32) -> f32 {
    if !speed.is_finite() {
        1.0
    } else {
        speed.clamp(MIN_PLAYBACK_SPEED, MAX_PLAYBACK_SPEED)
    }
}

/// High-level playback engine state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackState {
    #[default]
    Stopped,
    Loading,
    Playing,
    Paused,
    Buffering,
}

impl PlaybackState {
    pub fn is_playing(self) -> bool {
        matches!(self, Self::Playing)
    }

    pub fn is_active(self) -> bool {
        !matches!(self, Self::Stopped)
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Stopped => 0,
            Self::Loading => 1,
            Self::Playing => 2,
            Self::Paused => 3,
            Self::Buffering => 4,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Loading,
            2 => Self::Playing,
            3 => Self::Paused,
            4 => Self::Buffering,
            _ => Self::Stopped,
        }
    }
}

/// Lock-free real-time playback clock and state snapshot shared directly between the audio
/// engine / WASAPI callback and the UI thread.
///
/// Allows lyrics synchronization and progress UI to read the *actual* hardware-played audio
/// position at frame rate (~60 Hz) without independent timers, IPC lag, or drift.
#[derive(Debug)]
pub struct AudioTelemetry {
    generation: AtomicU64,
    applied_seek_seq: AtomicU64,
    state: AtomicU8,
    position_us: AtomicU64,
    duration_us: AtomicU64,
    playback_speed_bits: AtomicU32,
    sample_rate: AtomicU32,
    analysis_tap: AudioAnalysisTap,
}

impl Default for AudioTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioTelemetry {
    pub fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            applied_seek_seq: AtomicU64::new(0),
            state: AtomicU8::new(PlaybackState::Stopped.to_u8()),
            position_us: AtomicU64::new(0),
            duration_us: AtomicU64::new(0),
            playback_speed_bits: AtomicU32::new(1.0_f32.to_bits()),
            sample_rate: AtomicU32::new(48_000),
            analysis_tap: AudioAnalysisTap::new(),
        }
    }

    /// Lock-free real-time PCM tap fed directly by the WASAPI audio output callback.
    #[inline]
    pub fn analysis_tap(&self) -> &AudioAnalysisTap {
        &self.analysis_tap
    }

    #[inline]
    pub fn set_generation(&self, gen_id: u64) {
        self.generation.store(gen_id, Ordering::Release);
    }

    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    #[inline]
    pub fn set_applied_seek_seq(&self, seq: u64) {
        self.applied_seek_seq.store(seq, Ordering::Release);
    }

    #[inline]
    pub fn applied_seek_seq(&self) -> u64 {
        self.applied_seek_seq.load(Ordering::Acquire)
    }

    #[inline]
    pub fn set_state(&self, state: PlaybackState) {
        self.state.store(state.to_u8(), Ordering::Release);
    }

    #[inline]
    pub fn state(&self) -> PlaybackState {
        PlaybackState::from_u8(self.state.load(Ordering::Acquire))
    }

    #[inline]
    pub fn set_position_us(&self, pos_us: u64) {
        self.position_us.store(pos_us, Ordering::Release);
    }

    #[inline]
    pub fn position(&self) -> Duration {
        let pos_us = self.position_us.load(Ordering::Acquire);
        let dur_us = self.duration_us.load(Ordering::Acquire);
        let clamped = if dur_us > 0 {
            pos_us.min(dur_us)
        } else {
            pos_us
        };
        Duration::from_micros(clamped)
    }

    #[inline]
    pub fn set_duration(&self, duration: Option<Duration>) {
        let us = duration.map(|d| d.as_micros() as u64).unwrap_or(0);
        self.duration_us.store(us, Ordering::Release);
    }

    #[inline]
    pub fn duration(&self) -> Option<Duration> {
        let us = self.duration_us.load(Ordering::Acquire);
        (us > 0).then(|| Duration::from_micros(us))
    }

    #[inline]
    pub fn set_playback_speed(&self, speed: f32) {
        let clean = sanitize_playback_speed(speed);
        self.playback_speed_bits
            .store(clean.to_bits(), Ordering::Release);
    }

    #[inline]
    pub fn playback_speed(&self) -> f32 {
        f32::from_bits(self.playback_speed_bits.load(Ordering::Acquire))
    }

    #[inline]
    pub fn set_sample_rate(&self, rate: u32) {
        let clamped = rate.max(1);
        self.sample_rate.store(clamped, Ordering::Release);
        self.analysis_tap.set_sample_rate(clamped);
    }

    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Acquire)
    }
}

/// Target integrated loudness level (EBU R128 / ITU-R BS.1770-4) for volume normalization.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoudnessTarget {
    /// Quiet / audiophile dynamic-range preset (−18 LUFS, ReplayGain 2.0 reference).
    Quiet,
    /// Streaming standard preset (−14 LUFS, matches YouTube Music & Spotify).
    #[default]
    Normal,
    /// Higher perceived loudness preset (−11 LUFS) for noisy environments / laptops.
    Loud,
}

impl LoudnessTarget {
    pub const ALL: [Self; 3] = [Self::Quiet, Self::Normal, Self::Loud];

    pub fn target_lufs(self) -> f32 {
        match self {
            Self::Quiet => -18.0,
            Self::Normal => -14.0,
            Self::Loud => -11.0,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(1)
    }

    pub fn label(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Quiet, false) => "Тише (−18)",
            (Self::Normal, false) => "Стандарт (−14)",
            (Self::Loud, false) => "Громче (−11)",
            (Self::Quiet, true) => "Quiet (−18)",
            (Self::Normal, true) => "Standard (−14)",
            (Self::Loud, true) => "Loud (−11)",
        }
    }
}

/// Circular spatial sound mode (`Звук по кругу`: Выкл / 8D / 16D).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpatialMode {
    #[default]
    Off,
    Audio8D,
    Audio16D,
}

impl SpatialMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Audio8D, Self::Audio16D];

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Audio8D => 1,
            Self::Audio16D => 2,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Audio8D,
            2 => Self::Audio16D,
            _ => Self::Off,
        }
    }

    pub fn label(self, is_en: bool) -> &'static str {
        match (self, is_en) {
            (Self::Off, false) => "Выкл",
            (Self::Off, true) => "Off",
            (Self::Audio8D, _) => "8D",
            (Self::Audio16D, _) => "16D",
        }
    }
}

/// Stereo Freeverb acoustic space preset (`Эхо`: Нет / Комната / Зал / Атмосфера).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReverbPreset {
    #[default]
    Off,
    Room,
    Hall,
    Atmosphere,
}

impl ReverbPreset {
    pub const ALL: [Self; 4] = [Self::Off, Self::Room, Self::Hall, Self::Atmosphere];

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Room => 1,
            Self::Hall => 2,
            Self::Atmosphere => 3,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Room,
            2 => Self::Hall,
            3 => Self::Atmosphere,
            _ => Self::Off,
        }
    }

    pub fn label(self, is_en: bool) -> &'static str {
        match (self, is_en) {
            (Self::Off, false) => "Нет",
            (Self::Room, false) => "Комната",
            (Self::Hall, false) => "Зал",
            (Self::Atmosphere, false) => "Атмосфера",
            (Self::Off, true) => "Off",
            (Self::Room, true) => "Room",
            (Self::Hall, true) => "Hall",
            (Self::Atmosphere, true) => "Atmosphere",
        }
    }
}

/// Real-time spatialization + reverb settings pushed lock-free into the audio callback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundEffectsSettings {
    pub spatial: SpatialMode,
    pub reverb: ReverbPreset,
}

/// User-configurable audiophile DSP & output quality settings pushed to the audio engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioQualitySettings {
    /// Use 32-tap Blackman-Harris windowed-sinc polyphase resampler when source rate != DAC rate.
    pub sinc_resampler: bool,
    /// Engage transparent stereo-linked True-Peak soft-knee limiter (-0.25 dBFS ceiling).
    pub true_peak_limiter: bool,
    /// Attempt to open WASAPI output at the track's exact native sample rate (44.1/48/96/192 kHz)
    /// when supported by the audio driver, bypassing resampling altogether.
    pub prefer_native_sample_rate: bool,
    /// Equalize perceived track loudness via ReplayGain / ITU-R BS.1770-4 (EBU R128) integrated LUFS.
    pub loudness_normalization: bool,
    /// Target integrated loudness level when `loudness_normalization` is enabled.
    pub loudness_target: LoudnessTarget,
}

impl Default for AudioQualitySettings {
    fn default() -> Self {
        Self {
            sinc_resampler: true,
            true_peak_limiter: true,
            prefer_native_sample_rate: true,
            loudness_normalization: true,
            loudness_target: LoudnessTarget::Normal,
        }
    }
}

/// Real-time decoded audio stream and hardware output chain metadata displayed in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioFormatInfo {
    pub codec_name: String,
    pub source_sample_rate: u32,
    pub output_sample_rate: u32,
    pub bit_depth: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub channels: u16,
    pub is_lossless: bool,
    pub is_hi_res: bool,
    pub resampler_mode: String,
    pub output_sample_format: String,
    /// Measured integrated loudness in tenths of LUFS (e.g. `-102` = `-10.2 LUFS`).
    #[serde(default)]
    pub loudness_lufs_tenths: Option<i16>,
    /// Applied normalization gain in tenths of dB (e.g. `-38` = `-3.8 dB`).
    #[serde(default)]
    pub normalization_gain_tenths: Option<i16>,
}

impl AudioFormatInfo {
    /// Concise Quiet Precision pill label (e.g. `HI-RES 24/96`, `FLAC 44.1k`, `OPUS 160k`).
    pub fn badge_label(&self) -> String {
        let khz = format_khz(self.source_sample_rate);
        if self.is_hi_res {
            match self.bit_depth {
                Some(bits) => format!("HI-RES {bits}/{khz}"),
                None => format!("HI-RES {khz}k"),
            }
        } else if self.is_lossless {
            match self.bit_depth {
                Some(bits) => format!("{} {bits}/{khz}", self.codec_name),
                None => format!("{} {khz}k", self.codec_name),
            }
        } else if let Some(kbps) = self.bitrate_kbps.filter(|&b| b > 0) {
            format!("{} {kbps}k", self.codec_name)
        } else {
            format!("{} {khz}k", self.codec_name)
        }
    }

    /// Detailed real signal-path breakdown shown on hover (Russian default).
    pub fn tooltip_details(&self) -> String {
        self.tooltip_details_localized(false)
    }

    /// Detailed real signal-path breakdown localized for Russian (`false`) or English (`true`).
    pub fn tooltip_details_localized(&self, english: bool) -> String {
        let src_khz = format_khz(self.source_sample_rate);
        let out_khz = format_khz(self.output_sample_rate);
        let depth_part = match (self.bit_depth, self.bitrate_kbps) {
            (Some(bits), Some(kbps)) if self.is_lossless => {
                format!("{bits}-bit · {kbps} kbps")
            }
            (Some(bits), _) => format!("{bits}-bit"),
            (None, Some(kbps)) => format!("{kbps} kbps"),
            (None, None) => "float".to_owned(),
        };
        let tier = if self.is_hi_res {
            "Hi-Res Lossless"
        } else if self.is_lossless {
            "Lossless"
        } else if english {
            "Stream"
        } else {
            "Поток"
        };
        let resampler = if english && self.resampler_mode.starts_with("Direct") {
            "Direct (no resampling)"
        } else {
            self.resampler_mode.as_str()
        };
        let mut base = format!(
            "{tier} · {} {depth_part} · {src_khz} kHz → {out_khz} kHz WASAPI ({}) · {resampler}",
            self.codec_name, self.output_sample_format
        );
        if let (Some(lufs_t), Some(gain_t)) =
            (self.loudness_lufs_tenths, self.normalization_gain_tenths)
        {
            let lufs = f32::from(lufs_t) / 10.0;
            let gain = f32::from(gain_t) / 10.0;
            base.push_str(&format!(" · {lufs:.1} LUFS ({gain:+.1} dB)"));
        }
        base
    }
}

fn format_khz(hz: u32) -> String {
    if hz.is_multiple_of(1000) {
        format!("{}", hz / 1000)
    } else {
        let khz = f64::from(hz) / 1000.0;
        let s = format!("{khz:.1}");
        s.trim_end_matches(".0").to_owned()
    }
}

/// Queue repeat behavior (aligned with `ytmdesktop`'s `RepeatMode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repeat: Off",
            Self::All => "Repeat: All",
            Self::One => "Repeat: One",
        }
    }
}

/// Media input passed to an [`crate::audio::engine::AudioBackend`].
#[derive(Debug, Clone)]
pub enum AudioSource {
    /// Direct HTTP(S) audio stream URL (resolved via `yt-dlp`), streamed with range requests.
    HttpUrl(String),
    /// Direct local audio file on disk (played natively through Symphonia).
    LocalFile(PathBuf),
    /// In-memory encoded audio bytes (used for deterministic offline testing & local playback).
    Memory {
        bytes: Vec<u8>,
        hint_ext: Option<String>,
    },
}

/// Commands dispatched from the UI/app controller to the dedicated audio engine thread.
#[derive(Debug, Clone)]
pub enum AudioCommand {
    Play {
        track: Track,
        stream_url: String,
    },
    PlaySource {
        track: Track,
        source: AudioSource,
    },
    /// Generation-tagged playback load preventing race conditions during rapid track switching.
    Load {
        generation: u64,
        track: Track,
        source: AudioSource,
    },
    /// Pre-opens, probes, initializes codec/resampler, and pre-decodes ~150ms of startup PCM for
    /// the upcoming track (bounded strictly to 1 prepared track). When `auto_chain` is `true`,
    /// chains sample-accurately onto the active track at EOF for true 0ms gapless playback.
    PrepareNext {
        track: Track,
        source: AudioSource,
        auto_chain: bool,
    },
    /// Releases any pre-decoded next-track session (e.g. when queue head changes or clears).
    ClearPreparedNext,
    Pause,
    Resume,
    TogglePlayPause,
    Stop,
    Seek(Duration),
    /// Sequence-tagged seek preventing UI progress/lyrics flicker back to stale pre-seek position.
    SeekTo {
        position: Duration,
        seq: u64,
    },
    /// Linear UI slider volume in `0.0..=1.0` (mapped logarithmically inside the audio backend).
    SetVolume(f32),
    SetMuted(bool),
    /// Real-time playback speed multiplier (`0.5..=2.0`, default `1.0`).
    SetPlaybackSpeed(f32),
    /// Updates the real-time 10-band biquad peaking equalizer + preamp inside the audio callback.
    SetEq {
        enabled: bool,
        bands: [f32; EQ_BAND_COUNT],
        preamp_db: f32,
    },
    /// Updates audiophile DSP settings (Blackman-Harris Sinc resampler, True-Peak limiter, native DAC rate).
    SetAudioQuality(AudioQualitySettings),
    /// Updates real-time spatial audio (8D/16D) and stereo Freeverb reverb inside the audio callback.
    SetSoundEffects(SoundEffectsSettings),
    Shutdown,
}

/// Events emitted asynchronously from the dedicated audio engine thread back to the UI.
#[derive(Debug, Clone)]
pub enum AudioEvent {
    StateChanged(PlaybackState),
    Progress {
        generation: u64,
        position: Duration,
        duration: Option<Duration>,
    },
    /// Emitted when a track opens (with real decoded codec/rate/bit-depth/DAC chain) or stops (`None`).
    FormatChanged(Option<AudioFormatInfo>),
    /// Emitted at the exact sample boundary when a pre-decoded next track begins playing gaplessly.
    GaplessTransition {
        from_track_id: String,
        to_track_id: String,
        duration: Option<Duration>,
        format_info: Option<AudioFormatInfo>,
    },
    TrackEnded {
        track_id: String,
    },
    VolumeChanged {
        volume: f32,
        muted: bool,
    },
    SpeedChanged(f32),
    Error(String),
}
