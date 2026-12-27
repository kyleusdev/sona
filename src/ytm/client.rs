use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use futures::future::join_all;
use rand::seq::SliceRandom;
use rustypipe::client::{RustyPipe, RustyPipeQuery};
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

    fn query_for(&self, authenticated: bool) -> RustyPipeQuery {
        if authenticated {
            self.rp.query().authenticated()
        } else {
            self.rp.query()
        }
    }

    /// Generates an autoplay / Up Next radio tracklist seeded from a track ID.
    pub async fn get_radio_tracks(&self, video_id: &str) -> Result<Vec<Track>, YtmError> {
        self.get_radio_tracks_with_auth(video_id, false).await
    }

    /// Generates an autoplay / Up Next radio tracklist seeded from a track ID, optionally
    /// attaching account cookies so YouTube Music personalizes the radio stream.
    pub async fn get_radio_tracks_with_auth(
        &self,
        video_id: &str,
        authenticated: bool,
    ) -> Result<Vec<Track>, YtmError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(YtmError::NotFound("empty video id".to_owned()));
        }

        let res = self.query_for(authenticated).music_radio_track(id).await;
        let radio = match res {
            Ok(radio) => radio,
            Err(rustypipe::error::Error::Auth(_)) if authenticated => {
                self.rp.query().music_radio_track(id).await?
            }
            Err(err) => return Err(err.into()),
        };
        Ok(radio.items.into_iter().map(map_track).collect())
    }

    /// Fetches tracks and playlists related to a seed video ID via InnerTube `next` + `browse`.
    pub async fn get_related_for_track(
        &self,
        video_id: &str,
        authenticated: bool,
    ) -> Result<RelatedBundle, YtmError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(YtmError::NotFound("empty video id".to_owned()));
        }

        let details = match self.query_for(authenticated).music_details(id).await {
            Ok(d) => d,
            Err(rustypipe::error::Error::Auth(_)) if authenticated => {
                self.rp.query().music_details(id).await?
            }
            Err(err) => return Err(err.into()),
        };

        let Some(related_id) = details.related_id else {
            return Ok(RelatedBundle::default());
        };

        let related = match self
            .query_for(authenticated)
            .music_related(&related_id)
            .await
        {
            Ok(r) => r,
            Err(rustypipe::error::Error::Auth(_)) if authenticated => {
                self.rp.query().music_related(&related_id).await?
            }
            Err(err) => return Err(err.into()),
        };

        Ok(RelatedBundle {
            tracks: related.tracks.into_iter().map(map_track).collect(),
            playlists: related
                .playlists
                .into_iter()
                .map(map_playlist_item)
                .collect(),
        })
    }

    /// Fetches the authenticated user's recent YouTube Music listening history (requires cookies).
    pub async fn get_music_history(&self, max_tracks: usize) -> Result<Vec<Track>, YtmError> {
        let page = self.rp.query().authenticated().music_history().await?;
        Ok(page
            .items
            .into_iter()
            .take(max_tracks)
            .map(|entry| map_track(entry.item))
            .collect())
    }

    /// Builds a personalized "Моя волна" tracklist seeded from the user's listening history,
    /// liked songs, and playlists via YouTube Music radio and related recommendations.
    pub async fn generate_wave(
        &self,
        mut pool: WaveSeedPool,
        mode: WaveMixMode,
        limit: usize,
    ) -> Result<Vec<Track>, YtmError> {
        // When signed in with cookies, pull recent cross-device YTM history (and first page
        // of Liked Songs if the full library hasn't finished loading yet).
        if pool.authenticated {
            if pool.has_ytm_liked {
                if let Ok(history) = self.get_music_history(25).await {
                    prepend_tracks(&mut pool.recent, history);
                }
            } else {
                let (history_res, liked_res) =
                    tokio::join!(self.get_music_history(25), self.get_liked_tracks(50));
                if let Ok(history) = history_res {
                    prepend_tracks(&mut pool.recent, history);
                }
                if let Ok(liked) = liked_res {
                    prepend_tracks(&mut pool.liked, liked.tracks);
                }
            }
        }

        let (known_ids, known_keys) = build_known_track_sets(&pool);
        let seeds = pick_diverse_seeds(
            &pool.recent,
            &pool.liked,
            &pool.playlist_tracks,
            4,
            &mut rand::rng(),
        );

        // Cold start: user has zero YTM likes, history, or playlists.
        if seeds.is_empty() {
            if mode == WaveMixMode::Personal {
                return Ok(Vec::new());
            }
            let res = self
                .search(cold_start_mood_query(mode), SearchTab::Songs)
                .await?;
            return Ok(mix_wave_candidates(
                vec![res.songs],
                &known_ids,
                &known_keys,
                false,
                limit,
                2,
            ));
        }

        let auth = pool.authenticated;
        match mode {
            WaveMixMode::Personal => {
                let radio_futs = seeds.iter().map(|seed| async move {
                    let seed_id = ytm_video_id(seed).unwrap_or_default();
                    let tracks = self.get_radio_tracks_with_auth(&seed_id, auth).await?;
                    Ok::<Vec<Track>, YtmError>(strip_leading_seed(tracks, &seed_id))
                });
                let (mut batches, first_err) = collect_ok_batches(join_all(radio_futs).await);

                if seeds.len() == 1
                    && let Some(seed_id) = ytm_video_id(&seeds[0])
                    && let Ok(related) = self.get_related_for_track(&seed_id, auth).await
                    && !related.tracks.is_empty()
                {
                    batches.push(related.tracks);
                }

                if batches.is_empty()
                    && let Some(err) = first_err
                {
                    return Err(err);
                }

                Ok(mix_wave_candidates(
                    batches,
                    &known_ids,
                    &known_keys,
                    false,
                    limit,
                    2,
                ))
            }
            WaveMixMode::Discovery => {
                let radio_futs = seeds.iter().take(3).map(|seed| async move {
                    let seed_id = ytm_video_id(seed).unwrap_or_default();
                    let tracks = self.get_radio_tracks_with_auth(&seed_id, auth).await?;
                    Ok::<Vec<Track>, YtmError>(strip_leading_seed(tracks, &seed_id))
                });
                let related_futs = seeds.iter().take(2).map(|seed| async move {
                    let seed_id = ytm_video_id(seed).unwrap_or_default();
                    let related = self.get_related_for_track(&seed_id, auth).await?;
                    Ok::<Vec<Track>, YtmError>(related.tracks)
                });
                let (radio_res, related_res) =
                    tokio::join!(join_all(radio_futs), join_all(related_futs));
                let (mut batches, first_err) = collect_ok_batches(radio_res);
                let (rel_batches, rel_err) = collect_ok_batches(related_res);
                batches.extend(rel_batches);

                if batches.is_empty()
                    && let Some(err) = first_err.or(rel_err)
                {
                    return Err(err);
                }

                let mut mixed =
                    mix_wave_candidates(batches.clone(), &known_ids, &known_keys, true, limit, 2);
                if mixed.len() < 12 {
                    mixed = mix_wave_candidates(
                        batches.clone(),
                        &known_ids,
                        &known_keys,
                        true,
                        limit,
                        3,
                    );
                }
                if mixed.is_empty() {
                    mixed = mix_wave_candidates(batches, &known_ids, &known_keys, false, limit, 2);
                }
                Ok(mixed)
            }
            WaveMixMode::Energy | WaveMixMode::Chill | WaveMixMode::Focus => {
                let related_futs = seeds.iter().take(2).map(|seed| async move {
                    let seed_id = ytm_video_id(seed).unwrap_or_default();
                    self.get_related_for_track(&seed_id, auth).await
                });
                let artist_seed = seeds.iter().find_map(usable_primary_artist);
                let artist_search_fut = async {
                    let artist = artist_seed.as_deref()?;
                    let query = format!("{artist} {}", mood_artist_hint(mode));
                    self.search(&query, SearchTab::Songs).await.ok()
                };

                let (related_results, artist_search) =
                    tokio::join!(join_all(related_futs), artist_search_fut);

                let mut matched_playlist_ids = Vec::new();
                let mut seen_pl = HashSet::new();
                let mut related_tracks_batches = Vec::new();
                for bundle in related_results.into_iter().flatten() {
                    if !bundle.tracks.is_empty() {
                        related_tracks_batches.push(bundle.tracks);
                    }
                    for pl in bundle.playlists {
                        if matches_mood_playlist_title(mode, &pl.title)
                            && seen_pl.insert(pl.id.clone())
                        {
                            matched_playlist_ids.push(pl.id);
                        }
                    }
                }

                // Prefer playlists related to the user's seeds that match the requested mood.
                let pl_futs =
                    matched_playlist_ids
                        .into_iter()
                        .take(2)
                        .map(|pl_id| async move {
                            self.get_playlist(&pl_id, 24).await.map(|pl| pl.tracks)
                        });

                // Also seed a mood-steered radio if the artist+mood search matched the artist.
                let mood_radio_fut = async {
                    let results = artist_search?;
                    let artist = artist_seed.as_deref()?;
                    let best = results
                        .songs
                        .into_iter()
                        .find(|t| track_matches_artist_hint(t, artist))?;
                    let best_id = ytm_video_id(&best)?;
                    self.get_radio_tracks_with_auth(&best_id, auth).await.ok()
                };

                let (pl_results, mood_radio) = tokio::join!(join_all(pl_futs), mood_radio_fut);
                let (mut batches, _) = collect_ok_batches(pl_results);
                if let Some(radio) = mood_radio
                    && !radio.is_empty()
                {
                    batches.push(radio);
                }

                let mut mixed =
                    mix_wave_candidates(batches.clone(), &known_ids, &known_keys, false, limit, 2);
                if mixed.len() < 12 {
                    // Blend curated mood tracks (plus related tracks for Energy/Chill) if the
                    // user's niche artists had no mood-tagged playlists or tracks.
                    if let Ok(fallback) = self
                        .search(cold_start_mood_query(mode), SearchTab::Songs)
                        .await
                        && !fallback.songs.is_empty()
                    {
                        batches.push(fallback.songs);
                    }
                    if mode != WaveMixMode::Focus {
                        batches.extend(related_tracks_batches);
                    }
                    mixed = mix_wave_candidates(batches, &known_ids, &known_keys, false, limit, 2);
                }
                Ok(mixed)
            }
        }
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
}

