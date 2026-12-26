use std::time::{Duration, Instant};

use iced::widget::scrollable;
use iced::{Task, widget, window};
use raw_window_handle::RawWindowHandle;

use crate::app::message::{Message, Route};
use crate::app::state::{
    AppState, DetailContent, PendingRoomPlayback, RoomPillSummary, YtDlpStatus,
    lyrics_scrollable_id, search_input_id,
};
use crate::audio::commands::{AudioCommand, AudioEvent, PlaybackState};
use crate::audio::eq::{EQ_BAND_COUNT, EQ_MAX_DB, EQ_MIN_DB, EqPreset};
use crate::audio::queue::PreviousAction;
use crate::integrations::discord_rpc::PresenceSnapshot;
use crate::integrations::smtc::SmtcAction;
use crate::integrations::tray::TrayAction;
use crate::playlists::importer::{self, ImportEvent, ImportRequest};
use crate::playlists::store::PlaylistOrigin;
use crate::rooms::{self, RoomCommand, RoomEvent, RoomPlaybackState, RoomState, RoomTrack};
use crate::ytm::auth;
use crate::ytm::client::DEFAULT_PLAYLIST_TRACK_LIMIT;
use crate::ytm::local;
use crate::ytm::lyrics::{self, LyricsData};
use crate::ytm::models::{HomeItem, LikeStatus, SearchResults, SearchTab, Track};

/// Playback fraction at which we automatically prefetch the next track's stream URL in the background.
const PREFETCH_PROGRESS_THRESHOLD: f32 = 0.70;

/// Debounce delay before issuing InnerTube search requests while typing.
const SEARCH_DEBOUNCE_MS: u64 = 320;

/// Double-click threshold for toggling maximize on the custom frameless topbar.
const TOPBAR_DOUBLE_CLICK_MS: u64 = 350;

