use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::playlists::store::SyncedPlaylist;
use crate::storage::config::SonaPaths;
use crate::storage::image_cache::fnv1a_64;
use crate::ytm::models::{Album, ArtistRef, LikeStatus, Playlist, Track, TrackSource};

/// Persistent local music library & user favorites stored atomically in
/// `%APPDATA%\Sona\data\library.json`.
///
/// Guarantees that scanned local files and hearted tracks survive application restarts and remain
/// fully playable/searchable offline without requiring any account sign-in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalLibraryStore {
    pub local_tracks: Vec<Track>,
    pub liked_tracks: Vec<Track>,
    pub scanned_paths: Vec<String>,
}

/// Instant offline search matches found across the user's local files, liked songs, playlists,
/// and saved albums.
#[derive(Debug, Clone, Default)]
pub struct LibrarySearchMatches {
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub synced_playlists: Vec<SyncedPlaylist>,
    pub user_playlists: Vec<Playlist>,
}

impl LibrarySearchMatches {
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
            && self.albums.is_empty()
            && self.synced_playlists.is_empty()
            && self.user_playlists.is_empty()
    }
}

impl LocalLibraryStore {
    pub fn load_or_default() -> Self {
        let Some(path) = SonaPaths::default_root().map(|p| p.library_file()) else {
            return Self::default();
        };
        match Self::load_from(&path) {
            Ok(store) => store,
            Err(err) => {
                if path.exists() {
                    tracing::warn!(error = %err, "Failed to parse library.json; starting empty");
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

    pub fn save_to(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self).context("failed to serialize library")?;
        crate::storage::atomic::write_atomic_with_backup(path, json.as_bytes())
    }

    pub fn save_in_background(&self) {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicU64, Ordering};

        static LIBRARY_SAVE_LOCK: Mutex<()> = Mutex::new(());
        static LIBRARY_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

        let Some(path) = SonaPaths::default_root().map(|p| p.library_file()) else {
            return;
        };
        let sequence = LIBRARY_SAVE_SEQ
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        let snapshot = self.clone();
        tokio::task::spawn_blocking(move || {
            let json = match serde_json::to_string_pretty(&snapshot) {
                Ok(j) => j,
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to serialize library.json");
                    return;
                }
            };
            if let Err(err) = crate::storage::atomic::write_atomic_serialized(
                &LIBRARY_SAVE_LOCK,
                &LIBRARY_SAVE_SEQ,
                sequence,
                &path,
                json.as_bytes(),
            ) {
                tracing::warn!(error = %err, "Failed to persist library.json");
            }
        });
    }

    /// Merges newly scanned local tracks (deduplicated by stable ID), returning count added.
    pub fn add_local_tracks(&mut self, incoming: Vec<Track>) -> usize {
        let mut added = 0usize;
        for track in incoming {
            if let Some(existing) = self.local_tracks.iter_mut().find(|t| t.id == track.id) {
                *existing = track;
            } else {
                self.local_tracks.push(track);
                added += 1;
            }
        }
        added
    }

    /// Records a scanned folder/file path (deduplicated, bounded to 32 recent roots).
    pub fn record_scanned_path(&mut self, path: &str) {
        let trimmed = path.trim().trim_matches('"');
        if trimmed.is_empty() {
            return;
        }
        if !self
            .scanned_paths
            .iter()
            .any(|p| p.eq_ignore_ascii_case(trimmed))
        {
            self.scanned_paths.push(trimmed.to_owned());
            if self.scanned_paths.len() > 32 {
                self.scanned_paths.remove(0);
            }
        }
    }

    /// Removes a single local track by ID.
    pub fn remove_local_track(&mut self, track_id: &str) -> bool {
        let before = self.local_tracks.len();
        self.local_tracks.retain(|t| t.id != track_id);
        self.local_tracks.len() != before
    }

    /// Counts how many local tracks point to files that no longer exist on disk.
    pub fn count_missing_local_files(&self) -> usize {
        self.local_tracks
            .iter()
            .filter(|t| is_local_track_missing(t))
            .count()
    }

    /// Removes all local tracks whose backing audio files no longer exist on disk.
    pub fn prune_missing_local_files(&mut self) -> usize {
        let before = self.local_tracks.len();
        self.local_tracks.retain(|t| !is_local_track_missing(t));
        before.saturating_sub(self.local_tracks.len())
    }

    /// Toggles liked status for `track`, inserting at the front when liked so newest favorites
    /// appear first in `Избранное`. Returns the new liked boolean.
    pub fn toggle_like(&mut self, track: &Track) -> bool {
        if let Some(pos) = self.liked_tracks.iter().position(|t| t.id == track.id) {
            self.liked_tracks.remove(pos);
            false
        } else {
            let mut copy = track.clone();
            copy.like_status = LikeStatus::Like;
            self.liked_tracks.insert(0, copy);
            true
        }
    }

    /// Removes a liked track by ID if present.
    pub fn unlike_by_id(&mut self, track_id: &str) -> bool {
        let before = self.liked_tracks.len();
        self.liked_tracks.retain(|t| t.id != track_id);
        self.liked_tracks.len() != before
    }

    pub fn is_liked(&self, track_id: &str) -> bool {
        self.liked_tracks.iter().any(|t| t.id == track_id)
    }

    pub fn liked_id_set(&self) -> HashSet<String> {
        self.liked_tracks.iter().map(|t| t.id.clone()).collect()
    }

    /// Groups local tracks automatically into browsable `Album` collections using embedded album
    /// metadata (falling back to parent directory name when tracks have no album tag).
    pub fn local_albums(&self) -> Vec<Album> {
        let mut groups: BTreeMap<String, Vec<Track>> = BTreeMap::new();
        for track in &self.local_tracks {
            let album_name = track
                .album
                .as_ref()
                .map(|a| a.name.trim().to_owned())
                .filter(|n| !n.is_empty())
                .or_else(|| match track.resolved_source() {
                    TrackSource::LocalFile { path } => Path::new(&path)
                        .parent()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    _ => None,
                })
                .unwrap_or_else(|| "Локальные треки".to_owned());
            groups.entry(album_name).or_default().push(track.clone());
        }

        groups
            .into_iter()
            .map(|(title, tracks)| {
                let mut artist_names: Vec<String> = Vec::new();
                for t in &tracks {
                    let a = t.artist_display();
                    if !artist_names.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                        artist_names.push(a);
                    }
                }
                let artist_label = if artist_names.len() == 1 {
                    artist_names.remove(0)
                } else {
                    "Разные исполнители".to_owned()
                };
                let thumbnails = tracks
                    .iter()
                    .find(|t| !t.thumbnails.is_empty())
                    .map(|t| t.thumbnails.clone())
                    .unwrap_or_default();
                let id = format!("local_album:{:016x}", fnv1a_64(title.as_bytes()));
                Album {
                    id,
                    title,
                    artists: vec![ArtistRef {
                        id: None,
                        name: artist_label,
                    }],
                    year: None,
                    thumbnails,
                    tracks,
                }
            })
            .collect()
    }

