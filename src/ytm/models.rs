use serde::{Deserialize, Serialize};

/// Image thumbnail with pixel dimensions from YouTube Music.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thumbnail {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

impl Thumbnail {
    /// Returns the URL of the highest-resolution thumbnail in a slice, matching
    /// `ytmdesktop`'s `getHighestResThumbnail` selection logic.
    pub fn best_url(thumbnails: &[Self]) -> Option<&str> {
        thumbnails
            .iter()
            .max_by_key(|t| u64::from(t.width) * u64::from(t.height))
            .map(|t| t.url.as_str())
    }
}

/// Lightweight artist reference attached to tracks and albums.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistRef {
    pub id: Option<String>,
    pub name: String,
}

/// Lightweight album reference attached to tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRef {
    pub id: String,
    pub name: String,
}

/// Rating state for a track (aligned with `ytmdesktop`'s `LikeStatus`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LikeStatus {
    #[default]
    Unknown,
    Dislike,
    Indifferent,
    Like,
}

impl LikeStatus {
    pub fn is_liked(self) -> bool {
        matches!(self, Self::Like)
    }
}

/// Unified playable audio origin for a track across YouTube Music, SoundCloud, and Local files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrackSource {
    YouTubeMusic { video_id: String },
    SoundCloud { url: String },
    LocalFile { path: String },
}

impl Default for TrackSource {
    fn default() -> Self {
        Self::YouTubeMusic {
            video_id: String::new(),
        }
    }
}

/// Core playable track entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub album: Option<AlbumRef>,
    pub duration_secs: Option<u64>,
    pub thumbnails: Vec<Thumbnail>,
    pub like_status: LikeStatus,
    pub is_explicit: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default)]
    pub source: TrackSource,
}

impl Track {
    /// Returns the effective `TrackSource`, gracefully defaulting empty legacy sources to YouTube Music.
    pub fn resolved_source(&self) -> TrackSource {
        match &self.source {
            TrackSource::YouTubeMusic { video_id } if video_id.trim().is_empty() => {
                TrackSource::YouTubeMusic {
                    video_id: self.id.clone(),
                }
            }
            other => other.clone(),
        }
    }
    /// Formatted comma-separated artist display string.
    pub fn artist_display(&self) -> String {
        if self.artists.is_empty() {
            return "Unknown Artist".to_owned();
        }
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Primary artist channel ID, if available.
    pub fn primary_artist_id(&self) -> Option<&str> {
        self.artists.first().and_then(|a| a.id.as_deref())
    }

    /// Highest-resolution thumbnail URL for cover art / SMTC / Discord RPC.
    pub fn best_thumbnail_url(&self) -> Option<&str> {
        Thumbnail::best_url(&self.thumbnails)
    }

    /// Formats the track duration as `m:ss` or `h:mm:ss`.
    pub fn format_duration(&self) -> String {
        self.duration_secs
            .map(format_seconds)
            .unwrap_or_else(|| "--:--".to_owned())
    }
}

/// Album metadata and optional loaded tracklist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub year: Option<u32>,
    pub thumbnails: Vec<Thumbnail>,
    pub tracks: Vec<Track>,
}

impl Album {
    pub fn artist_display(&self) -> String {
        if self.artists.is_empty() {
            return "Unknown Artist".to_owned();
        }
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn best_thumbnail_url(&self) -> Option<&str> {
        Thumbnail::best_url(&self.thumbnails)
    }
}

/// Artist profile summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub subscribers: Option<String>,
    pub thumbnails: Vec<Thumbnail>,
}

impl Artist {
    pub fn best_thumbnail_url(&self) -> Option<&str> {
        Thumbnail::best_url(&self.thumbnails)
    }
}

/// Full artist page metadata including top tracks, albums, and featured playlists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistDetail {
    pub artist: Artist,
    pub description: Option<String>,
    pub top_tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub playlists: Vec<Playlist>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub similar_artists: Vec<Artist>,
    pub radio_id: Option<String>,
}

/// Playlist metadata and optional loaded tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub track_count: Option<u64>,
    pub thumbnails: Vec<Thumbnail>,
    pub tracks: Vec<Track>,
}

impl Playlist {
    pub fn best_thumbnail_url(&self) -> Option<&str> {
        Thumbnail::best_url(&self.thumbnails)
    }
}

/// Category filter tabs in the search view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SearchTab {
    #[default]
    Songs,
    Albums,
    Artists,
    Playlists,
}

impl SearchTab {
    pub const ALL: [Self; 4] = [Self::Songs, Self::Albums, Self::Artists, Self::Playlists];

    pub fn label(self) -> &'static str {
        match self {
            Self::Songs => "Songs",
            Self::Albums => "Albums",
            Self::Artists => "Artists",
            Self::Playlists => "Playlists",
        }
    }
}

/// Categorized search results returned by the YouTube Music client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResults {
    pub query: String,
    pub songs: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    pub playlists: Vec<Playlist>,
}

/// Home / Quick Picks feed item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HomeItem {
    Track(Track),
    Album(Album),
    Playlist(Playlist),
}

/// A titled shelf on the Home / Quick Picks feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeSection {
    pub title: String,
    pub items: Vec<HomeItem>,
}

/// Formats seconds into `m:ss` or `h:mm:ss`.
pub fn format_seconds(total_secs: u64) -> String {
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}
