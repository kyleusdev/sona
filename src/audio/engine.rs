use std::hash::{Hash, Hasher};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use reqwest::Client as HttpClient;
use rtrb::{Consumer, Producer, RingBuffer};
use stream_download::http::HttpStream;
use stream_download::source::SourceStream;
use stream_download::storage::temp::TempStorageProvider;
use stream_download::{Settings as StreamSettings, StreamDownload};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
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

use crate::audio::commands::{AudioCommand, AudioEvent, AudioSource, PlaybackState};
use crate::audio::eq::{EQ_BAND_COUNT, TenBandEq};

/// Interval between progress tick events emitted to the UI while playing (4 Hz).
const PROGRESS_TICK_INTERVAL: Duration = Duration::from_millis(250);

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

    fn pause(&mut self) -> Result<(), AudioError>;
    fn resume(&mut self) -> Result<(), AudioError>;
    fn stop(&mut self);

    /// Seeks to `position` and returns the actual seeked position.
    fn seek(&mut self, position: Duration) -> Result<Duration, AudioError>;

    /// Sets linear UI slider volume in `0.0..=1.0` (mapped logarithmically internally).
    fn set_volume(&mut self, linear_volume: f32);
    fn set_muted(&mut self, muted: bool);

    /// Updates the real-time 10-band equalizer state & band gains (dB).
    fn set_eq(&mut self, _enabled: bool, _bands: [f32; EQ_BAND_COUNT]) {}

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

/// Non-blocking handle used by the UI and integrations to send commands to the audio thread.
#[derive(Debug, Clone)]
pub struct AudioEngineHandle {
    tx: mpsc::Sender<AudioCommand>,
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

        std::thread::Builder::new()
            .name("sona-audio-engine".to_owned())
            .spawn(move || {
                run_engine_loop(backend, cmd_rx, evt_tx, initial_volume, initial_muted);
            })
            .map_err(|err| {
                AudioError::DeviceUnavailable(format!("Failed to spawn audio thread: {err}"))
            })?;

        Ok((Self { tx: cmd_tx }, evt_rx))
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
    initial_volume: f32,
    initial_muted: bool,
) {
    let mut current_track_id: Option<String> = None;
    let mut volume = initial_volume.clamp(0.0, 1.0);
    let mut muted = initial_muted;
    let mut last_progress_emit = Instant::now();

    backend.set_volume(volume);
    backend.set_muted(muted);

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
                        &mut current_track_id,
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
                &mut current_track_id,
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
                if backend.has_ended() {
                    let ended_id = current_track_id.take();
                    backend.stop();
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
                emit_event(&evt_tx, AudioEvent::StateChanged(PlaybackState::Stopped));
                emit_event(&evt_tx, AudioEvent::Error(err.to_string()));
            }
        }
    }

    backend.stop();
    tracing::debug!("Audio engine thread exited cleanly");
}