/// Direct audio stream candidate extracted via RustyPipe's native InnerTube player API.
#[derive(Debug, Clone)]
pub struct FastAudioStream {
    pub url: String,
    pub ext: &'static str,
    pub size: u64,
    pub user_agent: String,
}

impl YtmClient {
    /// Attempts fast pure-Rust direct audio stream extraction via a specific RustyPipe
    /// InnerTube client, returning the highest-bitrate Opus/AAC stream along with the
    /// exact matching `User-Agent` required by `googlevideo.com`.
    pub async fn resolve_fast_audio_stream_for_client(
        &self,
        video_id: &str,
        client_type: rustypipe::client::ClientType,
    ) -> Result<FastAudioStream, YtmError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(YtmError::NotFound("empty video id".to_owned()));
        }

        let query = self.rp.query();
        let player = query.player_from_client(id, client_type).await?;
        let user_agent = query.user_agent(client_type).into_owned();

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
        Ok(FastAudioStream {
            url: best.url,
            ext,
            size: best.size,
            user_agent,
        })
    }

    /// Attempts fast pure-Rust direct audio stream extraction via RustyPipe's native InnerTube
    /// player endpoints (typically ~150-500 ms with zero subprocess overhead).
    pub async fn resolve_fast_audio_stream(
        &self,
        video_id: &str,
    ) -> Result<FastAudioStream, YtmError> {
        use rustypipe::client::ClientType;
        let mut last_err = None;
        for client_type in [ClientType::Tv, ClientType::Ios, ClientType::Android] {
            match self
                .resolve_fast_audio_stream_for_client(video_id, client_type)
                .await
            {
                Ok(stream) => return Ok(stream),
                Err(err) => last_err = Some(err),
            }
        }
        Err(last_err.unwrap_or_else(|| YtmError::NotFound("no audio streams".to_owned())))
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

/// Tuning mode for personalized "Моя волна" generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveMixMode {
    Personal,
    Energy,
    Chill,
    Focus,
    Discovery,
}

