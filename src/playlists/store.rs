use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::storage::config::AppConfig;
use crate::ytm::models::Track;

/// Where a playlist originally came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaylistOrigin {
    YouTubeMusic { url: String },
    SoundCloud { url: String },
    Spotify { url: String },
    Local,
}

impl PlaylistOrigin {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::YouTubeMusic { url } | Self::SoundCloud { url } | Self::Spotify { url } => {
                Some(url.as_str())
            }
            Self::Local => None,
        }
    }

    /// Short monochrome badge label shown in the sidebar and playlist header.
    pub fn badge(&self) -> &'static str {
        match self {
            Self::YouTubeMusic { .. } => "YTM",
            Self::SoundCloud { .. } => "SC",
            Self::Spotify { .. } => "SP",
            Self::Local => "LOCAL",
        }
    }

    pub fn is_remote(&self) -> bool {
        !matches!(self, Self::Local)
    }
}

/// Synchronization status for a playlist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SyncStatus {
    #[default]
    Idle,
    Synced,
    Partial {
        unmatched: usize,
    },
    Error {
        message: String,
    },
}

/// A linked remote playlist (YouTube Music, SoundCloud, Spotify) or a custom local playlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedPlaylist {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub origin: PlaylistOrigin,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub created_at: u64,
    pub last_synced_at: Option<u64>,
    #[serde(default)]
    pub sync_status: SyncStatus,
    /// Unresolved Spotify tracks (`"Artist — Title"`) that did not meet the match confidence threshold.
    #[serde(default)]
    pub unresolved_tracks: Vec<String>,
    /// Spotify `title+artist` key -> resolved playable track, so re-syncs never re-search matched tracks.
    #[serde(default)]
    pub source_cache: HashMap<String, Track>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistStore {
    pub playlists: Vec<SyncedPlaylist>,
}