fn handle_command<B: AudioBackend>(
    cmd: AudioCommand,
    backend: &mut B,
    evt_tx: &mpsc::Sender<AudioEvent>,
    current_track_id: &mut Option<String>,
    volume: &mut f32,
    muted: &mut bool,
    last_progress_emit: &mut Instant,
) -> bool {
    match cmd {
        AudioCommand::Play { track, stream_url } => handle_play(
            track,
            AudioSource::HttpUrl(stream_url),
            backend,
            evt_tx,
            current_track_id,
            last_progress_emit,
        ),
        AudioCommand::PlaySource { track, source } => handle_play(
            track,
            source,
            backend,
            evt_tx,
            current_track_id,
            last_progress_emit,
        ),
        AudioCommand::Pause => {
            if let Err(err) = backend.pause() {
                emit_event(evt_tx, AudioEvent::Error(err.to_string()));
            } else {
                emit_event(evt_tx, AudioEvent::StateChanged(backend.state()));
            }
        }
        AudioCommand::Resume => {
            if let Err(err) = backend.resume() {
                emit_event(evt_tx, AudioEvent::Error(err.to_string()));
            } else {
                *last_progress_emit = Instant::now();
                emit_event(evt_tx, AudioEvent::StateChanged(backend.state()));
            }
        }
        AudioCommand::TogglePlayPause => match backend.state() {
            PlaybackState::Playing | PlaybackState::Buffering => {
                if let Err(err) = backend.pause() {
                    emit_event(evt_tx, AudioEvent::Error(err.to_string()));
                } else {
                    emit_event(evt_tx, AudioEvent::StateChanged(backend.state()));
                }
            }
            PlaybackState::Paused => {
                if let Err(err) = backend.resume() {
                    emit_event(evt_tx, AudioEvent::Error(err.to_string()));
                } else {
                    *last_progress_emit = Instant::now();
                    emit_event(evt_tx, AudioEvent::StateChanged(backend.state()));
                }
            }
            _ => {}
        },
        AudioCommand::Stop => {
            *current_track_id = None;
            backend.stop();
            emit_event(evt_tx, AudioEvent::StateChanged(PlaybackState::Stopped));
        }
        AudioCommand::Seek(target) => match backend.seek(target) {
            Ok(actual) => {
                *last_progress_emit = Instant::now();
                emit_event(
                    evt_tx,
                    AudioEvent::Progress {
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
        AudioCommand::SetEq { enabled, bands } => {
            backend.set_eq(enabled, bands);
        }
        AudioCommand::Shutdown => {
            *current_track_id = None;
            backend.stop();
            return false;
        }
    }

    true
}

fn handle_play<B: AudioBackend>(
    track: crate::ytm::models::Track,
    source: AudioSource,
    backend: &mut B,
    evt_tx: &mpsc::Sender<AudioEvent>,
    current_track_id: &mut Option<String>,
    last_progress_emit: &mut Instant,
) {
    let hint_duration = track.duration_secs.map(Duration::from_secs);
    *current_track_id = Some(track.id.clone());
    emit_event(evt_tx, AudioEvent::StateChanged(PlaybackState::Loading));

    match backend.load_and_play(source, hint_duration) {
        Ok(actual_duration) => {
            *last_progress_emit = Instant::now();
            emit_event(evt_tx, AudioEvent::StateChanged(backend.state()));
            emit_event(
                evt_tx,
                AudioEvent::Progress {
                    position: Duration::ZERO,
                    duration: actual_duration.or(hint_duration),
                },
            );
        }
        Err(err) => {
            tracing::error!(track_id = %track.id, error = %err, "Failed to start playback");
            *current_track_id = None;
            backend.stop();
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
    target_gain_bits: AtomicU32,
    paused: AtomicBool,
    flush_requested: AtomicBool,
    eof_reached: AtomicBool,
    drained: AtomicBool,
    device_error: AtomicBool,
    base_position_us: AtomicU64,
    played_frames: AtomicU64,
    eq_enabled: AtomicBool,
    eq_bands_bits: [AtomicU32; EQ_BAND_COUNT],
    eq_generation: AtomicU64,
}

impl SharedAudioState {
    fn new(initial_gain: f32) -> Self {
        Self {
            target_gain_bits: AtomicU32::new(initial_gain.to_bits()),
            paused: AtomicBool::new(true),
            flush_requested: AtomicBool::new(false),
            eof_reached: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            device_error: AtomicBool::new(false),
            base_position_us: AtomicU64::new(0),
            played_frames: AtomicU64::new(0),
            eq_enabled: AtomicBool::new(false),
            eq_bands_bits: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            eq_generation: AtomicU64::new(1),
        }
    }

    fn set_eq(&self, enabled: bool, bands: [f32; EQ_BAND_COUNT]) {
        for (slot, gain) in self.eq_bands_bits.iter().zip(bands) {
            slot.store(gain.to_bits(), Ordering::Relaxed);
        }
        self.eq_enabled.store(enabled, Ordering::Relaxed);
        self.eq_generation.fetch_add(1, Ordering::Release);
    }

    fn load_eq(&self) -> (bool, [f32; EQ_BAND_COUNT]) {
        let enabled = self.eq_enabled.load(Ordering::Relaxed);
        let bands =
            std::array::from_fn(|i| f32::from_bits(self.eq_bands_bits[i].load(Ordering::Relaxed)));
        (enabled, bands)
    }

    fn set_gain(&self, gain: f32) {
        self.target_gain_bits
            .store(gain.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn target_gain(&self) -> f32 {
        f32::from_bits(self.target_gain_bits.load(Ordering::Relaxed))
    }
}

struct OutputPipeline {
    /// Must remain alive for the audio output stream to continue playing.
    _stream: cpal::Stream,
    producer: Producer<f32>,
    output_sample_rate: u32,
    output_channels: usize,
    ring_capacity_samples: usize,
}

struct ActiveTrackSession {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    duration: Option<Duration>,
    source_sample_rate: u32,
    source_channels: usize,
    resampler: LinearStereoResampler,
    pcm_scratch: Vec<f32>,
    pending_output: Vec<f32>,
    pending_offset: usize,
}

/// Pure-Rust audio backend combining:
/// - `stream-download` (`TempStorageProvider` + HTTP range requests for instant seeking)
/// - `symphonia 0.6` (`mkv`/WebM, `isomp4`/M4A, AAC, Vorbis, MP3, FLAC, Ogg, WAV)
/// - `symphonia-opus` (100% safe pure-Rust RFC 6716 Opus decoder)
/// - `cpal` (Windows WASAPI low-latency output) + `rtrb` (lock-free SPSC ring buffer)
pub struct SymphoniaCpalBackend {
    rt: tokio::runtime::Runtime,
    http_client: HttpClient,
    codecs: CodecRegistry,
    shared: Arc<SharedAudioState>,
    output: Option<OutputPipeline>,
    session: Option<ActiveTrackSession>,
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
            .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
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

        Ok(Self {
            rt,
            http_client,
            codecs,
            shared: Arc::new(SharedAudioState::new(initial_gain)),
            output: None,
            session: None,
            linear_volume,
            muted: initial_muted,
            state: PlaybackState::Stopped,
        })
    }

    fn ensure_output_pipeline(&mut self) -> Result<&mut OutputPipeline, AudioError> {
        if self.shared.device_error.swap(false, Ordering::AcqRel) {
            tracing::warn!("Audio output device reported an error; rebuilding output stream");
            self.output = None;
        }

        if self.output.is_none() {
            self.output = Some(build_cpal_output(Arc::clone(&self.shared))?);
        }

        self.output
            .as_mut()
            .ok_or_else(|| AudioError::DeviceUnavailable("Output stream unavailable".to_owned()))
    }

    fn open_media_source(
        &self,
        source: AudioSource,
    ) -> Result<(Box<dyn MediaSource>, Hint), AudioError> {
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
                ))
            }
            AudioSource::LocalFile(path) => {
                let file = std::fs::File::open(&path).map_err(|err| {
                    AudioError::StreamOpen(format!("Could not open {}: {err}", path.display()))
                })?;
                let mut hint = Hint::new();
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    hint.with_extension(ext);
                }
                Ok((Box::new(file), hint))
            }
            AudioSource::Memory { bytes, hint_ext } => {
                let mut hint = Hint::new();
                if let Some(ext) = hint_ext {
                    hint.with_extension(&ext);
                }
                Ok((Box::new(Cursor::new(bytes)), hint))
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
        // Wait briefly for the real-time CPAL callback (typically 5–10 ms period) to acknowledge
        // and drain stale samples before pushing newly decoded audio.
        let deadline = Instant::now() + Duration::from_millis(45);
        while self.shared.flush_requested.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn output_sample_rate(&self) -> u32 {
        self.output
            .as_ref()
            .map(|o| o.output_sample_rate)
            .unwrap_or(48_000)
    }
}

impl AudioBackend for SymphoniaCpalBackend {
    fn load_and_play(
        &mut self,
        source: AudioSource,
        duration_hint: Option<Duration>,
    ) -> Result<Option<Duration>, AudioError> {
        self.stop();

        let (media_source, hint) = self.open_media_source(source)?;
        let mss = MediaSourceStream::new(media_source, Default::default());

        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|err| AudioError::Unsupported(format!("Container probe failed: {err}")))?;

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

        let decoder = self
            .codecs
            .make_audio_decoder(&codec_params, &AudioDecoderOptions::default())
            .map_err(|err| AudioError::Unsupported(format!("Codec init failed: {err}")))?;

        let output = self.ensure_output_pipeline()?;
        let output_rate = output.output_sample_rate;
        let output_channels = output.output_channels;

        // Reset shared playback counters & flush any stale samples before pushing new audio.
        self.shared.paused.store(true, Ordering::Release);
        self.flush_output_ring();
        self.shared.eof_reached.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        self.shared.base_position_us.store(0, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);

        self.session = Some(ActiveTrackSession {
            format,
            decoder,
            track_id,
            time_base,
            duration,
            source_sample_rate,
            source_channels,
            resampler: LinearStereoResampler::new(source_sample_rate, output_rate),
            pcm_scratch: Vec::with_capacity(8192),
            pending_output: Vec::with_capacity(8192 * output_channels),
            pending_offset: 0,
        });

        self.state = PlaybackState::Playing;
        self.update_effective_gain();

        // Pre-fill a small burst before unpausing WASAPI so playback starts smoothly without underrun.
        let _ = self.pump();
        self.shared.paused.store(false, Ordering::Release);

        tracing::info!(
            source_rate = source_sample_rate,
            source_channels,
            output_rate,
            output_channels,
            duration_secs = duration.map(|d| d.as_secs()),
            "Started native audio playback"
        );

        Ok(duration)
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
        self.shared.paused.store(true, Ordering::Release);
        self.shared.flush_requested.store(true, Ordering::Release);
        self.shared.eof_reached.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        self.shared.base_position_us.store(0, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);
        self.session = None;
        self.state = PlaybackState::Stopped;
    }

    fn seek(&mut self, position: Duration) -> Result<Duration, AudioError> {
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

        let seeked = session
            .format
            .seek(
                SeekMode::Coarse,
                SeekTo::Time {
                    time: target_time,
                    track_id: Some(session.track_id),
                },
            )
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

        self.flush_output_ring();
        self.shared.eof_reached.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        self.shared
            .base_position_us
            .store(actual.as_micros() as u64, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);

        Ok(actual)
    }

    fn set_volume(&mut self, linear_volume: f32) {
        self.linear_volume = linear_volume.clamp(0.0, 1.0);
        self.update_effective_gain();
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.update_effective_gain();
    }

    fn set_eq(&mut self, enabled: bool, bands: [f32; EQ_BAND_COUNT]) {
        self.shared.set_eq(enabled, bands);
    }

    fn position(&self) -> Duration {
        let base_us = self.shared.base_position_us.load(Ordering::Acquire);
        let frames = self.shared.played_frames.load(Ordering::Acquire);
        let rate = u64::from(self.output_sample_rate().max(1));
        let played_us = frames.saturating_mul(1_000_000) / rate;
        let pos = Duration::from_micros(base_us.saturating_add(played_us));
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
        // Recover cleanly if Windows audio output device changed or disconnected.
        if self.shared.device_error.load(Ordering::Acquire) {
            self.ensure_output_pipeline()?;
            if let (Some(session), Some(output)) = (&mut self.session, &self.output) {
                session.resampler = LinearStereoResampler::new(
                    session.source_sample_rate,
                    output.output_sample_rate,
                );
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

        // Decode up to a small bounded batch of packets per pump iteration so commands stay snappy.
        const MAX_PACKETS_PER_PUMP: usize = 6;
        let target_free_threshold = output.ring_capacity_samples / 3;

        for _ in 0..MAX_PACKETS_PER_PUMP {
            if output.producer.slots() < target_free_threshold {
                return Ok(true);
            }

            let packet = match session.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => {
                    self.shared.eof_reached.store(true, Ordering::Release);
                    return Ok(true);
                }
                Err(SymphoniaError::IoError(err)) if err.kind() == io::ErrorKind::UnexpectedEof => {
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
                session.resampler =
                    LinearStereoResampler::new(decoded_rate, output.output_sample_rate);
            }
            session.source_channels = decoded_channels;

            session.pcm_scratch.clear();
            decoded.copy_to_vec_interleaved::<f32>(&mut session.pcm_scratch);

            // Convert source channels -> stereo -> resampled stereo -> output device channels.
            session.pending_output.clear();
            session.pending_offset = 0;

            convert_and_resample(
                &session.pcm_scratch,
                decoded_channels,
                &mut session.resampler,
                output.output_channels,
                &mut session.pending_output,
            );

            let written = push_samples(&mut output.producer, &session.pending_output);
            session.pending_offset = written;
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

fn push_samples(producer: &mut Producer<f32>, samples: &[f32]) -> usize {
    if samples.is_empty() {
        return 0;
    }
    let available = producer.slots().min(samples.len());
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

/// Builds a CPAL WASAPI output stream consuming `f32` samples from a lock-free `rtrb` ring buffer.
fn build_cpal_output(shared: Arc<SharedAudioState>) -> Result<OutputPipeline, AudioError> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| {
        AudioError::DeviceUnavailable("No default audio output device".to_owned())
    })?;

    let default_cfg = device
        .default_output_config()
        .map_err(|err| AudioError::DeviceUnavailable(err.to_string()))?;

    let sample_format = default_cfg.sample_format();
    let stream_cfg: StreamConfig = default_cfg.into();
    let output_sample_rate = stream_cfg.sample_rate;
    let output_channels = usize::from(stream_cfg.channels).max(1);

    let ring_capacity_frames = ((output_sample_rate as f32) * RING_BUFFER_SECS) as usize;
    let ring_capacity_samples = (ring_capacity_frames * output_channels).max(16_384);
    let (producer, consumer) = RingBuffer::<f32>::new(ring_capacity_samples);

    let err_shared = Arc::clone(&shared);
    let error_callback = move |err: cpal::Error| {
        tracing::error!(error = %err, "CPAL output stream error");
        err_shared.device_error.store(true, Ordering::Release);
    };

    let stream = match sample_format {
        SampleFormat::F32 => build_typed_output_stream::<f32>(
            &device,
            stream_cfg,
            consumer,
            shared,
            output_channels,
            error_callback,
        )?,
        SampleFormat::I16 => build_typed_output_stream::<i16>(
            &device,
            stream_cfg,
            consumer,
            shared,
            output_channels,
            error_callback,
        )?,
        SampleFormat::U16 => build_typed_output_stream::<u16>(
            &device,
            stream_cfg,
            consumer,
            shared,
            output_channels,
            error_callback,
        )?,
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
    })
}

fn build_typed_output_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut consumer: Consumer<f32>,
    shared: Arc<SharedAudioState>,
    channels: usize,
    error_callback: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, AudioError>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut current_gain = shared.target_gain();
    let mut eq = TenBandEq::new(config.sample_rate);
    let mut applied_eq_gen = 0u64;
    // Smooth gain slew (~5 ms @ 48 kHz) eliminates clicks/pops on mute or rapid slider drags.
    const GAIN_STEP: f32 = 0.004;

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
                }

                // Refresh 10-band biquad coefficients lock-free whenever UI modifies EQ.
                let latest_gen = shared.eq_generation.load(Ordering::Acquire);
                if latest_gen != applied_eq_gen {
                    let (enabled, bands) = shared.load_eq();
                    eq.configure(enabled, &bands);
                    applied_eq_gen = latest_gen;
                }

                if shared.paused.load(Ordering::Acquire) {
                    for sample in data.iter_mut() {
                        *sample = T::EQUILIBRIUM;
                    }
                    return;
                }

                let target_gain = shared.target_gain();
                let mut consumed_samples = 0usize;

                for frame in data.chunks_exact_mut(channels) {
                    // Per-frame smooth gain interpolation.
                    let diff = target_gain - current_gain;
                    if diff.abs() <= GAIN_STEP {
                        current_gain = target_gain;
                    } else {
                        current_gain += diff.signum() * GAIN_STEP;
                    }

                    if consumer.slots() >= channels {
                        for (ch_idx, ch) in frame.iter_mut().enumerate() {
                            let raw = consumer.pop().unwrap_or(0.0);
                            let eq_sample = if ch_idx < 2 {
                                eq.process_sample(ch_idx, raw)
                            } else {
                                raw
                            };
                            let scaled = (eq_sample * current_gain).clamp(-1.0, 1.0);
                            *ch = T::from_sample(scaled);
                        }
                        consumed_samples += channels;
                    } else {
                        for ch in frame.iter_mut() {
                            *ch = T::EQUILIBRIUM;
                        }
                    }
                }

                if consumed_samples > 0 {
                    let frames = (consumed_samples / channels) as u64;
                    shared.played_frames.fetch_add(frames, Ordering::Relaxed);
                } else if shared.eof_reached.load(Ordering::Acquire) && consumer.is_empty() {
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

/// Lightweight streaming linear stereo resampler with fractional phase continuity across packets.
///
/// Bypasses completely when `input_rate == output_rate` (the common 48 kHz Opus -> 48 kHz WASAPI case).
struct LinearStereoResampler {
    input_rate: u32,
    output_rate: u32,
    ratio: f64,
    phase: f64,
    prev_l: f32,
    prev_r: f32,
    has_prev: bool,
}

impl LinearStereoResampler {
    fn new(input_rate: u32, output_rate: u32) -> Self {
        let in_r = input_rate.max(1);
        let out_r = output_rate.max(1);
        Self {
            input_rate: in_r,
            output_rate: out_r,
            ratio: f64::from(in_r) / f64::from(out_r),
            phase: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
            has_prev: false,
        }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.has_prev = false;
    }

    fn is_passthrough(&self) -> bool {
        self.input_rate == self.output_rate
    }
}

fn convert_and_resample(
    interleaved_in: &[f32],
    in_channels: usize,
    resampler: &mut LinearStereoResampler,
    out_channels: usize,
    out: &mut Vec<f32>,
) {
    let frames = interleaved_in.len() / in_channels.max(1);
    if frames == 0 {
        return;
    }

    let read_stereo = |frame_idx: usize| -> (f32, f32) {
        let base = frame_idx * in_channels;
        if in_channels == 1 {
            let m = interleaved_in[base];
            (m, m)
        } else {
            (interleaved_in[base], interleaved_in[base + 1])
        }
    };

    let push_output_frame = |l: f32, r: f32, dst: &mut Vec<f32>| match out_channels {
        1 => dst.push((l + r) * 0.5),
        2 => {
            dst.push(l);
            dst.push(r);
        }
        n => {
            dst.push(l);
            dst.push(r);
            for _ in 2..n {
                dst.push(0.0);
            }
        }
    };

    if resampler.is_passthrough() {
        out.reserve(frames * out_channels);
        for i in 0..frames {
            let (l, r) = read_stereo(i);
            push_output_frame(l, r, out);
        }
        return;
    }

    let est_out_frames = ((frames as f64) / resampler.ratio).ceil() as usize + 2;
    out.reserve(est_out_frames * out_channels);

    let (first_l, first_r) = read_stereo(0);
    if !resampler.has_prev {
        resampler.prev_l = first_l;
        resampler.prev_r = first_r;
        resampler.has_prev = true;
    }

    while resampler.phase < frames as f64 {
        let idx = resampler.phase.floor() as isize;
        let frac = (resampler.phase - idx as f64) as f32;

        let (l0, r0) = if idx <= 0 {
            (resampler.prev_l, resampler.prev_r)
        } else {
            read_stereo((idx - 1) as usize)
        };
        let (l1, r1) = read_stereo((idx as usize).min(frames - 1));

        let l = l0 + (l1 - l0) * frac;
        let r = r0 + (r1 - r0) * frac;
        push_output_frame(l, r, out);

        resampler.phase += resampler.ratio;
    }

    resampler.phase -= frames as f64;
    let (last_l, last_r) = read_stereo(frames - 1);
    resampler.prev_l = last_l;
    resampler.prev_r = last_r;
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
