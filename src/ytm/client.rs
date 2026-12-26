use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use rustypipe::client::RustyPipe;
use rustypipe::model as rp;
use rustypipe::model::richtext::ToPlaintext;
use thiserror::Error;

use crate::ytm::models::{
    Album, AlbumRef, Artist, ArtistDetail, ArtistRef, HomeItem, HomeSection, LikeStatus, Playlist,
    SearchResults, SearchTab, Thumbnail, Track, TrackSource,
};

/// Default request timeout for YouTube Music InnerTube calls.
const INNERTUBE_TIMEOUT: Duration = Duration::from_secs(20);
/// Default upper bound when paginating a playlist (matches YouTube Music's 5,000-track ceiling).
pub const DEFAULT_PLAYLIST_TRACK_LIMIT: usize = 5_000;

#[derive(Debug, Error)]
pub enum YtmError {
    #[error("Failed to initialize YouTube Music client: {0}")]
    Init(String),
    #[error("Search query cannot be empty")]
    EmptyQuery,
    #[error("InnerTube request failed: {0}")]
    Api(String),
    #[error("Requested item was not found: {0}")]
    NotFound(String),
    #[error("Authentication required to access library data")]
    Unauthenticated,
}

impl From<rustypipe::error::Error> for YtmError {
    fn from(err: rustypipe::error::Error) -> Self {
        match &err {
            rustypipe::error::Error::Auth(_) => Self::Unauthenticated,
            rustypipe::error::Error::Extraction(rustypipe::error::ExtractionError::NotFound {
                id,
                ..
            }) => Self::NotFound(id.clone()),
            _ => Self::Api(err.to_string()),
        }
    }
}

/// Async YouTube Music InnerTube client backed by `rustypipe`.
///
/// Cloning is cheap (`Arc`-backed internally) and safe to share across background tasks.
#[derive(Clone)]
pub struct YtmClient {
    rp: RustyPipe,
}

impl std::fmt::Debug for YtmClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YtmClient").finish_non_exhaustive()
    }
}

