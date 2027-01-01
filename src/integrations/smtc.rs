use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use tokio::sync::{Mutex, mpsc};

use crate::audio::commands::PlaybackState;
use crate::ytm::models::Track;

/// Actions arriving from Windows System Media Transport Controls (media keys, lock screen, flyout).
#[derive(Debug, Clone)]
pub enum SmtcAction {
    Play,
    Pause,
    TogglePlayPause,
    Next,
    Previous,
    Stop,
    SeekRelative(i64),
    SetPosition(Duration),
}

/// Bounded channel capacity for SMTC hardware media key events.
const SMTC_EVENT_CHANNEL_CAP: usize = 64;

/// Hashable handoff slot feeding SMTC events into Iced's `Subscription::run_with`.
#[derive(Clone)]
pub struct SmtcEventSlot(Arc<Mutex<Option<mpsc::Receiver<SmtcAction>>>>);

impl SmtcEventSlot {
    pub fn new(rx: mpsc::Receiver<SmtcAction>) -> Self {
        Self(Arc::new(Mutex::new(Some(rx))))
    }

    pub async fn take(&self) -> Option<mpsc::Receiver<SmtcAction>> {
        self.0.lock().await.take()
    }
}

impl Hash for SmtcEventSlot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl std::fmt::Debug for SmtcEventSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtcEventSlot").finish_non_exhaustive()
    }
}

/// Windows SMTC bridge powered by `souvlaki`.
pub struct SmtcBridge {
    controls: Option<MediaControls>,
    enabled: bool,
    hwnd: Option<usize>,
    tx: mpsc::Sender<SmtcAction>,
    last_track_id: Option<String>,
    last_duration: Option<Duration>,
}

impl std::fmt::Debug for SmtcBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtcBridge")
            .field("enabled", &self.enabled)
            .field("attached", &self.controls.is_some())
            .finish()
    }
}

impl SmtcBridge {
    /// Creates an SMTC bridge (attachment occurs once the main window HWND is obtained).
    pub fn new(enabled: bool) -> (Self, SmtcEventSlot) {
        let (tx, rx) = mpsc::channel(SMTC_EVENT_CHANNEL_CAP);
        (
            Self {
                controls: None,
                enabled,
                hwnd: None,
                tx,
                last_track_id: None,
                last_duration: None,
            },
            SmtcEventSlot::new(rx),
        )
    }

