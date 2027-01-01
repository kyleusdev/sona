use std::hash::{Hash, Hasher};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{I24, SampleFormat, StreamConfig};
use reqwest::Client as HttpClient;
use rtrb::{Consumer, Producer, RingBuffer};
use stream_download::http::HttpStream;
use stream_download::source::SourceStream;
use stream_download::storage::temp::TempStorageProvider;
use stream_download::{Settings as StreamSettings, StreamDownload};
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions, well_known};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};
use symphonia_opus::OpusDecoder;
use thiserror::Error;
use tokio::sync::mpsc;

use crate::audio::commands::{
    AudioCommand, AudioEvent, AudioFormatInfo, AudioQualitySettings, AudioSource, AudioTelemetry,
    LoudnessTarget, PlaybackState, ReverbPreset, SoundEffectsSettings, SpatialMode,
    sanitize_playback_speed,
};
use crate::audio::dsp::{
    CircularSpatialPanner, StereoFreeverb, TpdfDither, TruePeakLimiter, WindowedSincResampler,
};
use crate::audio::eq::{EQ_BAND_COUNT, TenBandEq};
use crate::audio::loudness::{
    self, LoudnessCache, TrackLoudness, extract_loudness_from_format, gain_db_tenths,
};

/// Interval between progress tick events emitted to the UI while playing (10 Hz fallback;
/// real-time 60 Hz UI reads directly from lock-free `AudioTelemetry`).
const PROGRESS_TICK_INTERVAL: Duration = Duration::from_millis(100);

/// Initial HTTP byte prefetch before starting Symphonia probing (192 KiB).
const STREAM_PREFETCH_BYTES: u64 = 192 * 1024;

/// Ring buffer duration target in seconds (~1.5s of stereo f32 audio -> ~576 KB at 48 kHz).
const RING_BUFFER_SECS: f32 = 1.5;

/// User-Agent sent on direct audio range requests to avoid CDN rejections.
const STREAM_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("Audio device unavailable: {0}")]
    DeviceUnavailable(String),
    #[error("Failed to open stream: {0}")]
    StreamOpen(String),
    #[error("Unsupported audio container or codec: {0}")]
    Unsupported(String),
    #[error("Audio decode failed: {0}")]
    Decode(String),
    #[error("Seek failed: {0}")]
    Seek(String),
    #[error("Audio engine channel closed")]
    ChannelClosed,
}

/// Metadata returned when the backend completes a sample-accurate gapless transition into
/// a previously prepared track.
#[derive(Debug, Clone)]
pub struct GaplessTransitionInfo {
    pub from_track_id: String,
    pub to_track_id: String,
    pub duration: Option<Duration>,
    pub format_info: Option<AudioFormatInfo>,
}

/// Swappable low-level audio playback backend abstraction.
///
/// The default implementation is [`SymphoniaCpalBackend`] (pure-Rust HTTP range streaming +
/// Symphonia + pure-Rust Opus + WASAPI via `cpal`), while tests or future backends (such as
/// `libmpv`) can implement this trait cleanly without touching UI or queue code.
pub trait AudioBackend: Send + 'static {
    /// Opens `source` and begins playback, returning the container's known duration if available.
    fn load_and_play(
        &mut self,
        source: AudioSource,
        duration_hint: Option<Duration>,
    ) -> Result<Option<Duration>, AudioError>;

    /// Pre-opens and pre-decodes startup frames for an upcoming track without interrupting
    /// active playback. Strictly bounded to 1 prepared track at a time.
    fn prepare_next(
        &mut self,
        _track_id: String,
        _source: AudioSource,
        _duration_hint: Option<Duration>,
        _auto_chain: bool,
    ) -> Result<(), AudioError> {
        Ok(())
    }

    /// Drops any prepared next track session.
    fn clear_prepared_next(&mut self) {}

    /// Attempts an instant swap into an already-prepared track matching `track_id`.
    /// Returns `Ok(Some(duration))` when activated, or `Ok(None)` if no matching prepared session exists.
    fn try_activate_prepared(
        &mut self,
        _track_id: &str,
    ) -> Result<Option<Option<Duration>>, AudioError> {
        Ok(None)
    }

    /// Returns transition info once the audio output callback crosses a gapless track boundary.
    fn take_gapless_transition(&mut self) -> Option<GaplessTransitionInfo> {
        None
    }

    fn pause(&mut self) -> Result<(), AudioError>;
    fn resume(&mut self) -> Result<(), AudioError>;
    fn stop(&mut self);

    /// Seeks to `position` and returns the actual seeked position.
    fn seek(&mut self, position: Duration) -> Result<Duration, AudioError>;

    /// Sets linear UI slider volume in `0.0..=1.0` (mapped logarithmically internally).
    fn set_volume(&mut self, linear_volume: f32);
    fn set_muted(&mut self, muted: bool);

    /// Updates the real-time 10-band equalizer state, band gains (dB), and preamp gain (dB).
    fn set_eq(&mut self, _enabled: bool, _bands: [f32; EQ_BAND_COUNT], _preamp_db: f32) {}

    /// Updates audiophile DSP and DAC rate-matching preferences.
    fn set_audio_quality(&mut self, _settings: AudioQualitySettings) {}

    /// Updates real-time spatial audio (8D/16D) and stereo reverb preset.
    fn set_sound_effects(&mut self, _settings: SoundEffectsSettings) {}

    /// Returns real decoded format and active DAC signal-chain metadata for the active track.
    fn format_info(&self) -> Option<AudioFormatInfo> {
        None
    }

    /// Returns an updated [`AudioFormatInfo`] when asynchronous loudness analysis finishes
    /// for the currently playing track.
    fn take_format_update(&mut self) -> Option<AudioFormatInfo> {
        None
    }

    /// Updates real-time playback speed (`0.5..=2.0`, default `1.0`).
    fn set_playback_speed(&mut self, _speed: f32) {}

    /// Returns current playback speed (`1.0` default).
    fn playback_speed(&self) -> f32 {
        1.0
    }

    /// Optional backend-owned lock-free real-time telemetry handle updated directly on the audio
    /// output callback.
    fn telemetry(&self) -> Option<Arc<AudioTelemetry>> {
        None
    }

    fn position(&self) -> Duration;
    fn duration(&self) -> Option<Duration>;
    fn state(&self) -> PlaybackState;

    /// Pumps decoding work into the audio output buffer. Returns `true` when the output buffer is
    /// sufficiently full and the engine thread may sleep briefly.
    fn pump(&mut self) -> Result<bool, AudioError>;

    /// Returns `true` once the decoded track has reached EOF and all buffered audio has finished
    /// playing out to the hardware device.
    fn has_ended(&self) -> bool;
}

/// Converts a linear UI slider value (`0.0..=1.0`) into a perceptual logarithmic amplitude gain.
///
/// Uses a 50 dB dynamic range curve (`10^(-50 * (1 - x) / 20)`), reaching exact silence at `0.0`.
pub fn linear_to_log_gain(linear: f32) -> f32 {
    let clamped = linear.clamp(0.0, 1.0);
    if clamped <= 0.0001 {
        return 0.0;
    }
    const MIN_DB: f32 = -50.0;
    let db = MIN_DB * (1.0 - clamped);
    10.0_f32.powf(db / 20.0)
}

/// Hashable, clonable handoff slot carrying the `AudioEvent` receiver into Iced's
/// `Subscription::run_with` without global statics.
#[derive(Clone)]
pub struct AudioEventSlot(Arc<tokio::sync::Mutex<Option<mpsc::Receiver<AudioEvent>>>>);

impl AudioEventSlot {
    pub fn new(rx: mpsc::Receiver<AudioEvent>) -> Self {
        Self(Arc::new(tokio::sync::Mutex::new(Some(rx))))
    }

    pub async fn take(&self) -> Option<mpsc::Receiver<AudioEvent>> {
        self.0.lock().await.take()
    }
}

impl Hash for AudioEventSlot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl std::fmt::Debug for AudioEventSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioEventSlot").finish_non_exhaustive()
    }
}

/// Non-blocking handle used by the UI and integrations to send commands to the audio thread
/// and read lock-free real-time playback telemetry (exact hardware-played audio position).
#[derive(Debug, Clone)]
pub struct AudioEngineHandle {
    tx: mpsc::Sender<AudioCommand>,
    telemetry: Arc<AudioTelemetry>,
}

impl AudioEngineHandle {
    /// Spawns the production pure-Rust `SymphoniaCpalBackend` on its own dedicated OS thread.
    pub fn spawn(
        initial_volume: f32,
        initial_muted: bool,
    ) -> Result<(Self, mpsc::Receiver<AudioEvent>), AudioError> {
        let backend = SymphoniaCpalBackend::new(initial_volume, initial_muted)?;
        Self::spawn_with_backend(backend, initial_volume, initial_muted)
    }

    /// Spawns the audio engine driver thread around any [`AudioBackend`] implementation.
    pub fn spawn_with_backend<B: AudioBackend>(
        backend: B,
        initial_volume: f32,
        initial_muted: bool,
    ) -> Result<(Self, mpsc::Receiver<AudioEvent>), AudioError> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioCommand>(64);
        let (evt_tx, evt_rx) = mpsc::channel::<AudioEvent>(128);
        let telemetry = backend
            .telemetry()
            .unwrap_or_else(|| Arc::new(AudioTelemetry::new()));
        let loop_telemetry = Arc::clone(&telemetry);

        std::thread::Builder::new()
            .name("sona-audio-engine".to_owned())
            .spawn(move || {
                run_engine_loop(
                    backend,
                    cmd_rx,
                    evt_tx,
                    loop_telemetry,
                    initial_volume,
                    initial_muted,
                );
            })
            .map_err(|err| {
                AudioError::DeviceUnavailable(format!("Failed to spawn audio thread: {err}"))
            })?;

        Ok((
            Self {
                tx: cmd_tx,
                telemetry,
            },
            evt_rx,
        ))
    }

    /// Lock-free real-time audio clock and playback telemetry shared with the audio thread.
    pub fn telemetry(&self) -> &Arc<AudioTelemetry> {
        &self.telemetry
    }

    pub fn try_send(&self, cmd: AudioCommand) -> Result<(), AudioError> {
        self.tx.try_send(cmd).map_err(|_| AudioError::ChannelClosed)
    }

    pub async fn send(&self, cmd: AudioCommand) -> Result<(), AudioError> {
        self.tx
            .send(cmd)
            .await
            .map_err(|_| AudioError::ChannelClosed)
    }
}

