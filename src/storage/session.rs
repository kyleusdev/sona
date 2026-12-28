use std::path::Path;
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::audio::commands::sanitize_playback_speed;
use crate::audio::queue::QueueManager;
use crate::storage::config::SonaPaths;
use crate::ytm::models::Track;

static SAVE_SEQUENCE: AtomicU64 = AtomicU64::new(0);
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Persisted playback session snapshot saved atomically to `%APPDATA%\Sona\data\queue.json`
/// when `continue_where_left_off` is enabled.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSession {
    pub listens: Vec<crate::ytm::wave::Listen>,
    pub current: Option<Track>,
    pub up_next: Vec<Track>,
    pub history: Vec<Track>,
    pub position_ms: u64,
    pub playback_speed: f32,
}

impl PlaybackSession {
    pub fn from_state(queue: &QueueManager, position: Duration, playback_speed: f32) -> Self {
        Self {
            listens: queue.listens.clone(),
            current: queue.current.clone(),
            up_next: queue.up_next.iter().take(200).cloned().collect(),
            history: queue
                .history
                .iter()
                .rev()
                .take(100)
                .cloned()
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect(),
            position_ms: position.as_millis() as u64,
            playback_speed: sanitize_playback_speed(playback_speed),
        }
    }

    pub fn load_default() -> Option<Self> {
        let path = SonaPaths::default_root()?.queue_file();
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let mut session: Self = serde_json::from_slice(&bytes).ok()?;
        session.playback_speed = sanitize_playback_speed(session.playback_speed);
        Some(session)
    }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        self.write_snapshot(
            path,
            SAVE_SEQUENCE.fetch_add(1, Ordering::SeqCst).wrapping_add(1),
        )
    }

    fn write_snapshot(&self, path: &Path, sequence: u64) -> anyhow::Result<()> {
        let _lock = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        if SAVE_SEQUENCE.load(Ordering::SeqCst) != sequence {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn save_in_background(self) {
        let Some(path) = SonaPaths::default_root().map(|p| p.queue_file()) else {
            return;
        };
        let sequence = SAVE_SEQUENCE.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        tokio::task::spawn_blocking(move || {
            if let Err(err) = self.write_snapshot(&path, sequence) {
                tracing::debug!(error = %err, "Failed to persist playback session");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ytm::models::{ArtistRef, LikeStatus, TrackSource};

    fn sample_track(id: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: format!("Title {id}"),
            artists: vec![ArtistRef {
                id: None,
                name: "Artist".to_owned(),
            }],
            album: None,
            duration_secs: Some(180),
            thumbnails: Vec::new(),
            like_status: LikeStatus::Unknown,
            is_explicit: false,
            genres: Vec::new(),
            source: TrackSource::default(),
        }
    }

    #[test]
    fn playback_session_roundtrips_atomically() {
        let mut q = QueueManager::new();
        q.play_now(sample_track("a"));
        q.add_to_queue(sample_track("b"));
        q.play_now(sample_track("c"));

        let session = PlaybackSession::from_state(&q, Duration::from_millis(42_500), 1.25);
        let dir = std::env::temp_dir().join(format!("sona_session_{}", std::process::id()));
        let path = dir.join("queue.json");
        session.save_to(&path).expect("save session");

        let loaded = PlaybackSession::load_from(&path).expect("load session");
        assert_eq!(loaded.current.as_ref().map(|t| t.id.as_str()), Some("c"));
        assert_eq!(loaded.up_next.len(), 1);
        assert_eq!(loaded.history.len(), 1);
        assert_eq!(loaded.position_ms, 42_500);
        assert!((loaded.playback_speed - 1.25).abs() < 1e-5);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