/// User taste signals passed into [`YtmClient::generate_wave`].
#[derive(Debug, Clone, Default)]
pub struct WaveSeedPool {
    /// Recently played tracks (newest first).
    pub recent: Vec<Track>,
    /// Liked tracks from Sona and/or YouTube Music (newest first).
    pub liked: Vec<Track>,
    /// Tracks from synced/local playlists.
    pub playlist_tracks: Vec<Track>,
    /// Whether `liked` already includes synced YTM Liked Songs (skips redundant 1-page fetch).
    pub has_ytm_liked: bool,
    /// Whether account cookies are active for authenticated InnerTube calls.
    pub authenticated: bool,
}

/// Tracks and playlists related to a single seed track.
#[derive(Debug, Clone, Default)]
pub struct RelatedBundle {
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
}

/// Extracts a valid YouTube Music video ID if the track is backed by YouTube Music.
pub fn ytm_video_id(track: &Track) -> Option<String> {
    match track.resolved_source() {
        TrackSource::YouTubeMusic { video_id } => {
            let trimmed = video_id.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        _ => None,
    }
}

fn normalize_key_part(s: &str) -> String {
    s.trim().to_lowercase()
}

fn primary_artist_key(track: &Track) -> String {
    track
        .artists
        .first()
        .map(|a| normalize_key_part(&a.name))
        .unwrap_or_default()
}

fn track_dedupe_key(track: &Track) -> String {
    format!(
        "{}\u{0}{}",
        normalize_key_part(&track.title),
        primary_artist_key(track)
    )
}

fn usable_primary_artist(track: &Track) -> Option<String> {
    let name = track.artists.first()?.name.trim();
    if name.is_empty()
        || name.eq_ignore_ascii_case("various artists")
        || name.eq_ignore_ascii_case("unknown artist")
    {
        None
    } else {
        Some(name.to_owned())
    }
}

fn track_matches_artist_hint(track: &Track, artist_hint: &str) -> bool {
    let needle = normalize_key_part(artist_hint);
    if needle.is_empty() {
        return false;
    }
    track.artists.iter().any(|a| {
        let cand = normalize_key_part(&a.name);
        !cand.is_empty() && (cand.contains(&needle) || needle.contains(&cand))
    })
}

fn prepend_tracks(dst: &mut Vec<Track>, mut incoming: Vec<Track>) {
    if incoming.is_empty() {
        return;
    }
    incoming.append(dst);
    *dst = incoming;
}

fn build_known_track_sets(pool: &WaveSeedPool) -> (HashSet<String>, HashSet<String>) {
    let mut ids = HashSet::new();
    let mut keys = HashSet::new();
    for t in pool
        .recent
        .iter()
        .chain(pool.liked.iter())
        .chain(pool.playlist_tracks.iter())
    {
        ids.insert(t.id.clone());
        if let Some(vid) = ytm_video_id(t) {
            ids.insert(vid);
        }
        keys.insert(track_dedupe_key(t));
    }
    (ids, keys)
}

fn strip_leading_seed(mut tracks: Vec<Track>, seed_id: &str) -> Vec<Track> {
    if tracks
        .first()
        .is_some_and(|t| t.id == seed_id || ytm_video_id(t).as_deref() == Some(seed_id))
    {
        tracks.remove(0);
    }
    tracks
}

fn collect_ok_batches(
    results: Vec<Result<Vec<Track>, YtmError>>,
) -> (Vec<Vec<Track>>, Option<YtmError>) {
    let mut batches = Vec::new();
    let mut first_err = None;
    for res in results {
        match res {
            Ok(tracks) if !tracks.is_empty() => batches.push(tracks),
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(error = %err, "Wave source batch failed");
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }
    (batches, first_err)
}

fn cold_start_mood_query(mode: WaveMixMode) -> &'static str {
    match mode {
        WaveMixMode::Personal => "indie electronic alternative pop hits",
        WaveMixMode::Energy => "energetic electronic rock dance workout",
        WaveMixMode::Chill => "chill indie dream pop night drive",
        WaveMixMode::Focus => "ambient lofi instrumental focus study",
        WaveMixMode::Discovery => "new indie alternative electronic releases",
    }
}

fn mood_artist_hint(mode: WaveMixMode) -> &'static str {
    match mode {
        WaveMixMode::Energy => "energy remix",
        WaveMixMode::Chill => "chill acoustic",
        WaveMixMode::Focus => "instrumental",
        WaveMixMode::Personal | WaveMixMode::Discovery => "",
    }
}