/// Core dedicated-thread event & decode loop driving any [`AudioBackend`].
fn run_engine_loop<B: AudioBackend>(
    mut backend: B,
    mut cmd_rx: mpsc::Receiver<AudioCommand>,
    evt_tx: mpsc::Sender<AudioEvent>,
    telemetry: Arc<AudioTelemetry>,
    initial_volume: f32,
    initial_muted: bool,
) {
    let mut current_track_id: Option<String> = None;
    let mut active_generation: u64 = 0;
    let mut volume = initial_volume.clamp(0.0, 1.0);
    let mut muted = initial_muted;
    let mut last_progress_emit = Instant::now();
    let backend_updates_telemetry = backend.telemetry().is_some();

    backend.set_volume(volume);
    backend.set_muted(muted);
    telemetry.set_state(backend.state());
    telemetry.set_playback_speed(backend.playback_speed());

    loop {
        let is_active_decoding = matches!(
            backend.state(),
            PlaybackState::Playing | PlaybackState::Buffering
        );

        // When Stopped or Paused, block on `cmd_rx` so the engine consumes 0% CPU at idle.
        if !is_active_decoding {
            match cmd_rx.blocking_recv() {
                Some(cmd) => {
                    if !handle_command(
                        cmd,
                        &mut backend,
                        &evt_tx,
                        &telemetry,
                        backend_updates_telemetry,
                        &mut current_track_id,
                        &mut active_generation,
                        &mut volume,
                        &mut muted,
                        &mut last_progress_emit,
                    ) {
                        break;
                    }
                }
                None => break,
            }
            continue;
        }

        // While actively playing, drain all queued commands without blocking.
        let mut shutdown = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            if !handle_command(
                cmd,
                &mut backend,
                &evt_tx,
                &telemetry,
                backend_updates_telemetry,
                &mut current_track_id,
                &mut active_generation,
                &mut volume,
                &mut muted,
                &mut last_progress_emit,
            ) {
                shutdown = true;
                break;
            }
        }
        if shutdown {
            break;
        }

        if !matches!(
            backend.state(),
            PlaybackState::Playing | PlaybackState::Buffering
        ) {
            continue;
        }

        // Decode audio packets into the ring buffer.
        match backend.pump() {
            Ok(buffer_healthy) => {
                // Check whether the WASAPI callback crossed a sample-accurate gapless boundary.
                if let Some(mut transition) = backend.take_gapless_transition() {
                    if transition.from_track_id.is_empty() {
                        transition.from_track_id = current_track_id.clone().unwrap_or_default();
                    }
                    current_track_id = Some(transition.to_track_id.clone());
                    telemetry.set_duration(transition.duration);
                    emit_event(
                        &evt_tx,
                        AudioEvent::FormatChanged(transition.format_info.clone()),
                    );
                    emit_event(
                        &evt_tx,
                        AudioEvent::GaplessTransition {
                            from_track_id: transition.from_track_id,
                            to_track_id: transition.to_track_id,
                            duration: transition.duration,
                            format_info: transition.format_info,
                        },
                    );
                    last_progress_emit = Instant::now();
                }

                // Emit updated signal-path format metadata once background loudness analysis finishes.
                if let Some(updated_fmt) = backend.take_format_update() {
                    emit_event(&evt_tx, AudioEvent::FormatChanged(Some(updated_fmt)));
                }

                if !backend_updates_telemetry {
                    telemetry.set_position_us(backend.position().as_micros() as u64);
                    telemetry.set_duration(backend.duration());
                }

                if backend.has_ended() {
                    let ended_id = current_track_id.take();
                    backend.stop();
                    telemetry.set_state(PlaybackState::Stopped);
                    emit_event(&evt_tx, AudioEvent::StateChanged(PlaybackState::Stopped));
                    if let Some(track_id) = ended_id {
                        emit_event(&evt_tx, AudioEvent::TrackEnded { track_id });
                    }
                    continue;
                }

                if last_progress_emit.elapsed() >= PROGRESS_TICK_INTERVAL {
                    last_progress_emit = Instant::now();
                    emit_event(
                        &evt_tx,
                        AudioEvent::Progress {
                            generation: active_generation,
                            position: backend.position(),
                            duration: backend.duration(),
                        },
                    );
                }

                if buffer_healthy {
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
            Err(err) => {
                tracing::error!(error = %err, "Audio playback error");
                current_track_id = None;
                backend.stop();
                telemetry.set_state(PlaybackState::Stopped);
                emit_event(&evt_tx, AudioEvent::StateChanged(PlaybackState::Stopped));
                emit_event(&evt_tx, AudioEvent::Error(err.to_string()));
            }
        }
    }

    backend.stop();
    telemetry.set_state(PlaybackState::Stopped);
    tracing::debug!("Audio engine thread exited cleanly");
}

#[allow(clippy::too_many_arguments)]
fn handle_command<B: AudioBackend>(
    cmd: AudioCommand,
    backend: &mut B,
    evt_tx: &mpsc::Sender<AudioEvent>,
    telemetry: &Arc<AudioTelemetry>,
    backend_updates_telemetry: bool,
    current_track_id: &mut Option<String>,
    active_generation: &mut u64,
    volume: &mut f32,
    muted: &mut bool,
    last_progress_emit: &mut Instant,
) -> bool {
    match cmd {
        AudioCommand::Play { track, stream_url } => handle_play(
            *active_generation,
            track,
            AudioSource::HttpUrl(stream_url),
            backend,
            evt_tx,
            telemetry,
            current_track_id,
            active_generation,
            last_progress_emit,
        ),
        AudioCommand::PlaySource { track, source } => handle_play(
            *active_generation,
            track,
            source,
            backend,
            evt_tx,
            telemetry,
            current_track_id,
            active_generation,
            last_progress_emit,
        ),
        AudioCommand::Load {
            generation,
            track,
            source,
        } => handle_play(
            generation,
            track,
            source,
            backend,
            evt_tx,
            telemetry,
            current_track_id,
            active_generation,
            last_progress_emit,
        ),
        AudioCommand::PrepareNext {
            track,
            source,
            auto_chain,
        } => {
            let hint_duration = track.duration_secs.map(Duration::from_secs);
            if let Err(err) =
                backend.prepare_next(track.id.clone(), source, hint_duration, auto_chain)
            {
                tracing::debug!(track_id = %track.id, error = %err, "Failed to pre-decode next track");
            }
        }
        AudioCommand::ClearPreparedNext => {
            backend.clear_prepared_next();
        }
        AudioCommand::Pause => {
            if let Err(err) = backend.pause() {
                emit_event(evt_tx, AudioEvent::Error(err.to_string()));
            } else {
                let st = backend.state();
                telemetry.set_state(st);
                if !backend_updates_telemetry {
                    telemetry.set_position_us(backend.position().as_micros() as u64);
                }
                emit_event(evt_tx, AudioEvent::StateChanged(st));
            }
        }
        AudioCommand::Resume => {
            if let Err(err) = backend.resume() {
                emit_event(evt_tx, AudioEvent::Error(err.to_string()));
            } else {
                *last_progress_emit = Instant::now();
                let st = backend.state();
                telemetry.set_state(st);
                emit_event(evt_tx, AudioEvent::StateChanged(st));
            }
        }
        AudioCommand::TogglePlayPause => match backend.state() {
            PlaybackState::Playing | PlaybackState::Buffering => {
                if let Err(err) = backend.pause() {
                    emit_event(evt_tx, AudioEvent::Error(err.to_string()));
                } else {
                    let st = backend.state();
                    telemetry.set_state(st);
                    emit_event(evt_tx, AudioEvent::StateChanged(st));
                }
            }
            PlaybackState::Paused => {
                if let Err(err) = backend.resume() {
                    emit_event(evt_tx, AudioEvent::Error(err.to_string()));
                } else {
                    *last_progress_emit = Instant::now();
                    let st = backend.state();
                    telemetry.set_state(st);
                    emit_event(evt_tx, AudioEvent::StateChanged(st));
                }
            }
            _ => {}
        },
        AudioCommand::Stop => {
            *current_track_id = None;
            backend.stop();
            telemetry.set_state(PlaybackState::Stopped);
            telemetry.set_position_us(0);
            emit_event(evt_tx, AudioEvent::FormatChanged(None));
            emit_event(evt_tx, AudioEvent::StateChanged(PlaybackState::Stopped));
        }
        AudioCommand::Seek(target) => match backend.seek(target) {
            Ok(actual) => {
                *last_progress_emit = Instant::now();
                telemetry.set_position_us(actual.as_micros() as u64);
                telemetry.set_duration(backend.duration());
                emit_event(
                    evt_tx,
                    AudioEvent::Progress {
                        generation: *active_generation,
                        position: actual,
                        duration: backend.duration(),
                    },
                );
            }
            Err(err) => {
                tracing::warn!(error = %err, "Audio seek failed");
                emit_event(evt_tx, AudioEvent::Error(err.to_string()));
            }
        },
        AudioCommand::SeekTo {
            position: target,
            seq,
        } => match backend.seek(target) {
            Ok(actual) => {
                *last_progress_emit = Instant::now();
                telemetry.set_position_us(actual.as_micros() as u64);
                telemetry.set_duration(backend.duration());
                telemetry.set_applied_seek_seq(seq);
                emit_event(
                    evt_tx,
                    AudioEvent::Progress {
                        generation: *active_generation,
                        position: actual,
                        duration: backend.duration(),
                    },
                );
            }
            Err(err) => {
                telemetry.set_applied_seek_seq(seq);
                tracing::warn!(error = %err, "Audio seek failed");
                emit_event(evt_tx, AudioEvent::Error(err.to_string()));
            }
        },
        AudioCommand::SetVolume(v) => {
            *volume = v.clamp(0.0, 1.0);
            if *volume > 0.0001 {
                *muted = false;
                backend.set_muted(false);
            }
            backend.set_volume(*volume);
            emit_event(
                evt_tx,
                AudioEvent::VolumeChanged {
                    volume: *volume,
                    muted: *muted,
                },
            );
        }
        AudioCommand::SetMuted(m) => {
            *muted = m;
            backend.set_muted(m);
            emit_event(
                evt_tx,
                AudioEvent::VolumeChanged {
                    volume: *volume,
                    muted: *muted,
                },
            );
        }
        AudioCommand::SetPlaybackSpeed(speed) => {
            let clean = sanitize_playback_speed(speed);
            backend.set_playback_speed(clean);
            telemetry.set_playback_speed(clean);
            emit_event(evt_tx, AudioEvent::SpeedChanged(clean));
        }
        AudioCommand::SetEq {
            enabled,
            bands,
            preamp_db,
        } => {
            backend.set_eq(enabled, bands, preamp_db);
        }
        AudioCommand::SetAudioQuality(settings) => {
            backend.set_audio_quality(settings);
            emit_event(evt_tx, AudioEvent::FormatChanged(backend.format_info()));
        }
        AudioCommand::SetSoundEffects(settings) => {
            backend.set_sound_effects(settings);
        }
        AudioCommand::Shutdown => {
            *current_track_id = None;
            backend.stop();
            telemetry.set_state(PlaybackState::Stopped);
            return false;
        }
    }

    true
}

#[allow(clippy::too_many_arguments)]
fn handle_play<B: AudioBackend>(
    generation: u64,
    track: crate::ytm::models::Track,
    source: AudioSource,
    backend: &mut B,
    evt_tx: &mpsc::Sender<AudioEvent>,
    telemetry: &Arc<AudioTelemetry>,
    current_track_id: &mut Option<String>,
    active_generation: &mut u64,
    last_progress_emit: &mut Instant,
) {
    let hint_duration = track.duration_secs.map(Duration::from_secs);
    *active_generation = generation;
    *current_track_id = Some(track.id.clone());
    telemetry.set_generation(generation);

    // Fast path: if this exact track was already pre-opened & pre-decoded via `PrepareNext`,
    // activate it immediately (<5 ms) without emitting a Loading flicker!
    match backend.try_activate_prepared(&track.id) {
        Ok(Some(actual_duration)) => {
            *last_progress_emit = Instant::now();
            let resolved_dur = actual_duration.or(hint_duration);
            let st = backend.state();
            telemetry.set_state(st);
            telemetry.set_duration(resolved_dur);
            telemetry.set_position_us(0);
            emit_event(evt_tx, AudioEvent::FormatChanged(backend.format_info()));
            emit_event(evt_tx, AudioEvent::StateChanged(st));
            emit_event(
                evt_tx,
                AudioEvent::Progress {
                    generation,
                    position: Duration::ZERO,
                    duration: resolved_dur,
                },
            );
            return;
        }
        Ok(None) => {}
        Err(err) => {
            tracing::debug!(track_id = %track.id, error = %err, "Prepared session activation failed; falling back to fresh load");
        }
    }

    telemetry.set_state(PlaybackState::Loading);
    telemetry.set_position_us(0);
    telemetry.set_duration(hint_duration);
    emit_event(evt_tx, AudioEvent::StateChanged(PlaybackState::Loading));

    match backend.load_and_play(source, hint_duration) {
        Ok(actual_duration) => {
            *last_progress_emit = Instant::now();
            let resolved_dur = actual_duration.or(hint_duration);
            let st = backend.state();
            telemetry.set_state(st);
            telemetry.set_duration(resolved_dur);
            telemetry.set_position_us(0);
            emit_event(evt_tx, AudioEvent::FormatChanged(backend.format_info()));
            emit_event(evt_tx, AudioEvent::StateChanged(st));
            emit_event(
                evt_tx,
                AudioEvent::Progress {
                    generation,
                    position: Duration::ZERO,
                    duration: resolved_dur,
                },
            );
        }
        Err(err) => {
            tracing::error!(track_id = %track.id, error = %err, "Failed to start playback");
            *current_track_id = None;
            backend.stop();
            telemetry.set_state(PlaybackState::Stopped);
            telemetry.set_position_us(0);
            emit_event(evt_tx, AudioEvent::FormatChanged(None));
            emit_event(evt_tx, AudioEvent::StateChanged(PlaybackState::Stopped));
            emit_event(evt_tx, AudioEvent::Error(err.to_string()));
        }
    }
}

fn emit_event(tx: &mpsc::Sender<AudioEvent>, event: AudioEvent) {
    // Non-blocking send prevents a slow UI from ever stalling the audio thread; drop only if full.
    if let Err(err) = tx.try_send(event) {
        tracing::trace!(error = %err, "Audio event channel full or closed");
    }
}

// ============================================================================
// Pure-Rust Production Backend: stream-download + Symphonia + Opus + CPAL
// ============================================================================

/// Shared lock-free atomic state bridging the decode thread and the real-time `cpal` callback.
struct SharedAudioState {
    telemetry: Arc<AudioTelemetry>,
    target_gain_bits: AtomicU32,
    norm_gain_bits: AtomicU32,
    next_norm_gain_bits: AtomicU32,
    norm_track_gen: AtomicU64,
    norm_enabled: AtomicBool,
    norm_target_lufs_bits: AtomicU32,
    playback_speed_bits: AtomicU32,
    paused: AtomicBool,
    flush_requested: AtomicBool,
    eof_reached: AtomicBool,
    drained: AtomicBool,
    device_error: AtomicBool,
    base_position_us: AtomicU64,
    position_epoch: AtomicU64,
    played_frames: AtomicU64,
    /// Number of remaining frames belonging to the outgoing track before a chained gapless track starts.
    pending_gapless_remaining_frames: AtomicU64,
    /// Flipped to `true` by the audio callback at the exact sample where the gapless track starts playing.
    gapless_crossed: AtomicBool,
    eq_enabled: AtomicBool,
    eq_bands_bits: [AtomicU32; EQ_BAND_COUNT],
    eq_preamp_bits: AtomicU32,
    eq_generation: AtomicU64,
    limiter_enabled: AtomicBool,
    spatial_mode: AtomicU8,
    reverb_preset: AtomicU8,
    fx_generation: AtomicU64,
}

impl SharedAudioState {
    fn new(initial_gain: f32) -> Self {
        Self {
            telemetry: Arc::new(AudioTelemetry::new()),
            target_gain_bits: AtomicU32::new(initial_gain.to_bits()),
            norm_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
            next_norm_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
            norm_track_gen: AtomicU64::new(1),
            norm_enabled: AtomicBool::new(true),
            norm_target_lufs_bits: AtomicU32::new(LoudnessTarget::Normal.target_lufs().to_bits()),
            playback_speed_bits: AtomicU32::new(1.0_f32.to_bits()),
            paused: AtomicBool::new(true),
            flush_requested: AtomicBool::new(false),
            eof_reached: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            device_error: AtomicBool::new(false),
            base_position_us: AtomicU64::new(0),
            position_epoch: AtomicU64::new(1),
            played_frames: AtomicU64::new(0),
            pending_gapless_remaining_frames: AtomicU64::new(0),
            gapless_crossed: AtomicBool::new(false),
            eq_enabled: AtomicBool::new(false),
            eq_bands_bits: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            eq_preamp_bits: AtomicU32::new(0.0_f32.to_bits()),
            eq_generation: AtomicU64::new(1),
            limiter_enabled: AtomicBool::new(true),
            spatial_mode: AtomicU8::new(SpatialMode::Off.to_u8()),
            reverb_preset: AtomicU8::new(ReverbPreset::Off.to_u8()),
            fx_generation: AtomicU64::new(1),
        }
    }

    fn set_sound_effects(&self, settings: SoundEffectsSettings) {
        self.spatial_mode
            .store(settings.spatial.to_u8(), Ordering::Relaxed);
        self.reverb_preset
            .store(settings.reverb.to_u8(), Ordering::Relaxed);
        self.fx_generation.fetch_add(1, Ordering::Release);
    }

    fn load_sound_effects(&self) -> SoundEffectsSettings {
        SoundEffectsSettings {
            spatial: SpatialMode::from_u8(self.spatial_mode.load(Ordering::Relaxed)),
            reverb: ReverbPreset::from_u8(self.reverb_preset.load(Ordering::Relaxed)),
        }
    }

    fn set_eq(&self, enabled: bool, bands: [f32; EQ_BAND_COUNT], preamp_db: f32) {
        for (slot, gain) in self.eq_bands_bits.iter().zip(bands) {
            slot.store(gain.to_bits(), Ordering::Relaxed);
        }
        self.eq_preamp_bits
            .store(preamp_db.to_bits(), Ordering::Relaxed);
        self.eq_enabled.store(enabled, Ordering::Relaxed);
        self.eq_generation.fetch_add(1, Ordering::Release);
    }

    fn load_eq(&self) -> (bool, [f32; EQ_BAND_COUNT], f32) {
        let enabled = self.eq_enabled.load(Ordering::Relaxed);
        let bands =
            std::array::from_fn(|i| f32::from_bits(self.eq_bands_bits[i].load(Ordering::Relaxed)));
        let preamp_db = f32::from_bits(self.eq_preamp_bits.load(Ordering::Relaxed));
        (enabled, bands, preamp_db)
    }

    fn set_gain(&self, gain: f32) {
        self.target_gain_bits
            .store(gain.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn target_gain(&self) -> f32 {
        f32::from_bits(self.target_gain_bits.load(Ordering::Relaxed))
    }

    fn set_norm_gain(&self, gain: f32) {
        let clamped = if gain.is_finite() {
            gain.clamp(0.10, 3.0)
        } else {
            1.0
        };
        self.norm_gain_bits
            .store(clamped.to_bits(), Ordering::Release);
    }

    fn target_norm_gain(&self) -> f32 {
        f32::from_bits(self.norm_gain_bits.load(Ordering::Acquire))
    }

    fn set_next_norm_gain(&self, gain: f32) {
        let clamped = if gain.is_finite() {
            gain.clamp(0.10, 3.0)
        } else {
            1.0
        };
        self.next_norm_gain_bits
            .store(clamped.to_bits(), Ordering::Release);
    }

    fn next_norm_gain(&self) -> f32 {
        f32::from_bits(self.next_norm_gain_bits.load(Ordering::Acquire))
    }

    fn bump_norm_track_gen(&self) -> u64 {
        self.norm_track_gen
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn norm_track_gen(&self) -> u64 {
        self.norm_track_gen.load(Ordering::Acquire)
    }

    fn set_loudness_settings(&self, enabled: bool, target: LoudnessTarget) {
        self.norm_enabled.store(enabled, Ordering::Release);
        self.norm_target_lufs_bits
            .store(target.target_lufs().to_bits(), Ordering::Release);
    }

    fn loudness_target_from_bits(&self) -> LoudnessTarget {
        let lufs = f32::from_bits(self.norm_target_lufs_bits.load(Ordering::Acquire));
        if lufs <= -16.0 {
            LoudnessTarget::Quiet
        } else if lufs >= -12.5 {
            LoudnessTarget::Loud
        } else {
            LoudnessTarget::Normal
        }
    }

    fn set_playback_speed(&self, speed: f32) {
        let clean = sanitize_playback_speed(speed);
        self.playback_speed_bits
            .store(clean.to_bits(), Ordering::Release);
        self.telemetry.set_playback_speed(clean);
    }

    fn playback_speed(&self) -> f32 {
        f32::from_bits(self.playback_speed_bits.load(Ordering::Acquire))
    }

    fn reset_position_us(&self, base_us: u64) {
        self.base_position_us.store(base_us, Ordering::Release);
        self.played_frames.store(0, Ordering::Release);
        self.telemetry.set_position_us(base_us);
        self.position_epoch.fetch_add(1, Ordering::AcqRel);
    }
}

struct OutputPipeline {
    /// Must remain alive for the audio output stream to continue playing.
    _stream: cpal::Stream,
    producer: Producer<f32>,
    output_sample_rate: u32,
    output_channels: usize,
    ring_capacity_samples: usize,
    sample_format_label: &'static str,
}

struct ActiveTrackSession {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    duration: Option<Duration>,
    source_sample_rate: u32,
    source_channels: usize,
    source_path: Option<PathBuf>,
    loudness: Option<TrackLoudness>,
    format_info: AudioFormatInfo,
    resampler: WindowedSincResampler,
    pcm_scratch: Vec<f32>,
    pending_output: Vec<f32>,
    pending_offset: usize,
    /// Leading output frames to discard after a keyframe/cluster seek so playback and synced
    /// lyrics land with sub-10ms accuracy on WebM/Opus, MP3, and M4A streams.
    seek_discard_frames: usize,
}

struct PreparedTrackSession {
    app_track_id: String,
    auto_chain: bool,
    output_sample_rate: u32,
    output_channels: usize,
    session: ActiveTrackSession,
}

/// Pure-Rust audiophile playback backend combining:
/// - `stream-download` (`TempStorageProvider` + HTTP range requests for instant seeking)
/// - `symphonia 0.6` (`mkv`/WebM, `isomp4`/M4A/ALAC, FLAC, WAV, AIFF, AAC, Vorbis, MP3, Ogg)
/// - `symphonia-opus` (100% safe pure-Rust RFC 6716 Opus decoder)
/// - 32-tap Blackman-Harris windowed-sinc polyphase resampler + `f64` 10-band EQ + True-Peak limiter
/// - `cpal` (Windows WASAPI `F32`/`I32`/`I24`/`I16` + 16-bit TPDF dither) + `rtrb` lock-free ring buffer
/// - Single-slot pre-decoded next-track preparation for sample-accurate 0ms gapless playback
pub struct SymphoniaCpalBackend {
    rt: tokio::runtime::Runtime,
    http_client: HttpClient,
    codecs: CodecRegistry,
    shared: Arc<SharedAudioState>,
    loudness_cache: Arc<Mutex<LoudnessCache>>,
    loudness_tx: std_mpsc::SyncSender<(PathBuf, Option<u64>)>,
    pending_loudness: Arc<Mutex<Option<(u64, TrackLoudness)>>>,
    pending_format_update: Option<AudioFormatInfo>,
    output: Option<OutputPipeline>,
    session: Option<ActiveTrackSession>,
    /// Retained while the previous track's final ring-buffer tail drains during a gapless handoff,
    /// so seeking before the boundary stays on the outgoing track instead of corrupting identity.
    outgoing_session: Option<ActiveTrackSession>,
    prepared_next: Option<PreparedTrackSession>,
    pending_gapless_info: Option<GaplessTransitionInfo>,
    quality: AudioQualitySettings,
    linear_volume: f32,
    muted: bool,
    state: PlaybackState,
}

impl SymphoniaCpalBackend {
    pub fn new(initial_volume: f32, initial_muted: bool) -> Result<Self, AudioError> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| AudioError::StreamOpen(format!("Audio runtime init failed: {err}")))?;

        let http_client = HttpClient::builder()
            .user_agent(STREAM_USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|err| AudioError::StreamOpen(format!("HTTP client init failed: {err}")))?;

        let mut codecs = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut codecs);
        codecs.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);

        let linear_volume = initial_volume.clamp(0.0, 1.0);
        let initial_gain = if initial_muted {
            0.0
        } else {
            linear_to_log_gain(linear_volume)
        };

        let shared = Arc::new(SharedAudioState::new(initial_gain));
        let loudness_cache = Arc::new(Mutex::new(LoudnessCache::default()));
        let pending_loudness: Arc<Mutex<Option<(u64, TrackLoudness)>>> = Arc::new(Mutex::new(None));
        let (loudness_tx, loudness_rx) = std_mpsc::sync_channel::<(PathBuf, Option<u64>)>(4);

        // Single dedicated background thread (0% CPU when idle) measuring ITU-R BS.1770-4
        // integrated loudness for uncached local/cached files without blocking audio decoding.
        let worker_shared = Arc::clone(&shared);
        let worker_cache = Arc::clone(&loudness_cache);
        let worker_pending = Arc::clone(&pending_loudness);
        let _ = std::thread::Builder::new()
            .name("sona-loudness".to_owned())
            .spawn(move || {
                while let Ok((path, opt_gen)) = loudness_rx.recv() {
                    if let Some(expected_gen) = opt_gen
                        && worker_shared.norm_track_gen() != expected_gen
                    {
                        continue;
                    }

                    let cached = worker_cache
                        .lock()
                        .ok()
                        .and_then(|mut c| c.get_for_path(&path));

                    let measured = cached.or_else(|| {
                        let cancel = opt_gen.map(|g| (&worker_shared.norm_track_gen, g));
                        let result = loudness::analyze_audio_file(&path, cancel)?;
                        if let Ok(mut c) = worker_cache.lock() {
                            c.insert_for_path(&path, result);
                            c.save_if_dirty();
                        }
                        Some(result)
                    });

                    if let (Some(expected_gen), Some(meas)) = (opt_gen, measured)
                        && worker_shared.norm_track_gen() == expected_gen
                    {
                        if worker_shared.norm_enabled.load(Ordering::Acquire) {
                            let target = worker_shared.loudness_target_from_bits();
                            let (lin, _) = meas.normalization_gain(target);
                            worker_shared.set_norm_gain(lin);
                        }
                        if let Ok(mut slot) = worker_pending.lock() {
                            *slot = Some((expected_gen, meas));
                        }
                    }
                }
            });

        Ok(Self {
            rt,
            http_client,
            codecs,
            shared,
            loudness_cache,
            loudness_tx,
            pending_loudness,
            pending_format_update: None,
            output: None,
            session: None,
            outgoing_session: None,
            prepared_next: None,
            pending_gapless_info: None,
            quality: AudioQualitySettings::default(),
            linear_volume,
            muted: initial_muted,
            state: PlaybackState::Stopped,
        })
    }

    fn apply_loudness_to_format(&self, fmt: &mut AudioFormatInfo, loudness: Option<TrackLoudness>) {
        if let Some(meas) = loudness {
            fmt.loudness_lufs_tenths = meas.lufs_tenths();
            if self.quality.loudness_normalization {
                let (_, applied_db) = meas.normalization_gain(self.quality.loudness_target);
                fmt.normalization_gain_tenths = gain_db_tenths(applied_db);
            } else {
                fmt.normalization_gain_tenths = None;
            }
        } else {
            fmt.loudness_lufs_tenths = None;
            fmt.normalization_gain_tenths = None;
        }
    }

    fn effective_norm_gain_for(&self, loudness: Option<TrackLoudness>) -> f32 {
        if !self.quality.loudness_normalization {
            return 1.0;
        }
        loudness
            .map(|l| l.normalization_gain(self.quality.loudness_target).0)
            .unwrap_or(1.0)
    }

    fn lookup_cached_loudness(&self, path: &std::path::Path) -> Option<TrackLoudness> {
        self.loudness_cache
            .lock()
            .ok()
            .and_then(|mut c| c.get_for_path(path))
    }

    fn record_cached_loudness(&self, path: &std::path::Path, loudness: TrackLoudness) {
        if let Ok(mut c) = self.loudness_cache.lock() {
            c.insert_for_path(path, loudness);
            c.save_if_dirty();
        }
    }

    fn ensure_output_pipeline(
        &mut self,
        preferred_rate: Option<u32>,
    ) -> Result<&mut OutputPipeline, AudioError> {
        if self.shared.device_error.swap(false, Ordering::AcqRel) {
            tracing::warn!("Audio output device reported an error; rebuilding output stream");
            self.output = None;
        }

        let desired_rate = if self.quality.prefer_native_sample_rate {
            preferred_rate
        } else {
            None
        };

        // Rebuild output stream cleanly when native sample-rate matching requests a different DAC rate,
        // without opening/dropping a duplicate default stream when the driver doesn't support `target_hz`.
        if let (Some(current), Some(target_hz)) = (&self.output, desired_rate)
            && current.output_sample_rate != target_hz
            && cpal_supports_sample_rate(target_hz)
        {
            self.output = None;
            self.output = Some(build_cpal_output(
                Arc::clone(&self.shared),
                Some(target_hz),
            )?);
        }

        if self.output.is_none() {
            self.output = Some(build_cpal_output(Arc::clone(&self.shared), desired_rate)?);
        }

        self.output
            .as_mut()
            .ok_or_else(|| AudioError::DeviceUnavailable("Output stream unavailable".to_owned()))
    }

    #[allow(clippy::type_complexity)]
    fn open_media_source(
        &self,
        source: AudioSource,
    ) -> Result<(Box<dyn MediaSource>, Hint, Option<u64>), AudioError> {
        match source {
            AudioSource::HttpUrl(url_str) => {
                let url = url_str
                    .parse::<reqwest::Url>()
                    .map_err(|err| AudioError::StreamOpen(format!("Invalid stream URL: {err}")))?;

                let client = self.http_client.clone();
                let (reader, content_length, content_type) = self.rt.block_on(async move {
                    let http_stream = HttpStream::new(client, url).await.map_err(|err| {
                        AudioError::StreamOpen(format!("HTTP stream error: {err}"))
                    })?;

                    let content_len = http_stream.content_length().final_value();
                    let mime = http_stream.content_type().clone();

                    let settings = StreamSettings::default().prefetch_bytes(STREAM_PREFETCH_BYTES);
                    let storage = TempStorageProvider::with_prefix("sona-audio-");
                    let download = StreamDownload::from_stream(http_stream, storage, settings)
                        .await
                        .map_err(|err| {
                            AudioError::StreamOpen(format!("Stream download init failed: {err}"))
                        })?;

                    Ok::<_, AudioError>((download, content_len, mime))
                })?;

                let mut hint = Hint::new();
                if let Some(ct) = content_type {
                    let mime = format!("{}/{}", ct.r#type, ct.subtype);
                    hint.mime_type(&mime);
                    match ct.subtype.as_str() {
                        "webm" => {
                            hint.with_extension("webm");
                        }
                        "mp4" | "m4a" | "x-m4a" => {
                            hint.with_extension("mp4");
                        }
                        "ogg" | "opus" => {
                            hint.with_extension("ogg");
                        }
                        "mpeg" => {
                            hint.with_extension("mp3");
                        }
                        _ => {}
                    }
                }

                Ok((
                    Box::new(SeekableStreamSource::new(reader, content_length)),
                    hint,
                    content_length,
                ))
            }
            AudioSource::LocalFile(path) => {
                let byte_len = std::fs::metadata(&path).ok().map(|m| m.len());
                let file = std::fs::File::open(&path).map_err(|err| {
                    AudioError::StreamOpen(format!("Could not open {}: {err}", path.display()))
                })?;
                let mut hint = Hint::new();
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    hint.with_extension(ext);
                }
                Ok((Box::new(file), hint, byte_len))
            }
            AudioSource::Memory { bytes, hint_ext } => {
                let byte_len = Some(bytes.len() as u64);
                let mut hint = Hint::new();
                if let Some(ext) = hint_ext {
                    hint.with_extension(&ext);
                }
                Ok((Box::new(Cursor::new(bytes)), hint, byte_len))
            }
        }
    }

    fn update_effective_gain(&self) {
        let gain = if self.muted {
            0.0
        } else {
            linear_to_log_gain(self.linear_volume)
        };
        self.shared.set_gain(gain);
    }

    fn flush_output_ring(&self) {
        self.shared.flush_requested.store(true, Ordering::Release);
        if self.output.is_none() {
            self.shared.flush_requested.store(false, Ordering::Release);
            return;
        }
        // Wait for the real-time CPAL callback (typically 5–10 ms period) to acknowledge
        // and drain stale samples before pushing newly decoded audio.
        let deadline = Instant::now() + Duration::from_millis(120);
        while self.shared.flush_requested.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        // Never leave `flush_requested` armed after timeout, or a delayed callback could wipe
        // newly loaded/seeked samples pushed right after this returns.
        if self.shared.flush_requested.swap(false, Ordering::AcqRel) {
            tracing::warn!("Audio callback flush ack timed out; clearing armed flush flag");
        }
    }

    /// Probes, decodes startup PCM (~150ms, ~58 KB), and constructs a ready-to-play
    /// [`ActiveTrackSession`] without disturbing active audio output.
    fn build_track_session(
        &self,
        source: AudioSource,
        duration_hint: Option<Duration>,
        output_rate: u32,
        output_channels: usize,
        output_fmt_label: &'static str,
        predecode_ms: u32,
    ) -> Result<ActiveTrackSession, AudioError> {
        let source_path = match &source {
            AudioSource::LocalFile(p) => Some(p.clone()),
            _ => None,
        };
        let (media_source, hint, source_bytes) = self.open_media_source(source)?;
        let mss = MediaSourceStream::new(media_source, Default::default());

        let mut format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|err| AudioError::Unsupported(format!("Container probe failed: {err}")))?;

        let tagged_loudness = extract_loudness_from_format(format.as_mut());
        let resolved_loudness = tagged_loudness.or_else(|| {
            source_path
                .as_ref()
                .and_then(|p| self.lookup_cached_loudness(p))
        });
        if let (Some(p), Some(l)) = (&source_path, tagged_loudness) {
            self.record_cached_loudness(p, l);
        }
        if resolved_loudness.is_none()
            && let Some(p) = source_path.clone()
        {
            let _ = self.loudness_tx.try_send((p, None));
        }

        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| AudioError::Unsupported("No audio track found in stream".to_owned()))?;

        let track_id = track.id;
        let time_base = track.time_base;
        let container_duration = match (track.time_base, track.duration) {
            (Some(tb), Some(dur)) => tb.calc_duration(dur).map(symphonia_time_to_duration),
            _ => None,
        };
        let duration = container_duration.or(duration_hint);

        let codec_params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| AudioError::Unsupported("Missing audio codec parameters".to_owned()))?
            .clone();

        let source_sample_rate = codec_params.sample_rate.unwrap_or(48_000);
        let source_channels = codec_params
            .channels
            .as_ref()
            .map(|c| c.count())
            .unwrap_or(2)
            .max(1);
        let bit_depth = codec_params
            .bits_per_sample
            .or(codec_params.bits_per_coded_sample)
            .filter(|&b| b > 0 && b <= 64);

        let mut decoder = self
            .codecs
            .make_audio_decoder(&codec_params, &AudioDecoderOptions::default())
            .map_err(|err| AudioError::Unsupported(format!("Codec init failed: {err}")))?;

        let mut resampler = WindowedSincResampler::new(
            source_sample_rate,
            output_rate,
            self.quality.sinc_resampler,
        );
        let mut format_info = build_audio_format_info(
            codec_params.codec,
            source_sample_rate,
            output_rate,
            bit_depth,
            source_bytes,
            duration,
            source_channels as u16,
            resampler.is_passthrough(),
            resampler.is_high_quality(),
            output_fmt_label,
        );
        self.apply_loudness_to_format(&mut format_info, resolved_loudness);

        let mut pcm_scratch = Vec::with_capacity(8192);
        let mut pending_output = Vec::with_capacity(8192 * output_channels);

        // Pre-decode a tiny bounded startup burst (~150ms) so activation / gapless chaining
        // immediately feeds ready PCM with zero decode latency.
        if predecode_ms > 0 {
            let target_samples = ((output_rate as usize) * (predecode_ms as usize) / 1000)
                .saturating_mul(output_channels)
                .min(48_000 * output_channels);
            for _ in 0..12 {
                if pending_output.len() >= target_samples {
                    break;
                }
                match format.next_packet() {
                    Ok(Some(packet)) => {
                        if packet.track_id != track_id {
                            continue;
                        }
                        if let Ok(buf) = decoder.decode(&packet)
                            && buf.frames() > 0
                        {
                            let decoded_channels = buf.spec().channels().count().max(1);
                            pcm_scratch.clear();
                            buf.copy_to_vec_interleaved::<f32>(&mut pcm_scratch);
                            resampler.process_interleaved(
                                &pcm_scratch,
                                decoded_channels,
                                output_channels,
                                &mut pending_output,
                            );
                        }
                    }
                    _ => break,
                }
            }
        }

        Ok(ActiveTrackSession {
            format,
            decoder,
            track_id,
            time_base,
            duration,
            source_sample_rate,
            source_channels,
            source_path,
            loudness: resolved_loudness,
            format_info,
            resampler,
            pcm_scratch,
            pending_output,
            pending_offset: 0,
            seek_discard_frames: 0,
        })
    }

    /// Chains a prepared next session seamlessly behind the active track's remaining ring buffer
    /// frames for sample-accurate 0ms gapless playback. Returns `true` if chained!
    fn try_chain_prepared_next(&mut self) -> bool {
        let (out_sr, out_ch) = match self.output.as_ref() {
            Some(o) => (o.output_sample_rate, o.output_channels),
            None => return false,
        };
        if self.pending_gapless_info.is_some() {
            return false;
        }
        let compatible = self.prepared_next.as_ref().is_some_and(|p| {
            p.auto_chain && p.output_sample_rate == out_sr && p.output_channels == out_ch
        });
        if !compatible {
            return false;
        }
        let Some(mut prepared) = self.prepared_next.take() else {
            return false;
        };

        // Pick up background loudness measurement completed during `prepare_next`.
        if prepared.session.loudness.is_none()
            && let Some(ref p) = prepared.session.source_path
        {
            prepared.session.loudness = self.lookup_cached_loudness(p);
        }
        self.apply_loudness_to_format(&mut prepared.session.format_info, prepared.session.loudness);
        let next_norm_gain = self.effective_norm_gain_for(prepared.session.loudness);
        self.shared.set_next_norm_gain(next_norm_gain);
        let next_gen = self.shared.bump_norm_track_gen();
        if prepared.session.loudness.is_none()
            && let Some(p) = prepared.session.source_path.clone()
        {
            let _ = self.loudness_tx.try_send((p, Some(next_gen)));
        }

        let Some(output) = self.output.as_mut() else {
            return false;
        };

        let buffered_samples = output
            .ring_capacity_samples
            .saturating_sub(output.producer.slots());
        let buffered_frames = (buffered_samples / output.output_channels.max(1)).max(1) as u64;
        self.shared
            .pending_gapless_remaining_frames
            .store(buffered_frames, Ordering::Release);
        self.shared.gapless_crossed.store(false, Ordering::Release);

        self.pending_gapless_info = Some(GaplessTransitionInfo {
            from_track_id: String::new(),
            to_track_id: prepared.app_track_id.clone(),
            duration: prepared.session.duration,
            format_info: Some(prepared.session.format_info.clone()),
        });

        // Push pre-decoded startup PCM straight behind the outgoing track's final sample.
        if prepared.session.pending_offset < prepared.session.pending_output.len() {
            let written = push_samples(
                &mut output.producer,
                &prepared.session.pending_output[prepared.session.pending_offset..],
                output.output_channels,
            );
            prepared.session.pending_offset += written;
            if prepared.session.pending_offset >= prepared.session.pending_output.len() {
                prepared.session.pending_output.clear();
                prepared.session.pending_offset = 0;
            }
        }

        tracing::info!(
            to_track_id = %prepared.app_track_id,
            buffered_frames,
            "Gaplessly chained pre-decoded next track onto active audio buffer"
        );
        self.outgoing_session = self.session.take();
        self.session = Some(prepared.session);
        true
    }
}