/// Pure MVU state transitions + async `Task` dispatching.
pub fn update(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        // ====================================================================
        // Navigation & Layout
        // ====================================================================
        Message::Navigate(route) => {
            state.lyrics_open = false;
            state.visible_track_limit = 150;
            if matches!(route, Route::Queue) {
                state.queue_open = true;
            }
            let prev = state.route.clone();
            state.route = route.clone();

            match route {
                Route::Home if state.home_sections.is_empty() && !state.home_loading => {
                    fetch_home_task(state)
                }
                Route::Search => widget::operation::focus(search_input_id()),
                Route::Playlist { id, title }
                    if prev
                        != (Route::Playlist {
                            id: id.clone(),
                            title: title.clone(),
                        }) =>
                {
                    fetch_playlist_task(state, id, title)
                }
                Route::Album { id, title } => fetch_album_task(state, id, title),
                Route::Artist { id, name } => fetch_artist_task(state, id, name),
                Route::LikedSongs
                    if state.liked_songs.is_none()
                        && !state.liked_loading
                        && state.auth_status.has_library_cookies() =>
                {
                    fetch_liked_songs_task(state)
                }
                Route::Library
                    if state.user_playlists.is_empty()
                        && state.saved_albums.is_empty()
                        && !state.library_loading
                        && state.auth_status.has_library_cookies() =>
                {
                    fetch_library_tasks(state)
                }
                _ => Task::none(),
            }
        }
        Message::FocusSearch => {
            state.lyrics_open = false;
            state.route = Route::Search;
            widget::operation::focus(search_input_id())
        }
        Message::ClearSearch => {
            state.search_query.clear();
            state.search_loading = false;
            state.search_results = None;
            state.search_debounce_seq = state.search_debounce_seq.wrapping_add(1);
            widget::operation::focus(search_input_id())
        }
        Message::ToggleSidebar => {
            state.sidebar_collapsed = !state.sidebar_collapsed;
            Task::none()
        }
        Message::ToggleQueueDrawer => {
            state.queue_open = !state.queue_open;
            if state.queue_open {
                state.route = Route::Queue;
            } else if matches!(state.route, Route::Queue) {
                state.route = Route::Home;
            }
            Task::none()
        }
        Message::ToggleLyrics => {
            state.lyrics_open = !state.lyrics_open;
            if state.lyrics_open {
                state.eq_open = false;
                state.rooms_open = false;
                state.lyrics_auto_scroll = true;
                let mut tasks = Vec::new();
                if let Some(track) = state.queue.current.clone() {
                    if let Some(url) = track.best_thumbnail_url() {
                        tasks.push(ensure_blurred_backdrop_task(state, url.to_owned()));
                    }
                    tasks.push(ensure_lyrics_task(state, &track, false));
                }
                if let Some(scroll_task) = sync_active_lyric_and_scroll(state, true) {
                    tasks.push(scroll_task);
                }
                return Task::batch(tasks);
            }
            Task::none()
        }
        Message::ToggleEqModal => {
            state.eq_open = !state.eq_open;
            if state.eq_open {
                state.rooms_open = false;
            }
            Task::none()
        }
        Message::ToggleRoomsModal => {
            state.rooms_open = !state.rooms_open;
            if state.rooms_open {
                state.eq_open = false;
                state.room.copied_feedback = false;
            }
            Task::none()
        }
        Message::CloseOverlays => {
            state.lyrics_open = false;
            state.eq_open = false;
            state.rooms_open = false;
            state.playlist_ui.modal_open = false;
            Task::none()
        }

        // ====================================================================
        // Local Audio Files (Phase 6)
        // ====================================================================
        Message::LocalPathInputChanged(val) => {
            state.local_path_input = val;
            Task::none()
        }
        Message::ScanLocalPathSubmit => {
            if state.local_scanning {
                return Task::none();
            }
            let raw = state.local_path_input.trim().to_owned();
            if raw.is_empty() {
                state.show_toast("Paste a local audio file or folder path first.", true);
                return Task::none();
            }
            state.local_scanning = true;
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || local::scan_local_path(&raw))
                        .await
                        .unwrap_or_else(|e| Err(format!("Local scan worker failed: {e}")))
                },
                Message::LocalFilesScanned,
            )
        }
        Message::LocalFilesScanned(res) => {
            state.local_scanning = false;
            match res {
                Ok(found) => {
                    let mut added = 0usize;
                    for track in found {
                        if !state.local_tracks.iter().any(|t| t.id == track.id) {
                            state.local_tracks.push(track);
                            added += 1;
                        }
                    }
                    state.local_path_input.clear();
                    state.show_toast(
                        format!(
                            "Added {added} local track{} ({} total).",
                            if added == 1 { "" } else { "s" },
                            state.local_tracks.len()
                        ),
                        false,
                    );
                }
                Err(err) => {
                    state.show_toast(err, true);
                }
            }
            Task::none()
        }

        // ====================================================================
        // Unified Playlists (YouTube Music / SoundCloud / Spotify / Local)
        // ====================================================================
        Message::OpenPlaylistModal => {
            state.playlist_ui.modal_open = true;
            state.playlist_ui.error = None;
            state.eq_open = false;
            state.rooms_open = false;
            Task::none()
        }
        Message::ClosePlaylistModal => {
            state.playlist_ui.modal_open = false;
            Task::none()
        }
        Message::PlaylistModalTabSelected(tab) => {
            state.playlist_ui.tab = tab;
            state.playlist_ui.error = None;
            Task::none()
        }
        Message::PlaylistUrlChanged(val) => {
            state.playlist_ui.url_input = val;
            state.playlist_ui.error = None;
            Task::none()
        }
        Message::PlaylistNameChanged(val) => {
            state.playlist_ui.name_input = val;
            state.playlist_ui.error = None;
            Task::none()
        }
        Message::PlaylistImportSubmit => start_playlist_import(state, None),
        Message::CancelPlaylistImport => {
            if let Some(flag) = &state.playlist_ui.cancel_flag {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
            state.playlist_ui.stage = "Cancelling...".to_owned();
            Task::none()
        }
        Message::SyncPlaylist(id) => start_playlist_import(state, Some(id)),
        Message::PlaylistCreateLocal => {
            let name = state.playlist_ui.name_input.trim().to_owned();
            if name.is_empty() {
                state.playlist_ui.error = Some("Enter a playlist name.".to_owned());
                return Task::none();
            }
            let id = state.playlists.create_local(&name);
            state.playlists.save_in_background();
            state.playlist_ui.name_input.clear();
            state.playlist_ui.modal_open = false;
            state.lyrics_open = false;
            state.route = Route::SyncedPlaylist { id };
            Task::none()
        }
        Message::OpenSyncedPlaylist(id) => {
            state.lyrics_open = false;
            state.visible_track_limit = 150;
            let urls = synced_playlist_image_urls(state, &id);
            state.route = Route::SyncedPlaylist { id };
            prefetch_images_task(state, urls)
        }
        Message::DeletePlaylist(id) => {
            if state.playlists.delete(&id) {
                state.playlists.save_in_background();
                if matches!(&state.route, Route::SyncedPlaylist { id: cur } if *cur == id) {
                    state.route = Route::Home;
                }
            }
            Task::none()
        }
        Message::AddTrackToPlaylist { playlist_id, track } => {
            let title = track.title.clone();
            if state.playlists.add_track(&playlist_id, track) {
                state.playlists.save_in_background();
                state.show_toast(format!("Added \"{title}\" to playlist"), false);
            } else {
                state.show_toast("Track is already in that playlist.", false);
            }
            Task::none()
        }
        Message::RemoveTrackFromPlaylist { playlist_id, index } => {
            if state.playlists.remove_track(&playlist_id, index).is_some() {
                state.playlists.save_in_background();
            }
            Task::none()
        }
        Message::PlaylistImportEvent(event) => match event {
            ImportEvent::Progress { stage, done, total } => {
                state.playlist_ui.stage = stage;
                state.playlist_ui.done = done;
                state.playlist_ui.total = total;
                Task::none()
            }
            ImportEvent::Cancelled => {
                state.playlist_ui.importing = false;
                state.playlist_ui.syncing_id = None;
                state.playlist_ui.cancel_flag = None;
                state.playlist_ui.stage.clear();
                state.show_toast("Playlist import cancelled.", false);
                Task::none()
            }
            ImportEvent::Finished(Ok(playlist)) => {
                state.playlist_ui.importing = false;
                state.playlist_ui.syncing_id = None;
                state.playlist_ui.cancel_flag = None;
                state.playlist_ui.stage.clear();
                state.playlist_ui.error = None;
                state.playlist_ui.url_input.clear();
                state.playlist_ui.modal_open = false;

                let id = playlist.id.clone();
                let name = playlist.name.clone();
                let count = playlist.tracks.len();
                let mut urls: Vec<String> = playlist.cover_url.iter().cloned().collect();
                urls.extend(
                    playlist
                        .tracks
                        .iter()
                        .take(40)
                        .filter_map(|t| t.best_thumbnail_url().map(str::to_owned)),
                );

                state.playlists.upsert(playlist);
                state.playlists.save_in_background();
                state.show_toast(format!("Synced \"{name}\" ({count} tracks)"), false);
                if state.playlist_ui.navigate_on_finish {
                    state.route = Route::SyncedPlaylist { id };
                }
                prefetch_images_task(state, urls)
            }
            ImportEvent::Finished(Err(err)) => {
                state.playlist_ui.importing = false;
                state.playlist_ui.syncing_id = None;
                state.playlist_ui.cancel_flag = None;
                state.playlist_ui.stage.clear();
                state.playlist_ui.error = Some(err.clone());
                state.show_toast(err, true);
                Task::none()
            }
        },

        // ====================================================================
        // Frameless Window Controls
        // ====================================================================
        Message::WindowDragOrMaximize => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            let now = Instant::now();
            let is_double_click = state.last_topbar_press.is_some_and(|prev| {
                now.duration_since(prev) <= Duration::from_millis(TOPBAR_DOUBLE_CLICK_MS)
            });

            if is_double_click {
                state.last_topbar_press = None;
                Task::batch([
                    window::toggle_maximize(id),
                    window::is_maximized(id).map(Message::WindowMaximizedChanged),
                ])
            } else {
                state.last_topbar_press = Some(now);
                window::drag(id)
            }
        }
        Message::WindowDragResize(direction) => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            window::drag_resize(id, direction)
        }
        Message::WindowMinimize => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            window::minimize(id, true)
        }
        Message::WindowToggleMaximize => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            state.last_topbar_press = None;
            Task::batch([
                window::toggle_maximize(id),
                window::is_maximized(id).map(Message::WindowMaximizedChanged),
            ])
        }
        Message::WindowMaximizedChanged(maximized) => {
            state.window_maximized = maximized;
            if state.config.window.maximized != maximized {
                state.config.window.maximized = maximized;
                state.config.save_in_background();
            }
            Task::none()
        }
        Message::WindowCloseButtonPressed => {
            if let Some(id) = state.main_window_id {
                update(state, Message::WindowCloseRequested(id))
            } else {
                graceful_shutdown(state)
            }
        }

        // ====================================================================
        // Home / Quick Picks
        // ====================================================================
        Message::RefreshHome => fetch_home_task(state),
        Message::HomeLoaded(res) => {
            state.home_loading = false;
            match res {
                Ok(sections) => {
                    let mut urls = Vec::new();
                    for sec in &sections {
                        for item in &sec.items {
                            let url = match item {
                                HomeItem::Track(t) => t.best_thumbnail_url(),
                                HomeItem::Album(a) => a.best_thumbnail_url(),
                                HomeItem::Playlist(p) => p.best_thumbnail_url(),
                            };
                            if let Some(u) = url {
                                urls.push(u.to_owned());
                            }
                        }
                    }
                    state.home_sections = sections;
                    state.home_error = None;
                    prefetch_images_task(state, urls)
                }
                Err(err) => {
                    state.home_error = Some(err);
                    Task::none()
                }
            }
        }

        // ====================================================================
        // Debounced Search
        // ====================================================================
        Message::SearchInputChanged(query) => {
            state.search_query = query;
            state.search_debounce_seq = state.search_debounce_seq.wrapping_add(1);
            let seq = state.search_debounce_seq;

            if state.search_query.trim().is_empty() {
                state.search_loading = false;
                state.search_results = None;
                return Task::none();
            }

            if state.route != Route::Search {
                state.route = Route::Search;
            }
            state.lyrics_open = false;

            Task::perform(
                async move {
                    tokio::time::sleep(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
                    seq
                },
                Message::SearchDebounced,
            )
        }
        Message::SearchDebounced(seq) => {
            if seq != state.search_debounce_seq {
                return Task::none();
            }
            trigger_search(state)
        }
        Message::SearchTabSelected(tab) => {
            if state.search_tab == tab {
                return Task::none();
            }
            state.search_tab = tab;
            if state.search_query.trim().is_empty() {
                return Task::none();
            }
            // Fetch the newly selected tab if not already populated for this query.
            let already_loaded = state.search_results.as_ref().is_some_and(|r| {
                r.query == state.search_query.trim()
                    && match tab {
                        SearchTab::Songs => !r.songs.is_empty(),
                        SearchTab::Albums => !r.albums.is_empty(),
                        SearchTab::Artists => !r.artists.is_empty(),
                        SearchTab::Playlists => !r.playlists.is_empty(),
                    }
            });
            if already_loaded {
                Task::none()
            } else {
                trigger_search(state)
            }
        }
        Message::SearchSubmit => {
            if !state.search_query.trim().is_empty() {
                state.route = Route::Search;
            }
            state.search_debounce_seq = state.search_debounce_seq.wrapping_add(1);
            trigger_search(state)
        }
        Message::SearchCompleted {
            query,
            tab,
            seq,
            result,
        } => {
            if seq != state.search_debounce_seq {
                return Task::none();
            }
            state.search_loading = false;
            match result {
                Ok(incoming) => {
                    let urls = collect_search_image_urls(&incoming, tab);
                    let entry = state.search_results.get_or_insert_with(|| SearchResults {
                        query: query.clone(),
                        ..Default::default()
                    });
                    if entry.query != query {
                        *entry = SearchResults {
                            query,
                            ..Default::default()
                        };
                    }
                    match tab {
                        SearchTab::Songs => entry.songs = incoming.songs,
                        SearchTab::Albums => entry.albums = incoming.albums,
                        SearchTab::Artists => entry.artists = incoming.artists,
                        SearchTab::Playlists => entry.playlists = incoming.playlists,
                    }
                    prefetch_images_task(state, urls)
                }
                Err(err) => {
                    state.show_toast(format!("Search failed: {err}"), true);
                    Task::none()
                }
            }
        }

        // ====================================================================
        // Detail Views (Playlist / Album / Artist)
        // ====================================================================
        Message::OpenPlaylist { id, title } => fetch_playlist_task(state, id, title),
        Message::PlaylistLoaded { id, result } => {
            state.detail_loading = false;
            match result {
                Ok(playlist) => {
                    let mut urls = Vec::new();
                    if let Some(u) = playlist.best_thumbnail_url() {
                        urls.push(u.to_owned());
                    }
                    for t in playlist.tracks.iter().take(40) {
                        if let Some(u) = t.best_thumbnail_url() {
                            urls.push(u.to_owned());
                        }
                    }
                    state.route = Route::Playlist {
                        id,
                        title: playlist.title.clone(),
                    };
                    state.detail_content = Some(DetailContent::Playlist(playlist));
                    prefetch_images_task(state, urls)
                }
                Err(err) => {
                    state.show_toast(format!("Could not load playlist: {err}"), true);
                    Task::none()
                }
            }
        }
        Message::OpenAlbum { id, title } => fetch_album_task(state, id, title),
        Message::AlbumLoaded { id, result } => {
            state.detail_loading = false;
            match result {
                Ok(album) => {
                    let mut urls = Vec::new();
                    if let Some(u) = album.best_thumbnail_url() {
                        urls.push(u.to_owned());
                    }
                    for t in album.tracks.iter().take(40) {
                        if let Some(u) = t.best_thumbnail_url() {
                            urls.push(u.to_owned());
                        }
                    }
                    state.route = Route::Album {
                        id,
                        title: album.title.clone(),
                    };
                    state.detail_content = Some(DetailContent::Album(album));
                    prefetch_images_task(state, urls)
                }
                Err(err) => {
                    state.show_toast(format!("Could not load album: {err}"), true);
                    Task::none()
                }
            }
        }
        Message::OpenArtist { id, name } => fetch_artist_task(state, id, name),
        Message::ArtistLoaded { id, result } => {
            state.detail_loading = false;
            match result {
                Ok(artist) => {
                    let mut urls = Vec::new();
                    if let Some(u) = artist.artist.best_thumbnail_url() {
                        urls.push(u.to_owned());
                    }
                    for t in artist.top_tracks.iter().take(25) {
                        if let Some(u) = t.best_thumbnail_url() {
                            urls.push(u.to_owned());
                        }
                    }
                    for a in artist.albums.iter().take(12) {
                        if let Some(u) = a.best_thumbnail_url() {
                            urls.push(u.to_owned());
                        }
                    }
                    state.route = Route::Artist {
                        id,
                        name: artist.artist.name.clone(),
                    };
                    state.detail_content = Some(DetailContent::Artist(artist));
                    prefetch_images_task(state, urls)
                }
                Err(err) => {
                    state.show_toast(format!("Could not load artist: {err}"), true);
                    Task::none()
                }
            }
        }

        // ====================================================================
        // Cover Art Cache & Blurred Backdrop
        // ====================================================================
        Message::ImageLoaded { url, .. } => {
            state.image_cache.release_fetch(&url);
            Task::none()
        }
        Message::BackdropBlurred { url, .. } => {
            state.image_cache.release_blurred(&url);
            Task::none()
        }

        // ====================================================================
        // Listening Rooms (Phase 4)
        // ====================================================================
        Message::RoomDisplayNameChanged(val) => {
            state.room.display_name_input = val;
            Task::none()
        }
        Message::RoomServerUrlChanged(val) => {
            state.room.server_url_input = val;
            Task::none()
        }
        Message::RoomJoinCodeChanged(val) => {
            state.room.join_code_input = val.to_uppercase();
            Task::none()
        }
        Message::RoomCreateClicked => {
            persist_room_inputs(state);
            state.room.connecting = true;
            state.room.error = None;
            let url = state.room.server_url_input.clone();
            Task::perform(rooms::create_room(url), Message::RoomCreated)
        }
        Message::RoomCreated(res) => match res {
            Ok(code) => {
                state.room.join_code_input = code.clone();
                state.rooms_client.connect(
                    state.room.server_url_input.clone(),
                    code,
                    state.room.display_name_input.clone(),
                );
                Task::none()
            }
            Err(err) => {
                state.room.connecting = false;
                state.room.error = Some(err);
                Task::none()
            }
        },
        Message::RoomJoinClicked => {
            let code = rooms::normalize_room_code(&state.room.join_code_input);
            if code.len() < 3 {
                state.room.error = Some("Enter a valid room code (e.g. RYK-492).".to_owned());
                return Task::none();
            }
            persist_room_inputs(state);
            state.room.connecting = true;
            state.room.error = None;
            state.rooms_client.connect(
                state.room.server_url_input.clone(),
                code,
                state.room.display_name_input.clone(),
            );
            Task::none()
        }
        Message::RoomLeaveClicked => {
            state.rooms_client.disconnect(true);
            clear_room_session(state, None);
            Task::none()
        }
        Message::RoomCloseClicked => {
            state.rooms_client.send(RoomCommand::CloseRoom);
            Task::none()
        }
        Message::RoomSyncRequest => {
            state.rooms_client.send(RoomCommand::SyncRequest);
            Task::none()
        }
        Message::RoomCopyCode => {
            if let Some(st) = &state.room.state {
                let code = st.room_code.clone();
                state.room.copied_feedback = true;
                state.show_toast(format!("Copied room code {code}"), false);
                return iced::clipboard::write(code);
            }
            Task::none()
        }
        Message::RoomToggleCollaborative(enabled) => {
            state.config.rooms.collaborative = enabled;
            state.config.save_in_background();
            state.rooms_client.send(RoomCommand::UpdateSettings {
                collaborative: Some(enabled),
                allow_guest_queue: None,
            });
            Task::none()
        }
        Message::RoomToggleGuestQueue(enabled) => {
            state.rooms_client.send(RoomCommand::UpdateSettings {
                collaborative: None,
                allow_guest_queue: Some(enabled),
            });
            Task::none()
        }
        Message::RoomChatInputChanged(val) => {
            state.room.chat_input = val;
            Task::none()
        }
        Message::RoomChatSubmit => {
            let text = state.room.chat_input.trim().to_owned();
            if !text.is_empty() {
                state.room.chat_input.clear();
                state.rooms_client.send(RoomCommand::ChatSend { text });
            }
            Task::none()
        }
        Message::RoomEvent(event) => handle_room_event(state, event),

        // ====================================================================
        // 10-Band Equalizer (Phase 3 & 5)
        // ====================================================================
        Message::ToggleEqEnabled(enabled) => {
            state.config.equalizer.enabled = enabled;
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectEqPreset(preset) => {
            state.config.equalizer.preset = preset;
            if let Some(bands) = preset.bands() {
                state.config.equalizer.bands = bands;
                if preset != EqPreset::Flat {
                    state.config.equalizer.enabled = true;
                }
            }
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::EqBandChanged { band, gain_db } => {
            if band < EQ_BAND_COUNT {
                state.config.equalizer.bands[band] = gain_db.clamp(EQ_MIN_DB, EQ_MAX_DB);
                state.config.equalizer.preset = EqPreset::Custom;
                if !state.config.equalizer.enabled {
                    state.config.equalizer.enabled = true;
                }
                push_eq_to_engine(state);
                state.config.save_in_background();
            }
            Task::none()
        }
        Message::ResetEq => {
            state.config.equalizer.preset = EqPreset::Flat;
            state.config.equalizer.bands = [0.0; EQ_BAND_COUNT];
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }

        // ====================================================================
        // Synced Lyrics (Phase 2 & 4)
        // ====================================================================
        Message::RetryLyrics => {
            if let Some(track) = state.queue.current.clone() {
                state.lyrics_cache.remove(&track.id);
                state.lyrics_error = None;
                state.lyrics_auto_scroll = true;
                return ensure_lyrics_task(state, &track, true);
            }
            Task::none()
        }
        Message::LyricsScrolled(y) => {
            // Distinguish user manual scrolling from our own programmatic auto-scroll snap.
            let is_programmatic = state
                .last_auto_scroll_y
                .is_some_and(|target| (y - target).abs() < 0.035);
            if !is_programmatic {
                state.lyrics_auto_scroll = false;
            }
            Task::none()
        }
        Message::ResumeLyricsAutoScroll => {
            state.lyrics_auto_scroll = true;
            sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none)
        }
        Message::LyricsLoaded { track_id, result } => {
            if state.lyrics_loading_for.as_deref() == Some(track_id.as_str()) {
                state.lyrics_loading_for = None;
            }
            match result {
                Ok(data) => {
                    state.lyrics_error = None;
                    state.lyrics_cache.insert(track_id.clone(), data);
                    let is_current = state
                        .queue
                        .current
                        .as_ref()
                        .is_some_and(|t| t.id == track_id);
                    if is_current
                        && let Some(scroll_task) = sync_active_lyric_and_scroll(state, true)
                    {
                        return scroll_task;
                    }
                }
                Err(err) => {
                    tracing::warn!(track_id, error = %err, "LRCLIB lyrics fetch failed");
                    state.lyrics_error = Some(err);
                }
            }
            Task::none()
        }

        // ====================================================================
        // Playback Controls
        // ====================================================================
        Message::PlayTrack(track) => {
            let played = state.queue.play_now(track);
            dispatch_play_track(state, played)
        }
        Message::PlayTrackList {
            tracks,
            start_index,
            shuffle,
        } => {
            if shuffle {
                state.queue.set_shuffle(true);
                state.config.playback.shuffle = true;
                state.config.save_in_background();
            }
            if let Some(track) = state.queue.play_list(tracks, start_index) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::PlayActiveCollection {
            start_index,
            shuffle,
        } => {
            let Some(tracks) = active_collection_tracks(state) else {
                return Task::none();
            };
            if shuffle {
                state.queue.set_shuffle(true);
                state.config.playback.shuffle = true;
                state.config.save_in_background();
            }
            if let Some(track) = state.queue.play_list(tracks, start_index) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::AddActiveCollectionToQueue => {
            let Some(tracks) = active_collection_tracks(state) else {
                return Task::none();
            };
            let count = tracks.len();
            state.queue.extend_queue(tracks);
            state.show_toast(format!("Added {count} tracks to queue."), false);
            Task::none()
        }
        Message::ShowMoreTracks => {
            state.visible_track_limit = state.visible_track_limit.saturating_add(200);
            if let Some(tracks) = active_collection_tracks(state) {
                let start = state.visible_track_limit.saturating_sub(200);
                let urls: Vec<String> = tracks
                    .iter()
                    .skip(start)
                    .take(60)
                    .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                    .collect();
                return prefetch_images_task(state, urls);
            }
            Task::none()
        }
        Message::StreamResolved {
            track_id,
            generation,
            result,
        } => {
            if generation != state.playback_generation {
                return Task::none();
            }
            match result {
                Ok(stream_url) => {
                    if let Some(track) = state.queue.current.clone()
                        && track.id == track_id
                    {
                        if let Some(engine) = &state.audio_engine {
                            let is_remote_http = stream_url.starts_with("http://")
                                || stream_url.starts_with("https://");
                            let command = if is_remote_http {
                                AudioCommand::Play { track, stream_url }
                            } else {
                                AudioCommand::PlaySource {
                                    source: crate::audio::commands::AudioSource::LocalFile(
                                        std::path::PathBuf::from(&stream_url),
                                    ),
                                    track,
                                }
                            };
                            if let Err(err) = engine.try_send(command) {
                                state.player.playback_state = PlaybackState::Stopped;
                                state.show_toast(format!("Audio engine error: {err}"), true);
                            } else {
                                // Eagerly warm the next 3 upcoming tracks in the background right
                                // as playback begins so Next / auto-advance starts instantaneously.
                                prefetch_upcoming_tracks(state, 3);
                            }
                        } else {
                            state.player.playback_state = PlaybackState::Stopped;
                            state.show_toast("Audio engine is not initialized.", true);
                        }
                    }
                }
                Err(err) => {
                    state.player.playback_state = PlaybackState::Stopped;
                    sync_integrations(state);
                    state.show_toast(err, true);
                }
            }
            Task::none()
        }
        Message::TogglePlayPause => {
            if state.queue.current.is_some() {
                let will_play = !state.player.playback_state.is_playing();
                if let Some(engine) = &state.audio_engine {
                    let _ = engine.try_send(AudioCommand::TogglePlayPause);
                }
                if state.room.can_broadcast() {
                    let pos_ms = state.player.position.as_millis() as i64;
                    if will_play {
                        state.rooms_client.send(RoomCommand::Play {
                            position_ms: Some(pos_ms),
                        });
                    } else {
                        state.rooms_client.send(RoomCommand::Pause {
                            position_ms: Some(pos_ms),
                        });
                    }
                }
            } else if let Some(track) = state.queue.next_track(true) {
                return dispatch_play_track(state, track);
            }
            Task::none()
        }
        Message::NextTrack => {
            if let Some(next) = state.queue.next_track(true) {
                dispatch_play_track(state, next)
            } else {
                stop_playback(state);
                Task::none()
            }
        }
        Message::PreviousTrack => match state.queue.previous_track(state.player.position) {
            PreviousAction::RestartCurrent => {
                state.player.position = Duration::ZERO;
                if let Some(engine) = &state.audio_engine {
                    let _ = engine.try_send(AudioCommand::Seek(Duration::ZERO));
                }
                sync_integrations(state);
                Task::none()
            }
            PreviousAction::PlayTrack(prev) => dispatch_play_track(state, prev),
            PreviousAction::None => Task::none(),
        },
        Message::ToggleShuffle => {
            let enabled = state.queue.toggle_shuffle();
            state.config.playback.shuffle = enabled;
            state.config.save_in_background();
            prefetch_upcoming_tracks(state, 2);
            Task::none()
        }
        Message::CycleRepeat => {
            let mode = state.queue.cycle_repeat();
            state.config.playback.repeat_mode = mode;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleLikeCurrent => {
            if let Some(curr) = &mut state.queue.current {
                curr.like_status = if curr.like_status.is_liked() {
                    LikeStatus::Indifferent
                } else {
                    LikeStatus::Like
                };
            }
            Task::none()
        }
        Message::SeekPreview(fraction) => {
            state.player.seeking_fraction = Some(fraction.clamp(0.0, 1.0));
            Task::none()
        }
        Message::SeekCommit => {
            if let (Some(frac), Some(total)) =
                (state.player.seeking_fraction.take(), state.player.duration)
            {
                let target = total.mul_f32(frac);
                return seek_to_duration(state, target);
            }
            Task::none()
        }
        Message::SeekTo(target) => {
            state.player.seeking_fraction = None;
            state.lyrics_auto_scroll = true;
            seek_to_duration(state, target)
        }
        Message::SeekRelative(delta_secs) => {
            if state.queue.current.is_some() {
                let current_secs = state.player.position.as_secs_f64();
                let mut target_secs = (current_secs + delta_secs as f64).max(0.0);
                if let Some(total) = state.player.duration {
                    target_secs = target_secs.min(total.as_secs_f64());
                }
                let target = Duration::from_secs_f64(target_secs);
                return seek_to_duration(state, target);
            }
            Task::none()
        }
        Message::VolumeChanged(volume) => {
            apply_volume(state, volume);
            Task::none()
        }
        Message::VolumeStep(delta) => {
            let base = if state.player.muted {
                0.0
            } else {
                state.player.volume
            };
            apply_volume(state, (base + delta).clamp(0.0, 1.0));
            Task::none()
        }
        Message::ToggleMute => {
            state.player.muted = !state.player.muted;
            state.config.playback.muted = state.player.muted;
            state.config.save_in_background();
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetMuted(state.player.muted));
            }
            Task::none()
        }

        // ====================================================================
        // Queue Management
        // ====================================================================
        Message::AddToQueue(track) => {
            let title = track.title.clone();
            state.queue.add_to_queue(track);
            state.show_toast(format!("Added \"{title}\" to queue"), false);
            Task::none()
        }
        Message::AddTracksToQueue(tracks) => {
            let count = tracks.len();
            state.queue.extend_queue(tracks);
            prefetch_upcoming_tracks(state, 2);
            state.show_toast(format!("Added {count} tracks to queue"), false);
            Task::none()
        }
        Message::PlayNext(track) => {
            let title = track.title.clone();
            state.queue.play_next(track);
            prefetch_upcoming_tracks(state, 2);
            state.show_toast(format!("Playing \"{title}\" next"), false);
            Task::none()
        }
        Message::JumpToQueueIndex(idx) => {
            if let Some(track) = state.queue.jump_to(idx) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::MoveQueueItem { from, to } => {
            state.queue.move_item(from, to);
            Task::none()
        }
        Message::RemoveFromQueue(idx) => {
            state.queue.remove_at(idx);
            Task::none()
        }
        Message::ClearQueue => {
            state.queue.clear_up_next();
            Task::none()
        }

        // ====================================================================
        // Auth & Library (Phase 5)
        // ====================================================================
        Message::AuthRestored(status) => {
            let has_cookies = status.has_library_cookies();
            state.auth_status = status;
            if has_cookies {
                return fetch_library_tasks(state);
            }
            Task::none()
        }
        Message::CookiesInputChanged(input) => {
            state.cookies_input = input;
            Task::none()
        }
        Message::ImportCookiesSubmit => {
            let Some(client) = state.ytm_client.clone() else {
                state.show_toast("YouTube Music client is not ready.", true);
                return Task::none();
            };
            let raw = state.cookies_input.clone();
            if raw.trim().is_empty() {
                state.show_toast("Paste a Cookie header or path to cookies.txt first.", true);
                return Task::none();
            }
            state.auth_busy = true;
            Task::perform(
                async move {
                    auth::import_cookies(&client, &raw)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::CookiesImported,
            )
        }
        Message::CookiesImported(res) => {
            state.auth_busy = false;
            match res {
                Ok(status) => {
                    state.cookies_input.clear();
                    state.auth_status = status;
                    state.show_toast("Signed in with browser cookies. Loading library...", false);
                    fetch_library_tasks(state)
                }
                Err(err) => {
                    state.show_toast(format!("Cookie sign-in failed: {err}"), true);
                    Task::none()
                }
            }
        }
        Message::StartGoogleWebLogin => {
            let Some(client) = state.ytm_client.clone() else {
                state.show_toast("YouTube Music client is not ready.", true);
                return Task::none();
            };
            state.auth_busy = true;
            state.show_toast("Opening Google sign-in window...", false);
            Task::perform(
                async move {
                    let cookie_header =
                        crate::integrations::google_login::spawn_login_subprocess().await?;
                    auth::import_cookies(&client, &cookie_header)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::GoogleWebLoginCompleted,
            )
        }
        Message::GoogleWebLoginCompleted(res) => {
            state.auth_busy = false;
            match res {
                Ok(status) => {
                    state.auth_status = status;
                    state.show_toast("Signed in with Google. Loading your library...", false);
                    fetch_library_tasks(state)
                }
                Err(err) => {
                    state.show_toast(err, true);
                    Task::none()
                }
            }
        }
        Message::StartOAuthDeviceFlow => {
            let Some(client) = state.ytm_client.clone() else {
                state.show_toast("YouTube Music client is not ready.", true);
                return Task::none();
            };
            state.auth_busy = true;
            Task::perform(
                async move {
                    auth::begin_oauth_device_flow(&client)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::OAuthCodeReceived,
            )
        }
        Message::CopyText(value) => {
            state.show_toast("Copied to clipboard.", false);
            iced::clipboard::write(value)
        }
        Message::OpenExternalUrl(url) => {
            open_url_in_browser(&url);
            Task::none()
        }
        Message::ToggleAdvancedCookies => {
            state.advanced_cookies_open = !state.advanced_cookies_open;
            Task::none()
        }
        Message::OAuthCodeReceived(res) => match res {
            Ok(device) => {
                let verification_url = device.verification_url().to_owned();
                let user_code = device.user_code().to_owned();
                state.auth_status = auth::AuthStatus::PendingDeviceCode {
                    verification_url: verification_url.clone(),
                    user_code: user_code.clone(),
                };
                open_url_in_browser(&verification_url);
                state.show_toast(
                    format!("Code {user_code} copied — browser opened. Paste to sign in."),
                    false,
                );
                let copy_task = iced::clipboard::write(user_code);
                let Some(client) = state.ytm_client.clone() else {
                    state.auth_busy = false;
                    return copy_task;
                };
                let await_task = Task::perform(
                    async move {
                        auth::await_oauth_device_login(&client, device)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::OAuthCompleted,
                );
                Task::batch([copy_task, await_task])
            }
            Err(err) => {
                state.auth_busy = false;
                state.show_toast(format!("OAuth start failed: {err}"), true);
                Task::none()
            }
        },
        Message::OAuthCompleted(res) => {
            state.auth_busy = false;
            match res {
                Ok(status) => {
                    state.auth_status = status;
                    state.show_toast("Signed in with Google OAuth.", false);
                    Task::none()
                }
                Err(err) => {
                    state.auth_status = auth::AuthStatus::SignedOut;
                    state.show_toast(format!("OAuth verification failed: {err}"), true);
                    Task::none()
                }
            }
        }
        Message::SignOut => {
            let Some(client) = state.ytm_client.clone() else {
                return Task::none();
            };
            state.auth_busy = true;
            Task::perform(
                async move { auth::sign_out(&client).await },
                Message::SignedOut,
            )
        }
        Message::SignedOut(status) => {
            state.auth_busy = false;
            state.auth_status = status;
            state.liked_songs = None;
            state.user_playlists.clear();
            state.saved_albums.clear();
            state.show_toast("Signed out.", false);
            Task::none()
        }
        Message::RefreshLibrary => {
            if !state.auth_status.has_library_cookies() {
                state.show_toast(
                    "Click 'Sign in with Google' in Settings to connect your YouTube Music library.",
                    false,
                );
                return Task::none();
            }
            fetch_library_tasks(state)
        }
        Message::LikedSongsLoaded(res) => {
            state.liked_loading = false;
            match res {
                Ok(pl) => {
                    let urls: Vec<String> = pl
                        .tracks
                        .iter()
                        .take(40)
                        .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                        .collect();
                    state.liked_songs = Some(pl);
                    prefetch_images_task(state, urls)
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to load Liked Songs");
                    Task::none()
                }
            }
        }
        Message::SavedPlaylistsLoaded(res) => {
            state.library_loading = false;
            match res {
                Ok(playlists) => {
                    let urls: Vec<String> = playlists
                        .iter()
                        .take(30)
                        .filter_map(|p| p.best_thumbnail_url().map(str::to_owned))
                        .collect();
                    state.user_playlists = playlists;
                    prefetch_images_task(state, urls)
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to load saved playlists");
                    Task::none()
                }
            }
        }
        Message::SavedAlbumsLoaded(res) => match res {
            Ok(albums) => {
                let urls: Vec<String> = albums
                    .iter()
                    .take(30)
                    .filter_map(|a| a.best_thumbnail_url().map(str::to_owned))
                    .collect();
                state.saved_albums = albums;
                prefetch_images_task(state, urls)
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to load saved albums");
                Task::none()
            }
        },

        // ====================================================================
        // Settings (Phase 5)
        // ====================================================================
        Message::YtDlpPathInputChanged(val) => {
            state.yt_dlp_path_input = val;
            Task::none()
        }
        Message::ApplyYtDlpPath => {
            let trimmed = state.yt_dlp_path_input.trim().to_owned();
            let path_opt = (!trimmed.is_empty()).then_some(trimmed);
            state.config.general.yt_dlp_path = path_opt.clone();
            state.stream_resolver.set_custom_path(path_opt);
            state.yt_dlp_status = YtDlpStatus::Checking;
            state.config.save_in_background();

            let resolver = state.stream_resolver.clone();
            Task::perform(
                async move { resolver.check_available().await.map_err(|e| e.to_string()) },
                Message::YtDlpProbeResult,
            )
        }
        Message::YtDlpProbeResult(res) => {
            state.yt_dlp_status = match res {
                Ok(ver) => YtDlpStatus::Available(ver),
                Err(err) => YtDlpStatus::Missing(err),
            };
            Task::none()
        }
        Message::ToggleDiscordRpc(enabled) => {
            state.config.integrations.discord_rpc_enabled = enabled;
            state.discord_rpc.set_enabled(enabled);
            if enabled {
                sync_integrations(state);
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleSmtc(enabled) => {
            state.config.integrations.smtc_enabled = enabled;
            state.smtc.set_enabled(enabled);
            if enabled {
                sync_integrations(state);
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleTray(enabled) => {
            state.config.integrations.tray_enabled = enabled;
            state.tray.set_enabled(enabled);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleHideToTrayOnClose(enabled) => {
            state.config.general.hide_to_tray_on_close = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleContinueWhereLeftOff(enabled) => {
            state.config.general.continue_where_left_off = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ClearImageCache => {
            let cache = state.image_cache.clone();
            Task::perform(
                async move { cache.clear_all().await },
                Message::ImageCacheCleared,
            )
        }
        Message::ImageCacheCleared(count) => {
            state.show_toast(
                format!("Cleared cover art cache ({count} disk files)."),
                false,
            );
            Task::none()
        }

        // ====================================================================
        // Backend & Native Windows Events (Phase 3 & 6)
        // ====================================================================
        Message::AudioEvent(event) => handle_audio_event(state, event),
        Message::SmtcEvent(action) => handle_smtc_action(state, action),
        Message::TrayEvent(action) => handle_tray_action(state, action),
        Message::WindowOpened(id) => {
            state.main_window_id = Some(id);
            let mut tasks = vec![window::run(id, extract_raw_hwnd).map(Message::WindowHwndReady)];
            if state.config.general.start_minimized && state.tray.is_enabled() {
                state.window_visible = false;
                tasks.push(window::set_mode(id, window::Mode::Hidden));
            } else if state.config.window.maximized {
                state.window_maximized = true;
                tasks.push(window::maximize(id, true));
            }
            tasks.push(window::is_maximized(id).map(Message::WindowMaximizedChanged));
            Task::batch(tasks)
        }
        Message::WindowHwndReady(hwnd) => {
            state.smtc.attach_window(hwnd);
            sync_integrations(state);
            Task::none()
        }
        Message::WindowResized(size) => {
            if !state.window_maximized && size.width >= 900.0 && size.height >= 600.0 {
                state.config.window.width = size.width;
                state.config.window.height = size.height;
                state.config.save_in_background();
            }
            if let Some(id) = state.main_window_id {
                window::is_maximized(id).map(Message::WindowMaximizedChanged)
            } else {
                Task::none()
            }
        }
        Message::WindowCloseRequested(id) => {
            if state.config.general.hide_to_tray_on_close && state.tray.is_enabled() {
                state.window_visible = false;
                window::set_mode(id, window::Mode::Hidden)
            } else {
                graceful_shutdown(state)
            }
        }
        Message::QuitApp => graceful_shutdown(state),

        // Notifications
        Message::DismissToast => {
            state.toast = None;
            Task::none()
        }
        Message::Noop => Task::none(),
    }
}

// ============================================================================
// Helpers
// ============================================================================

fn extract_raw_hwnd(w: &dyn window::Window) -> Option<usize> {
    let handle = w.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as usize),
        _ => None,
    }
}

fn apply_volume(state: &mut AppState, volume: f32) {
    let clamped = volume.clamp(0.0, 1.0);
    state.player.volume = clamped;
    if clamped > 0.0001 {
        state.player.muted = false;
    }
    state.config.playback.volume = clamped;
    state.config.playback.muted = state.player.muted;
    state.config.save_in_background();
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SetVolume(clamped));
    }
}

fn trigger_search(state: &mut AppState) -> Task<Message> {
    let query = state.search_query.trim().to_owned();
    if query.is_empty() {
        state.search_loading = false;
        state.search_results = None;
        return Task::none();
    }
    let Some(client) = state.ytm_client.clone() else {
        state.show_toast("YouTube Music client is not ready.", true);
        return Task::none();
    };

    let tab = state.search_tab;
    let seq = state.search_debounce_seq;
    state.search_loading = true;

    Task::perform(
        async move {
            let res = client.search(&query, tab).await.map_err(|e| e.to_string());
            (query, res)
        },
        move |(query, result)| Message::SearchCompleted {
            query,
            tab,
            seq,
            result,
        },
    )
}

fn fetch_home_task(state: &mut AppState) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.home_loading = true;
    state.home_error = None;
    Task::perform(
        async move { client.get_home_sections().await.map_err(|e| e.to_string()) },
        Message::HomeLoaded,
    )
}

fn fetch_playlist_task(state: &mut AppState, id: String, title: String) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.route = Route::Playlist {
        id: id.clone(),
        title,
    };
    state.detail_loading = true;
    state.detail_content = None;
    Task::perform(
        async move {
            let res = client
                .get_playlist(&id, DEFAULT_PLAYLIST_TRACK_LIMIT)
                .await
                .map_err(|e| e.to_string());
            (id, res)
        },
        |(id, result)| Message::PlaylistLoaded { id, result },
    )
}

fn fetch_album_task(state: &mut AppState, id: String, title: String) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.route = Route::Album {
        id: id.clone(),
        title,
    };
    state.detail_loading = true;
    state.detail_content = None;
    Task::perform(
        async move {
            let res = client.get_album(&id).await.map_err(|e| e.to_string());
            (id, res)
        },
        |(id, result)| Message::AlbumLoaded { id, result },
    )
}

fn fetch_artist_task(state: &mut AppState, id: String, name: String) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.route = Route::Artist {
        id: id.clone(),
        name,
    };
    state.detail_loading = true;
    state.detail_content = None;
    Task::perform(
        async move {
            let res = client.get_artist(&id).await.map_err(|e| e.to_string());
            (id, res)
        },
        |(id, result)| Message::ArtistLoaded { id, result },
    )
}

fn fetch_liked_songs_task(state: &mut AppState) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.liked_loading = true;
    Task::perform(
        async move {
            client
                .get_liked_tracks(DEFAULT_PLAYLIST_TRACK_LIMIT)
                .await
                .map_err(|e| e.to_string())
        },
        Message::LikedSongsLoaded,
    )
}

fn fetch_library_tasks(state: &mut AppState) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.library_loading = true;
    state.liked_loading = true;

    let c1 = client.clone();
    let c2 = client.clone();
    let c3 = client;

    Task::batch([
        Task::perform(
            async move {
                c1.get_liked_tracks(DEFAULT_PLAYLIST_TRACK_LIMIT)
                    .await
                    .map_err(|e| e.to_string())
            },
            Message::LikedSongsLoaded,
        ),
        Task::perform(
            async move { c2.get_saved_playlists().await.map_err(|e| e.to_string()) },
            Message::SavedPlaylistsLoaded,
        ),
        Task::perform(
            async move { c3.get_saved_albums().await.map_err(|e| e.to_string()) },
            Message::SavedAlbumsLoaded,
        ),
    ])
}

fn dispatch_play_track(state: &mut AppState, track: Track) -> Task<Message> {
    dispatch_play_track_inner(state, track, true)
}

fn dispatch_play_track_inner(
    state: &mut AppState,
    track: Track,
    broadcast_to_room: bool,
) -> Task<Message> {
    if broadcast_to_room && state.room.can_broadcast() {
        state.rooms_client.send(RoomCommand::TrackChanged {
            track: RoomTrack::from_track(&track),
            position_ms: Some(0),
            is_playing: Some(true),
        });
    }

    state.playback_generation = state.playback_generation.wrapping_add(1);
    let generation = state.playback_generation;

    state.prefetched_for_track_id = None;
    state.active_lyric_index = None;
    state.lyrics_error = None;
    state.lyrics_auto_scroll = true;
    state.last_auto_scroll_y = None;
    state.player.playback_state = PlaybackState::Loading;
    state.player.position = Duration::ZERO;
    state.player.duration = track.duration_secs.map(Duration::from_secs);
    state.player.seeking_fraction = None;
    state.config.playback.last_track_id = Some(track.id.clone());
    state.config.save_in_background();

    sync_integrations(state);

    let mut tasks = Vec::with_capacity(4);
    if let Some(url) = track.best_thumbnail_url() {
        tasks.push(prefetch_images_task(state, vec![url.to_owned()]));
        tasks.push(ensure_blurred_backdrop_task(state, url.to_owned()));
    }
    tasks.push(ensure_lyrics_task(state, &track, false));

    let resolver = state.stream_resolver.clone();
    let source = track.resolved_source();
    let track_id = track.id;
    let track_id_for_msg = track_id.clone();

    tasks.push(Task::perform(
        async move {
            resolver
                .resolve_source(&source)
                .await
                .map_err(|e| e.to_string())
        },
        move |result| Message::StreamResolved {
            track_id: track_id_for_msg,
            generation,
            result,
        },
    ));

    Task::batch(tasks)
}

fn handle_audio_event(state: &mut AppState, event: AudioEvent) -> Task<Message> {
    match event {
        AudioEvent::StateChanged(pb) => {
            state.player.playback_state = pb;
            // Apply deferred room sync position/play-state once a synced track starts playing.
            if pb == PlaybackState::Playing
                && let Some(pending) = state.room.pending_playback.take()
            {
                let is_matching = state
                    .queue
                    .current
                    .as_ref()
                    .is_some_and(|t| t.id == pending.track_id);
                if is_matching {
                    if pending.position_ms > state.config.rooms.drift_threshold_ms as i64 {
                        let target = Duration::from_millis(pending.position_ms as u64);
                        state.player.position = target;
                        if let Some(engine) = &state.audio_engine {
                            let _ = engine.try_send(AudioCommand::Seek(target));
                        }
                    }
                    if !pending.is_playing
                        && let Some(engine) = &state.audio_engine
                    {
                        let _ = engine.try_send(AudioCommand::Pause);
                    }
                }
            }
            sync_integrations(state);
            Task::none()
        }
        AudioEvent::Progress { position, duration } => {
            state.player.position = position;
            if duration.is_some() {
                state.player.duration = duration;
            }
            maybe_prefetch_next_track(state);
            state
                .smtc
                .update_playback(state.player.playback_state, position);
            if let Some(scroll_task) = sync_active_lyric_and_scroll(state, false) {
                return scroll_task;
            }
            Task::none()
        }
        AudioEvent::VolumeChanged { volume, muted } => {
            state.player.volume = volume;
            state.player.muted = muted;
            Task::none()
        }
        AudioEvent::TrackEnded { track_id } => {
            let is_current = state
                .queue
                .current
                .as_ref()
                .is_some_and(|t| t.id == track_id);
            if !is_current {
                return Task::none();
            }

            if let Some(next) = state.queue.next_track(false) {
                dispatch_play_track(state, next)
            } else {
                state.player.playback_state = PlaybackState::Stopped;
                state.player.position = Duration::ZERO;
                sync_integrations(state);
                Task::none()
            }
        }
        AudioEvent::Error(err) => {
            if let Some(curr) = &state.queue.current {
                state.stream_resolver.invalidate(&curr.id);
                state.stream_resolver.remove_cached_audio_file(&curr.id);
            }
            state.show_toast(err, true);
            sync_integrations(state);
            Task::none()
        }
    }
}

fn handle_smtc_action(state: &mut AppState, action: SmtcAction) -> Task<Message> {
    match action {
        SmtcAction::Play => {
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Resume);
            }
            Task::none()
        }
        SmtcAction::Pause => {
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Pause);
            }
            Task::none()
        }
        SmtcAction::TogglePlayPause => update(state, Message::TogglePlayPause),
        SmtcAction::Next => update(state, Message::NextTrack),
        SmtcAction::Previous => update(state, Message::PreviousTrack),
        SmtcAction::Stop => {
            stop_playback(state);
            Task::none()
        }
        SmtcAction::SeekRelative(secs) => update(state, Message::SeekRelative(secs)),
        SmtcAction::SetPosition(pos) => {
            state.player.position = pos;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Seek(pos));
            }
            sync_integrations(state);
            Task::none()
        }
    }
}