fn matches_mood_playlist_title(mode: WaveMixMode, title: &str) -> bool {
    let lower = title.to_lowercase();
    let keywords: &[&str] = match mode {
        WaveMixMode::Energy => &[
            "workout",
            "energy",
            "energetic",
            "hype",
            "pump",
            "gym",
            "running",
            "party",
            "upbeat",
            "drive",
            "dance",
            "club",
            "power",
            "бодр",
            "энерг",
            "трен",
            "спорт",
            "драйв",
            "вечерин",
        ],
        WaveMixMode::Chill => &[
            "chill",
            "calm",
            "relax",
            "mellow",
            "acoustic",
            "sleep",
            "night",
            "soft",
            "lofi",
            "lo-fi",
            "unplugged",
            "ambient",
            "спокой",
            "релакс",
            "вечер",
            "ноч",
            "чилл",
        ],
        WaveMixMode::Focus => &[
            "focus",
            "study",
            "work",
            "instrumental",
            "ambient",
            "lofi",
            "lo-fi",
            "coding",
            "concentration",
            "beats",
            "soundtrack",
            "фокус",
            "работ",
            "учеб",
            "инструментал",
            "концентр",
        ],
        WaveMixMode::Personal | WaveMixMode::Discovery => return false,
    };
    keywords.iter().any(|kw| lower.contains(kw))
}