impl AudioBackend for SymphoniaCpalBackend {
    fn load_and_play(
        &mut self,
        source: AudioSource,
        duration_hint: Option<Duration>,
    ) -> Result<Option<Duration>, AudioError> {
        self.stop();

        let source_path = match &source {
            AudioSource::LocalFile(p) => Some(p.clone()),
            _ => None,
        };
        let (media_source, hint, source_bytes) = self.open_media_source(source)?;
        let mss = MediaSourceStream::new(media_source, Default::default());

        let mut format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|err| AudioError::Unsupported(format!("Container probe failed: {err}")))?;

        let tagged_loudness = extract_loudness_from_format(format.as_mut());
        let resolved_loudness = tagged_loudness.or_else(|| {
            source_path
                .as_ref()
                .and_then(|p| self.lookup_cached_loudness(p))
        });
        if let (Some(p), Some(l)) = (&source_path, tagged_loudness) {
            self.record_cached_loudness(p, l);
        }

        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| AudioError::Unsupported("No audio track found in stream".to_owned()))?;

        let track_id = track.id;
        let time_base = track.time_base;
        let container_duration = match (track.time_base, track.duration) {
            (Some(tb), Some(dur)) => tb.calc_duration(dur).map(symphonia_time_to_duration),
            _ => None,
        };
        let duration = container_duration.or(duration_hint);

        let codec_params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| AudioError::Unsupported("Missing audio codec parameters".to_owned()))?
            .clone();

        let source_sample_rate = codec_params.sample_rate.unwrap_or(48_000);
        let source_channels = codec_params
            .channels
            .as_ref()
            .map(|c| c.count())
            .unwrap_or(2)
            .max(1);
        let bit_depth = codec_params
            .bits_per_sample
            .or(codec_params.bits_per_coded_sample)
            .filter(|&b| b > 0 && b <= 64);

        let decoder = self
            .codecs
            .make_audio_decoder(&codec_params, &AudioDecoderOptions::default())
            .map_err(|err| AudioError::Unsupported(format!("Codec init failed: {err}")))?;

        let high_quality_resampler = self.quality.sinc_resampler;
        let output = self.ensure_output_pipeline(Some(source_sample_rate))?;
        let output_rate = output.output_sample_rate;
        let output_channels = output.output_channels;
        let output_fmt_label = output.sample_format_label;

        let resampler =
            WindowedSincResampler::new(source_sample_rate, output_rate, high_quality_resampler);
        let mut format_info = build_audio_format_info(
            codec_params.codec,
            source_sample_rate,
            output_rate,
            bit_depth,
            source_bytes,
            duration,
            source_channels as u16,
            resampler.is_passthrough(),
            resampler.is_high_quality(),
            output_fmt_label,
        );
        self.apply_loudness_to_format(&mut format_info, resolved_loudness);

        let norm_gen = self.shared.bump_norm_track_gen();
        let initial_norm_gain = self.effective_norm_gain_for(resolved_loudness);
        self.shared.set_norm_gain(initial_norm_gain);
        self.shared.set_next_norm_gain(1.0);
        if resolved_loudness.is_none()
            && let Some(p) = source_path.clone()
        {
            let _ = self.loudness_tx.try_send((p, Some(norm_gen)));
        }

        // Reset shared playback counters & flush any stale samples before pushing new audio.
        self.shared.paused.store(true, Ordering::Release);
        self.flush_output_ring();
        self.shared.eof_reached.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        self.shared.telemetry.set_sample_rate(output_rate);
        self.shared.telemetry.set_duration(duration);
        self.shared.reset_position_us(0);

        self.session = Some(ActiveTrackSession {
            format,
            decoder,
            track_id,
            time_base,
            duration,
            source_sample_rate,
            source_channels,
            source_path,
            loudness: resolved_loudness,
            format_info: format_info.clone(),
            resampler,
            pcm_scratch: Vec::with_capacity(8192),
            pending_output: Vec::with_capacity(8192 * output_channels),
            pending_offset: 0,
            seek_discard_frames: 0,
        });

        self.state = PlaybackState::Playing;
        self.update_effective_gain();

        // Pre-fill a small burst before unpausing WASAPI so playback starts smoothly without underrun.
        let _ = self.pump();
        self.shared.paused.store(false, Ordering::Release);

        tracing::info!(
            codec = %format_info.codec_name,
            bit_depth = ?format_info.bit_depth,
            bitrate_kbps = ?format_info.bitrate_kbps,
            source_rate = source_sample_rate,
            source_channels,
            output_rate,
            output_channels,
            output_format = output_fmt_label,
            resampler = %format_info.resampler_mode,
            duration_secs = duration.map(|d| d.as_secs()),
            "Started native audio playback"
        );

        Ok(duration)
    }

    fn prepare_next(
        &mut self,
        track_id: String,
        source: AudioSource,
        duration_hint: Option<Duration>,
        auto_chain: bool,
    ) -> Result<(), AudioError> {
        if self
            .prepared_next
            .as_ref()
            .is_some_and(|p| p.app_track_id == track_id && p.auto_chain == auto_chain)
        {
            return Ok(());
        }
        let (output_rate, output_channels, output_fmt_label) = match &self.output {
            Some(out) => (
                out.output_sample_rate,
                out.output_channels,
                out.sample_format_label,
            ),
            None => (48_000, 2, "32-bit float"),
        };
        let session = self.build_track_session(
            source,
            duration_hint,
            output_rate,
            output_channels,
            output_fmt_label,
            150,
        )?;
        self.prepared_next = Some(PreparedTrackSession {
            app_track_id: track_id,
            auto_chain,
            output_sample_rate: output_rate,
            output_channels,
            session,
        });
        Ok(())
    }

    fn clear_prepared_next(&mut self) {
        self.prepared_next = None;
    }

    fn try_activate_prepared(
        &mut self,
        track_id: &str,
    ) -> Result<Option<Option<Duration>>, AudioError> {
        if !self
            .prepared_next
            .as_ref()
            .is_some_and(|p| p.app_track_id == track_id)
        {
            return Ok(None);
        }
        let Some(mut prepared) = self.prepared_next.take() else {
            return Ok(None);
        };

        self.stop();

        let source_rate = prepared.session.source_sample_rate;
        let output = self.ensure_output_pipeline(Some(source_rate))?;
        let output_rate = output.output_sample_rate;
        let output_channels = output.output_channels;
        let output_fmt_label = output.sample_format_label;

        // If native DAC rate/channel count changed after preparation, discard pre-decoded PCM,
        // rewind the container back to 0 so the first ~150 ms is never dropped, and rebuild resampler.
        if output_rate != prepared.output_sample_rate || output_channels != prepared.output_channels
        {
            let rewind_ok = prepared
                .session
                .format
                .seek(
                    SeekMode::Coarse,
                    SeekTo::Time {
                        time: Time::ZERO,
                        track_id: Some(prepared.session.track_id),
                    },
                )
                .is_ok();
            if !rewind_ok {
                return Ok(None);
            }
            prepared.session.decoder.reset();
            prepared.session.pending_output.clear();
            prepared.session.pending_offset = 0;
            prepared.session.resampler =
                WindowedSincResampler::new(source_rate, output_rate, self.quality.sinc_resampler);
            prepared.session.format_info.output_sample_rate = output_rate;
            prepared.session.format_info.output_sample_format = output_fmt_label.to_owned();
            prepared.session.format_info.resampler_mode = resampler_mode_label(
                prepared.session.resampler.is_passthrough(),
                prepared.session.resampler.is_high_quality(),
            )
            .to_owned();
        }

        if prepared.session.loudness.is_none()
            && let Some(ref p) = prepared.session.source_path
        {
            prepared.session.loudness = self.lookup_cached_loudness(p);
        }
        self.apply_loudness_to_format(&mut prepared.session.format_info, prepared.session.loudness);

        let norm_gen = self.shared.bump_norm_track_gen();
        let initial_norm_gain = self.effective_norm_gain_for(prepared.session.loudness);
        self.shared.set_norm_gain(initial_norm_gain);
        self.shared.set_next_norm_gain(1.0);
        if prepared.session.loudness.is_none()
            && let Some(p) = prepared.session.source_path.clone()
        {
            let _ = self.loudness_tx.try_send((p, Some(norm_gen)));
        }

        let duration = prepared.session.duration;
        self.shared.paused.store(true, Ordering::Release);
        self.flush_output_ring();
        self.shared.eof_reached.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        self.shared.telemetry.set_sample_rate(output_rate);
        self.shared.telemetry.set_duration(duration);
        self.shared.reset_position_us(0);

        self.session = Some(prepared.session);
        self.state = PlaybackState::Playing;
        self.update_effective_gain();

        let _ = self.pump();
        self.shared.paused.store(false, Ordering::Release);
        tracing::info!(
            track_id,
            "Activated pre-decoded track session instantaneously"
        );
        Ok(Some(duration))
    }

    fn take_gapless_transition(&mut self) -> Option<GaplessTransitionInfo> {
        if self.shared.gapless_crossed.swap(false, Ordering::AcqRel) {
            self.outgoing_session = None;
            self.pending_gapless_info.take()
        } else {
            None
        }
    }

    fn pause(&mut self) -> Result<(), AudioError> {
        if self.session.is_some() {
            self.shared.paused.store(true, Ordering::Release);
            self.state = PlaybackState::Paused;
        }
        Ok(())
    }

    fn resume(&mut self) -> Result<(), AudioError> {
        if self.session.is_some() {
            self.shared.paused.store(false, Ordering::Release);
            self.state = PlaybackState::Playing;
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.shared.bump_norm_track_gen();
        self.shared.set_norm_gain(1.0);
        self.shared.set_next_norm_gain(1.0);
        if let Ok(mut slot) = self.pending_loudness.lock() {
            *slot = None;
        }
        self.pending_format_update = None;
        self.shared.paused.store(true, Ordering::Release);
        self.shared.flush_requested.store(true, Ordering::Release);
        self.shared.eof_reached.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        self.shared
            .pending_gapless_remaining_frames
            .store(0, Ordering::Release);
        self.shared.gapless_crossed.store(false, Ordering::Release);
        self.shared.reset_position_us(0);
        self.shared.telemetry.analysis_tap().clear();
        self.pending_gapless_info = None;
        self.outgoing_session = None;
        self.session = None;
        self.state = PlaybackState::Stopped;
    }

    fn seek(&mut self, position: Duration) -> Result<Duration, AudioError> {
        // If we are still draining the outgoing track's ring-buffer tail before a queued
        // gapless boundary, restore the outgoing track so seeking applies to the track shown in UI.
        let cancel_pending_gapless =
            self.outgoing_session.is_some() && !self.shared.gapless_crossed.load(Ordering::Acquire);
        if cancel_pending_gapless {
            self.session = self.outgoing_session.take();
            self.shared
                .pending_gapless_remaining_frames
                .store(0, Ordering::Release);
            self.pending_gapless_info = None;
        } else {
            self.outgoing_session = None;
        }

        let session = self
            .session
            .as_mut()
            .ok_or_else(|| AudioError::Seek("No active track to seek".to_owned()))?;

        let clamped = match session.duration {
            Some(total) if position > total => total,
            _ => position,
        };

        let target_time = Time::try_new(clamped.as_secs() as i64, clamped.subsec_nanos())
            .ok_or_else(|| AudioError::Seek("Seek position out of range".to_owned()))?;

        // Prefer sample-accurate seeking for crisp lyrics synchronization; fall back to Coarse
        // for containers that do not support accurate index seeks.
        let seeked = session
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: target_time,
                    track_id: Some(session.track_id),
                },
            )
            .or_else(|_| {
                session.format.seek(
                    SeekMode::Coarse,
                    SeekTo::Time {
                        time: target_time,
                        track_id: Some(session.track_id),
                    },
                )
            })
            .map_err(|err| AudioError::Seek(err.to_string()))?;

        session.decoder.reset();
        session.resampler.reset();
        session.pending_output.clear();
        session.pending_offset = 0;

        let actual = session
            .time_base
            .and_then(|tb| tb.calc_time(seeked.actual_ts))
            .map(symphonia_time_to_duration)
            .unwrap_or(clamped);

        // When a container seeks to an earlier keyframe/cluster (common in WebM/Opus & MP3),
        // trim decoded frames up to `clamped` (capped at 8s) so clicking a lyric line lands on
        // the exact millisecond instead of jumping 2–5 seconds earlier.
        let output_rate = self
            .output
            .as_ref()
            .map(|o| o.output_sample_rate)
            .unwrap_or(48_000);
        let delta = clamped.saturating_sub(actual);
        let resolved_actual =
            if delta > Duration::from_millis(20) && delta <= Duration::from_secs(8) {
                session.seek_discard_frames =
                    (delta.as_secs_f64() * f64::from(output_rate)).round() as usize;
                clamped
            } else {
                session.seek_discard_frames = 0;
                actual
            };

        self.flush_output_ring();
        self.shared.eof_reached.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        if cancel_pending_gapless {
            self.shared
                .pending_gapless_remaining_frames
                .store(0, Ordering::Release);
            self.shared.gapless_crossed.store(false, Ordering::Release);
            self.pending_gapless_info = None;
        }
        self.shared
            .reset_position_us(resolved_actual.as_micros() as u64);

        Ok(resolved_actual)
    }

    fn set_volume(&mut self, linear_volume: f32) {
        self.linear_volume = linear_volume.clamp(0.0, 1.0);
        self.update_effective_gain();
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.update_effective_gain();
    }

    fn set_eq(&mut self, enabled: bool, bands: [f32; EQ_BAND_COUNT], preamp_db: f32) {
        self.shared.set_eq(enabled, bands, preamp_db);
    }

    fn set_sound_effects(&mut self, settings: SoundEffectsSettings) {
        self.shared.set_sound_effects(settings);
    }

    fn set_audio_quality(&mut self, settings: AudioQualitySettings) {
        let resampler_changed = self.quality.sinc_resampler != settings.sinc_resampler;
        let loudness_changed = self.quality.loudness_normalization
            != settings.loudness_normalization
            || self.quality.loudness_target != settings.loudness_target;
        self.quality = settings;
        self.shared
            .limiter_enabled
            .store(settings.true_peak_limiter, Ordering::Release);
        self.shared
            .set_loudness_settings(settings.loudness_normalization, settings.loudness_target);

        if resampler_changed
            && let (Some(session), Some(output)) = (&mut self.session, &self.output)
        {
            session.resampler = WindowedSincResampler::new(
                session.source_sample_rate,
                output.output_sample_rate,
                settings.sinc_resampler,
            );
            session.format_info.resampler_mode = resampler_mode_label(
                session.resampler.is_passthrough(),
                session.resampler.is_high_quality(),
            )
            .to_owned();
        }

        if loudness_changed {
            let active_loudness = self.session.as_ref().and_then(|s| s.loudness);
            let new_norm_gain = self.effective_norm_gain_for(active_loudness);
            self.shared.set_norm_gain(new_norm_gain);
            if let Some(session) = &mut self.session {
                let l = session.loudness;
                if let Some(meas) = l {
                    session.format_info.loudness_lufs_tenths = meas.lufs_tenths();
                    if settings.loudness_normalization {
                        let (_, db) = meas.normalization_gain(settings.loudness_target);
                        session.format_info.normalization_gain_tenths = gain_db_tenths(db);
                    } else {
                        session.format_info.normalization_gain_tenths = None;
                    }
                }
            }
        }
    }

    fn format_info(&self) -> Option<AudioFormatInfo> {
        self.session.as_ref().map(|s| s.format_info.clone())
    }

    fn take_format_update(&mut self) -> Option<AudioFormatInfo> {
        self.pending_format_update.take()
    }

    fn set_playback_speed(&mut self, speed: f32) {
        self.shared.set_playback_speed(speed);
    }

    fn playback_speed(&self) -> f32 {
        self.shared.playback_speed()
    }

    fn telemetry(&self) -> Option<Arc<AudioTelemetry>> {
        Some(Arc::clone(&self.shared.telemetry))
    }

    fn position(&self) -> Duration {
        let pos = self.shared.telemetry.position();
        match self.duration() {
            Some(total) if pos > total => total,
            _ => pos,
        }
    }

    fn duration(&self) -> Option<Duration> {
        self.session.as_ref().and_then(|s| s.duration)
    }

    fn state(&self) -> PlaybackState {
        self.state
    }

    fn pump(&mut self) -> Result<bool, AudioError> {
        // Harvest finished background loudness analysis for the active track (non-blocking).
        if let Ok(mut slot) = self.pending_loudness.try_lock()
            && let Some((gen_id, meas)) = slot.take()
            && gen_id == self.shared.norm_track_gen()
            && let Some(session) = &mut self.session
        {
            session.loudness = Some(meas);
            let enabled = self.quality.loudness_normalization;
            let target = self.quality.loudness_target;
            session.format_info.loudness_lufs_tenths = meas.lufs_tenths();
            session.format_info.normalization_gain_tenths = if enabled {
                let (_, db) = meas.normalization_gain(target);
                gain_db_tenths(db)
            } else {
                None
            };
            self.pending_format_update = Some(session.format_info.clone());
        }

        // Recover cleanly if Windows audio output device changed or disconnected.
        if self.shared.device_error.load(Ordering::Acquire) {
            let preferred_rate = self.session.as_ref().map(|s| s.source_sample_rate);
            self.ensure_output_pipeline(preferred_rate)?;
            if let (Some(session), Some(output)) = (&mut self.session, &self.output) {
                session.resampler = WindowedSincResampler::new(
                    session.source_sample_rate,
                    output.output_sample_rate,
                    self.quality.sinc_resampler,
                );
                session.format_info.output_sample_rate = output.output_sample_rate;
                session.format_info.output_sample_format = output.sample_format_label.to_owned();
                session.format_info.resampler_mode = resampler_mode_label(
                    session.resampler.is_passthrough(),
                    session.resampler.is_high_quality(),
                )
                .to_owned();
            }
        }

        let (Some(session), Some(output)) = (self.session.as_mut(), self.output.as_mut()) else {
            return Ok(true);
        };

        // First push any leftover output samples from the previous decoded packet.
        if session.pending_offset < session.pending_output.len() {
            let written = push_samples(
                &mut output.producer,
                &session.pending_output[session.pending_offset..],
                output.output_channels,
            );
            session.pending_offset += written;
            if session.pending_offset < session.pending_output.len() {
                return Ok(true);
            }
            session.pending_output.clear();
            session.pending_offset = 0;
        }

        if self.shared.eof_reached.load(Ordering::Acquire) {
            return Ok(true);
        }

        // Decode up to a small bounded batch of packets per pump iteration so commands stay snappy
        // and high playback speeds (up to 2.0x) never underrun the ring buffer. While trimming
        // frames after a coarse keyframe seek, allow a deeper burst so trimming finishes in ~2–5ms.
        let max_packets = if session.seek_discard_frames > 0 {
            160
        } else {
            10
        };
        let target_free_threshold = output.ring_capacity_samples / 3;

        for _ in 0..max_packets {
            if session.seek_discard_frames == 0 && output.producer.slots() < target_free_threshold {
                return Ok(true);
            }

            let packet = match session.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => {
                    if self.try_chain_prepared_next() {
                        return Ok(false);
                    }
                    self.shared.eof_reached.store(true, Ordering::Release);
                    return Ok(true);
                }
                Err(SymphoniaError::IoError(err)) if err.kind() == io::ErrorKind::UnexpectedEof => {
                    if self.try_chain_prepared_next() {
                        return Ok(false);
                    }
                    self.shared.eof_reached.store(true, Ordering::Release);
                    return Ok(true);
                }
                Err(SymphoniaError::ResetRequired) => {
                    session.decoder.reset();
                    continue;
                }
                Err(err) => {
                    return Err(AudioError::Decode(format!("Demux error: {err}")));
                }
            };

            if packet.track_id != session.track_id {
                continue;
            }

            let decoded = match session.decoder.decode(&packet) {
                Ok(buf) => buf,
                Err(SymphoniaError::DecodeError(msg)) => {
                    tracing::debug!(error = msg, "Skipped corrupt audio packet");
                    continue;
                }
                Err(SymphoniaError::IoError(err)) if err.kind() == io::ErrorKind::UnexpectedEof => {
                    self.shared.eof_reached.store(true, Ordering::Release);
                    return Ok(true);
                }
                Err(err) => {
                    return Err(AudioError::Decode(format!("Decode error: {err}")));
                }
            };

            let frames = decoded.frames();
            if frames == 0 {
                continue;
            }

            let spec = decoded.spec();
            let decoded_rate = spec.rate();
            let decoded_channels = spec.channels().count().max(1);
            if decoded_rate != session.source_sample_rate {
                session.source_sample_rate = decoded_rate;
                session.resampler = WindowedSincResampler::new(
                    decoded_rate,
                    output.output_sample_rate,
                    self.quality.sinc_resampler,
                );
                session.format_info.source_sample_rate = decoded_rate;
                session.format_info.resampler_mode = resampler_mode_label(
                    session.resampler.is_passthrough(),
                    session.resampler.is_high_quality(),
                )
                .to_owned();
            }
            session.source_channels = decoded_channels;

            session.pcm_scratch.clear();
            decoded.copy_to_vec_interleaved::<f32>(&mut session.pcm_scratch);

            // Convert source channels -> stereo -> Sinc-resampled stereo -> output device channels.
            session.pending_output.clear();
            session.pending_offset = 0;

            session.resampler.process_interleaved(
                &session.pcm_scratch,
                decoded_channels,
                output.output_channels,
                &mut session.pending_output,
            );

            if session.seek_discard_frames > 0 {
                let produced_frames = session.pending_output.len() / output.output_channels.max(1);
                let drop_frames = session.seek_discard_frames.min(produced_frames);
                session.seek_discard_frames -= drop_frames;
                let drop_samples = drop_frames * output.output_channels;
                if drop_samples >= session.pending_output.len() {
                    session.pending_output.clear();
                    session.pending_offset = 0;
                    continue;
                }
                session.pending_offset = drop_samples;
            }

            let written = push_samples(
                &mut output.producer,
                &session.pending_output[session.pending_offset..],
                output.output_channels,
            );
            session.pending_offset += written;
            if session.pending_offset < session.pending_output.len() {
                return Ok(true);
            }
            session.pending_output.clear();
            session.pending_offset = 0;
        }

        let healthy = output.producer.slots() < (output.ring_capacity_samples / 2);
        Ok(healthy)
    }

    fn has_ended(&self) -> bool {
        self.shared.eof_reached.load(Ordering::Acquire)
            && self.shared.drained.load(Ordering::Acquire)
    }
}