fn handle_tray_action(state: &mut AppState, action: TrayAction) -> Task<Message> {
    match action {
        TrayAction::ShowHide => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            if state.window_visible {
                state.window_visible = false;
                window::set_mode(id, window::Mode::Hidden)
            } else {
                state.window_visible = true;
                Task::batch([
                    window::set_mode(id, window::Mode::Windowed),
                    window::gain_focus(id),
                ])
            }
        }
        TrayAction::Show => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            state.window_visible = true;
            Task::batch([
                window::set_mode(id, window::Mode::Windowed),
                window::gain_focus(id),
            ])
        }
        TrayAction::PlayPause => update(state, Message::TogglePlayPause),
        TrayAction::Previous => update(state, Message::PreviousTrack),
        TrayAction::Next => update(state, Message::NextTrack),
        TrayAction::Quit => graceful_shutdown(state),
    }
}

fn sync_integrations(state: &mut AppState) {
    let current = state.queue.current.as_ref();
    state.smtc.update_metadata(current, state.player.duration);
    state
        .smtc
        .update_playback(state.player.playback_state, state.player.position);

    let track_label = current.map(|t| format!("{} — {}", t.title, t.artist_display()));
    let tooltip = match &track_label {
        Some(label) => format!("{label} · Sona"),
        None => "Sona".to_owned(),
    };
    state.tray.set_tooltip(&tooltip);
    state.tray.set_playback_label(
        track_label.as_deref(),
        state.player.playback_state.is_playing(),
    );

    let presence = current.map(|track| PresenceSnapshot {
        track: track.clone(),
        state: state.player.playback_state,
        position: state.player.position,
        duration: state.player.duration,
    });
    state.discord_rpc.update(presence);
}

