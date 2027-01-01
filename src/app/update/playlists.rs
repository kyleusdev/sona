use std::time::Instant;

use iced::Task;

use crate::app::i18n::{self, t};
use crate::app::message::{Message, Route};
use crate::app::state::AppState;
use crate::playlists::importer::{self, ImportEvent, ImportRequest};
use crate::playlists::store::PlaylistOrigin;
use crate::rooms;

use super::{navigation, search_library};

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        Message::OpenPlaylistModal => {
            let now = Instant::now();
            state.anim.now = now;
            state.playlist_ui.modal_open = true;
            state.playlist_ui.error = None;
            state.anim.playlist_modal.go_mut(true, now);
            state.eq_open = false;
            state.anim.eq_modal.go_mut(false, now);
            state.rooms_open = false;
            state.anim.rooms_modal.go_mut(false, now);
            navigation::close_context_menu(state, now);
            Task::none()
        }
        Message::ClosePlaylistModal => {
            let now = Instant::now();
            state.anim.now = now;
            state.playlist_ui.modal_open = false;
            state.anim.playlist_modal.go_mut(false, now);
            Task::none()
        }
        Message::PlaylistModalTabSelected(tab) => {
            state.playlist_ui.tab = tab;
            let idx = match tab {
                crate::app::state::PlaylistModalTab::Link => 0.0,
                crate::app::state::PlaylistModalTab::Local => 1.0,
            };
            state.anim.playlist_tab_pill.set_target(idx);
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
            state.playlist_ui.stage = t(state.lang(), "Отмена...", "Cancelling...").to_owned();
            Task::none()
        }
        Message::SyncPlaylist(id) => start_playlist_import(state, Some(id)),
        Message::PlaylistCreateLocal => {
            let name = state.playlist_ui.name_input.trim().to_owned();
            if name.is_empty() {
                state.playlist_ui.error = Some(
                    t(
                        state.lang(),
                        "Введите название плейлиста.",
                        "Enter a playlist name.",
                    )
                    .to_owned(),
                );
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
            state.playlist_search_query.clear();
            let urls = synced_playlist_image_urls(state, &id);
            if !state.player.playback_state.is_playing()
                && state.player.playback_state != crate::audio::commands::PlaybackState::Loading
                && state.room.state.is_none()
                && let Some(first) = state.playlists.get(&id).and_then(|p| p.tracks.first())
            {
                state
                    .stream_resolver
                    .prewarm_idle_track(first.resolved_source());
            }
            let next_route = Route::SyncedPlaylist { id };
            search_library::push_detail_nav_history(state, &next_route);
            state.route = next_route;
            search_library::prefetch_images_task(state, urls)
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
            let now = Instant::now();
            navigation::close_context_menu(state, now);
            let title = track.title.clone();
            let siblings = state
                .playlists
                .get(&playlist_id)
                .map(|p| p.tracks.clone())
                .unwrap_or_default();
            if state.playlists.add_track(&playlist_id, track.clone()) {
                state.playlists.save_in_background();
                state.taste_profile.record_playlist_add(
                    &track,
                    &siblings,
                    rooms::now_unix_ms() / 1000,
                );
                state.taste_profile.save_in_background();
                let lang = state.lang();
                state.show_toast(
                    if lang.is_en() {
                        format!("Added \"{title}\" to playlist")
                    } else {
                        format!("Добавлено «{title}» в плейлист")
                    },
                    false,
                );
            } else {
                state.show_toast(
                    t(
                        state.lang(),
                        "Этот трек уже есть в плейлисте.",
                        "This track is already in the playlist.",
                    ),
                    false,
                );
            }
            Task::none()
        }
        Message::RemoveTrackFromPlaylist { playlist_id, index } => {
            if state.playlists.remove_track(&playlist_id, index).is_some() {
                state.playlists.save_in_background();
            }
            Task::none()
        }
        Message::PlaylistSearchChanged(query) => {
            state.playlist_search_query = query;
            Task::none()
        }
        Message::ClearPlaylistSearch => {
            state.playlist_search_query.clear();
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
                state.show_toast(
                    t(
                        state.lang(),
                        "Импорт плейлиста отменён.",
                        "Playlist import cancelled.",
                    ),
                    false,
                );
                Task::none()
            }
            ImportEvent::Finished(Ok(playlist)) => {
                let playlist = *playlist;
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
                let lang = state.lang();
                let tracks_str = i18n::tracks_count(lang, count);
                state.show_toast(
                    if lang.is_en() {
                        format!("Synced \"{name}\" ({tracks_str})")
                    } else {
                        format!("Синхронизирован «{name}» ({tracks_str})")
                    },
                    false,
                );
                if state.playlist_ui.navigate_on_finish {
                    state.route = Route::SyncedPlaylist { id };
                }
                search_library::prefetch_images_task(state, urls)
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
        _ => Task::none(),
    }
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
                state.show_toast(
                    t(
                        state.lang(),
                        "Локальный плейлист не требует синхронизации.",
                        "Local playlists have nothing to sync.",
                    ),
                    false,
                );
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
                state.playlist_ui.error = Some(
                    t(
                        state.lang(),
                        "Вставьте ссылку на плейлист YouTube Music, SoundCloud или Spotify.",
                        "Paste a YouTube Music, SoundCloud, or Spotify playlist link.",
                    )
                    .to_owned(),
                );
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
    state.playlist_ui.stage = t(state.lang(), "Запуск...", "Starting...").to_owned();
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

pub(super) fn synced_playlist_image_urls(state: &AppState, id: &str) -> Vec<String> {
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