fn push_samples(producer: &mut Producer<f32>, samples: &[f32], channels: usize) -> usize {
    if samples.is_empty() {
        return 0;
    }
    let ch = channels.max(1);
    let available = (producer.slots().min(samples.len()) / ch) * ch;
    if available == 0 {
        return 0;
    }
    if let Ok(mut chunk) = producer.write_chunk_uninit(available) {
        let (first, second) = chunk.as_mut_slices();
        let first_len = first.len();
        for (dst, &src) in first.iter_mut().zip(&samples[..first_len]) {
            dst.write(src);
        }
        for (dst, &src) in second.iter_mut().zip(&samples[first_len..available]) {
            dst.write(src);
        }
        // SAFETY: Every element in `0..available` was initialized above.
        unsafe { chunk.commit_all() };
        available
    } else {
        0
    }
}

fn cpal_supports_sample_rate(target_rate: u32) -> bool {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        return false;
    };
    let Ok(ranges) = device.supported_output_configs() else {
        return false;
    };
    ranges.into_iter().any(|r| {
        r.min_sample_rate() <= target_rate
            && target_rate <= r.max_sample_rate()
            && matches!(
                r.sample_format(),
                SampleFormat::F32
                    | SampleFormat::I32
                    | SampleFormat::I24
                    | SampleFormat::I16
                    | SampleFormat::U16
            )
    })
}