/// Eagerly warms up to `count` upcoming tracks in `%APPDATA%\Sona\cache\audio\`
/// (bounded to 2 concurrent `yt-dlp` workers inside `StreamResolver`).
fn prefetch_upcoming_tracks(state: &AppState, count: usize) {
    let curr_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    for track in state.queue.up_next.iter().take(count) {
        if Some(track.id.as_str()) != curr_id {
            state
                .stream_resolver
                .prefetch_source(track.resolved_source());
        }
    }
}

fn maybe_prefetch_next_track(state: &mut AppState) {
    let (Some(curr), Some(total)) = (&state.queue.current, state.player.duration) else {
        return;
    };
    if total.is_zero() {
        return;
    }

    let fraction = state.player.position.as_secs_f32() / total.as_secs_f32();
    if fraction < PREFETCH_PROGRESS_THRESHOLD {
        return;
    }

    if state.prefetched_for_track_id.as_deref() == Some(curr.id.as_str()) {
        return;
    }

    state.prefetched_for_track_id = Some(curr.id.clone());

    if let Some(next) = state.queue.peek_next()
        && next.id != curr.id
    {
        tracing::debug!(
            current_id = %curr.id,
            next_id = %next.id,
            progress = format!("{:.0}%", fraction * 100.0),
            "Passed 70% playback; prefetching next track"
        );
        state
            .stream_resolver
            .prefetch_source(next.resolved_source());
    }
}