impl YtmClient {
    /// Creates a new `YtmClient`, storing RustyPipe's client/auth cache in `storage_dir`
    /// when provided (and never writing report files or spawning botguard binaries).
    pub fn with_storage_dir(storage_dir: Option<PathBuf>) -> Result<Self, YtmError> {
        let mut builder = RustyPipe::builder()
            .no_reporter()
            .no_botguard()
            .timeout(INNERTUBE_TIMEOUT);

        if let Some(dir) = storage_dir {
            match std::fs::create_dir_all(&dir) {
                Ok(()) => {
                    builder = builder.storage_dir(dir);
                }
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        path = %dir.display(),
                        "Could not create RustyPipe storage dir; falling back to in-memory cache"
                    );
                    builder = builder.no_storage();
                }
            }
        } else {
            builder = builder.no_storage();
        }

        let rp = builder.build().map_err(|e| YtmError::Init(e.to_string()))?;

        Ok(Self { rp })
    }

    /// Creates a client without disk persistence (ideal for tests or fallback initialization).
    pub fn in_memory() -> Result<Self, YtmError> {
        Self::with_storage_dir(None)
    }

    /// Exposes the underlying `RustyPipe` instance for authentication and user-library queries.
    pub fn inner(&self) -> &RustyPipe {
        &self.rp
    }

    /// Searches YouTube Music for a specific category tab (Songs, Albums, Artists, or Playlists).
    pub async fn search(&self, query: &str, tab: SearchTab) -> Result<SearchResults, YtmError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(YtmError::EmptyQuery);
        }

        let mut results = SearchResults {
            query: trimmed.to_owned(),
            ..Default::default()
        };

        let q = self.rp.query();
        match tab {
            SearchTab::Songs => {
                let res = q.music_search_tracks(trimmed).await?;
                results.songs = res.items.items.into_iter().map(map_track).collect();
            }
            SearchTab::Albums => {
                let res = q.music_search_albums(trimmed).await?;
                results.albums = res.items.items.into_iter().map(map_album_item).collect();
            }
            SearchTab::Artists => {
                let res = q.music_search_artists(trimmed).await?;
                results.artists = res.items.items.into_iter().map(map_artist_item).collect();
            }
            SearchTab::Playlists => {
                // Fetch curated YTM playlists and community playlists concurrently, deduplicating by ID.
                let (ytm_res, community_res) = tokio::join!(
                    q.music_search_playlists(trimmed, false),
                    q.music_search_playlists(trimmed, true)
                );

                let mut seen = HashSet::new();
                let mut playlists = Vec::new();
                let mut had_success = false;
                let mut first_err: Option<YtmError> = None;

                for res in [ytm_res, community_res] {
                    match res {
                        Ok(page) => {
                            had_success = true;
                            for item in page.items.items {
                                if seen.insert(item.id.clone()) {
                                    playlists.push(map_playlist_item(item));
                                }
                            }
                        }
                        Err(err) => {
                            tracing::debug!(error = %err, "Playlist search partition failed");
                            if first_err.is_none() {
                                first_err = Some(err.into());
                            }
                        }
                    }
                }

                if !had_success {
                    return Err(first_err
                        .unwrap_or_else(|| YtmError::Api("Playlist search failed".to_owned())));
                }

                results.playlists = playlists;
            }
        }

        Ok(results)
    }

    /// Executes an unfiltered YouTube Music search and partitions items into songs, albums,
    /// artists, and playlists.
    pub async fn search_all(&self, query: &str) -> Result<SearchResults, YtmError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(YtmError::EmptyQuery);
        }

        let res = self.rp.query().music_search_main(trimmed).await?;
        let mut out = SearchResults {
            query: trimmed.to_owned(),
            ..Default::default()
        };

        for item in res.items.items {
            match item {
                rp::MusicItem::Track(t) => out.songs.push(map_track(t)),
                rp::MusicItem::Album(a) => out.albums.push(map_album_item(a)),
                rp::MusicItem::Artist(ar) => out.artists.push(map_artist_item(ar)),
                rp::MusicItem::Playlist(pl) => out.playlists.push(map_playlist_item(pl)),
                rp::MusicItem::User(_) => {}
            }
        }

        Ok(out)
    }

    /// Fetches query autocomplete suggestions from YouTube Music.
    pub async fn search_suggestions(&self, query: &str) -> Result<Vec<String>, YtmError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let suggestion = self.rp.query().music_search_suggestion(trimmed).await?;
        Ok(suggestion.terms)
    }

    /// Fetches playlist metadata and up to `max_tracks` tracks via InnerTube pagination.
    pub async fn get_playlist(
        &self,
        playlist_id: &str,
        max_tracks: usize,
    ) -> Result<Playlist, YtmError> {
        let id = playlist_id.trim();
        if id.is_empty() {
            return Err(YtmError::NotFound("empty playlist id".to_owned()));
        }

        let q = if self.rp.user_auth_check_cookie().await.is_ok() {
            self.rp.query().authenticated()
        } else {
            self.rp.query()
        };
        let mut playlist = q.music_playlist(id).await?;

        if max_tracks > playlist.tracks.items.len()
            && playlist.tracks.ctoken.is_some()
            && let Err(err) = playlist.tracks.extend_limit(&q, max_tracks).await
        {
            tracing::warn!(
                playlist_id = id,
                loaded = playlist.tracks.items.len(),
                error = %err,
                "Stopped playlist continuation early; returning already loaded tracks"
            );
        }

        Ok(map_playlist_full(playlist))
    }

    /// Fetches a full YouTube Music album including its tracklist.
    pub async fn get_album(&self, album_id: &str) -> Result<Album, YtmError> {
        let id = album_id.trim();
        if id.is_empty() {
            return Err(YtmError::NotFound("empty album id".to_owned()));
        }

        let album = self.rp.query().music_album(id).await?;
        Ok(map_album_full(album))
    }

    /// Fetches a YouTube Music artist profile with top tracks, albums, and playlists.
    pub async fn get_artist(&self, artist_id: &str) -> Result<ArtistDetail, YtmError> {
        let id = artist_id.trim();
        if id.is_empty() {
            return Err(YtmError::NotFound("empty artist id".to_owned()));
        }

        let artist = self.rp.query().music_artist(id, false).await?;
        Ok(map_artist_full(artist))
    }

    /// Fetches rich metadata for a single track ID.
    pub async fn get_track_details(&self, video_id: &str) -> Result<Track, YtmError> {
        let details = self.rp.query().music_details(video_id).await?;
        Ok(map_track(details.track))
    }

    /// Generates an autoplay / Up Next radio tracklist seeded from a track ID.
    pub async fn get_radio_tracks(&self, video_id: &str) -> Result<Vec<Track>, YtmError> {
        let radio = self.rp.query().music_radio_track(video_id).await?;
        Ok(radio.items.into_iter().map(map_track).collect())
    }

    /// Builds unauthenticated Home / Quick Picks shelves from YouTube Music charts and new releases.
    pub async fn get_home_sections(&self) -> Result<Vec<HomeSection>, YtmError> {
        let q = self.rp.query();
        let (charts_res, new_albums_res) = tokio::join!(q.music_charts(None), q.music_new_albums());

        let mut sections = Vec::new();
        let mut first_err: Option<YtmError> = None;

        match charts_res {
            Ok(charts) => {
                if !charts.top_tracks.is_empty() {
                    sections.push(HomeSection {
                        title: "Top Tracks".to_owned(),
                        items: charts
                            .top_tracks
                            .into_iter()
                            .take(12)
                            .map(|t| HomeItem::Track(map_track(t)))
                            .collect(),
                    });
                }
                if !charts.trending_tracks.is_empty() {
                    sections.push(HomeSection {
                        title: "Trending Now".to_owned(),
                        items: charts
                            .trending_tracks
                            .into_iter()
                            .take(12)
                            .map(|t| HomeItem::Track(map_track(t)))
                            .collect(),
                    });
                }
                if !charts.playlists.is_empty() {
                    sections.push(HomeSection {
                        title: "Featured Charts".to_owned(),
                        items: charts
                            .playlists
                            .into_iter()
                            .take(12)
                            .map(|p| HomeItem::Playlist(map_playlist_item(p)))
                            .collect(),
                    });
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to fetch YouTube Music charts");
                first_err = Some(err.into());
            }
        }

        match new_albums_res {
            Ok(albums) => {
                if !albums.is_empty() {
                    sections.push(HomeSection {
                        title: "New Releases".to_owned(),
                        items: albums
                            .into_iter()
                            .take(12)
                            .map(|a| HomeItem::Album(map_album_item(a)))
                            .collect(),
                    });
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to fetch YouTube Music new albums");
                if first_err.is_none() {
                    first_err = Some(err.into());
                }
            }
        }

        if sections.is_empty()
            && let Some(err) = first_err
        {
            return Err(err);
        }

        Ok(sections)
    }

    /// Fetches the authenticated user's Liked Songs playlist (requires browser cookies).
    pub async fn get_liked_tracks(&self, max_tracks: usize) -> Result<Playlist, YtmError> {
        let q = self.rp.query().authenticated();
        let mut playlist = q.music_liked_tracks().await?;

        if max_tracks > playlist.tracks.items.len()
            && playlist.tracks.ctoken.is_some()
            && let Err(err) = playlist.tracks.extend_limit(&q, max_tracks).await
        {
            tracing::warn!(
                loaded = playlist.tracks.items.len(),
                error = %err,
                "Stopped Liked Songs pagination early"
            );
        }

        let mut mapped = map_playlist_full(playlist);
        if mapped.title.is_empty() {
            mapped.title = "Liked Songs".to_owned();
        }
        for track in &mut mapped.tracks {
            track.like_status = LikeStatus::Like;
        }
        Ok(mapped)
    }

    /// Fetches the authenticated user's saved YouTube Music playlists (requires browser cookies).
    pub async fn get_saved_playlists(&self) -> Result<Vec<Playlist>, YtmError> {
        let q = self.rp.query().authenticated();
        let mut page = q.music_saved_playlists().await?;
        let _ = page.extend_limit(&q, 100).await;
        Ok(page.items.into_iter().map(map_playlist_item).collect())
    }

    /// Fetches the authenticated user's saved YouTube Music albums (requires browser cookies).
    pub async fn get_saved_albums(&self) -> Result<Vec<Album>, YtmError> {
        let q = self.rp.query().authenticated();
        let mut page = q.music_saved_albums().await?;
        let _ = page.extend_limit(&q, 100).await;
        Ok(page.items.into_iter().map(map_album_item).collect())
    }

    /// Attempts fast pure-Rust direct audio stream extraction via RustyPipe's native InnerTube
    /// player endpoints (typically ~100-500 ms with zero subprocess overhead).
    /// Returns `(url, ext, expected_size_bytes)` for the highest-bitrate Opus/AAC audio stream.
    pub async fn resolve_fast_audio_stream(
        &self,
        video_id: &str,
    ) -> Result<(String, &'static str, u64), YtmError> {
        use rustypipe::client::ClientType;
        let id = video_id.trim();
        if id.is_empty() {
            return Err(YtmError::NotFound("empty video id".to_owned()));
        }

        let player = self
            .rp
            .query()
            .player_from_clients(
                id,
                &[
                    ClientType::Ios,
                    ClientType::Android,
                    ClientType::Tv,
                    ClientType::Desktop,
                ],
            )
            .await?;

        let best = player
            .audio_streams
            .into_iter()
            .filter(|s| !s.url.is_empty())
            .max_by_key(|s| {
                let is_opus_or_aac = matches!(
                    s.mime.as_str(),
                    "audio/webm" | "audio/mp4" | "audio/ogg" | "audio/mpeg"
                );
                (is_opus_or_aac, s.bitrate)
            })
            .ok_or_else(|| YtmError::NotFound("no audio streams in player response".to_owned()))?;

        let ext = match best.mime.as_str() {
            "audio/webm" => "webm",
            "audio/mp4" => "m4a",
            "audio/ogg" => "ogg",
            "audio/mpeg" => "mp3",
            _ => "webm",
        };
        Ok((best.url, ext, best.size))
    }
}

pub(crate) fn map_thumbnail(t: rp::Thumbnail) -> Thumbnail {
    Thumbnail {
        url: t.url,
        width: t.width,
        height: t.height,
    }
}

pub(crate) fn map_artist_ref(a: rp::ArtistId) -> ArtistRef {
    ArtistRef {
        id: a.id,
        name: a.name,
    }
}

pub(crate) fn map_album_ref(a: rp::AlbumId) -> AlbumRef {
    AlbumRef {
        id: a.id,
        name: a.name,
    }
}

fn normalize_artists(
    raw: Vec<rp::ArtistId>,
    primary_id: Option<String>,
    by_va: bool,
) -> Vec<ArtistRef> {
    let mut artists: Vec<ArtistRef> = raw.into_iter().map(map_artist_ref).collect();
    if artists.is_empty() && by_va {
        artists.push(ArtistRef {
            id: None,
            name: "Various Artists".to_owned(),
        });
    } else if let (Some(first), Some(id)) = (artists.first_mut(), primary_id)
        && first.id.is_none()
    {
        first.id = Some(id);
    }
    artists
}

pub(crate) fn map_track(t: rp::TrackItem) -> Track {
    let artists = normalize_artists(t.artists, t.artist_id, t.by_va);

    let video_id = t.id.clone();
    Track {
        id: t.id,
        title: t.name,
        artists,
        album: t.album.map(map_album_ref),
        duration_secs: t.duration.map(u64::from),
        thumbnails: t.cover.into_iter().map(map_thumbnail).collect(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        source: TrackSource::YouTubeMusic { video_id },
    }
}

pub(crate) fn map_album_item(a: rp::AlbumItem) -> Album {
    let artists = normalize_artists(a.artists, a.artist_id, a.by_va);

    Album {
        id: a.id,
        title: a.name,
        artists,
        year: a.year.map(u32::from),
        thumbnails: a.cover.into_iter().map(map_thumbnail).collect(),
        tracks: Vec::new(),
    }
}

pub(crate) fn map_album_full(a: rp::MusicAlbum) -> Album {
    let artists = normalize_artists(a.artists, a.artist_id, a.by_va);

    Album {
        id: a.id,
        title: a.name,
        artists,
        year: a.year.map(u32::from),
        thumbnails: a.cover.into_iter().map(map_thumbnail).collect(),
        tracks: a.tracks.into_iter().map(map_track).collect(),
    }
}

pub(crate) fn map_artist_item(a: rp::ArtistItem) -> Artist {
    Artist {
        id: a.id,
        name: a.name,
        subscribers: a.subscriber_count.map(format_compact_count),
        thumbnails: a.avatar.into_iter().map(map_thumbnail).collect(),
    }
}

pub(crate) fn map_artist_full(a: rp::MusicArtist) -> ArtistDetail {
    ArtistDetail {
        artist: Artist {
            id: a.id,
            name: a.name,
            subscribers: a.subscriber_count.map(format_compact_count),
            thumbnails: a.header_image.into_iter().map(map_thumbnail).collect(),
        },
        description: a.description,
        top_tracks: a.tracks.into_iter().map(map_track).collect(),
        albums: a.albums.into_iter().map(map_album_item).collect(),
        playlists: a.playlists.into_iter().map(map_playlist_item).collect(),
        radio_id: a.radio_id,
    }
}

pub(crate) fn map_playlist_item(p: rp::MusicPlaylistItem) -> Playlist {
    let author = p
        .channel
        .map(|c| c.name)
        .or_else(|| p.from_ytm.then(|| "YouTube Music".to_owned()));

    Playlist {
        id: p.id,
        title: p.name,
        author,
        description: None,
        track_count: p.track_count,
        thumbnails: p.thumbnail.into_iter().map(map_thumbnail).collect(),
        tracks: Vec::new(),
    }
}

pub(crate) fn map_playlist_full(p: rp::MusicPlaylist) -> Playlist {
    let author = p
        .channel
        .map(|c| c.name)
        .or_else(|| p.from_ytm.then(|| "YouTube Music".to_owned()));

    let tracks: Vec<Track> = p.tracks.items.into_iter().map(map_track).collect();
    let track_count = p.track_count.or(Some(tracks.len() as u64));

    Playlist {
        id: p.id,
        title: p.name,
        author,
        description: p.description.map(|rt| rt.to_plaintext()),
        track_count,
        thumbnails: p.thumbnail.into_iter().map(map_thumbnail).collect(),
        tracks,
    }
}

fn format_compact_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M subscribers", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K subscribers", count as f64 / 1_000.0)
    } else {
        format!("{count} subscribers")
    }
}