/// Builds a CPAL WASAPI output stream consuming `f32` samples from a lock-free `rtrb` ring buffer.
///
/// When `preferred_sample_rate` is provided, queries `supported_output_configs()` to select a
/// native hardware rate matching the track (preferring `F32 > I32 > I24 > I16`) and gracefully
/// falls back to the device's default shared config if unavailable.
fn build_cpal_output(
    shared: Arc<SharedAudioState>,
    preferred_sample_rate: Option<u32>,
) -> Result<OutputPipeline, AudioError> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| {
        AudioError::DeviceUnavailable("No default audio output device".to_owned())
    })?;

    let default_cfg = device
        .default_output_config()
        .map_err(|err| AudioError::DeviceUnavailable(err.to_string()))?;

    let default_channels = default_cfg.channels();
    let mut chosen_format = default_cfg.sample_format();
    let mut chosen_cfg: StreamConfig = default_cfg.into();

    if let Some(target_rate) = preferred_sample_rate
        && target_rate != chosen_cfg.sample_rate
        && let Ok(ranges) = device.supported_output_configs()
    {
        let format_rank = |fmt: SampleFormat| -> u8 {
            match fmt {
                SampleFormat::F32 => 5,
                SampleFormat::I32 => 4,
                SampleFormat::I24 => 3,
                SampleFormat::I16 => 2,
                SampleFormat::U16 => 1,
                _ => 0,
            }
        };
        let best = ranges
            .filter(|r| {
                r.min_sample_rate() <= target_rate
                    && target_rate <= r.max_sample_rate()
                    && format_rank(r.sample_format()) > 0
            })
            .max_by_key(|r| {
                let exact_ch = u8::from(r.channels() == default_channels);
                let stereo_pref = u8::from(r.channels() == 2);
                (exact_ch, stereo_pref, format_rank(r.sample_format()))
            });
        if let Some(range) = best {
            let candidate = range.with_sample_rate(target_rate);
            chosen_format = candidate.sample_format();
            chosen_cfg = candidate.into();
        }
    }

    match open_output_pipeline_for_config(&device, chosen_format, chosen_cfg, Arc::clone(&shared)) {
        Ok(pipe) => Ok(pipe),
        Err(err) if preferred_sample_rate.is_some() => {
            tracing::debug!(
                error = %err,
                "Native sample-rate config rejected by driver; falling back to default WASAPI config"
            );
            open_output_pipeline_for_config(
                &device,
                default_cfg.sample_format(),
                default_cfg.into(),
                shared,
            )
        }
        Err(err) => Err(err),
    }
}