fn stop_playback(state: &mut AppState) {
    state.playback_generation = state.playback_generation.wrapping_add(1);
    state.prefetched_for_track_id = None;
    state.player.playback_state = PlaybackState::Stopped;
    state.player.position = Duration::ZERO;
    state.player.seeking_fraction = None;
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::Stop);
    }
    sync_integrations(state);
}

fn start_playlist_import(state: &mut AppState, resync_id: Option<String>) -> Task<Message> {
    if state.playlist_ui.importing {
        return Task::none();
    }

    let (url, existing) = match &resync_id {
        Some(id) => {
            let Some(pl) = state.playlists.get(id).cloned() else {
                return Task::none();
            };
            if matches!(pl.origin, PlaylistOrigin::Local) {
                state.show_toast("Local playlists have nothing to sync.", false);
                return Task::none();
            }
            let Some(url) = pl.origin.url().map(str::to_owned) else {
                return Task::none();
            };
            (url, Some(pl))
        }
        None => {
            let url = state.playlist_ui.url_input.trim().to_owned();
            if importer::detect_link_kind(&url).is_none() {
                state.playlist_ui.error =
                    Some("Paste a YouTube Music, SoundCloud, or Spotify playlist link.".to_owned());
                return Task::none();
            }
            let existing = state.playlists.find_by_remote_url(&url).cloned();
            (url, existing)
        }
    };

    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    state.playlist_ui.importing = true;
    state.playlist_ui.syncing_id = existing.as_ref().map(|p| p.id.clone());
    state.playlist_ui.navigate_on_finish = resync_id.is_none();
    state.playlist_ui.stage = "Starting...".to_owned();
    state.playlist_ui.done = 0;
    state.playlist_ui.total = 0;
    state.playlist_ui.error = None;
    state.playlist_ui.cancel_flag = Some(std::sync::Arc::clone(&cancel));

    let request = ImportRequest {
        url,
        existing,
        client: state.ytm_client.clone(),
        resolver: state.stream_resolver.clone(),
        match_confidence: importer::DEFAULT_MATCH_CONFIDENCE,
        cancel,
    };
    Task::run(
        importer::start_import(request),
        Message::PlaylistImportEvent,
    )
}