/// Samples up to `max_seeds` YouTube Music seed tracks across recent plays, likes, and playlists,
/// preferring distinct primary artists so radio mixes stay diverse.
fn pick_diverse_seeds<R: rand::Rng>(
    recent: &[Track],
    liked: &[Track],
    playlists: &[Track],
    max_seeds: usize,
    rng: &mut R,
) -> Vec<Track> {
    if max_seeds == 0 {
        return Vec::new();
    }

    let mut chosen = Vec::with_capacity(max_seeds);
    let mut seen_ids = HashSet::new();
    let mut seen_artists = HashSet::new();

    let mut pick_from = |source: &[Track], window: usize, quota: usize, distinct_artist: bool| {
        let mut pool: Vec<Track> = source
            .iter()
            .filter(|t| ytm_video_id(t).is_some())
            .take(window)
            .cloned()
            .collect();
        pool.shuffle(rng);

        let mut picked_here = 0usize;
        for track in pool {
            if chosen.len() >= max_seeds || picked_here >= quota {
                break;
            }
            let Some(vid) = ytm_video_id(&track) else {
                continue;
            };
            if seen_ids.contains(&vid) {
                continue;
            }
            let artist = primary_artist_key(&track);
            if distinct_artist && !artist.is_empty() && seen_artists.contains(&artist) {
                continue;
            }
            seen_ids.insert(vid);
            if !artist.is_empty() {
                seen_artists.insert(artist);
            }
            chosen.push(track);
            picked_here += 1;
        }
    };

    // Balanced blend: up to 2 recent listens + up to 2 liked tracks, then fill from playlists.
    pick_from(recent, 16, 2, true);
    pick_from(liked, 60, 2, true);
    pick_from(playlists, 80, max_seeds, true);
    pick_from(liked, 120, max_seeds, true);
    pick_from(recent, 40, max_seeds, true);
    // Single-artist library fallback: allow another track from the same artist if still short.
    pick_from(recent, 20, max_seeds, false);
    pick_from(liked, 40, max_seeds, false);
    pick_from(playlists, 40, max_seeds, false);

    chosen
}