    /// Performs instant, case-insensitive Unicode search across local tracks, liked tracks,
    /// synced/local playlists, saved YTM playlists, and local/saved albums.
    pub fn search_all<F>(
        &self,
        raw_query: &str,
        synced_playlists: &[SyncedPlaylist],
        ytm_liked: Option<&Playlist>,
        user_playlists: &[Playlist],
        saved_albums: &[Album],
        source_matches: F,
    ) -> LibrarySearchMatches
    where
        F: Fn(&Track) -> bool,
    {
        let q = raw_query.trim().to_lowercase();
        if q.is_empty() {
            return LibrarySearchMatches::default();
        }
        let tokens: Vec<&str> = q.split_whitespace().collect();
        if tokens.is_empty() {
            return LibrarySearchMatches::default();
        }

        let matches_tokens = |haystack: &str| -> bool {
            let lower = haystack.to_lowercase();
            tokens.iter().all(|tok| lower.contains(tok))
        };

        let track_matches = |t: &Track| -> bool {
            if !source_matches(t) {
                return false;
            }
            let album_name = t.album.as_ref().map(|a| a.name.as_str()).unwrap_or("");
            let combined = format!("{} {} {}", t.title, t.artist_display(), album_name);
            matches_tokens(&combined)
        };

        let mut seen_tracks = HashSet::new();
        let mut tracks = Vec::new();
        let mut push_track = |t: &Track| {
            if tracks.len() < 80 && track_matches(t) && seen_tracks.insert(t.id.clone()) {
                tracks.push(t.clone());
            }
        };

        for t in &self.local_tracks {
            push_track(t);
        }
        for t in &self.liked_tracks {
            push_track(t);
        }
        if let Some(liked) = ytm_liked {
            for t in &liked.tracks {
                push_track(t);
            }
        }
        for pl in synced_playlists {
            for t in &pl.tracks {
                push_track(t);
            }
        }

        let mut albums = Vec::new();
        let mut seen_albums = HashSet::new();
        for album in self.local_albums() {
            let combined = format!("{} {}", album.title, album.artist_display());
            if matches_tokens(&combined)
                && album.tracks.iter().any(&source_matches)
                && seen_albums.insert(album.id.clone())
            {
                albums.push(album);
            }
        }
        for album in saved_albums {
            let combined = format!("{} {}", album.title, album.artist_display());
            if matches_tokens(&combined) && seen_albums.insert(album.id.clone()) {
                albums.push(album.clone());
            }
        }

        let matched_synced: Vec<SyncedPlaylist> = synced_playlists
            .iter()
            .filter(|pl| {
                matches_tokens(&pl.name)
                    && (pl.tracks.is_empty() || pl.tracks.iter().any(&source_matches))
            })
            .cloned()
            .collect();

        let matched_user: Vec<Playlist> = user_playlists
            .iter()
            .filter(|pl| {
                let author = pl.author.as_deref().unwrap_or("");
                matches_tokens(&format!("{} {author}", pl.title))
            })
            .cloned()
            .collect();

        LibrarySearchMatches {
            tracks,
            albums,
            synced_playlists: matched_synced,
            user_playlists: matched_user,
        }
    }
}

