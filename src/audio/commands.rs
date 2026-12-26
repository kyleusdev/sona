use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::audio::eq::EQ_BAND_COUNT;
use crate::ytm::models::Track;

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
    Pause,
    Resume,
    TogglePlayPause,
    Stop,
    Seek(Duration),
    /// Linear UI slider volume in `0.0..=1.0` (mapped logarithmically inside the audio backend).
    SetVolume(f32),
    SetMuted(bool),
    /// Updates the real-time 10-band biquad peaking equalizer inside the audio callback.
    SetEq {
        enabled: bool,
        bands: [f32; EQ_BAND_COUNT],
    },
    Shutdown,
}

/// Events emitted asynchronously from the dedicated audio engine thread back to the UI.
#[derive(Debug, Clone)]
pub enum AudioEvent {
    StateChanged(PlaybackState),
    Progress {
        position: Duration,
        duration: Option<Duration>,
    },
    TrackEnded {
        track_id: String,
    },
    VolumeChanged {
        volume: f32,
        muted: bool,
    },
    Error(String),
}