fn open_output_pipeline_for_config(
    device: &cpal::Device,
    sample_format: SampleFormat,
    stream_cfg: StreamConfig,
    shared: Arc<SharedAudioState>,
) -> Result<OutputPipeline, AudioError> {
    let output_sample_rate = stream_cfg.sample_rate;
    let output_channels = usize::from(stream_cfg.channels).max(1);

    let ring_capacity_frames = ((output_sample_rate as f32) * RING_BUFFER_SECS) as usize;
    let min_frames = 16_384_usize.div_ceil(output_channels);
    let ring_capacity_samples = ring_capacity_frames.max(min_frames) * output_channels;
    let (producer, consumer) = RingBuffer::<f32>::new(ring_capacity_samples);

    let err_shared = Arc::clone(&shared);
    let error_callback = move |err: cpal::Error| {
        tracing::error!(error = %err, "CPAL output stream error");
        err_shared.device_error.store(true, Ordering::Release);
    };

    let (stream, sample_format_label) = match sample_format {
        SampleFormat::F32 => (
            build_typed_output_stream::<f32>(
                device,
                stream_cfg,
                consumer,
                shared,
                output_channels,
                false,
                error_callback,
            )?,
            "32-bit float",
        ),
        SampleFormat::I32 => (
            build_typed_output_stream::<i32>(
                device,
                stream_cfg,
                consumer,
                shared,
                output_channels,
                false,
                error_callback,
            )?,
            "32-bit PCM",
        ),
        SampleFormat::I24 => (
            build_typed_output_stream::<I24>(
                device,
                stream_cfg,
                consumer,
                shared,
                output_channels,
                false,
                error_callback,
            )?,
            "24-bit PCM",
        ),
        SampleFormat::I16 => (
            build_typed_output_stream::<i16>(
                device,
                stream_cfg,
                consumer,
                shared,
                output_channels,
                true,
                error_callback,
            )?,
            "16-bit PCM",
        ),
        SampleFormat::U16 => (
            build_typed_output_stream::<u16>(
                device,
                stream_cfg,
                consumer,
                shared,
                output_channels,
                true,
                error_callback,
            )?,
            "16-bit PCM",
        ),
        other => {
            return Err(AudioError::DeviceUnavailable(format!(
                "Unsupported output sample format: {other:?}"
            )));
        }
    };

    stream.play().map_err(|err| {
        AudioError::DeviceUnavailable(format!("Failed to start output stream: {err}"))
    })?;

    Ok(OutputPipeline {
        _stream: stream,
        producer,
        output_sample_rate,
        output_channels,
        ring_capacity_samples,
        sample_format_label,
    })
}