/// Round-robin interleaves candidate tracklists, deduplicates by ID and normalized title+artist,
/// optionally filters out known tracks (for Discovery), and caps tracks per artist.
fn mix_wave_candidates(
    batches: Vec<Vec<Track>>,
    known_ids: &HashSet<String>,
    known_keys: &HashSet<String>,
    exclude_known: bool,
    limit: usize,
    max_per_artist: usize,
) -> Vec<Track> {
    if limit == 0 || batches.is_empty() {
        return Vec::new();
    }

    let max_len = batches.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::with_capacity(limit);
    let mut overflow = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_keys = HashSet::new();
    let mut artist_counts: HashMap<String, usize> = HashMap::new();

    for idx in 0..max_len {
        for batch in &batches {
            if out.len() >= limit {
                return out;
            }
            let Some(track) = batch.get(idx) else {
                continue;
            };
            let vid = ytm_video_id(track).unwrap_or_else(|| track.id.clone());
            let key = track_dedupe_key(track);

            if exclude_known
                && (known_ids.contains(&track.id)
                    || known_ids.contains(&vid)
                    || known_keys.contains(&key))
            {
                continue;
            }
            if !seen_ids.insert(vid) || !seen_keys.insert(key) {
                continue;
            }

            let artist = primary_artist_key(track);
            if !artist.is_empty() && max_per_artist > 0 {
                let count = artist_counts.entry(artist).or_insert(0);
                if *count >= max_per_artist {
                    overflow.push(track.clone());
                    continue;
                }
                *count += 1;
            }
            out.push(track.clone());
        }
    }

    // If strict per-artist cap produced a sparse mix on a narrow seed pool, relax gently.
    let min_target = limit.min(18);
    if out.len() < min_target {
        for track in overflow {
            if out.len() >= min_target {
                break;
            }
            out.push(track);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn ytm_track(id: &str, title: &str, artist: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: title.to_owned(),
            artists: vec![ArtistRef {
                id: None,
                name: artist.to_owned(),
            }],
            album: None,
            duration_secs: Some(200),
            thumbnails: Vec::new(),
            like_status: LikeStatus::Unknown,
            is_explicit: false,
            source: TrackSource::YouTubeMusic {
                video_id: id.to_owned(),
            },
        }
    }

    fn local_track(id: &str, title: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: title.to_owned(),
            artists: vec![ArtistRef {
                id: None,
                name: "Local Artist".to_owned(),
            }],
            album: None,
            duration_secs: Some(180),
            thumbnails: Vec::new(),
            like_status: LikeStatus::Unknown,
            is_explicit: false,
            source: TrackSource::LocalFile {
                path: format!("C:/Music/{id}.mp3"),
            },
        }
    }

    #[test]
    fn pick_diverse_seeds_prefers_distinct_artists_and_skips_non_ytm() {
        let mut rng = StdRng::seed_from_u64(42);
        let recent = vec![
            local_track("loc1", "Local Song"),
            ytm_track("r1", "Track 1", "Кино"),
            ytm_track("r2", "Track 2", "Кино"),
            ytm_track("r3", "Track 3", "Молчат Дома"),
        ];
        let liked = vec![
            ytm_track("l1", "Track 4", "Кино"),
            ytm_track("l2", "Track 5", "Daft Punk"),
            ytm_track("l3", "Track 6", "Электрофорез"),
        ];
        let playlists = vec![ytm_track("p1", "Track 7", "Justice")];

        let seeds = pick_diverse_seeds(&recent, &liked, &playlists, 4, &mut rng);
        assert_eq!(seeds.len(), 4);
        assert!(seeds.iter().all(|t| ytm_video_id(t).is_some()));

        let unique_artists: HashSet<String> = seeds.iter().map(primary_artist_key).collect();
        assert_eq!(unique_artists.len(), 4);
    }

    #[test]
    fn mix_wave_candidates_interleaves_dedupes_and_caps_artists() {
        let batch_a = vec![
            ytm_track("a1", "Alpha", "Artist A"),
            ytm_track("a2", "Beta", "Artist A"),
            ytm_track("a3", "Gamma", "Artist A"), // capped by max_per_artist = 2
            ytm_track("dup_id", "Same Song", "Artist C"),
        ];
        let batch_b = vec![
            ytm_track("b1", "Delta", "Artist B"),
            ytm_track("dup_key", "  same song ", "artist c"), // duplicate by title+artist
            ytm_track("b2", "Epsilon", "Artist D"),
        ];

        let mixed = mix_wave_candidates(
            vec![batch_a, batch_b],
            &HashSet::new(),
            &HashSet::new(),
            false,
            10,
            2,
        );

        // Interleaved: a1 (A), b1 (B), a2 (A), dup_key (C), b2 (D), then overflow a3 (A) since < 10
        assert_eq!(mixed[0].id, "a1");
        assert_eq!(mixed[1].id, "b1");
        let same_song_count = mixed
            .iter()
            .filter(|t| t.title.trim().eq_ignore_ascii_case("same song"))
            .count();
        assert_eq!(same_song_count, 1);
    }

    #[test]
    fn mix_wave_candidates_discovery_excludes_known_tracks() {
        let pool = WaveSeedPool {
            recent: vec![ytm_track("k1", "Known Song", "Artist X")],
            liked: vec![ytm_track("k2", "Liked Hit", "Artist Y")],
            ..Default::default()
        };
        let (known_ids, known_keys) = build_known_track_sets(&pool);

        let batch = vec![
            ytm_track("k1", "Known Song", "Artist X"),
            ytm_track("k2_alt", "liked hit", "artist y"),
            ytm_track("new1", "Fresh Cut", "Artist Z"),
        ];

        let mixed = mix_wave_candidates(vec![batch], &known_ids, &known_keys, true, 10, 2);
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed[0].id, "new1");
    }

    #[test]
    fn mood_playlist_title_matches_english_and_russian() {
        assert!(matches_mood_playlist_title(
            WaveMixMode::Chill,
            "Вечерний чилл и акустика"
        ));
        assert!(matches_mood_playlist_title(
            WaveMixMode::Energy,
            "High Energy Workout Rock"
        ));
        assert!(matches_mood_playlist_title(
            WaveMixMode::Focus,
            "Инструментальный фокус для работы"
        ));
        assert!(!matches_mood_playlist_title(
            WaveMixMode::Focus,
            "Top 100 Songs Germany"
        ));
    }
}
