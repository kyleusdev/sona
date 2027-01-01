use std::time::{Duration, Instant};

use iced::Task;

use crate::app::i18n::t;
use crate::app::message::{Message, Route};
use crate::app::state::{AppState, DetailContent, FullscreenSidePanel, SourceFilter};
use crate::ytm::auth;
use crate::ytm::client::DEFAULT_PLAYLIST_TRACK_LIMIT;
use crate::ytm::local;
use crate::ytm::models::{HomeItem, SearchResults, SearchTab, Track};

use super::{navigation, playback, wave};

/// Debounce delay before issuing InnerTube search requests while typing.
const SEARCH_DEBOUNCE_MS: u64 = 320;

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        // Home / Quick Picks
        Message::RefreshHome => Task::batch([
            fetch_home_task(state),
            wave::fetch_wave_tracks_for_mood(state, state.wave_mood),
        ]),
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

        // Debounced Search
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
            if let Some(idx) = SearchTab::ALL.iter().position(|&t| t == tab) {
                state.anim.search_tab_pill.set_target(idx as f32);
            }
            if state.search_tab == tab {
                return Task::none();
            }
            let now = Instant::now();
            state.anim.now = now;
            state.anim.search_tab_transition.trigger(now);
            state.search_tab = tab;
            if state.search_query.trim().is_empty() {
                return Task::none();
            }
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
                state.search_debounce_seq = state.search_debounce_seq.wrapping_add(1);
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
                    if search_local_library(state).is_empty() {
                        state.show_toast(
                            if state.lang().is_en() {
                                format!("Search failed: {err}")
                            } else {
                                format!("Ошибка поиска: {err}")
                            },
                            true,
                        );
                    }
                    Task::none()
                }
            }
        }
        Message::PlaySearchSong { start_index } => {
            let Some(tracks) = state.search_results.as_ref().map(|r| r.songs.clone()) else {
                return Task::none();
            };
            if let Some(track) = state.queue.play_list(tracks, start_index) {
                playback::dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::PlayLibrarySearchTrack { start_index } => {
            let matches = search_local_library(state);
            if let Some(track) = state.queue.play_list(matches.tracks, start_index) {
                playback::dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }

        // Detail Views (Playlist / Album / Artist)
        Message::OpenPlaylist { id, title } => fetch_playlist_task(state, id, title),
        Message::PlaylistLoaded { id, result } => {
            if !matches!(&state.route, Route::Playlist { id: cur, .. } if *cur == id) {
                return Task::none();
            }
            state.detail_loading = false;
            match result {
                Ok(playlist) => {
                    let now = std::time::Instant::now();
                    state.anim.now = now;
                    state.anim.detail_reveal.trigger(now);
                    let mut urls = Vec::new();
                    if let Some(u) = playlist.best_thumbnail_url() {
                        urls.push(u.to_owned());
                    }
                    for t in playlist.tracks.iter().take(40) {
                        if let Some(u) = t.best_thumbnail_url() {
                            urls.push(u.to_owned());
                        }
                    }
                    if !state.player.playback_state.is_playing()
                        && state.player.playback_state
                            != crate::audio::commands::PlaybackState::Loading
                        && state.room.state.is_none()
                        && let Some(first) = playlist.tracks.first()
                    {
                        state
                            .stream_resolver
                            .prewarm_idle_track(first.resolved_source());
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
            if !matches!(&state.route, Route::Album { id: cur, .. } if *cur == id) {
                return Task::none();
            }
            state.detail_loading = false;
            match result {
                Ok(album) => {
                    let now = std::time::Instant::now();
                    state.anim.now = now;
                    state.anim.detail_reveal.trigger(now);
                    let mut urls = Vec::new();
                    if let Some(u) = album.best_thumbnail_url() {
                        urls.push(u.to_owned());
                    }
                    for t in album.tracks.iter().take(40) {
                        if let Some(u) = t.best_thumbnail_url() {
                            urls.push(u.to_owned());
                        }
                    }
                    if !state.player.playback_state.is_playing()
                        && state.player.playback_state
                            != crate::audio::commands::PlaybackState::Loading
                        && state.room.state.is_none()
                        && let Some(first) = album.tracks.first()
                    {
                        state
                            .stream_resolver
                            .prewarm_idle_track(first.resolved_source());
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
            if !matches!(&state.route, Route::Artist { id: cur, .. } if *cur == id) {
                return Task::none();
            }
            state.detail_loading = false;
            match result {
                Ok(artist) => {
                    let now = std::time::Instant::now();
                    state.anim.now = now;
                    state.anim.detail_reveal.trigger(now);
                    // Feed real YTM artist similarity graph & description genres into TasteProfile.
                    let sim_pairs: Vec<(Option<String>, String)> = artist
                        .similar_artists
                        .iter()
                        .map(|a| (Some(a.id.clone()), a.name.clone()))
                        .collect();
                    let desc_genres = artist
                        .description
                        .as_deref()
                        .map(crate::ytm::wave::extract_genre_hints_from_text)
                        .unwrap_or_default();
                    if !sim_pairs.is_empty() || !desc_genres.is_empty() {
                        state.taste_profile.ingest_artist_relationships(
                            &artist.artist.name,
                            &sim_pairs,
                            &desc_genres,
                        );
                        state.taste_profile.save_in_background();
                    }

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

        // Cover Art Cache & Blurred Backdrop
        Message::ImageLoaded { url, ok } => {
            state.image_cache.release_fetch(&url);
            if ok {
                state.sync_accent_from_current_track();
                if let Some(handle) = state.image_cache.peek(&url) {
                    let now = Instant::now();
                    state.anim.now = now;
                    state
                        .anim
                        .artwork_crossfade
                        .on_handle_ready(&url, handle, now);
                }
            } else {
                state.image_cache.mark_failed(&url);
            }
            Task::none()
        }
        Message::BackdropBlurred { url, ok } => {
            state.image_cache.release_blurred(&url);
            if ok && let Some(handle) = state.image_cache.peek_blurred(&url) {
                let now = Instant::now();
                state.anim.now = now;
                state
                    .anim
                    .backdrop_crossfade
                    .on_handle_ready(&url, handle, now);
            }
            Task::none()
        }

        // Local Audio Files & Library Management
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
                state.show_toast(
                    t(
                        state.lang(),
                        "Укажите путь к локальному аудиофайлу или папке.",
                        "Enter a path to a local audio file or folder.",
                    ),
                    true,
                );
                return Task::none();
            }
            state.local_library.record_scanned_path(&raw);
            state.local_scanning = true;
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || local::scan_local_path(&raw))
                        .await
                        .unwrap_or_else(|e| Err(format!("Scan failed: {e}")))
                },
                Message::LocalFilesScanned,
            )
        }
        Message::LocalFilesScanned(res) => {
            state.local_scanning = false;
            let lang = state.lang();
            match res {
                Ok(found) => {
                    let added = state.local_library.add_local_tracks(found);
                    state.local_library.save_in_background();
                    state.local_path_input.clear();
                    let total = state.local_library.local_tracks.len();
                    state.show_toast(
                        if lang.is_en() {
                            format!("Added {added} local tracks (total: {total}).")
                        } else {
                            format!("Добавлено локальных треков: {added} (всего: {total}).")
                        },
                        false,
                    );
                }
                Err(err) => {
                    state.show_toast(err, true);
                }
            }
            Task::none()
        }
        Message::PlayLocalTrack { start_index } => {
            let tracks = state.local_library.local_tracks.clone();
            if let Some(track) = state.queue.play_list(tracks, start_index) {
                playback::dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::RemoveLocalTrack(track_id) => {
            if state.local_library.remove_local_track(&track_id) {
                state.local_library.save_in_background();
                state.show_toast(
                    t(
                        state.lang(),
                        "Локальный трек удалён из медиатеки.",
                        "Removed local track from library.",
                    ),
                    false,
                );
            }
            Task::none()
        }
        Message::PruneMissingLocalFiles => {
            let removed = state.local_library.prune_missing_local_files();
            let lang = state.lang();
            if removed > 0 {
                state.local_library.save_in_background();
                state.show_toast(
                    if lang.is_en() {
                        format!("Removed {removed} unavailable files.")
                    } else {
                        format!("Удалено недоступных файлов: {removed}.")
                    },
                    false,
                );
            } else {
                state.show_toast(
                    t(
                        lang,
                        "Все локальные файлы доступны.",
                        "All local files are available.",
                    ),
                    false,
                );
            }
            Task::none()
        }
        Message::OpenLocalAlbum(album) => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open {
                state.lyrics_open = false;
                state.anim.fullscreen.go_mut(false, now);
            }
            navigation::close_context_menu(state, now);
            let prev = state.route.clone();
            state.nav_back.push(prev);
            if state.nav_back.len() > 32 {
                state.nav_back.remove(0);
            }
            state.nav_forward.clear();
            state.visible_track_limit = 150;
            state.playlist_search_query.clear();
            state.detail_loading = false;
            state.route = Route::Album {
                id: album.id.clone(),
                title: album.title.clone(),
            };
            state.detail_content = Some(DetailContent::Album(album));
            state.anim.route_transition.trigger(now);
            Task::none()
        }

        // Auth & Library
        Message::AuthRestored(status) => {
            let has_cookies = status.has_library_cookies();
            state.auth_status = status;
            if has_cookies {
                return Task::batch([
                    fetch_library_tasks(state),
                    wave::fetch_wave_tracks_for_mood(state, state.wave_mood),
                ]);
            }
            if state.wave_request_seq == 0 {
                return wave::fetch_wave_tracks_for_mood(state, state.wave_mood);
            }
            Task::none()
        }
        Message::CookiesInputChanged(input) => {
            state.cookies_input = input;
            Task::none()
        }
        Message::ImportCookiesSubmit => {
            let lang = state.lang();
            let Some(client) = state.ytm_client.clone() else {
                state.show_toast(
                    t(
                        lang,
                        "Клиент YouTube Music ещё не готов.",
                        "YouTube Music client is not ready.",
                    ),
                    true,
                );
                return Task::none();
            };
            let raw = state.cookies_input.clone();
            if raw.trim().is_empty() {
                state.show_toast(
                    t(
                        lang,
                        "Сначала вставьте строку Cookie или путь к cookies.txt.",
                        "Paste a Cookie header or path to cookies.txt first.",
                    ),
                    true,
                );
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
            let lang = state.lang();
            match res {
                Ok(status) => {
                    state.cookies_input.clear();
                    state.auth_status = status;
                    state.show_toast(
                        t(
                            lang,
                            "Вход по cookies выполнен. Загружаем медиатеку...",
                            "Signed in with browser cookies. Loading library...",
                        ),
                        false,
                    );
                    Task::batch([
                        fetch_library_tasks(state),
                        wave::fetch_wave_tracks_for_mood(state, state.wave_mood),
                    ])
                }
                Err(err) => {
                    state.show_toast(
                        if lang.is_en() {
                            format!("Cookie sign-in failed: {err}")
                        } else {
                            format!("Ошибка входа по cookies: {err}")
                        },
                        true,
                    );
                    Task::none()
                }
            }
        }
        Message::StartGoogleWebLogin => {
            let lang = state.lang();
            let Some(client) = state.ytm_client.clone() else {
                state.show_toast(
                    t(
                        lang,
                        "Клиент YouTube Music ещё не готов.",
                        "YouTube Music client is not ready.",
                    ),
                    true,
                );
                return Task::none();
            };
            state.auth_busy = true;
            state.show_toast(
                t(
                    lang,
                    "Открываем окно входа Google...",
                    "Opening Google sign-in window...",
                ),
                false,
            );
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
            let lang = state.lang();
            match res {
                Ok(status) => {
                    state.auth_status = status;
                    state.show_toast(
                        t(
                            lang,
                            "Вход через Google выполнен. Загружаем медиатеку...",
                            "Signed in with Google. Loading your library...",
                        ),
                        false,
                    );
                    Task::batch([
                        fetch_library_tasks(state),
                        wave::fetch_wave_tracks_for_mood(state, state.wave_mood),
                    ])
                }
                Err(err) => {
                    state.show_toast(err, true);
                    Task::none()
                }
            }
        }
        Message::StartOAuthDeviceFlow => {
            let lang = state.lang();
            let Some(client) = state.ytm_client.clone() else {
                state.show_toast(
                    t(
                        lang,
                        "Клиент YouTube Music ещё не готов.",
                        "YouTube Music client is not ready.",
                    ),
                    true,
                );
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
        Message::OAuthCodeReceived(res) => {
            let lang = state.lang();
            match res {
                Ok(device) => {
                    let verification_url = device.verification_url().to_owned();
                    let user_code = device.user_code().to_owned();
                    state.auth_status = auth::AuthStatus::PendingDeviceCode {
                        verification_url: verification_url.clone(),
                        user_code: user_code.clone(),
                    };
                    navigation::open_url_in_browser(&verification_url);
                    state.show_toast(
                        if lang.is_en() {
                            format!("Code {user_code} copied — browser opened. Paste to sign in.")
                        } else {
                            format!(
                                "Код {user_code} скопирован — браузер открыт. Вставьте его для входа."
                            )
                        },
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
                    state.show_toast(
                        if lang.is_en() {
                            format!("OAuth start failed: {err}")
                        } else {
                            format!("Не удалось начать вход OAuth: {err}")
                        },
                        true,
                    );
                    Task::none()
                }
            }
        }
        Message::OAuthCompleted(res) => {
            state.auth_busy = false;
            let lang = state.lang();
            match res {
                Ok(status) => {
                    state.auth_status = status;
                    state.show_toast(
                        t(
                            lang,
                            "Вход через OAuth выполнен. Для полной синхронизации медиатеки используйте «Войти через Google».",
                            "Signed in with Google OAuth. Use \"Sign in with Google\" to sync Liked Songs & Library.",
                        ),
                        false,
                    );
                    Task::none()
                }
                Err(err) => {
                    state.auth_status = auth::AuthStatus::SignedOut;
                    state.show_toast(
                        if lang.is_en() {
                            format!("OAuth verification failed: {err}")
                        } else {
                            format!("Ошибка подтверждения OAuth: {err}")
                        },
                        true,
                    );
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
            state.liked_track_ids = state.local_library.liked_id_set();
            state.user_playlists.clear();
            state.saved_albums.clear();
            state.saved_artists.clear();
            state.wave_tracks.clear();
            state.wave_page = 0;
            state.show_toast(
                t(
                    state.lang(),
                    "Вы вышли из аккаунта.",
                    "Signed out of your account.",
                ),
                false,
            );
            wave::fetch_wave_tracks_for_mood(state, state.wave_mood)
        }
        Message::RefreshLibrary => {
            if !state.auth_status.has_library_cookies() {
                state.show_toast(
                    t(
                        state.lang(),
                        "Нажмите «Войти через Google» в Настройках для синхронизации YouTube Music.",
                        "Click \"Sign in with Google\" in Settings to sync YouTube Music.",
                    ),
                    false,
                );
                return Task::none();
            }
            fetch_library_tasks(state)
        }
        Message::SelectLibraryTab(tab) => {
            if state.library_tab != tab {
                let now = std::time::Instant::now();
                state.anim.now = now;
                state.anim.library_tab_transition.trigger(now);
                for (i, anim) in state.anim.library_tab_underline.iter_mut().enumerate() {
                    anim.go_mut(i == tab.index(), now);
                }
            }
            state.library_tab = tab;
            Task::none()
        }
        Message::CycleLibrarySort => {
            state.library_sort = state.library_sort.next();
            let lang = state.lang();
            state.show_toast(
                if lang.is_en() {
                    format!("Sorted: {}", state.library_sort.label(lang))
                } else {
                    format!("Сортировка: {}", state.library_sort.label(lang))
                },
                false,
            );
            Task::none()
        }
        Message::ToggleLibrarySearch => {
            let now = std::time::Instant::now();
            state.anim.now = now;
            state.library_search_open = !state.library_search_open;
            state
                .anim
                .library_search
                .go_mut(state.library_search_open, now);
            if !state.library_search_open {
                state.library_search_query.clear();
            }
            Task::none()
        }
        Message::LibrarySearchChanged(q) => {
            state.library_search_query = q;
            Task::none()
        }
        Message::ToggleLibraryLocalPanel => {
            let now = std::time::Instant::now();
            state.anim.now = now;
            state.library_local_open = !state.library_local_open;
            state
                .anim
                .library_local
                .go_mut(state.library_local_open, now);
            Task::none()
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
                    // Sync authoritative liked IDs from both YouTube Music and local non-YTM likes.
                    let mut ids = state.local_library.liked_id_set();
                    for t in &pl.tracks {
                        ids.insert(t.id.clone());
                    }
                    state.liked_track_ids = ids;
                    if let Some(curr) = &mut state.queue.current
                        && state.liked_track_ids.contains(&curr.id)
                    {
                        curr.like_status = crate::ytm::models::LikeStatus::Like;
                    }
                    state.liked_songs = Some(pl);
                    if matches!(state.route, Route::LikedSongs)
                        && !state.player.playback_state.is_playing()
                        && state.player.playback_state
                            != crate::audio::commands::PlaybackState::Loading
                        && state.room.state.is_none()
                        && let Some(first) = merged_liked_tracks(state).into_iter().next()
                    {
                        state
                            .stream_resolver
                            .prewarm_idle_track(first.resolved_source());
                    }
                    let mut tasks = vec![prefetch_images_task(state, urls)];
                    if state.wave_tracks.is_empty() && !state.wave_loading {
                        tasks.push(wave::fetch_wave_tracks_for_mood(state, state.wave_mood));
                    }
                    Task::batch(tasks)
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
                let album_ids: Vec<String> = albums.iter().map(|a| a.id.clone()).collect();
                state
                    .taste_profile
                    .ingest_library_signals(&[], &album_ids, &[]);
                state.taste_profile.save_in_background();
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
        Message::SavedArtistsLoaded(res) => match res {
            Ok(artists) => {
                let pairs: Vec<(Option<String>, String)> = artists
                    .iter()
                    .map(|a| (Some(a.id.clone()), a.name.clone()))
                    .collect();
                state.taste_profile.ingest_library_signals(&pairs, &[], &[]);
                state.taste_profile.save_in_background();
                let urls: Vec<String> = artists
                    .iter()
                    .take(40)
                    .filter_map(|a| a.best_thumbnail_url().map(str::to_owned))
                    .collect();
                state.saved_artists = artists;
                prefetch_images_task(state, urls)
            }
            Err(err) => {
                tracing::debug!(error = %err, "Failed to load saved artists");
                Task::none()
            }
        },
        _ => Task::none(),
    }
}

pub(super) fn trigger_search(state: &mut AppState) -> Task<Message> {
    let query = state.search_query.trim().to_owned();
    if query.is_empty() {
        state.search_loading = false;
        state.search_results = None;
        return Task::none();
    }
    if state.source_filter == SourceFilter::Local {
        state.search_loading = false;
        return Task::none();
    }
    let Some(client) = state.ytm_client.clone() else {
        state.search_loading = false;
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

pub(super) fn fetch_home_task(state: &mut AppState) -> Task<Message> {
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

pub(super) fn fetch_playlist_task(
    state: &mut AppState,
    id: String,
    title: String,
) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.playlist_search_query.clear();
    let next_route = Route::Playlist {
        id: id.clone(),
        title,
    };
    push_detail_nav_history(state, &next_route);
    state.route = next_route;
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

pub(super) fn fetch_album_task(state: &mut AppState, id: String, title: String) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.playlist_search_query.clear();
    let next_route = Route::Album {
        id: id.clone(),
        title,
    };
    push_detail_nav_history(state, &next_route);
    state.route = next_route;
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

pub(super) fn fetch_artist_task(state: &mut AppState, id: String, name: String) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.playlist_search_query.clear();
    let next_route = Route::Artist {
        id: id.clone(),
        name,
    };
    push_detail_nav_history(state, &next_route);
    state.route = next_route;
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

pub(super) fn push_detail_nav_history(state: &mut AppState, next_route: &Route) {
    if &state.route != next_route {
        state.nav_back.push(state.route.clone());
        if state.nav_back.len() > 32 {
            state.nav_back.remove(0);
        }
        state.nav_forward.clear();
    }
}

pub(super) fn fetch_liked_songs_task(state: &mut AppState) -> Task<Message> {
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

pub(super) fn fetch_library_tasks(state: &mut AppState) -> Task<Message> {
    let Some(client) = state.ytm_client.clone() else {
        return Task::none();
    };
    state.library_loading = true;
    state.liked_loading = true;

    let c1 = client.clone();
    let c2 = client.clone();
    let c3 = client.clone();
    let c4 = client;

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
        Task::perform(
            async move { c4.get_saved_artists().await.map_err(|e| e.to_string()) },
            Message::SavedArtistsLoaded,
        ),
    ])
}

pub(super) fn is_queue_visible(state: &AppState) -> bool {
    matches!(state.route, Route::Queue)
        || (state.lyrics_open && state.fs_side_panel == FullscreenSidePanel::Queue)
}

pub(super) fn prefetch_queue_covers(
    state: &AppState,
    start_index: usize,
    count: usize,
) -> Task<Message> {
    let mut urls = Vec::new();
    if let Some(curr) = &state.queue.current
        && let Some(u) = curr.best_thumbnail_url()
    {
        urls.push(u.to_owned());
    }
    urls.extend(
        state
            .queue
            .up_next
            .iter()
            .skip(start_index)
            .take(count)
            .filter_map(|t| t.best_thumbnail_url().map(str::to_owned)),
    );
    if start_index == 0 {
        urls.extend(
            state
                .queue
                .history
                .iter()
                .rev()
                .take(15)
                .filter_map(|t| t.best_thumbnail_url().map(str::to_owned)),
        );
    }
    prefetch_images_task(state, urls)
}

pub(super) fn prefetch_images_task(state: &AppState, urls: Vec<String>) -> Task<Message> {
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

/// Merges YouTube Music liked songs (in native YouTube Music order) with any local-only
/// likes (SoundCloud / Local files / offline), deduplicated by track ID.
pub fn merged_liked_tracks(state: &AppState) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    if let Some(pl) = &state.liked_songs {
        for t in &pl.tracks {
            if seen.insert(t.id.clone()) {
                out.push(t.clone());
            }
        }
    }
    for t in &state.local_library.liked_tracks {
        if seen.insert(t.id.clone()) {
            out.push(t.clone());
        }
    }
    out
}

/// Performs instant offline search across local files, favorites, playlists, and albums.
pub fn search_local_library(state: &AppState) -> crate::storage::library::LibrarySearchMatches {
    let filter = state.source_filter;
    state.local_library.search_all(
        &state.search_query,
        &state.playlists.playlists,
        state.liked_songs.as_ref(),
        &state.user_playlists,
        &state.saved_albums,
        |track| wave::matches_source_filter(track, filter),
    )
}