fn build_typed_output_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut consumer: Consumer<f32>,
    shared: Arc<SharedAudioState>,
    channels: usize,
    apply_16bit_dither: bool,
    error_callback: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, AudioError>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut current_gain = shared.target_gain();
    let mut current_norm_gain = shared.target_norm_gain();
    let mut eq = TenBandEq::new(config.sample_rate);
    let mut applied_eq_gen = 0u64;
    let mut spatial = CircularSpatialPanner::new(config.sample_rate);
    let mut reverb = StereoFreeverb::new(config.sample_rate);
    let mut applied_fx_gen = 0u64;
    let mut limiter = TruePeakLimiter::new(
        config.sample_rate,
        shared.limiter_enabled.load(Ordering::Acquire),
    );
    let mut dither = TpdfDither::default();
    let output_rate_f64 = f64::from(config.sample_rate.max(1));
    let mut tracked_epoch = shared.position_epoch.load(Ordering::Acquire);
    let mut consumed_source_frames: f64 = 0.0;

    // Zero-allocation fractional-phase speed interpolator state (up to 8 channels).
    const MAX_CH: usize = 8;
    let ch_used = channels.min(MAX_CH);
    let mut prev_frame = [0.0_f32; MAX_CH];
    let mut curr_frame = [0.0_f32; MAX_CH];
    let mut has_interpolator = false;
    let mut phase: f64 = 0.0;

    // Smooth gain slew (~5 ms @ 48 kHz) eliminates clicks/pops on mute or rapid slider drags.
    const GAIN_STEP: f32 = 0.004;
    // Gentle normalization gain slew (~120 ms @ 48 kHz) keeps live toggle / async LUFS arrival inaudible.
    const NORM_GAIN_STEP: f32 = 0.00025;

    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                // Handle seek / stop flush immediately inside the audio callback.
                if shared.flush_requested.swap(false, Ordering::AcqRel) {
                    let slots = consumer.slots();
                    if let Ok(chunk) = consumer.read_chunk(slots) {
                        chunk.commit_all();
                    }
                    eq.reset();
                    spatial.reset();
                    reverb.reset();
                    limiter.reset();
                    shared.telemetry.analysis_tap().clear();
                    has_interpolator = false;
                    phase = 0.0;
                    consumed_source_frames = 0.0;
                    current_norm_gain = shared.target_norm_gain();
                    tracked_epoch = shared.position_epoch.load(Ordering::Acquire);
                }

                let cur_epoch = shared.position_epoch.load(Ordering::Acquire);
                if cur_epoch != tracked_epoch {
                    tracked_epoch = cur_epoch;
                    consumed_source_frames = 0.0;
                    phase = 0.0;
                    has_interpolator = false;
                }

                // Refresh 10-band biquad coefficients, spatial/reverb & limiter toggle lock-free.
                let latest_gen = shared.eq_generation.load(Ordering::Acquire);
                if latest_gen != applied_eq_gen {
                    let (enabled, bands, preamp_db) = shared.load_eq();
                    eq.configure_with_preamp(enabled, &bands, preamp_db);
                    applied_eq_gen = latest_gen;
                }
                let latest_fx_gen = shared.fx_generation.load(Ordering::Acquire);
                if latest_fx_gen != applied_fx_gen {
                    let fx = shared.load_sound_effects();
                    spatial.set_mode(fx.spatial);
                    reverb.set_preset(fx.reverb);
                    applied_fx_gen = latest_fx_gen;
                }
                limiter.set_enabled(shared.limiter_enabled.load(Ordering::Relaxed));

                if shared.paused.load(Ordering::Acquire) {
                    for sample in data.iter_mut() {
                        *sample = T::EQUILIBRIUM;
                    }
                    return;
                }

                let target_gain = shared.target_gain();
                let target_norm_gain = shared.target_norm_gain();
                let speed = f64::from(shared.playback_speed()).clamp(0.5, 2.0);
                // Re-enter the zero-overhead bit-exact unity fast path once playback speed returns to 1.0x.
                if (speed - 1.0).abs() < 0.001 && has_interpolator && phase < 0.01 {
                    has_interpolator = false;
                    phase = 0.0;
                }
                let unity_speed = (speed - 1.0).abs() < 0.001 && !has_interpolator;
                let mut produced_any = false;
                let mut popped_frames: u64 = 0;

                for frame in data.chunks_exact_mut(channels) {
                    // Per-frame smooth volume & normalization gain interpolation.
                    let diff = target_gain - current_gain;
                    if diff.abs() <= GAIN_STEP {
                        current_gain = target_gain;
                    } else {
                        current_gain += diff.signum() * GAIN_STEP;
                    }
                    let norm_diff = target_norm_gain - current_norm_gain;
                    if norm_diff.abs() <= NORM_GAIN_STEP {
                        current_norm_gain = target_norm_gain;
                    } else {
                        current_norm_gain += norm_diff.signum() * NORM_GAIN_STEP;
                    }
                    let gain_f64 = f64::from(current_gain);
                    let norm_f64 = f64::from(current_norm_gain);

                    let mut process_stereo_dsp = |raw_l: f32, raw_r: f32| -> (f32, f32) {
                        let safe_l = if raw_l.is_finite() { raw_l } else { 0.0 };
                        let safe_r = if raw_r.is_finite() { raw_r } else { 0.0 };
                        let eq_l = eq.process_sample_f64(0, f64::from(safe_l) * norm_f64);
                        let eq_r = if channels >= 2 {
                            eq.process_sample_f64(1, f64::from(safe_r) * norm_f64)
                        } else {
                            eq_l
                        };
                        let (sp_l, sp_r) = spatial.process_stereo(eq_l, eq_r);
                        let (rv_l, rv_r) = reverb.process_stereo(sp_l, sp_r);
                        let (lim_l, lim_r) =
                            limiter.process_stereo(rv_l * gain_f64, rv_r * gain_f64);
                        let out_l = if apply_16bit_dither {
                            dither.apply_16bit(lim_l as f32)
                        } else {
                            lim_l as f32
                        };
                        let out_r = if apply_16bit_dither {
                            dither.apply_16bit(lim_r as f32)
                        } else {
                            lim_r as f32
                        };
                        (out_l, out_r)
                    };

                    if unity_speed {
                        if consumer.slots() >= channels {
                            let mut raw_frame = [0.0_f32; MAX_CH];
                            for ch_idx in 0..channels {
                                let raw = consumer.pop().unwrap_or(0.0);
                                let safe = if raw.is_finite() { raw } else { 0.0 };
                                if ch_idx < ch_used {
                                    curr_frame[ch_idx] = safe;
                                    raw_frame[ch_idx] = safe;
                                }
                            }
                            let (out_l, out_r) = process_stereo_dsp(
                                raw_frame[0],
                                if channels >= 2 {
                                    raw_frame[1]
                                } else {
                                    raw_frame[0]
                                },
                            );

                            frame[0] = T::from_sample(out_l);
                            if channels >= 2 {
                                frame[1] = T::from_sample(out_r);
                                for (idx, slot) in frame.iter_mut().enumerate().skip(2) {
                                    let aux = if idx < ch_used {
                                        (raw_frame[idx] * current_norm_gain * current_gain)
                                            .clamp(-1.0, 1.0)
                                    } else {
                                        0.0
                                    };
                                    *slot = T::from_sample(aux);
                                }
                                shared
                                    .telemetry
                                    .analysis_tap()
                                    .push_sample((out_l + out_r) * 0.5);
                            } else {
                                shared.telemetry.analysis_tap().push_sample(out_l);
                            }

                            consumed_source_frames += 1.0;
                            popped_frames += 1;
                            produced_any = true;
                        } else {
                            for ch in frame.iter_mut() {
                                *ch = T::EQUILIBRIUM;
                            }
                        }
                    } else {
                        // Variable playback speed (`0.5x..=2.0x`) via fractional-phase linear
                        // interpolation: every `speed` source frame consumed advances track time
                        // by exact source duration regardless of speed changes!
                        if !has_interpolator {
                            if consumer.slots() >= channels {
                                prev_frame = curr_frame;
                                for slot in curr_frame.iter_mut().take(ch_used) {
                                    let raw = consumer.pop().unwrap_or(0.0);
                                    *slot = if raw.is_finite() { raw } else { 0.0 };
                                }
                                for _ in ch_used..channels {
                                    let _ = consumer.pop();
                                }
                                popped_frames += 1;
                                consumed_source_frames += 1.0;
                                phase = 0.0;
                                has_interpolator = true;
                            } else {
                                for ch in frame.iter_mut() {
                                    *ch = T::EQUILIBRIUM;
                                }
                                continue;
                            }
                        }

                        phase += speed;
                        let mut underrun = false;
                        while phase >= 1.0 {
                            if consumer.slots() >= channels {
                                prev_frame = curr_frame;
                                for slot in curr_frame.iter_mut().take(ch_used) {
                                    let raw = consumer.pop().unwrap_or(0.0);
                                    *slot = if raw.is_finite() { raw } else { 0.0 };
                                }
                                for _ in ch_used..channels {
                                    let _ = consumer.pop();
                                }
                                phase -= 1.0;
                                popped_frames += 1;
                                consumed_source_frames += 1.0;
                            } else {
                                phase = 1.0;
                                underrun = true;
                                break;
                            }
                        }

                        if underrun {
                            for ch in frame.iter_mut() {
                                *ch = T::EQUILIBRIUM;
                            }
                        } else {
                            let frac = phase as f32;
                            let raw_l = prev_frame[0] + (curr_frame[0] - prev_frame[0]) * frac;
                            let raw_r = if ch_used >= 2 {
                                prev_frame[1] + (curr_frame[1] - prev_frame[1]) * frac
                            } else {
                                raw_l
                            };
                            let (out_l, out_r) = process_stereo_dsp(raw_l, raw_r);

                            frame[0] = T::from_sample(out_l);
                            if channels >= 2 {
                                frame[1] = T::from_sample(out_r);
                                for slot in frame.iter_mut().skip(2) {
                                    *slot = T::EQUILIBRIUM;
                                }
                                shared
                                    .telemetry
                                    .analysis_tap()
                                    .push_sample((out_l + out_r) * 0.5);
                            } else {
                                shared.telemetry.analysis_tap().push_sample(out_l);
                            }
                            produced_any = true;
                        }
                    }
                }

                if popped_frames > 0 {
                    shared
                        .played_frames
                        .fetch_add(popped_frames, Ordering::Relaxed);

                    let pending_gap = shared
                        .pending_gapless_remaining_frames
                        .load(Ordering::Acquire);
                    if pending_gap > 0 {
                        if popped_frames >= pending_gap {
                            let overshoot = popped_frames - pending_gap;
                            shared
                                .pending_gapless_remaining_frames
                                .store(0, Ordering::Release);
                            shared.base_position_us.store(0, Ordering::Release);
                            let next_norm = shared.next_norm_gain();
                            shared.set_norm_gain(next_norm);
                            consumed_source_frames = overshoot as f64;
                            shared.gapless_crossed.store(true, Ordering::Release);
                        } else {
                            shared
                                .pending_gapless_remaining_frames
                                .store(pending_gap - popped_frames, Ordering::Release);
                        }
                    }
                }

                if produced_any {
                    let base_us = shared.base_position_us.load(Ordering::Acquire);
                    let exact_frames =
                        consumed_source_frames + if has_interpolator { phase } else { 0.0 };
                    let played_us = (exact_frames * 1_000_000.0 / output_rate_f64) as u64;
                    shared
                        .telemetry
                        .set_position_us(base_us.saturating_add(played_us));
                } else if shared.eof_reached.load(Ordering::Acquire) && consumer.slots() < channels
                {
                    shared.drained.store(true, Ordering::Release);
                }
            },
            error_callback,
            None,
        )
        .map_err(|err| {
            AudioError::DeviceUnavailable(format!("Failed to build output stream: {err}"))
        })
}