/// Returns `true` if `track` is a local audio file whose path no longer exists on disk.
pub fn is_local_track_missing(track: &Track) -> bool {
    match track.resolved_source() {
        TrackSource::LocalFile { path } => !Path::new(&path).is_file(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ytm::models::AlbumRef;

    fn local_track(id: &str, title: &str, artist: &str, album: &str, path: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: title.to_owned(),
            artists: vec![ArtistRef {
                id: None,
                name: artist.to_owned(),
            }],
            album: Some(AlbumRef {
                id: String::new(),
                name: album.to_owned(),
            }),
            duration_secs: Some(210),
            thumbnails: Vec::new(),
            like_status: LikeStatus::Unknown,
            is_explicit: false,
            genres: Vec::new(),
            source: TrackSource::LocalFile {
                path: path.to_owned(),
            },
        }
    }

    #[test]
    fn library_persists_tracks_favorites_and_derives_local_albums() {
        let dir = std::env::temp_dir().join(format!("sona_lib_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let existing_file = dir.join("track1.flac");
        std::fs::write(&existing_file, b"audio").unwrap();

        let t1 = local_track(
            "local:1",
            "Ночной звонок",
            "Кино",
            "Звезда по имени Солнце",
            &existing_file.to_string_lossy(),
        );
        let t2 = local_track(
            "local:2",
            "Deleted Song",
            "Кино",
            "Звезда по имени Солнце",
            &dir.join("missing.flac").to_string_lossy(),
        );

        let mut store = LocalLibraryStore::default();
        assert_eq!(store.add_local_tracks(vec![t1.clone(), t2.clone()]), 2);
        assert_eq!(store.add_local_tracks(vec![t1.clone()]), 0);
        assert!(store.toggle_like(&t1));
        assert!(store.is_liked("local:1"));

        let lib_path = dir.join("library.json");
        store.save_to(&lib_path).expect("save library");
        let mut loaded = LocalLibraryStore::load_from(&lib_path).expect("load library");
        assert_eq!(loaded, store);

        // Local album grouping combines both tracks under one album
        let albums = loaded.local_albums();
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].title, "Звезда по имени Солнце");
        assert_eq!(albums[0].tracks.len(), 2);

        // Search works across Cyrillic title & artist
        let matches = loaded.search_all("кино ночной", &[], None, &[], &[], |_| true);
        assert_eq!(matches.tracks.len(), 1);
        assert_eq!(matches.tracks[0].id, "local:1");

        // Missing file detection & pruning removes deleted file cleanly
        assert_eq!(loaded.count_missing_local_files(), 1);
        assert_eq!(loaded.prune_missing_local_files(), 1);
        assert_eq!(loaded.local_tracks.len(), 1);

        // Toggle like off works cleanly
        assert!(!loaded.toggle_like(&t1));
        assert!(!loaded.is_liked("local:1"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