    /// Attaches `souvlaki::MediaControls` to the native window handle (`HWND` on Windows).
    pub fn attach_window(&mut self, raw_hwnd: Option<usize>) {
        self.hwnd = raw_hwnd;
        if self.enabled {
            self.ensure_attached();
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if enabled {
            self.ensure_attached();
        } else {
            self.detach();
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn ensure_attached(&mut self) {
        if self.controls.is_some() {
            return;
        }

        #[cfg(target_os = "windows")]
        let hwnd_ptr: Option<*mut c_void> = match self.hwnd {
            Some(addr) if addr != 0 => Some(addr as *mut c_void),
            _ => return,
        };
        #[cfg(not(target_os = "windows"))]
        let hwnd_ptr: Option<*mut c_void> = None;

        let config = PlatformConfig {
            dbus_name: "sona",
            display_name: "Sona",
            hwnd: hwnd_ptr,
        };

        match MediaControls::new(config) {
            Ok(mut controls) => {
                let tx = self.tx.clone();
                if let Err(err) = controls.attach(move |event: MediaControlEvent| {
                    let mapped = match event {
                        MediaControlEvent::Play => Some(SmtcAction::Play),
                        MediaControlEvent::Pause => Some(SmtcAction::Pause),
                        MediaControlEvent::Toggle => Some(SmtcAction::TogglePlayPause),
                        MediaControlEvent::Next => Some(SmtcAction::Next),
                        MediaControlEvent::Previous => Some(SmtcAction::Previous),
                        MediaControlEvent::Stop => Some(SmtcAction::Stop),
                        MediaControlEvent::Seek(SeekDirection::Forward) => {
                            Some(SmtcAction::SeekRelative(5))
                        }
                        MediaControlEvent::Seek(SeekDirection::Backward) => {
                            Some(SmtcAction::SeekRelative(-5))
                        }
                        MediaControlEvent::SeekBy(SeekDirection::Forward, d) => {
                            Some(SmtcAction::SeekRelative(d.as_secs() as i64))
                        }
                        MediaControlEvent::SeekBy(SeekDirection::Backward, d) => {
                            Some(SmtcAction::SeekRelative(-(d.as_secs() as i64)))
                        }
                        MediaControlEvent::SetPosition(MediaPosition(pos)) => {
                            Some(SmtcAction::SetPosition(pos))
                        }
                        _ => None,
                    };
                    if let Some(action) = mapped {
                        let _ = tx.try_send(action);
                    }
                }) {
                    tracing::warn!(error = %err, "Failed to attach SMTC event listener");
                    return;
                }
                tracing::info!("Attached Windows SMTC media controls");
                self.controls = Some(controls);
            }
            Err(err) => {
                tracing::warn!(error = %err, "Could not initialize Windows SMTC");
            }
        }
    }

    /// Updates SMTC track metadata (title, artist, album, cover art URL, duration).
    pub fn update_metadata(&mut self, track: Option<&Track>, duration: Option<Duration>) {
        if !self.enabled {
            return;
        }
        let Some(controls) = self.controls.as_mut() else {
            return;
        };

        match track {
            Some(t) => {
                let dur = duration.or_else(|| t.duration_secs.map(Duration::from_secs));
                let changed = self.last_track_id.as_deref() != Some(t.id.as_str())
                    || self.last_duration != dur;
                if !changed {
                    return;
                }
                self.last_track_id = Some(t.id.clone());
                self.last_duration = dur;

                let artist = t.artist_display();
                let album = t.album.as_ref().map(|a| a.name.as_str());
                let cover = t.best_thumbnail_url();

                let meta = MediaMetadata {
                    title: Some(&t.title),
                    artist: Some(&artist),
                    album,
                    cover_url: cover,
                    duration: dur,
                };
                if let Err(err) = controls.set_metadata(meta) {
                    tracing::debug!(error = %err, "SMTC set_metadata warning");
                }
            }
            None => {
                self.last_track_id = None;
                self.last_duration = None;
                let _ = controls.set_playback(MediaPlayback::Stopped);
            }
        }
    }

    /// Updates SMTC playback status and timeline position.
    pub fn update_playback(&mut self, state: PlaybackState, position: Duration) {
        if !self.enabled {
            return;
        }
        let Some(controls) = self.controls.as_mut() else {
            return;
        };

        let pb = map_playback_state(state, position);

        if let Err(err) = controls.set_playback(pb) {
            tracing::debug!(error = %err, "SMTC set_playback warning");
        }
    }

    pub fn detach(&mut self) {
        if let Some(mut controls) = self.controls.take() {
            let _ = controls.set_playback(MediaPlayback::Stopped);
            let _ = controls.detach();
        }
        self.last_track_id = None;
    }
}

/// Maps internal [`PlaybackState`] + timeline position into `souvlaki::MediaPlayback`.
pub fn map_playback_state(state: PlaybackState, position: Duration) -> MediaPlayback {
    match state {
        PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Loading => {
            MediaPlayback::Playing {
                progress: Some(MediaPosition(position)),
            }
        }
        PlaybackState::Paused => MediaPlayback::Paused {
            progress: Some(MediaPosition(position)),
        },
        PlaybackState::Stopped => MediaPlayback::Stopped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_playback_states_to_smtc_media_playback() {
        let pos = Duration::from_secs(42);
        assert!(matches!(
            map_playback_state(PlaybackState::Playing, pos),
            MediaPlayback::Playing {
                progress: Some(MediaPosition(p))
            } if p == pos
        ));
        assert!(matches!(
            map_playback_state(PlaybackState::Paused, pos),
            MediaPlayback::Paused {
                progress: Some(MediaPosition(p))
            } if p == pos
        ));
        assert!(matches!(
            map_playback_state(PlaybackState::Stopped, pos),
            MediaPlayback::Stopped
        ));
    }
}