fn resampler_mode_label(passthrough: bool, high_quality: bool) -> &'static str {
    if passthrough {
        "Direct (без ресемплинга)"
    } else if high_quality {
        "Sinc 32-tap Blackman-Harris"
    } else {
        "Linear"
    }
}

#[allow(clippy::too_many_arguments)]
fn build_audio_format_info(
    codec: AudioCodecId,
    source_sample_rate: u32,
    output_sample_rate: u32,
    bit_depth: Option<u32>,
    source_bytes: Option<u64>,
    duration: Option<Duration>,
    channels: u16,
    passthrough: bool,
    high_quality_resampler: bool,
    output_sample_format: &str,
) -> AudioFormatInfo {
    let (codec_name, is_lossless) = classify_audio_codec(codec);
    let bitrate_kbps = match (source_bytes, duration) {
        (Some(bytes), Some(dur)) if dur.as_secs_f64() > 0.5 => {
            let kbps = ((bytes as f64 * 8.0) / (dur.as_secs_f64() * 1000.0)).round() as u32;
            (kbps > 0 && kbps < 20_000).then_some(kbps)
        }
        _ => None,
    };
    let is_hi_res =
        is_lossless && (bit_depth.is_some_and(|b| b >= 24) || source_sample_rate > 48_000);

    AudioFormatInfo {
        codec_name: codec_name.to_owned(),
        source_sample_rate,
        output_sample_rate,
        bit_depth,
        bitrate_kbps,
        channels,
        is_lossless,
        is_hi_res,
        resampler_mode: resampler_mode_label(passthrough, high_quality_resampler).to_owned(),
        output_sample_format: output_sample_format.to_owned(),
        loudness_lufs_tenths: None,
        normalization_gain_tenths: None,
    }
}

fn classify_audio_codec(codec: AudioCodecId) -> (&'static str, bool) {
    match codec {
        well_known::CODEC_ID_FLAC => ("FLAC", true),
        well_known::CODEC_ID_ALAC => ("ALAC", true),
        well_known::CODEC_ID_WAVPACK => ("WV", true),
        well_known::CODEC_ID_OPUS => ("OPUS", false),
        well_known::CODEC_ID_AAC => ("AAC", false),
        well_known::CODEC_ID_MP3 => ("MP3", false),
        well_known::CODEC_ID_VORBIS => ("VORBIS", false),
        well_known::CODEC_ID_PCM_S32LE
        | well_known::CODEC_ID_PCM_S32LE_PLANAR
        | well_known::CODEC_ID_PCM_S32BE
        | well_known::CODEC_ID_PCM_S32BE_PLANAR
        | well_known::CODEC_ID_PCM_S24LE
        | well_known::CODEC_ID_PCM_S24LE_PLANAR
        | well_known::CODEC_ID_PCM_S24BE
        | well_known::CODEC_ID_PCM_S24BE_PLANAR
        | well_known::CODEC_ID_PCM_S16LE
        | well_known::CODEC_ID_PCM_S16LE_PLANAR
        | well_known::CODEC_ID_PCM_S16BE
        | well_known::CODEC_ID_PCM_S16BE_PLANAR
        | well_known::CODEC_ID_PCM_S8
        | well_known::CODEC_ID_PCM_S8_PLANAR
        | well_known::CODEC_ID_PCM_U32LE
        | well_known::CODEC_ID_PCM_U32LE_PLANAR
        | well_known::CODEC_ID_PCM_U32BE
        | well_known::CODEC_ID_PCM_U32BE_PLANAR
        | well_known::CODEC_ID_PCM_U24LE
        | well_known::CODEC_ID_PCM_U24LE_PLANAR
        | well_known::CODEC_ID_PCM_U24BE
        | well_known::CODEC_ID_PCM_U24BE_PLANAR
        | well_known::CODEC_ID_PCM_U16LE
        | well_known::CODEC_ID_PCM_U16LE_PLANAR
        | well_known::CODEC_ID_PCM_U16BE
        | well_known::CODEC_ID_PCM_U16BE_PLANAR
        | well_known::CODEC_ID_PCM_U8
        | well_known::CODEC_ID_PCM_U8_PLANAR
        | well_known::CODEC_ID_PCM_F32LE
        | well_known::CODEC_ID_PCM_F32LE_PLANAR
        | well_known::CODEC_ID_PCM_F32BE
        | well_known::CODEC_ID_PCM_F32BE_PLANAR
        | well_known::CODEC_ID_PCM_F64LE
        | well_known::CODEC_ID_PCM_F64LE_PLANAR
        | well_known::CODEC_ID_PCM_F64BE
        | well_known::CODEC_ID_PCM_F64BE_PLANAR => ("PCM", true),
        _ => ("AUDIO", false),
    }
}

/// Safe `Send + Sync` Symphonia `MediaSource` adapter wrapping `StreamDownload<TempStorageProvider>`.
struct SeekableStreamSource {
    reader: Mutex<StreamDownload<TempStorageProvider>>,
    byte_len: Option<u64>,
}

impl SeekableStreamSource {
    fn new(reader: StreamDownload<TempStorageProvider>, byte_len: Option<u64>) -> Self {
        Self {
            reader: Mutex::new(reader),
            byte_len,
        }
    }
}

impl Read for SeekableStreamSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut guard = self
            .reader
            .lock()
            .map_err(|_| io::Error::other("stream reader mutex poisoned"))?;
        guard.read(buf)
    }
}

impl Seek for SeekableStreamSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let mut guard = self
            .reader
            .lock()
            .map_err(|_| io::Error::other("stream reader mutex poisoned"))?;
        guard.seek(pos)
    }
}

impl MediaSource for SeekableStreamSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.byte_len
    }
}

fn symphonia_time_to_duration(t: Time) -> Duration {
    let (secs, nanos) = t.parts();
    if secs < 0 {
        Duration::ZERO
    } else {
        Duration::new(secs as u64, nanos)
    }
}

/// Pure-Rust Symphonia decoding verification helper (decodes an in-memory container through the
/// exact same probe + Opus/Symphonia codec registry without opening audio hardware).
pub fn decode_memory_for_test(
    bytes: Vec<u8>,
    hint_ext: Option<&str>,
) -> Result<(u32, usize, usize), AudioError> {
    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);

    let mut hint = Hint::new();
    if let Some(ext) = hint_ext {
        hint.with_extension(ext);
    }

    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|err| AudioError::Unsupported(err.to_string()))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| AudioError::Unsupported("No audio track".to_owned()))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| AudioError::Unsupported("No audio params".to_owned()))?
        .clone();

    let mut decoder = codecs
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|err| AudioError::Unsupported(err.to_string()))?;

    let mut total_frames = 0usize;
    let mut rate = params.sample_rate.unwrap_or(0);
    let mut channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(0);

    while let Some(packet) = format
        .next_packet()
        .map_err(|err| AudioError::Decode(err.to_string()))?
    {
        if packet.track_id != track_id {
            continue;
        }
        let buf = decoder
            .decode(&packet)
            .map_err(|err| AudioError::Decode(err.to_string()))?;
        rate = buf.spec().rate();
        channels = buf.spec().channels().count();
        total_frames += buf.frames();
    }

    Ok((rate, channels, total_frames))
}