fn synced_playlist_image_urls(state: &AppState, id: &str) -> Vec<String> {
    let Some(pl) = state.playlists.get(id) else {
        return Vec::new();
    };
    let mut urls: Vec<String> = pl.cover_url.iter().cloned().collect();
    urls.extend(
        pl.tracks
            .iter()
            .take(60)
            .filter_map(|t| t.best_thumbnail_url().map(str::to_owned)),
    );
    urls
}

fn push_eq_to_engine(state: &AppState) {
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SetEq {
            enabled: state.config.equalizer.enabled,
            bands: state.config.equalizer.bands,
        });
    }
}

fn seek_to_duration(state: &mut AppState, target: Duration) -> Task<Message> {
    let clamped = match state.player.duration {
        Some(total) => target.min(total),
        None => target,
    };
    state.player.position = clamped;
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::Seek(clamped));
    }
    if state.room.can_broadcast() {
        state.rooms_client.send(RoomCommand::Seek {
            position_ms: clamped.as_millis() as i64,
        });
    }
    sync_integrations(state);
    if let Some(scroll_task) = sync_active_lyric_and_scroll(state, true) {
        return scroll_task;
    }
    Task::none()
}

fn persist_room_inputs(state: &mut AppState) {
    let name = state.room.display_name_input.trim();
    state.config.rooms.display_name = if name.is_empty() {
        "Listener".to_owned()
    } else {
        name.to_owned()
    };
    state.config.rooms.server_url = state.room.server_url_input.trim().to_owned();
    state.config.save_in_background();
}