/// Generates an RFC 4122 UUID v4 string (`xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx`).
pub fn new_playlist_id() -> String {
    let mut b: [u8; 16] = rand::random();
    b[6] = (b[6] & 0x0f) | 0x40; // version 4
    b[8] = (b[8] & 0x3f) | 0x80; // RFC 4122 variant
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Human-friendly relative time such as `just now`, `5m ago`, `3h ago`, `2d ago`.
pub fn relative_time(ts: u64, now: u64) -> String {
    let diff = now.saturating_sub(ts);
    match diff {
        0..=44 => "just now".to_owned(),
        45..=3599 => format!("{}m ago", (diff / 60).max(1)),
        3600..=86_399 => format!("{}h ago", diff / 3600),
        _ => format!("{}d ago", diff / 86_400),
    }
}

/// Human-friendly Russian relative time used in the Sona desktop UI.
pub fn relative_time_ru(ts: u64, now: u64) -> String {
    let diff = now.saturating_sub(ts);
    match diff {
        0..=44 => "только что".to_owned(),
        45..=3599 => format!("{} мин назад", (diff / 60).max(1)),
        3600..=86_399 => format!("{} ч назад", diff / 3600),
        _ => format!("{} дн назад", diff / 86_400),
    }
}

impl PlaylistStore {
    pub fn load_or_default() -> Self {
        let Some(path) = AppConfig::playlists_path() else {
            return Self::default();
        };
        match Self::load_from(&path) {
            Ok(store) => store,
            Err(err) => {
                if path.exists() {
                    tracing::warn!(error = %err, "Failed to parse playlists.json; starting empty");
                }
                Self::default()
            }
        }
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        serde_json::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))
    }

    /// Atomic write (`*.tmp` + `.bak` + rename) to `%APPDATA%/Sona/playlists.json`.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self).context("failed to serialize playlists")?;
        crate::storage::atomic::write_atomic_with_backup(path, json.as_bytes())
    }

    /// Non-blocking serialized background save so disk I/O never touches the UI thread.
    pub fn save_in_background(&self) {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicU64, Ordering};

        static PLAYLIST_SAVE_LOCK: Mutex<()> = Mutex::new(());
        static PLAYLIST_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

        let Some(path) = AppConfig::playlists_path() else {
            return;
        };
        let sequence = PLAYLIST_SAVE_SEQ
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        let cloned = self.clone();
        tokio::task::spawn_blocking(move || {
            let json = match serde_json::to_string_pretty(&cloned) {
                Ok(j) => j,
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to serialize playlists.json");
                    return;
                }
            };
            if let Err(err) = crate::storage::atomic::write_atomic_serialized(
                &PLAYLIST_SAVE_LOCK,
                &PLAYLIST_SAVE_SEQ,
                sequence,
                &path,
                json.as_bytes(),
            ) {
                tracing::warn!(error = %err, "Failed to persist playlists.json");
            }
        });
    }

    pub fn get(&self, id: &str) -> Option<&SyncedPlaylist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn find_by_remote_url(&self, url: &str) -> Option<&SyncedPlaylist> {
        let wanted = url.trim();
        self.playlists
            .iter()
            .find(|p| p.origin.url().is_some_and(|u| u == wanted))
    }

    pub fn create_local(&mut self, name: &str) -> String {
        let id = new_playlist_id();
        self.playlists.push(SyncedPlaylist {
            id: id.clone(),
            name: name.trim().to_owned(),
            cover_url: None,
            origin: PlaylistOrigin::Local,
            tracks: Vec::new(),
            created_at: now_unix_secs(),
            last_synced_at: None,
            sync_status: SyncStatus::Idle,
            unresolved_tracks: Vec::new(),
            source_cache: HashMap::new(),
        });
        id
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.playlists.len();
        self.playlists.retain(|p| p.id != id);
        self.playlists.len() != before
    }

    /// Adds a track unless a track with the same ID already exists. Returns `true` when added.
    pub fn add_track(&mut self, playlist_id: &str, track: Track) -> bool {
        let Some(pl) = self.playlists.iter_mut().find(|p| p.id == playlist_id) else {
            return false;
        };
        if pl.tracks.iter().any(|t| t.id == track.id) {
            return false;
        }
        if pl.cover_url.is_none() {
            pl.cover_url = track.best_thumbnail_url().map(str::to_owned);
        }
        pl.tracks.push(track);
        true
    }

    pub fn remove_track(&mut self, playlist_id: &str, index: usize) -> Option<Track> {
        let pl = self.playlists.iter_mut().find(|p| p.id == playlist_id)?;
        (index < pl.tracks.len()).then(|| pl.tracks.remove(index))
    }

    /// Inserts or replaces a playlist (matched by ID, or by identical remote URL).
    pub fn upsert(&mut self, mut incoming: SyncedPlaylist) {
        let by_id = self.playlists.iter().position(|p| p.id == incoming.id);
        let by_url = incoming.origin.url().and_then(|u| {
            self.playlists
                .iter()
                .position(|p| p.origin.url().is_some_and(|existing| existing == u))
        });
        match by_id.or(by_url) {
            Some(idx) => {
                incoming.id = self.playlists[idx].id.clone();
                self.playlists[idx] = incoming;
            }
            None => self.playlists.push(incoming),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ytm::models::{ArtistRef, LikeStatus, TrackSource};

    fn track(id: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: format!("Song {id}"),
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
            source: TrackSource::YouTubeMusic {
                video_id: id.to_owned(),
            },
        }
    }

    #[test]
    fn local_playlist_lifecycle_and_atomic_roundtrip() {
        let mut store = PlaylistStore::default();
        let id = store.create_local("  Night Drive ");
        assert_eq!(store.get(&id).map(|p| p.name.as_str()), Some("Night Drive"));

        assert!(store.add_track(&id, track("a")));
        assert!(!store.add_track(&id, track("a")), "duplicates are rejected");
        assert!(store.add_track(&id, track("b")));
        assert_eq!(
            store.remove_track(&id, 0).map(|t| t.id),
            Some("a".to_owned())
        );

        let dir = std::env::temp_dir().join(format!("sona_pl_test_{}", std::process::id()));
        let path = dir.join("playlists.json");
        store.save_to(&path).expect("atomic save");
        let loaded = PlaylistStore::load_from(&path).expect("load");
        assert_eq!(loaded, store);

        let mut loaded = loaded;
        assert!(loaded.delete(&id));
        assert!(loaded.playlists.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn upsert_replaces_same_remote_url_and_keeps_id() {
        let mut store = PlaylistStore::default();
        let mk = |id: &str, n: usize| SyncedPlaylist {
            id: id.to_owned(),
            name: "Mix".to_owned(),
            cover_url: None,
            origin: PlaylistOrigin::SoundCloud {
                url: "https://soundcloud.com/a/sets/mix".to_owned(),
            },
            tracks: (0..n).map(|i| track(&i.to_string())).collect(),
            created_at: 1,
            last_synced_at: Some(1),
            sync_status: SyncStatus::Synced,
            unresolved_tracks: Vec::new(),
            source_cache: HashMap::new(),
        };
        store.upsert(mk("first", 2));
        store.upsert(mk("second", 5));
        assert_eq!(store.playlists.len(), 1);
        assert_eq!(store.playlists[0].id, "first");
        assert_eq!(store.playlists[0].tracks.len(), 5);
    }

    #[test]
    fn relative_time_formats() {
        assert_eq!(relative_time(100, 110), "just now");
        assert_eq!(relative_time(0, 600), "10m ago");
        assert_eq!(relative_time(0, 7200), "2h ago");
        assert_eq!(relative_time(0, 172_800), "2d ago");
    }
}