fn clear_room_session(state: &mut AppState, error: Option<String>) {
    state.room.connecting = false;
    state.room.error = error;
    state.room.member_id = None;
    state.room.state = None;
    state.room.chat_messages.clear();
    state.room.clock_offset_ms = 0;
    state.room.rtt_ms = None;
    state.room.copied_feedback = false;
    state.room.pending_playback = None;
    state.room.drift_controller.reset();
    state.room_pill_status = None;
}

fn handle_room_event(state: &mut AppState, event: RoomEvent) -> Task<Message> {
    match event {
        RoomEvent::Connected {
            room_code,
            member_id,
        } => {
            state.room.connecting = false;
            state.room.error = None;
            if !member_id.is_empty() {
                state.room.member_id = Some(member_id);
            }
            state.room_pill_status = Some(RoomPillSummary {
                code: room_code.clone(),
                member_count: 1,
            });
            state.show_toast(format!("Connected to room {room_code}"), false);
            Task::none()
        }
        RoomEvent::Reconnecting {
            attempt,
            delay_secs,
        } => {
            state.room.connecting = true;
            state.show_toast(
                format!("Reconnecting to room (attempt {attempt}, {delay_secs}s)..."),
                false,
            );
            Task::none()
        }
        RoomEvent::StateSync(room_state) => apply_room_state_sync(state, room_state),
        RoomEvent::PlaybackSync(playback) => apply_room_playback_sync(state, &playback),
        RoomEvent::QueueUpdated(queue) => {
            if let Some(st) = &mut state.room.state {
                st.queue = queue;
            }
            Task::none()
        }
        RoomEvent::ParticipantList(members) => {
            let count = members.len().max(1);
            if let Some(st) = &mut state.room.state {
                st.members = members;
            }
            if let Some(pill) = &mut state.room_pill_status {
                pill.member_count = count;
            }
            Task::none()
        }
        RoomEvent::HostChanged { host_id, host_name } => {
            if let Some(st) = &mut state.room.state {
                st.host_id = host_id.clone();
                for m in &mut st.members {
                    m.is_host = host_id.as_deref() == Some(m.id.as_str());
                }
            }
            if let Some(name) = host_name {
                state.show_toast(format!("{name} is now the room host"), false);
            }
            Task::none()
        }
        RoomEvent::ChatMessage(msg) => {
            state.room.chat_messages.push(msg);
            if state.room.chat_messages.len() > 150 {
                let excess = state.room.chat_messages.len() - 150;
                state.room.chat_messages.drain(0..excess);
            }
            Task::none()
        }
        RoomEvent::ClockSync { offset_ms, rtt_ms } => {
            state.room.clock_offset_ms = offset_ms;
            state.room.rtt_ms = Some(rtt_ms);
            Task::none()
        }
        RoomEvent::MemberJoined(member) => {
            state.show_toast(format!("{} joined the room", member.name), false);
            Task::none()
        }
        RoomEvent::MemberLeft { name } => {
            state.show_toast(format!("{name} left the room"), false);
            Task::none()
        }
        RoomEvent::RoomClosed { reason } => {
            clear_room_session(state, Some(reason.clone()));
            state.show_toast(reason, false);
            Task::none()
        }
        RoomEvent::ServerError { message, .. } => {
            state.show_toast(message, true);
            Task::none()
        }
        RoomEvent::Disconnected { reason } => {
            let was_connected = state.room.state.is_some();
            clear_room_session(state, reason.clone());
            if was_connected && let Some(msg) = reason {
                state.show_toast(msg, false);
            }
            Task::none()
        }
    }
}

fn apply_room_state_sync(state: &mut AppState, room_state: RoomState) -> Task<Message> {
    let was_first_sync = state.room.state.is_none();
    state.room_pill_status = Some(RoomPillSummary {
        code: room_state.room_code.clone(),
        member_count: room_state.members.len().max(1),
    });
    let playback = room_state.playback.clone();
    state.room.state = Some(room_state.clone());

    if was_first_sync && playback.current_track.is_none() && state.room.is_local_host() {
        if let Some(curr) = &state.queue.current {
            let pos_ms = state.player.position.as_millis() as i64;
            state.rooms_client.send(RoomCommand::TrackChanged {
                track: RoomTrack::from_track(curr),
                position_ms: Some(pos_ms),
                is_playing: Some(state.player.playback_state.is_playing()),
            });
        }
        return Task::none();
    }

    apply_room_playback_sync(state, &playback)
}

fn apply_room_playback_sync(state: &mut AppState, playback: &RoomPlaybackState) -> Task<Message> {
    if let Some(st) = &mut state.room.state {
        st.playback = playback.clone();
    }

    let Some(ref room_track) = playback.current_track else {
        return Task::none();
    };

    let expected_ms = rooms::expected_room_position_ms(
        playback,
        rooms::now_unix_ms(),
        state.room.clock_offset_ms,
    );

    let same_track = state
        .queue
        .current
        .as_ref()
        .is_some_and(|t| t.id == room_track.video_id);

    if !same_track {
        let track = room_track.to_track();
        let track_id = track.id.clone();
        state.queue.play_now(track.clone());
        state.room.pending_playback = Some(PendingRoomPlayback {
            track_id,
            position_ms: expected_ms,
            is_playing: playback.is_playing,
        });
        state.room.drift_controller.reset();
        return dispatch_play_track_inner(state, track, false);
    }

    if let Some(engine) = &state.audio_engine {
        if playback.is_playing && state.player.playback_state == PlaybackState::Paused {
            let _ = engine.try_send(AudioCommand::Resume);
        } else if !playback.is_playing && state.player.playback_state == PlaybackState::Playing {
            let _ = engine.try_send(AudioCommand::Pause);
        }

        let local_ms = state.player.position.as_millis() as i64;
        let threshold_ms = state.config.rooms.drift_threshold_ms;
        if state.player.seeking_fraction.is_none()
            && state.room.drift_controller.check_and_arm(
                local_ms,
                expected_ms,
                threshold_ms,
                Instant::now(),
            )
        {
            let target = Duration::from_millis(expected_ms.max(0) as u64);
            state.player.position = target;
            let _ = engine.try_send(AudioCommand::Seek(target));
        }
    }

    Task::none()
}

fn ensure_blurred_backdrop_task(state: &AppState, url: String) -> Task<Message> {
    if !state.image_cache.claim_blurred(&url) {
        return Task::none();
    }
    let cache = state.image_cache.clone();
    Task::perform(
        async move {
            let ok = cache.fetch_blurred(url.clone()).await.is_ok();
            (url, ok)
        },
        |(url, ok)| Message::BackdropBlurred { url, ok },
    )
}

fn ensure_lyrics_task(state: &mut AppState, track: &Track, force: bool) -> Task<Message> {
    if !force && state.lyrics_cache.contains(&track.id) {
        return Task::none();
    }
    if !force && state.lyrics_loading_for.as_deref() == Some(track.id.as_str()) {
        return Task::none();
    }

    state.lyrics_loading_for = Some(track.id.clone());
    state.lyrics_error = None;

    let disk_dir = state.lyrics_cache.disk_dir();
    let track_id = track.id.clone();
    let artist = track.artist_display();
    let title = track.title.clone();
    let album = track.album.as_ref().map(|a| a.name.clone());
    let duration_secs = track.duration_secs;

    Task::perform(
        async move {
            let result = lyrics::fetch_or_load_lyrics(
                disk_dir,
                track_id.clone(),
                artist,
                title,
                album,
                duration_secs,
                force,
            )
            .await;
            (track_id, result)
        },
        |(track_id, result)| Message::LyricsLoaded { track_id, result },
    )
}

/// Computes the current active synced lyric line and emits a scroll operation whenever the
/// active line changes (or when `force_scroll` is set) while auto-scroll is active.
fn sync_active_lyric_and_scroll(state: &mut AppState, force_scroll: bool) -> Option<Task<Message>> {
    let curr = state.queue.current.as_ref()?;
    let lyrics_data = state.lyrics_cache.peek(&curr.id)?;
    let LyricsData::Synced(lines) = lyrics_data else {
        state.active_lyric_index = None;
        return None;
    };

    let new_idx = lyrics_data.active_line_index(state.player.position);
    let changed = new_idx != state.active_lyric_index;
    let total_lines = lines.len();
    state.active_lyric_index = new_idx;

    if !state.lyrics_open || !state.lyrics_auto_scroll || (!changed && !force_scroll) {
        return None;
    }

    let idx = new_idx?;
    let denom = total_lines.saturating_sub(1).max(1) as f32;
    let y = (idx as f32 / denom).clamp(0.0, 1.0);
    state.last_auto_scroll_y = Some(y);
    Some(widget::operation::snap_to(
        lyrics_scrollable_id(),
        scrollable::RelativeOffset { x: 0.0, y },
    ))
}

fn prefetch_images_task(state: &AppState, urls: Vec<String>) -> Task<Message> {
    let mut tasks = Vec::new();
    for url in urls {
        if state.image_cache.claim_fetch(&url) {
            let cache = state.image_cache.clone();
            tasks.push(Task::perform(
                async move {
                    let ok = cache.fetch(url.clone()).await.is_ok();
                    (url, ok)
                },
                |(url, ok)| Message::ImageLoaded { url, ok },
            ));
        }
    }
    if tasks.is_empty() {
        Task::none()
    } else {
        Task::batch(tasks)
    }
}

fn collect_search_image_urls(results: &SearchResults, tab: SearchTab) -> Vec<String> {
    match tab {
        SearchTab::Songs => results
            .songs
            .iter()
            .take(30)
            .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
            .collect(),
        SearchTab::Albums => results
            .albums
            .iter()
            .take(24)
            .filter_map(|a| a.best_thumbnail_url().map(str::to_owned))
            .collect(),
        SearchTab::Artists => results
            .artists
            .iter()
            .take(24)
            .filter_map(|a| a.best_thumbnail_url().map(str::to_owned))
            .collect(),
        SearchTab::Playlists => results
            .playlists
            .iter()
            .take(24)
            .filter_map(|p| p.best_thumbnail_url().map(str::to_owned))
            .collect(),
    }
}

/// Resolves the active route's full track slice on demand so `view()` never clones entire playlists.
fn active_collection_tracks(state: &AppState) -> Option<Vec<Track>> {
    match &state.route {
        Route::LikedSongs => state.liked_songs.as_ref().map(|p| p.tracks.clone()),
        Route::SyncedPlaylist { id } => state.playlists.get(id).map(|p| p.tracks.clone()),
        Route::Playlist { .. } | Route::Album { .. } | Route::Artist { .. } => {
            match state.detail_content.as_ref()? {
                DetailContent::Playlist(p) => Some(p.tracks.clone()),
                DetailContent::Album(a) => Some(a.tracks.clone()),
                DetailContent::Artist(a) => Some(a.top_tracks.clone()),
            }
        }
        _ => None,
    }
}

/// Opens an HTTP/HTTPS URL in the user's default system browser without spawning a console window.
fn open_url_in_browser(url: &str) {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("explorer.exe")
            .arg(trimmed)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open").arg(trimmed).spawn();
    }
}

/// Clean, leak-free graceful shutdown across audio engine, Windows integrations, and config persistence.
fn graceful_shutdown(state: &mut AppState) -> Task<Message> {
    tracing::info!("Shutting down Sona cleanly");
    state.rooms_client.disconnect(false);
    if let Some(engine) = state.audio_engine.take() {
        let _ = engine.try_send(AudioCommand::Shutdown);
    }
    state.discord_rpc.shutdown();
    state.smtc.detach();
    state.tray.destroy();
    if let Err(err) = state.config.save() {
        tracing::warn!(error = %err, "Failed final config save on exit");
    }
    iced::exit()
}
