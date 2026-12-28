use std::time::{Duration, Instant};

use iced::widget::scrollable;
use iced::{Task, widget, window};
use raw_window_handle::RawWindowHandle;

use crate::app::message::{Message, Route};
use crate::app::state::{
    AppState, DetailContent, FullscreenSidePanel, PendingRoomPlayback, RoomPillSummary,
    TrackContextMenu, YtDlpStatus, lyrics_scrollable_id, search_input_id,
};
use crate::audio::commands::{
    AudioCommand, AudioEvent, AudioSource, PLAYBACK_SPEED_PRESETS, PlaybackState,
    sanitize_playback_speed,
};
use crate::audio::eq::{
    EQ_BAND_COUNT, EQ_MAX_DB, EQ_MIN_DB, EQ_PREAMP_MAX_DB, EQ_PREAMP_MIN_DB, EqPreset,
};
use crate::audio::queue::PreviousAction;
use crate::audio::visualizer::VisualizerMode;
use crate::integrations::discord_rpc::PresenceSnapshot;
use crate::integrations::smtc::SmtcAction;
use crate::integrations::tray::TrayAction;
use crate::playlists::importer::{self, ImportEvent, ImportRequest};
use crate::playlists::store::PlaylistOrigin;
use crate::rooms::{
    self, DriftDecision, MemberStatus, RoomCommand, RoomConnectOptions, RoomEvent,
    RoomPlaybackState, RoomState, RoomTrack,
};
use crate::ytm::auth;
use crate::ytm::client::{DEFAULT_PLAYLIST_TRACK_LIMIT, WaveSeedPool, ytm_video_id};
use crate::ytm::local;
use crate::ytm::lyrics::{
    self, LyricsData, LyricsEntry, LyricsSource, LyricsSyncEngine, LyricsSyncSnapshot,
};
use crate::ytm::models::{HomeItem, LikeStatus, SearchResults, SearchTab, Track, TrackSource};

/// Playback fraction at which we automatically prefetch the next track's stream URL in the background.
const PREFETCH_PROGRESS_THRESHOLD: f32 = 0.70;

/// Debounce delay before issuing InnerTube search requests while typing.
const SEARCH_DEBOUNCE_MS: u64 = 320;

/// Double-click threshold for toggling maximize on the custom frameless topbar.
const TOPBAR_DOUBLE_CLICK_MS: u64 = 350;

/// Pure MVU state transitions + async `Task` dispatching.
pub fn update(state: &mut AppState, message: Message) -> Task<Message> {
    let prev_toast_seq = state.toast_seq;
    let task = update_inner(state, message);

    // Automatically attach a zero-CPU one-shot dismiss timer whenever any handler displays a toast.
    if state.toast_seq != prev_toast_seq
        && let Some(ref toast) = state.toast
    {
        let seq = state.toast_seq;
        let ttl = if toast.is_error {
            Duration::from_secs(6)
        } else {
            Duration::from_millis(3400)
        };
        let dismiss_task = Task::perform(
            async move {
                tokio::time::sleep(ttl).await;
                seq
            },
            Message::AutoDismissToast,
        );
        return Task::batch([task, dismiss_task]);
    }

    task
}

fn update_inner(state: &mut AppState, message: Message) -> Task<Message> {
    if state.room.state.is_some()
        && !state.room.can_broadcast()
        && matches!(
            message,
            Message::PlayMyWave
                | Message::PlayWaveTrack { .. }
                | Message::PlayLocalTrack { .. }
                | Message::PlaySearchSong { .. }
                | Message::PlayLibrarySearchTrack { .. }
                | Message::PlayTrack(_)
                | Message::PlayTrackList { .. }
                | Message::PlayActiveCollection { .. }
                | Message::PreviousTrack
                | Message::JumpToQueueIndex(_)
                | Message::SeekTo(_)
                | Message::SeekPreview(_)
        )
    {
        state.show_toast("Управление воспроизведением сейчас недоступно", false);
        return Task::none();
    }
    match message {
        // ====================================================================
        // 60 FPS Animation Frame Tick & Smooth Visual Interpolation
        // ====================================================================
        Message::Tick(now) => {
            let target_vol = state.effective_volume();
            let toggle_targets = state.toggle_targets();
            let dt = state.anim.tick(
                now,
                &state.config.equalizer.bands,
                state.config.equalizer.preamp_db,
                target_vol,
                toggle_targets,
            );

            // Feed real PCM samples from lock-free AudioAnalysisTap into zero-alloc FFT/waveform analyzer
            // and smoothly integrate the Home wave mesh phase by dt * speed(rms).
            let is_playing = state.player.playback_state.is_playing();
            let tap = state
                .audio_engine
                .as_ref()
                .map(|engine| engine.telemetry().analysis_tap());
            state.visualizer.update_from_tap(tap, is_playing, dt);
            state
                .anim
                .advance_wave(dt, is_playing, state.visualizer.rms_energy);

            // Sync real-time audio position directly from lock-free AudioTelemetry (hardware audio
            // sample clock, zero independent timer drift) so lyrics & progress bar glide at 60 Hz.
            let mut tasks: Vec<Task<Message>> = Vec::new();
            if state.player.playback_state.is_playing()
                && state.player.seeking_fraction.is_none()
                && let Some(engine) = &state.audio_engine
            {
                let telemetry = engine.telemetry();
                if telemetry.generation() == state.playback_generation
                    && telemetry.state() == PlaybackState::Playing
                    && telemetry.applied_seek_seq() == state.seek_seq
                {
                    let live_pos = telemetry.position();
                    if live_pos != state.player.position {
                        state.player.position = live_pos;
                        if let Some(task) = sync_active_lyric_and_scroll(state, false) {
                            tasks.push(task);
                        }
                    }
                }
            }

            // Once fullscreen lyrics finishes laying out after open/panel switch, snap cleanly
            // to the active line so mid-song opens never start stuck at the top.
            if state.lyrics_open
                && state.fs_side_panel == FullscreenSidePanel::Lyrics
                && state.lyrics_needs_initial_scroll
                && state.anim.fullscreen.interpolate(0.0_f32, 1.0_f32, now) >= 0.85
            {
                state.lyrics_needs_initial_scroll = false;
                if let Some(task) = sync_active_lyric_and_scroll(state, true) {
                    tasks.push(task);
                }
            }

            // Smooth critically-damped spring auto-scrolling for synced lyrics.
            if state.lyrics_open
                && state.lyrics_auto_scroll
                && (state.anim.lyrics_scroll_driving || state.anim.lyrics_scroll_spring.is_moving())
            {
                let y = state.anim.lyrics_scroll_spring.value.clamp(0.0, 1.0);
                let prev_y = state.last_auto_scroll_y.unwrap_or(-1.0);
                if (y - prev_y).abs() > 0.0005 {
                    state.last_auto_scroll_y = Some(y);
                    state.last_programmatic_scroll_at = Some(now);
                    tasks.push(widget::operation::snap_to(
                        lyrics_scrollable_id(),
                        scrollable::RelativeOffset { x: 0.0, y },
                    ));
                }
            }

            // Free cached exit-fade overlay payloads once their close animations finish.
            if state.context_menu.is_none() && !state.anim.context_menu.is_animating(now) {
                state.last_context_menu = None;
            }
            if state.toast.is_none() && !state.anim.toast.is_animating(now) {
                state.last_toast = None;
            }

            // Expire ephemeral live Listening Room reactions after 5 seconds.
            if !state.room.reactions.is_empty() {
                state
                    .room
                    .reactions
                    .retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(5));
            }

            // Continuous 1 Hz two-stage drift monitor for active Listening Rooms
            // (inaudible micro-speed nudge for 85..650ms drift, hard seek only for large jumps).
            if !state.room.connecting
                && state.room.pending_playback.is_none()
                && state.player.seeking_fraction.is_none()
                && state.player.playback_state.is_playing()
                && state
                    .room
                    .last_drift_check_at
                    .is_none_or(|prev| now.duration_since(prev) >= Duration::from_secs(1))
                && let Some(pb) = state
                    .room
                    .state
                    .as_ref()
                    .filter(|st| st.playback.is_playing && st.playback.current_track.is_some())
                    .map(|st| st.playback.clone())
            {
                state.room.last_drift_check_at = Some(now);
                apply_two_stage_room_drift_sync(state, &pb, now);
            }

            if tasks.is_empty() {
                Task::none()
            } else {
                Task::batch(tasks)
            }
        }

        // ====================================================================
        // Navigation & Layout
        // ====================================================================
        Message::Navigate(route) => navigate_to(state, route, true),
        Message::NavigateBack => {
            if let Some(prev) = state.nav_back.pop() {
                let current = state.route.clone();
                state.nav_forward.push(current);
                if state.nav_forward.len() > 32 {
                    state.nav_forward.remove(0);
                }
                navigate_to(state, prev, false)
            } else {
                Task::none()
            }
        }
        Message::NavigateForward => {
            if let Some(next) = state.nav_forward.pop() {
                let current = state.route.clone();
                state.nav_back.push(current);
                if state.nav_back.len() > 32 {
                    state.nav_back.remove(0);
                }
                navigate_to(state, next, false)
            } else {
                Task::none()
            }
        }
        Message::FocusSearch => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open {
                state.lyrics_open = false;
                state.anim.fullscreen.go_mut(false, now);
            }
            close_context_menu(state, now);
            if state.route != Route::Search {
                let prev = state.route.clone();
                state.nav_back.push(prev);
                if state.nav_back.len() > 32 {
                    state.nav_back.remove(0);
                }
                state.nav_forward.clear();
                state.route = Route::Search;
                sync_nav_indicator(state);
                state.anim.route_transition.trigger(now);
            }
            widget::operation::focus(search_input_id())
        }
        Message::ClearSearch => {
            state.search_query.clear();
            state.search_loading = false;
            state.search_results = None;
            state.search_debounce_seq = state.search_debounce_seq.wrapping_add(1);
            widget::operation::focus(search_input_id())
        }
        Message::SourceFilterSelected(filter) => {
            state.source_filter = filter;
            if let Some(idx) = crate::app::state::SourceFilter::ALL
                .iter()
                .position(|&f| f == filter)
            {
                state.anim.set_source_filter_index(idx);
            }
            state.wave_page = 0;
            state.quick_picks_page = 0;
            if state.route == Route::Home {
                return fetch_wave_tracks_for_mood(state, state.wave_mood);
            }
            if state.route == Route::Search
                && filter != crate::app::state::SourceFilter::Local
                && !state.search_query.trim().is_empty()
                && state.search_results.is_none()
                && !state.search_loading
            {
                return trigger_search(state);
            }
            Task::none()
        }
        Message::SourceSlideDrag(center_x) => {
            let (pill_x, pill_w, idx) = crate::ui::animated_controls::interpolate_variable_pill(
                &crate::ui::animated_controls::SOURCE_PILL_WIDTHS,
                crate::ui::animated_controls::SOURCE_PILL_SPACING,
                center_x,
            );
            state.anim.drag_source_pill(pill_x, pill_w);
            if let Some(&filter) = crate::app::state::SourceFilter::ALL.get(idx)
                && state.source_filter != filter
            {
                state.source_filter = filter;
                state.wave_page = 0;
                state.quick_picks_page = 0;
            }
            Task::none()
        }
        Message::SourceSlideRelease(filter) => {
            state.source_filter = filter;
            if let Some(idx) = crate::app::state::SourceFilter::ALL
                .iter()
                .position(|&f| f == filter)
            {
                state.anim.set_source_filter_index(idx);
            }
            state.wave_page = 0;
            state.quick_picks_page = 0;
            if state.route == Route::Home {
                return fetch_wave_tracks_for_mood(state, state.wave_mood);
            }
            if state.route == Route::Search
                && filter != crate::app::state::SourceFilter::Local
                && !state.search_query.trim().is_empty()
                && state.search_results.is_none()
                && !state.search_loading
            {
                return trigger_search(state);
            }
            Task::none()
        }
        Message::ToggleSidebar => {
            state.sidebar_collapsed = !state.sidebar_collapsed;
            let now = Instant::now();
            state.anim.now = now;
            state.anim.sidebar.go_mut(state.sidebar_collapsed, now);
            Task::none()
        }
        Message::ToggleSidebarPlaylists => {
            state.sidebar_playlists_expanded = !state.sidebar_playlists_expanded;
            let now = Instant::now();
            state.anim.now = now;
            state
                .anim
                .playlists_expanded
                .go_mut(state.sidebar_playlists_expanded, now);
            Task::none()
        }
        Message::ToggleQueueDrawer => {
            if state.lyrics_open {
                let next = if state.fs_side_panel == FullscreenSidePanel::Queue {
                    FullscreenSidePanel::None
                } else {
                    FullscreenSidePanel::Queue
                };
                return update_inner(state, Message::SetFullscreenPanel(next));
            }
            state.queue_open = !state.queue_open;
            if state.queue_open {
                navigate_to(state, Route::Queue, true)
            } else if matches!(state.route, Route::Queue) {
                navigate_to(state, Route::Home, true)
            } else {
                Task::none()
            }
        }
        Message::OpenFullscreenNowPlaying => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open {
                state.lyrics_open = false;
                state.anim.fullscreen.go_mut(false, now);
                return Task::none();
            }
            state.fs_side_panel = FullscreenSidePanel::None;
            state.anim.fullscreen_panel.go_mut(false, now);
            open_fullscreen_overlay(state)
        }
        Message::OpenFullscreenLyrics => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open && state.fs_side_panel == FullscreenSidePanel::Lyrics {
                state.fs_side_panel = FullscreenSidePanel::None;
                state.anim.fullscreen_panel.go_mut(false, now);
                return Task::none();
            }
            state.fs_side_panel = FullscreenSidePanel::Lyrics;
            state.anim.fullscreen_panel.go_mut(true, now);
            open_fullscreen_overlay(state)
        }
        Message::OpenFullscreenQueue => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open && state.fs_side_panel == FullscreenSidePanel::Queue {
                state.fs_side_panel = FullscreenSidePanel::None;
                state.anim.fullscreen_panel.go_mut(false, now);
                return Task::none();
            }
            state.fs_side_panel = FullscreenSidePanel::Queue;
            state.anim.fullscreen_panel.go_mut(true, now);
            open_fullscreen_overlay(state)
        }
        Message::SetFullscreenPanel(panel) => {
            let now = Instant::now();
            state.anim.now = now;
            state.fs_side_panel = panel;
            state
                .anim
                .fullscreen_panel
                .go_mut(panel != FullscreenSidePanel::None, now);
            if panel == FullscreenSidePanel::Lyrics {
                state.lyrics_needs_initial_scroll = true;
                let mut tasks = Vec::new();
                if let Some(track) = state.queue.current.clone() {
                    tasks.push(ensure_lyrics_task(state, &track, false));
                }
                if let Some(scroll_task) = sync_active_lyric_and_scroll(state, true) {
                    tasks.push(scroll_task);
                }
                return Task::batch(tasks);
            }
            if panel == FullscreenSidePanel::Queue {
                return prefetch_queue_covers(state, 0, 25);
            }
            Task::none()
        }
        Message::ToggleLyrics => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open {
                state.lyrics_open = false;
                state.anim.fullscreen.go_mut(false, now);
                return Task::none();
            }
            state.fs_side_panel = FullscreenSidePanel::Lyrics;
            state.anim.fullscreen_panel.go_mut(true, now);
            open_fullscreen_overlay(state)
        }
        Message::ToggleEqModal => {
            state.eq_open = !state.eq_open;
            let now = Instant::now();
            state.anim.now = now;
            state.anim.eq_modal.go_mut(state.eq_open, now);
            if state.eq_open {
                state.rooms_open = false;
                state.anim.rooms_modal.go_mut(false, now);
                close_context_menu(state, now);
            }
            Task::none()
        }
        Message::ToggleRoomsModal => {
            state.rooms_open = !state.rooms_open;
            let now = Instant::now();
            state.anim.now = now;
            state.anim.rooms_modal.go_mut(state.rooms_open, now);
            if state.rooms_open {
                state.eq_open = false;
                state.anim.eq_modal.go_mut(false, now);
                close_context_menu(state, now);
                state.room.copied_feedback = false;
                if state.room.state.is_none() {
                    rooms::prewarm_server(state.room.server_url_input.clone());
                }
            }
            Task::none()
        }
        Message::CloseOverlays => {
            let now = Instant::now();
            state.anim.now = now;
            if state.context_menu.is_some() {
                close_context_menu(state, now);
                return Task::none();
            }
            state.lyrics_open = false;
            state.eq_open = false;
            state.rooms_open = false;
            state.playlist_ui.modal_open = false;
            state.wave_config_open = false;
            state.lyrics_import_open = false;
            state.anim.fullscreen.go_mut(false, now);
            state.anim.eq_modal.go_mut(false, now);
            state.anim.rooms_modal.go_mut(false, now);
            state.anim.playlist_modal.go_mut(false, now);
            Task::none()
        }

        // ====================================================================
        // Home "Моя волна" & Quick Picks Controls
        // ====================================================================
        Message::PlayMyWave => {
            if state.playing_wave
                && state.player.playback_state.is_playing()
                && state.queue.current.is_some()
            {
                return update(state, Message::TogglePlayPause);
            }
            if state.playing_wave
                && state.queue.current.is_some()
                && state.player.playback_state == PlaybackState::Paused
            {
                return update(state, Message::TogglePlayPause);
            }
            let wave_tracks = collect_wave_tracks(state);
            if !wave_tracks.is_empty() {
                if let Some(first) = state.queue.play_list(wave_tracks, 0) {
                    return dispatch_wave_track(state, first);
                }
            } else {
                state.show_toast("Волна загружается...", false);
            }
            Task::none()
        }
        Message::PlayWaveTrack { start_index } => {
            let wave_tracks = collect_wave_tracks(state);
            if let Some(track) = state.queue.play_list(wave_tracks, start_index) {
                dispatch_wave_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::AddWaveToQueue => {
            let wave_tracks = collect_wave_tracks(state);
            if !wave_tracks.is_empty() {
                let count = wave_tracks.len();
                state.queue.extend_queue(wave_tracks);
                state.save_session_in_background();
                state.show_toast(format!("Добавлено в очередь: {count}"), false);
                return prefetch_and_prepare_upcoming(state);
            }
            Task::none()
        }
        Message::ToggleWaveConfig => {
            state.wave_config_open = !state.wave_config_open;
            Task::none()
        }
        Message::WaveMoodSelected(mood) => {
            state.wave_mood = mood;
            if let Some(idx) = crate::app::state::WaveMood::ALL
                .iter()
                .position(|&m| m == mood)
            {
                state.anim.set_wave_mood_index(idx);
            }
            state.wave_page = 0;
            state.show_toast(format!("Волна настроена: {}", mood.label()), false);
            fetch_wave_tracks_for_mood(state, mood)
        }
        Message::WavePageStep(delta) => {
            let total = collect_wave_tracks(state).len();
            let page_size = 6usize;
            let max_page = total.saturating_sub(1) / page_size;
            let next = (state.wave_page as i32 + delta).clamp(0, max_page as i32) as usize;
            state.wave_page = next;
            Task::none()
        }
        Message::QuickPicksPageStep(delta) => {
            let total = collect_quick_pick_count(state);
            let page_size = 6usize;
            let max_page = total.saturating_sub(1) / page_size;
            let next = (state.quick_picks_page as i32 + delta).clamp(0, max_page as i32) as usize;
            state.quick_picks_page = next;
            Task::none()
        }

        // ====================================================================
        // Track Context Menu Popover
        // ====================================================================
        Message::OpenTrackMenu(track) => {
            let now = Instant::now();
            state.anim.now = now;
            let menu = TrackContextMenu {
                track,
                playlists_expanded: false,
            };
            state.context_menu = Some(menu.clone());
            state.last_context_menu = Some(menu);
            state.anim.context_menu.go_mut(true, now);
            Task::none()
        }
        Message::CloseTrackMenu => {
            let now = Instant::now();
            state.anim.now = now;
            close_context_menu(state, now);
            Task::none()
        }
        Message::ToggleContextMenuPlaylists => {
            if let Some(menu) = &mut state.context_menu {
                menu.playlists_expanded = !menu.playlists_expanded;
                state.last_context_menu = Some(menu.clone());
            }
            Task::none()
        }

        // ====================================================================
        // Local Audio Files & Library Management (Phase 6)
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
                state.show_toast("Укажите путь к локальному аудиофайлу или папке.", true);
                return Task::none();
            }
            state.local_library.record_scanned_path(&raw);
            state.local_scanning = true;
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || local::scan_local_path(&raw))
                        .await
                        .unwrap_or_else(|e| Err(format!("Ошибка сканирования: {e}")))
                },
                Message::LocalFilesScanned,
            )
        }
        Message::LocalFilesScanned(res) => {
            state.local_scanning = false;
            match res {
                Ok(found) => {
                    let added = state.local_library.add_local_tracks(found);
                    state.local_library.save_in_background();
                    state.local_path_input.clear();
                    state.show_toast(
                        format!(
                            "Добавлено локальных треков: {added} (всего: {}).",
                            state.local_library.local_tracks.len()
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
        Message::PlayLocalTrack { start_index } => {
            let tracks = state.local_library.local_tracks.clone();
            if let Some(track) = state.queue.play_list(tracks, start_index) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::RemoveLocalTrack(track_id) => {
            if state.local_library.remove_local_track(&track_id) {
                state.local_library.save_in_background();
                state.show_toast("Локальный трек удалён из медиатеки.", false);
            }
            Task::none()
        }
        Message::PruneMissingLocalFiles => {
            let removed = state.local_library.prune_missing_local_files();
            if removed > 0 {
                state.local_library.save_in_background();
                state.show_toast(format!("Удалено недоступных файлов: {removed}."), false);
            } else {
                state.show_toast("Все локальные файлы доступны.", false);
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
            close_context_menu(state, now);
            let prev = state.route.clone();
            state.nav_back.push(prev);
            if state.nav_back.len() > 32 {
                state.nav_back.remove(0);
            }
            state.nav_forward.clear();
            state.visible_track_limit = 150;
            state.detail_loading = false;
            state.route = Route::Album {
                id: album.id.clone(),
                title: album.title.clone(),
            };
            state.detail_content = Some(DetailContent::Album(album));
            state.anim.route_transition.trigger(now);
            Task::none()
        }
        Message::PlaySearchSong { start_index } => {
            let Some(tracks) = state.search_results.as_ref().map(|r| r.songs.clone()) else {
                return Task::none();
            };
            if let Some(track) = state.queue.play_list(tracks, start_index) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::PlayLibrarySearchTrack { start_index } => {
            let matches = search_local_library(state);
            if let Some(track) = state.queue.play_list(matches.tracks, start_index) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::FileDropped(path) => handle_file_dropped(state, path),

        // ====================================================================
        // Unified Playlists (YouTube Music / SoundCloud / Spotify / Local)
        // ====================================================================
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
            close_context_menu(state, now);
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
            let now = Instant::now();
            close_context_menu(state, now);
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
                state.show_toast(format!("Добавлено «{title}» в плейлист"), false);
            } else {
                state.show_toast("Этот трек уже есть в плейлисте.", false);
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
                state.show_toast("Импорт плейлиста отменён.", false);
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
                state.show_toast(format!("Синхронизирован «{name}» ({count} треков)"), false);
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
            apply_window_chrome(state);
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
        Message::RefreshHome => Task::batch([
            fetch_home_task(state),
            fetch_wave_tracks_for_mood(state, state.wave_mood),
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
        Message::WaveTracksLoaded { seq, result } => {
            if seq != state.wave_request_seq {
                return Task::none();
            }
            state.wave_loading = false;
            match result {
                Ok(output) if !output.tracks.is_empty() => {
                    let now_secs = rooms::now_unix_ms() / 1000;
                    for upd in &output.graph_updates {
                        state.taste_profile.ingest_artist_relationships(
                            &upd.seed_artist,
                            &upd.related_artists,
                            &upd.inferred_genres,
                        );
                    }
                    state
                        .taste_profile
                        .record_exposures(&output.tracks, now_secs);
                    state.taste_profile.save_in_background();

                    let tracks = output.tracks;
                    let mut tasks = Vec::new();
                    if state.refill_seq.take() == Some(seq)
                        && state.playing_wave
                        && state.room.state.is_none()
                    {
                        let queued: std::collections::HashSet<_> = state
                            .queue
                            .up_next
                            .iter()
                            .chain(&state.queue.current)
                            .chain(state.queue.history.iter().rev().take(30))
                            .map(|t| t.id.clone())
                            .collect();
                        state.queue.extend_queue(
                            tracks
                                .iter()
                                .filter(|t| {
                                    matches_source_filter(t, state.source_filter)
                                        && !queued.contains(&t.id)
                                })
                                .cloned(),
                        );
                        state.save_session_in_background();
                        tasks.push(prefetch_and_prepare_upcoming(state));
                    }
                    let urls: Vec<String> = tracks
                        .iter()
                        .take(36)
                        .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                        .collect();
                    state.wave_tracks = tracks;
                    state.wave_page = 0;
                    tasks.push(prefetch_images_task(state, urls));
                    Task::batch(tasks)
                }
                Ok(_) => Task::none(),
                Err(err) => {
                    tracing::warn!(error = %err, "Wave track fetch warning");
                    Task::none()
                }
            }
        }
        Message::DislikeTrack(track) => {
            let now = Instant::now();
            close_context_menu(state, now);
            let now_secs = rooms::now_unix_ms() / 1000;
            let inferred = state.taste_profile.genres_for_track(&track);
            state.taste_profile.record_dislike(&track, now_secs);
            state.wave_session.record_dislike(&track, &inferred);
            state.taste_profile.save_in_background();

            // Remove rejected track from current wave list & unplayed queue immediately.
            state.wave_tracks.retain(|t| t.id != track.id);
            state.queue.up_next.retain(|t| t.id != track.id);
            if state.playing_wave && state.room.state.is_none() && state.queue.up_next.len() > 1 {
                rerank_remaining_wave_up_next(state);
            }
            state.show_toast("Учтём — будем реже предлагать похожее", false);

            let is_currently_playing = state
                .queue
                .current
                .as_ref()
                .is_some_and(|c| c.id == track.id);
            if is_currently_playing && state.room.state.is_none() {
                update_inner(state, Message::NextTrack)
            } else {
                prefetch_and_prepare_upcoming(state)
            }
        }
        Message::NextTrackAudioReady { track_id, path } => {
            maybe_send_prepare_next_for_ready_file(state, &track_id, path);
            Task::none()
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
            if let Some(idx) = SearchTab::ALL.iter().position(|&t| t == tab) {
                state.anim.search_tab_pill.set_target(idx as f32);
            }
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
                    if search_local_library(state).is_empty() {
                        state.show_toast(format!("Ошибка поиска: {err}"), true);
                    }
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

        // ====================================================================
        // Cover Art Cache & Blurred Backdrop
        // ====================================================================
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

        // ====================================================================
        // Listening Rooms (Phase 4)
        // ====================================================================
        Message::RoomDisplayNameChanged(val) => {
            state.room.display_name_input = val;
            Task::none()
        }
        Message::RoomNameChanged(val) => {
            state.room.room_name_input = val;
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
        Message::RoomTabSelected(tab) => {
            state.room.active_tab = tab;
            let idx = match tab {
                crate::app::state::RoomTab::Queue => 0.0,
                crate::app::state::RoomTab::Chat => 1.0,
                crate::app::state::RoomTab::Participants => 2.0,
            };
            state.anim.room_tab_pill.set_target(idx);
            Task::none()
        }
        Message::ToggleRoomSettings => {
            state.room.settings_open = !state.room.settings_open;
            Task::none()
        }
        Message::ToggleRoomServerConfig => {
            state.room.server_expanded = !state.room.server_expanded;
            Task::none()
        }
        Message::RoomAddTrackToQueue(track) => {
            state.context_menu = None;
            if matches!(track.resolved_source(), TrackSource::LocalFile { .. })
                && state.room.state.is_some()
            {
                state.show_toast("Локальный файл недоступен другим участникам", true);
                return Task::none();
            }
            if state.room.state.is_some() {
                state.rooms_client.send(RoomCommand::QueueAdd {
                    track: RoomTrack::from_track(&track),
                });
            } else {
                state.queue.add_to_queue(track);
                state.show_toast("Трек добавлен в очередь", false);
            }
            Task::none()
        }
        Message::RoomPlayQueueItem(idx) => {
            if let Some(st) = &state.room.state
                && let Some(item) = st.queue.get(idx)
                && state.room.can_broadcast()
            {
                state.rooms_client.send(RoomCommand::QueuePlayNow {
                    item_id: item.item_id.clone(),
                    index: Some(idx),
                });
            }
            Task::none()
        }
        Message::RoomRemoveQueueIndex(idx) => {
            if let Some(st) = &state.room.state
                && let Some(item) = st.queue.get(idx)
            {
                state.rooms_client.send(RoomCommand::QueueRemove {
                    item_id: item.item_id.clone(),
                    index: Some(idx),
                });
            }
            Task::none()
        }
        Message::RoomMoveQueueItem { from, to } => {
            if let Some(st) = &state.room.state
                && let Some(item) = st.queue.get(from)
                && to < st.queue.len()
                && from != to
            {
                state.rooms_client.send(RoomCommand::QueueMove {
                    item_id: item.item_id.clone(),
                    from: Some(from),
                    to,
                });
            }
            Task::none()
        }
        Message::RoomClearQueue => {
            if state.room.state.is_some() && !state.room.connecting {
                state.rooms_client.send(RoomCommand::QueueClear);
            }
            Task::none()
        }
        Message::RoomTransferHost(target_member_id) => {
            if state.room.is_local_host() && !state.room.connecting {
                state
                    .rooms_client
                    .send(RoomCommand::TransferHost { target_member_id });
            }
            Task::none()
        }
        Message::RoomCreateClicked => {
            persist_room_inputs(state);
            state.rooms_client.disconnect(false);
            clear_room_session(state, None);
            state.room.connecting = true;
            state.room.error = None;
            let url = state.room.server_url_input.clone();
            Task::perform(rooms::create_room(url), Message::RoomCreated)
        }
        Message::RoomCreated(res) => match res {
            Ok(code) => {
                if !state.room.connecting {
                    return Task::none();
                }
                state.room.join_code_input = code.clone();
                let room_name = {
                    let trimmed = state.room.room_name_input.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                };
                state.rooms_client.connect_with_options(
                    state.room.server_url_input.clone(),
                    code,
                    state.room.display_name_input.clone(),
                    RoomConnectOptions {
                        room_name,
                        collaborative: Some(state.config.rooms.collaborative),
                        allow_guest_queue: Some(state.room.allow_guest_queue),
                        avatar_color: None,
                        client_id: None,
                    },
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
            state.rooms_client.disconnect(false);
            clear_room_session(state, None);
            state.room.connecting = true;
            state.room.error = None;
            state.rooms_client.connect_with_options(
                state.room.server_url_input.clone(),
                code,
                state.room.display_name_input.clone(),
                RoomConnectOptions::default(),
            );
            Task::none()
        }
        Message::RoomCancelConnect => {
            state.rooms_client.disconnect(false);
            clear_room_session(state, None);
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
            if let Some(st) = &mut state.room.state {
                st.settings.collaborative = enabled;
            }
            state.config.save_in_background();
            state.rooms_client.send(RoomCommand::UpdateSettings {
                collaborative: Some(enabled),
                allow_guest_queue: None,
                room_name: None,
            });
            Task::none()
        }
        Message::RoomToggleGuestQueue(enabled) => {
            state.room.allow_guest_queue = enabled;
            if let Some(st) = &mut state.room.state {
                st.settings.allow_guest_queue = enabled;
            }
            state.rooms_client.send(RoomCommand::UpdateSettings {
                collaborative: None,
                allow_guest_queue: Some(enabled),
                room_name: None,
            });
            Task::none()
        }
        Message::RoomChatInputChanged(val) => {
            state.room.chat_input = val;
            Task::none()
        }
        Message::RoomChatSubmit => {
            if state.room.connecting {
                return Task::none();
            }
            let text = state.room.chat_input.trim().to_owned();
            if !text.is_empty() {
                state.room.chat_input.clear();
                state.rooms_client.send(RoomCommand::ChatSend { text });
            }
            Task::none()
        }
        Message::RoomReaction(label) => {
            if !state.room.connecting && state.room.state.is_some() {
                state.rooms_client.send(RoomCommand::Reaction {
                    emoji: label.to_owned(),
                });
            }
            Task::none()
        }
        Message::RoomEvent(generation, event) => {
            if state.rooms_client.generation() == generation {
                handle_room_event(state, event)
            } else {
                Task::none()
            }
        }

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
            state.anim.set_eq_preset(preset);
            if let Some(bands) = preset.bands() {
                state.config.equalizer.bands = bands;
                if preset != EqPreset::Flat {
                    state.config.equalizer.enabled = true;
                }
            }
            if let Some(preamp) = preset.preamp_db() {
                state.config.equalizer.preamp_db = preamp;
            }
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::EqBandChanged { band, gain_db } => {
            if band < EQ_BAND_COUNT {
                let clamped = gain_db.clamp(EQ_MIN_DB, EQ_MAX_DB);
                state.config.equalizer.bands[band] = clamped;
                state.anim.display_eq_bands[band] = clamped;
                state.config.equalizer.preset = EqPreset::Custom;
                state.anim.set_eq_preset(EqPreset::Custom);
                if !state.config.equalizer.enabled {
                    state.config.equalizer.enabled = true;
                }
                push_eq_to_engine(state);
                state.config.save_in_background();
            }
            Task::none()
        }
        Message::EqPreampChanged(preamp_db) => {
            let clamped = preamp_db.clamp(EQ_PREAMP_MIN_DB, EQ_PREAMP_MAX_DB);
            state.config.equalizer.preamp_db = clamped;
            state.anim.display_preamp_db = clamped;
            if !state.config.equalizer.enabled && clamped.abs() > 0.05 {
                state.config.equalizer.enabled = true;
            }
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::ResetEq => {
            state.config.equalizer.preset = EqPreset::Flat;
            state.anim.set_eq_preset(EqPreset::Flat);
            state.config.equalizer.bands = [0.0; EQ_BAND_COUNT];
            state.config.equalizer.preamp_db = 0.0;
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectVisualizerMode(mode) => {
            state.visualizer.mode = mode;
            if let Some(idx) = VisualizerMode::ALL.iter().position(|&m| m == mode) {
                state.anim.vis_mode_pill.set_target(idx as f32);
            }
            match mode {
                VisualizerMode::Spectrum => {
                    state.anim.target_visualizer_mode = 0.0;
                    state.anim.target_visualizer_visibility = 1.0;
                }
                VisualizerMode::Waveform => {
                    state.anim.target_visualizer_mode = 1.0;
                    state.anim.target_visualizer_visibility = 1.0;
                }
                VisualizerMode::Off => {
                    state.anim.target_visualizer_visibility = 0.0;
                }
            }
            Task::none()
        }

        // ====================================================================
        // Synced Lyrics (Phase 1 & 2)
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
        Message::QueueScrolled { relative_y } => {
            let total = state.queue.up_next.len();
            if total == 0 {
                return Task::none();
            }
            let center = (relative_y.clamp(0.0, 1.0) * total as f32) as usize;
            let start = center.saturating_sub(15);
            prefetch_queue_covers(state, start, 45)
        }
        Message::LyricsScrolled {
            relative_y,
            scrollable_height,
        } => {
            // Short songs that fit inside the viewport cannot be manually scrolled; never disable auto-scroll.
            if scrollable_height <= 8.0 {
                return Task::none();
            }
            // Distinguish user manual scrolling from our own programmatic spring auto-scroll.
            let recently_scrolled = state
                .last_programmatic_scroll_at
                .is_some_and(|at| at.elapsed() < Duration::from_millis(220));
            let near_target = state
                .last_auto_scroll_y
                .is_some_and(|target| (relative_y - target).abs() < 0.085);
            let near_spring = (relative_y - state.anim.lyrics_scroll_spring.value).abs() < 0.085;
            if !(recently_scrolled && (near_target || near_spring)) {
                state.lyrics_auto_scroll = false;
                state.anim.lyrics_scroll_driving = false;
                state.anim.lyrics_scroll_spring.snap(relative_y);
            }
            Task::none()
        }
        Message::ResumeLyricsAutoScroll => {
            state.lyrics_auto_scroll = true;
            sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none)
        }
        Message::CopyCurrentLyrics => {
            if let Some(curr) = &state.queue.current
                && let Some(entry) = state.lyrics_cache.peek_entry(&curr.id)
            {
                let copied = match &entry.data {
                    LyricsData::Synced(lines) => Some(
                        lines
                            .iter()
                            .map(|l| l.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                    LyricsData::Plain(lines) => Some(lines.join("\n")),
                    LyricsData::Instrumental | LyricsData::NotFound => None,
                };
                if let Some(body) = copied
                    && !body.trim().is_empty()
                {
                    state.show_toast("Текст песни скопирован.", false);
                    return iced::clipboard::write(body);
                }
            }
            Task::none()
        }
        Message::LyricsOffsetAdjust(delta_ms) => {
            if let Some(track_id) = state.queue.current.as_ref().map(|t| t.id.clone())
                && let Some(current_offset) = state
                    .lyrics_cache
                    .peek_entry(&track_id)
                    .map(|e| e.user_offset_ms)
            {
                let next =
                    LyricsSyncEngine::clamp_offset_ms(current_offset.saturating_add(delta_ms));
                state.lyrics_cache.set_user_offset(&track_id, next);
                return sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none);
            }
            Task::none()
        }
        Message::LyricsOffsetReset => {
            if let Some(track_id) = state.queue.current.as_ref().map(|t| t.id.clone()) {
                state.lyrics_cache.set_user_offset(&track_id, 0);
                return sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none);
            }
            Task::none()
        }
        Message::ToggleLyricsWordHighlight => {
            state.lyrics_word_highlight_enabled = !state.lyrics_word_highlight_enabled;
            Task::none()
        }
        Message::ToggleLyricsImportPanel => {
            state.lyrics_import_open = !state.lyrics_import_open;
            Task::none()
        }
        Message::LyricsImportInputChanged(val) => {
            state.lyrics_import_input = val;
            Task::none()
        }
        Message::LyricsImportSubmit => {
            let Some(curr) = state.queue.current.clone() else {
                state.show_toast("Нет активного трека для загрузки текста.", true);
                return Task::none();
            };
            let raw = state.lyrics_import_input.trim().to_owned();
            if raw.is_empty() {
                state.show_toast("Укажите путь к .lrc файлу или вставьте текст LRC.", true);
                return Task::none();
            }

            // Accept either direct pasted LRC text (`[00:12.00]...`) or a local `.lrc` file path!
            if raw.contains('\n') || (raw.starts_with('[') && raw.contains(']')) {
                let parsed = lyrics::parse_lrc_document(&raw);
                if let Some(entry) = LyricsEntry::from_parsed_lrc(
                    parsed,
                    LyricsSource::UserFile("вставленный .lrc".to_owned()),
                ) {
                    let disk_dir = state.lyrics_cache.disk_dir();
                    let track_id = curr.id.clone();
                    let entry_for_disk = entry.clone();
                    if let Some(dir) = disk_dir {
                        tokio::spawn(async move {
                            let path = lyrics::disk_path_in_dir(&dir, &track_id);
                            if let Ok(json) = serde_json::to_vec(&entry_for_disk) {
                                let tmp = path.with_extension("json.tmp");
                                if tokio::fs::write(&tmp, &json).await.is_ok() {
                                    let _ = tokio::fs::rename(&tmp, &path).await;
                                }
                            }
                        });
                    }
                    state.lyrics_cache.insert_entry(curr.id.clone(), entry);
                    state.lyrics_error = None;
                    state.lyrics_import_input.clear();
                    state.lyrics_import_open = false;
                    state.lyrics_auto_scroll = true;
                    state.show_toast("Текст LRC загружен.", false);
                    return sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none);
                }
                state.show_toast("Не удалось распознать текст LRC.", true);
                return Task::none();
            }

            let disk_dir = state.lyrics_cache.disk_dir();
            let track_id = curr.id.clone();
            state.lyrics_loading_for = Some(track_id.clone());
            state.lyrics_import_open = false;
            state.lyrics_import_input.clear();
            Task::perform(
                async move {
                    let result = lyrics::load_local_lrc_file(
                        std::path::PathBuf::from(raw),
                        disk_dir,
                        track_id.clone(),
                    )
                    .await;
                    (track_id, result)
                },
                |(track_id, result)| Message::LyricsLoaded { track_id, result },
            )
        }
        Message::LyricsLoaded { track_id, result } => {
            if state.lyrics_loading_for.as_deref() == Some(track_id.as_str()) {
                state.lyrics_loading_for = None;
            }
            let is_current = state
                .queue
                .current
                .as_ref()
                .is_some_and(|t| t.id == track_id);
            match result {
                Ok(entry) => {
                    if is_current {
                        state.lyrics_error = None;
                    }
                    state.lyrics_cache.insert_entry(track_id, entry);
                    if is_current
                        && let Some(scroll_task) = sync_active_lyric_and_scroll(state, true)
                    {
                        return scroll_task;
                    }
                }
                Err(err) => {
                    tracing::warn!(track_id, error = %err, "Lyrics load failed");
                    if is_current {
                        state.lyrics_error = Some(err);
                    }
                }
            }
            Task::none()
        }

        // ====================================================================
        // Playback Controls
        // ====================================================================
        Message::SetPlaybackSpeed(speed) => {
            if state.room.state.is_some() {
                state.show_toast("В комнате все слушают на скорости 1×", false);
                return Task::none();
            }
            let clean = sanitize_playback_speed(speed);
            state.player.playback_speed = clean;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(clean));
            }
            state.save_session_in_background();
            sync_active_lyric_and_scroll(state, false).unwrap_or_else(Task::none)
        }
        Message::CyclePlaybackSpeed => {
            let current = state.player.playback_speed;
            let next = PLAYBACK_SPEED_PRESETS
                .iter()
                .copied()
                .find(|&p| p > current + 0.01)
                .unwrap_or(PLAYBACK_SPEED_PRESETS[0]);
            update(state, Message::SetPlaybackSpeed(next))
        }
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
            state.save_session_in_background();
            state.show_toast(format!("Добавлено в очередь: {count} треков."), false);
            let prep = prefetch_and_prepare_upcoming(state);
            if is_queue_visible(state) {
                Task::batch([prep, prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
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
                            let source = if is_remote_http {
                                AudioSource::HttpUrl(stream_url)
                            } else {
                                AudioSource::LocalFile(std::path::PathBuf::from(&stream_url))
                            };
                            let command = AudioCommand::Load {
                                generation,
                                track,
                                source,
                            };
                            if let Err(err) = engine.try_send(command) {
                                state.player.playback_state = PlaybackState::Stopped;
                                state.show_toast(format!("Audio engine error: {err}"), true);
                            } else {
                                // Eagerly warm the next 3 upcoming tracks + prepare next track
                                // for gapless handoff + preload covers/backdrop/lyrics in parallel!
                                return prefetch_and_prepare_upcoming(state);
                            }
                        } else {
                            state.player.playback_state = PlaybackState::Stopped;
                            state.show_toast("Audio engine is not initialized.", true);
                        }
                    }
                }
                Err(err) => {
                    // Superseded foreground resolutions cancel cleanly without flashing an error toast.
                    if err.contains("Track resolution cancelled") {
                        return Task::none();
                    }
                    state.player.playback_state = PlaybackState::Stopped;
                    sync_integrations(state);
                    let display_err = format_playback_error_ru(&err);
                    state.show_toast(display_err, true);
                }
            }
            Task::none()
        }
        Message::TogglePlayPause => {
            if state.room.state.is_some() && !state.room.can_broadcast() {
                return Task::none();
            }
            if state.queue.current.is_none() && advance_shared_queue(state) {
                return Task::none();
            }
            if let Some(curr) = state.queue.current.clone() {
                // If session was restored in Stopped state, pressing Play starts the restored track
                // and resumes cleanly at the saved playback position.
                if state.player.playback_state == PlaybackState::Stopped {
                    return dispatch_play_track_inner(state, curr, true, true);
                }
                let will_play = !state.player.playback_state.is_playing();
                if let Some(engine) = &state.audio_engine {
                    let _ = engine.try_send(AudioCommand::TogglePlayPause);
                }
                if !will_play {
                    state.save_session_in_background();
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
            if state.room.state.is_some()
                && (!state.room.can_broadcast() || advance_shared_queue(state))
            {
                return Task::none();
            }
            if let Some(next) = state.queue.next_track(true) {
                if state.playing_wave {
                    dispatch_wave_track(state, next)
                } else {
                    dispatch_play_track(state, next)
                }
            } else {
                stop_playback(state);
                Task::none()
            }
        }
        Message::PreviousTrack => match state.queue.previous_track(state.player.position) {
            PreviousAction::RestartCurrent => {
                if let Some(obs) = &mut state.wave_observation
                    && obs.heard_secs(Instant::now()) >= 15.0
                {
                    obs.mark_repeated();
                }
                state.lyrics_auto_scroll = true;
                seek_to_duration(state, Duration::ZERO)
            }
            PreviousAction::PlayTrack(prev) => dispatch_play_track(state, prev),
            PreviousAction::None => Task::none(),
        },
        Message::ToggleShuffle => {
            let enabled = state.queue.toggle_shuffle();
            state.config.playback.shuffle = enabled;
            state.config.save_in_background();
            let prep = prefetch_and_prepare_upcoming(state);
            if is_queue_visible(state) {
                Task::batch([prep, prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
        }
        Message::CycleRepeat => {
            let mode = state.queue.cycle_repeat();
            state.config.playback.repeat_mode = mode;
            state.config.save_in_background();
            prefetch_and_prepare_upcoming(state)
        }
        Message::ToggleLikeCurrent => {
            if let Some(curr) = state.queue.current.clone() {
                let now_liked = toggle_like_persistent(state, &curr);
                if let Some(active) = &mut state.queue.current
                    && active.id == curr.id
                {
                    active.like_status = if now_liked {
                        LikeStatus::Like
                    } else {
                        LikeStatus::Indifferent
                    };
                }
            }
            Task::none()
        }
        Message::ToggleLikeTrack(track_id) => {
            let now_liked = if let Some(found) = find_track_by_id(state, &track_id) {
                toggle_like_persistent(state, &found)
            } else if state.liked_track_ids.contains(&track_id) {
                state.liked_track_ids.remove(&track_id);
                state.local_library.unlike_by_id(&track_id);
                state.local_library.save_in_background();
                false
            } else {
                state.liked_track_ids.insert(track_id.clone());
                true
            };
            if let Some(curr) = &mut state.queue.current
                && curr.id == track_id
            {
                curr.like_status = if now_liked {
                    LikeStatus::Like
                } else {
                    LikeStatus::Indifferent
                };
            }
            Task::none()
        }
        Message::SeekPreview(fraction) => {
            state.player.seeking_fraction = Some(fraction.clamp(0.0, 1.0));
            // Preview synced lyric highlight smoothly while scrubbing the seek slider.
            sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none)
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
            // Clicking a lyric line while stopped starts the active track directly at that timestamp!
            if state.player.playback_state == PlaybackState::Stopped
                && let Some(curr) = state.queue.current.clone()
            {
                let clamped = match state.player.duration {
                    Some(total) => target.min(total),
                    None => target,
                };
                state.player.position = clamped;
                state.pending_restore_seek_ms = Some(clamped.as_millis() as u64);
                return dispatch_play_track_inner(state, curr, true, true);
            }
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
            let now = Instant::now();
            state.anim.now = now;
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
            let now = Instant::now();
            close_context_menu(state, now);
            let was_empty = state.queue.up_next.is_empty();
            state.queue.add_to_queue(track);
            state.save_session_in_background();
            state.show_toast("Трек добавлен в очередь", false);
            if was_empty {
                prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            }
        }
        Message::AddTracksToQueue(tracks) => {
            let count = tracks.len();
            state.queue.extend_queue(tracks);
            state.save_session_in_background();
            state.show_toast(format!("Добавлено в очередь: {count}"), false);
            let prep = prefetch_and_prepare_upcoming(state);
            if is_queue_visible(state) {
                Task::batch([prep, prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
        }
        Message::PlayNext(track) => {
            let now = Instant::now();
            close_context_menu(state, now);
            let title = track.title.clone();
            state.queue.play_next(track);
            state.save_session_in_background();
            state.show_toast(format!("Следующим: {title}"), false);
            let prep = prefetch_and_prepare_upcoming(state);
            if is_queue_visible(state) {
                Task::batch([prep, prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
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
            let prep = if from.min(to) < 2 {
                prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            };
            state.save_session_in_background();
            if is_queue_visible(state) {
                Task::batch([
                    prep,
                    prefetch_queue_covers(state, to.saturating_sub(10), 30),
                ])
            } else {
                prep
            }
        }
        Message::RemoveFromQueue(idx) => {
            state.queue.remove_at(idx);
            let prep = if idx < 2 {
                prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            };
            state.save_session_in_background();
            if is_queue_visible(state) {
                Task::batch([
                    prep,
                    prefetch_queue_covers(state, idx.saturating_sub(10), 30),
                ])
            } else {
                prep
            }
        }
        Message::ClearQueue => {
            state.playing_wave = false;
            state.refill_seq = None;
            state.queue.clear_up_next();
            clear_prepared_next_audio(state);
            state.stream_resolver.prefetch_queue(Vec::new());
            state.save_session_in_background();
            Task::none()
        }

        // ====================================================================
        // Auth & Library (Phase 5)
        // ====================================================================
        Message::AuthRestored(status) => {
            let has_cookies = status.has_library_cookies();
            state.auth_status = status;
            if has_cookies {
                return Task::batch([
                    fetch_library_tasks(state),
                    fetch_wave_tracks_for_mood(state, state.wave_mood),
                ]);
            }
            if state.wave_request_seq == 0 {
                return fetch_wave_tracks_for_mood(state, state.wave_mood);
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
                    Task::batch([
                        fetch_library_tasks(state),
                        fetch_wave_tracks_for_mood(state, state.wave_mood),
                    ])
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
                    Task::batch([
                        fetch_library_tasks(state),
                        fetch_wave_tracks_for_mood(state, state.wave_mood),
                    ])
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
            state.show_toast("Скопировано в буфер обмена.", false);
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
                    state.show_toast(
                        "Signed in with Google OAuth. Use 'Sign in with Google' to sync Liked Songs & Library.",
                        false,
                    );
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
            state.wave_tracks.clear();
            state.wave_page = 0;
            state.show_toast("Вы вышли из аккаунта.", false);
            fetch_wave_tracks_for_mood(state, state.wave_mood)
        }
        Message::RefreshLibrary => {
            if !state.auth_status.has_library_cookies() {
                state.show_toast(
                    "Нажмите «Войти через Google» в Настройках для синхронизации YouTube Music.",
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
                    let mut tasks = vec![prefetch_images_task(state, urls)];
                    if state.wave_tracks.is_empty() && !state.wave_loading {
                        tasks.push(fetch_wave_tracks_for_mood(state, state.wave_mood));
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
                state.saved_artists = artists;
                Task::none()
            }
            Err(err) => {
                tracing::debug!(error = %err, "Failed to load saved artists");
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
                async move {
                    resolver
                        .ensure_managed_tools(false)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::YtDlpProbeResult,
            )
        }
        Message::DownloadYtDlp => {
            state.yt_dlp_status = YtDlpStatus::Downloading;
            state.show_toast("Downloading yt-dlp and JS runtime...", false);
            let resolver = state.stream_resolver.clone();
            Task::perform(
                async move {
                    resolver
                        .ensure_managed_tools(true)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::YtDlpProbeResult,
            )
        }
        Message::YtDlpProbeResult(res) => {
            let was_downloading = matches!(state.yt_dlp_status, YtDlpStatus::Downloading);
            state.yt_dlp_status = match res {
                Ok(ver) => {
                    if was_downloading {
                        state.show_toast(format!("Stream resolver ready (yt-dlp {ver})."), false);
                    }
                    YtDlpStatus::Available(ver)
                }
                Err(err) => {
                    if was_downloading {
                        state.show_toast(format!("yt-dlp setup failed: {err}"), true);
                    }
                    YtDlpStatus::Missing(err)
                }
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
        Message::ToggleSincResampler(enabled) => {
            state.config.audio.sinc_resampler = enabled;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetAudioQuality(
                    state.config.audio.to_engine_settings(),
                ));
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleTruePeakLimiter(enabled) => {
            state.config.audio.true_peak_limiter = enabled;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetAudioQuality(
                    state.config.audio.to_engine_settings(),
                ));
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::TogglePreferNativeSampleRate(enabled) => {
            state.config.audio.prefer_native_sample_rate = enabled;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetAudioQuality(
                    state.config.audio.to_engine_settings(),
                ));
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::TogglePreferLocalLossless(enabled) => {
            state.config.audio.prefer_local_lossless = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleUseYtmPremiumCookies(enabled) => {
            state.config.audio.use_ytm_premium_cookies = enabled;
            state.stream_resolver.set_use_ytm_cookies(enabled);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectThemePreset(preset) => {
            state.config.appearance.theme = preset;
            state.sync_accent_from_current_track();
            apply_window_chrome(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectAccentPreset(accent) => {
            state.config.appearance.accent = accent;
            state.sync_accent_from_current_track();
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectSeekBarStyle(style) => {
            state.config.appearance.seek_bar_style = style;
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectHeroWaveStyle(style) => {
            state.config.appearance.wave_style = style;
            state.anim.wave_style_pill.set_target(style.index() as f32);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectCornerStyle(style) => {
            state.config.appearance.corner_style = style;
            state
                .anim
                .corner_style_pill
                .set_target(style.index() as f32);
            apply_window_chrome(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectPlayerDockStyle(style) => {
            state.config.appearance.player_dock_style = style;
            state.anim.dock_style_pill.set_target(style.index() as f32);
            state.config.save_in_background();
            Task::none()
        }
        Message::ResetAppearance => {
            state.config.appearance = crate::storage::config::AppearanceConfig::default();
            state
                .anim
                .wave_style_pill
                .set_target(state.config.appearance.wave_style.index() as f32);
            state
                .anim
                .corner_style_pill
                .set_target(state.config.appearance.corner_style.index() as f32);
            state
                .anim
                .dock_style_pill
                .set_target(state.config.appearance.player_dock_style.index() as f32);
            state.sync_accent_from_current_track();
            apply_window_chrome(state);
            state.config.save_in_background();
            state.show_toast("Внешний вид сброшен по умолчанию.", false);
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
            state.show_toast(format!("Кэш обложек очищен ({count} файлов)."), false);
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
            state.main_hwnd = hwnd;
            apply_window_chrome(state);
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
                hide_main_window(state, id)
            } else {
                graceful_shutdown(state)
            }
        }
        Message::QuitApp => graceful_shutdown(state),

        // Auto-updater (GitHub Releases)
        Message::CheckForUpdates { silent } => {
            if matches!(
                state.update_status,
                crate::updater::UpdateStatus::Checking | crate::updater::UpdateStatus::Downloading
            ) {
                return Task::none();
            }
            if !silent {
                state.update_status = crate::updater::UpdateStatus::Checking;
            }
            Task::perform(
                async {
                    crate::updater::check_for_update()
                        .await
                        .map_err(|e| e.to_string())
                },
                move |result| Message::UpdateCheckFinished { silent, result },
            )
        }
        Message::UpdateCheckFinished { silent, result } => match result {
            Ok(Some(release)) => {
                let version = release.version.clone();
                state.update_status = crate::updater::UpdateStatus::Available(release);
                state.show_toast_task(
                    format!(
                        "Доступно обновление Sona v{version} — откройте Настройки → О программе"
                    ),
                    false,
                )
            }
            Ok(None) => {
                state.update_status = crate::updater::UpdateStatus::UpToDate;
                if silent {
                    Task::none()
                } else {
                    state.show_toast_task("Установлена последняя версия Sona", false)
                }
            }
            Err(err) => {
                if silent {
                    tracing::debug!("Silent update check skipped: {err}");
                    Task::none()
                } else {
                    state.update_status = crate::updater::UpdateStatus::Error(err.clone());
                    state.show_toast_task(format!("Ошибка проверки обновлений: {err}"), true)
                }
            }
        },
        Message::StartAppUpdate => {
            let release = match &state.update_status {
                crate::updater::UpdateStatus::Available(info) => info.clone(),
                _ => return Task::none(),
            };
            state.update_status = crate::updater::UpdateStatus::Downloading;
            let toast_task =
                state.show_toast_task(format!("Скачивание Sona v{}…", release.version), false);
            let dl_task = Task::perform(
                async move {
                    crate::updater::download_self_update(&release)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::AppUpdateFinished,
            );
            Task::batch([toast_task, dl_task])
        }
        Message::AppUpdateFinished(result) => match result {
            Ok(staged_path) => {
                if let Err(err) = crate::updater::apply_self_update_and_restart(&staged_path) {
                    let msg = err.to_string();
                    state.update_status = crate::updater::UpdateStatus::Error(msg.clone());
                    state.show_toast_task(format!("Не удалось применить обновление: {msg}"), true)
                } else {
                    Task::none()
                }
            }
            Err(err) => {
                state.update_status = crate::updater::UpdateStatus::Error(err.clone());
                state.show_toast_task(format!("Ошибка скачивания обновления: {err}"), true)
            }
        },

        // Notifications
        Message::DismissToast => {
            let now = Instant::now();
            state.anim.now = now;
            state.toast = None;
            state.anim.toast.go_mut(false, now);
            Task::none()
        }
        Message::AutoDismissToast(seq) => {
            if state.toast_seq == seq && state.toast.is_some() {
                let now = Instant::now();
                state.anim.now = now;
                state.toast = None;
                state.anim.toast.go_mut(false, now);
            }
            Task::none()
        }
        Message::Noop => Task::none(),
    }
}

fn close_context_menu(state: &mut AppState, now: Instant) {
    if state.context_menu.is_some() {
        state.context_menu = None;
        state.anim.now = now;
        state.anim.context_menu.go_mut(false, now);
    }
}

fn primary_route_index(route: &Route) -> Option<usize> {
    match route {
        Route::Home => Some(0),
        Route::Search => Some(1),
        Route::LikedSongs => Some(2),
        Route::Library => Some(3),
        Route::Queue => Some(4),
        _ => None,
    }
}

fn sync_nav_indicator(state: &mut AppState) {
    if let Some(idx) = primary_route_index(&state.route) {
        state.anim.nav_indicator_spring.set_target(idx as f32);
    }
}

// ============================================================================
// Helpers
// ============================================================================

fn apply_window_chrome(state: &mut AppState) {
    if let Some(hwnd) = state.main_hwnd {
        state.native_dwm_rounded = crate::ui::window_frame::apply_native_window_corners(
            hwnd,
            state.window_maximized,
            state.config.appearance.corner_style,
            state.config.appearance.theme.dwm_border_rgb(),
        );
    }
}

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
    // When filtered to Local files, instant offline library search runs without hitting YouTube Music.
    if state.source_filter == crate::app::state::SourceFilter::Local {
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

fn dispatch_play_track(state: &mut AppState, track: Track) -> Task<Message> {
    dispatch_play_track_inner(state, track, true, false)
}

fn dispatch_wave_track(state: &mut AppState, track: Track) -> Task<Message> {
    let refill = state.refill_seq;
    let play = dispatch_play_track(state, track);
    state.playing_wave = true;
    state.refill_seq = refill;
    if state.queue.up_next.len() <= 4
        && !state.wave_loading
        && state.room.state.is_none()
        && matches!(
            state.source_filter,
            crate::app::state::SourceFilter::All | crate::app::state::SourceFilter::YouTubeMusic
        )
    {
        let fetch = fetch_wave_tracks_for_mood(state, state.wave_mood);
        state.refill_seq = Some(state.wave_request_seq);
        return Task::batch([play, fetch]);
    }
    play
}

fn finish_listen(state: &mut AppState, natural_end: bool) {
    if let Some(observation) = state.wave_observation.take()
        && let Some(listen) =
            observation.finish(Instant::now(), rooms::now_unix_ms() / 1000, natural_end)
    {
        let inferred = state.taste_profile.genres_for_track(&listen.track);
        let is_early_skip = listen.weight <= -3;
        state.wave_session.record_listen(&listen, &inferred);
        state.taste_profile.record_listen(listen.clone());
        state.taste_profile.save_in_background();

        if state.queue.listens.len() >= 200 {
            state.queue.listens.remove(0);
        }
        state.queue.listens.push(listen);

        // Live dynamic wave adaptation: if the user early-skipped a track during Personal Wave,
        // immediately re-rank remaining unplayed queue tracks to deprioritize that artist/genre!
        if is_early_skip
            && state.playing_wave
            && state.room.state.is_none()
            && state.queue.up_next.len() > 1
        {
            rerank_remaining_wave_up_next(state);
        }
    }
}

fn rerank_remaining_wave_up_next(state: &mut AppState) {
    let pool = build_wave_seed_pool(state);
    let current = state.queue.current.clone();
    let up_next = std::mem::take(&mut state.queue.up_next);
    state.queue.up_next = crate::ytm::wave::rerank_active_wave_queue(
        &pool,
        state.wave_mood.to_mix_mode(),
        current.as_ref(),
        up_next,
        rooms::now_unix_ms() / 1000,
    );
    clear_prepared_next_audio(state);
}

fn dispatch_play_track_inner(
    state: &mut AppState,
    track: Track,
    broadcast_to_room: bool,
    keep_restore_seek: bool,
) -> Task<Message> {
    if !keep_restore_seek {
        state.pending_restore_seek_ms = None;
    }
    let was_playing_wave = state.playing_wave;
    state.playing_wave = false;
    state.refill_seq = None;
    if broadcast_to_room && state.room.state.is_none() {
        // Restore playing_wave flag temporarily so `finish_listen` can re-rank remaining wave tracks on skip.
        state.playing_wave = was_playing_wave;
        finish_listen(state, false);
        state.playing_wave = false;
        let is_repeat_in_session = state
            .wave_session
            .recent_track_ids
            .iter()
            .any(|id| id == &track.id);
        let mut obs = crate::ytm::wave::Observation::new(track.clone());
        if is_repeat_in_session {
            obs.mark_repeated();
        }
        state.wave_observation = Some(obs);
        state.wave_session.record_play_started(&track);
    } else {
        state.wave_observation = None;
    }
    if broadcast_to_room && state.room.can_broadcast() {
        state.rooms_client.send(RoomCommand::TrackChanged {
            track: RoomTrack::from_track(&track),
            position_ms: Some(0),
            is_playing: Some(true),
        });
    }

    state.playback_generation = state.playback_generation.wrapping_add(1);
    let generation = state.playback_generation;

    // Resolve instant local/cached audio synchronously BEFORE tearing down playback so
    // cached/pre-decoded switches incur zero Loading flicker and zero async hop latency!
    let lossless_override = if state.config.audio.prefer_local_lossless {
        local::find_matching_local_lossless(&track, &state.local_library.local_tracks)
    } else {
        None
    };
    let source = track.resolved_source();
    let instant_local_path =
        lossless_override.or_else(|| state.stream_resolver.peek_cached_file(&source));
    let is_predecoded_hit = state
        .prepared_next_track_id
        .as_deref()
        .is_some_and(|id| id == track.id);

    // If audio must be fetched remotely, immediately silence the outgoing track so stale
    // progress/ended events cannot bleed into the incoming track while downloading.
    if instant_local_path.is_none()
        && let Some(engine) = &state.audio_engine
    {
        let _ = engine.try_send(AudioCommand::Stop);
    }

    state.prefetched_for_track_id = None;
    if is_predecoded_hit {
        state.prepared_next_track_id = None;
    }
    state.active_lyric_index = None;
    state.lyrics_sync = LyricsSyncSnapshot::default();
    state.lyrics_error = None;
    state.lyrics_import_open = false;
    state.lyrics_auto_scroll = true;
    state.lyrics_needs_initial_scroll = state.lyrics_open;
    state.last_auto_scroll_y = None;
    state.player.playback_state = if instant_local_path.is_some() {
        PlaybackState::Playing
    } else {
        PlaybackState::Loading
    };
    state.player.position = if keep_restore_seek {
        state
            .pending_restore_seek_ms
            .map(Duration::from_millis)
            .unwrap_or(Duration::ZERO)
    } else {
        Duration::ZERO
    };
    state.player.duration = track.duration_secs.map(Duration::from_secs);
    state.player.seeking_fraction = None;
    if !is_predecoded_hit {
        state.player.format_info = None;
    }
    state.config.playback.last_track_id = Some(track.id.clone());
    state.config.save_in_background();
    state.save_session_in_background();
    let now = Instant::now();
    close_context_menu(state, now);
    state.sync_accent_from_current_track();

    let cover_url_owned = track.best_thumbnail_url().map(str::to_owned);
    let cover_handle = cover_url_owned
        .as_deref()
        .and_then(|u| state.image_cache.peek(u));
    let blurred_handle = cover_url_owned
        .as_deref()
        .and_then(|u| state.image_cache.peek_blurred(u));
    state
        .anim
        .on_track_changed(cover_url_owned, cover_handle, blurred_handle, now);

    sync_integrations(state);
    report_listening_status(state);

    let mut tasks = Vec::with_capacity(6);
    if let Some(url) = track.best_thumbnail_url() {
        tasks.push(prefetch_images_task(state, vec![url.to_owned()]));
        tasks.push(ensure_blurred_backdrop_task(state, url.to_owned()));
    }
    if is_queue_visible(state) {
        tasks.push(prefetch_queue_covers(state, 0, 35));
    }
    tasks.push(ensure_lyrics_task(state, &track, false));

    // Zero-hop fast path: local Lossless file OR already-cached audio file on disk!
    // Skips async `StreamResolved` hop & switches instantaneously (<5ms if pre-decoded!).
    if let Some(ready_path) = instant_local_path {
        state.stream_resolver.cancel_foreground();
        if let Some(engine) = &state.audio_engine {
            let cmd = AudioCommand::Load {
                generation,
                track,
                source: AudioSource::LocalFile(ready_path),
            };
            if let Err(err) = engine.try_send(cmd) {
                state.player.playback_state = PlaybackState::Stopped;
                state.show_toast(format!("Audio engine error: {err}"), true);
            } else {
                tasks.push(prefetch_and_prepare_upcoming(state));
            }
        } else {
            state.player.playback_state = PlaybackState::Stopped;
            state.show_toast("Audio engine is not initialized.", true);
        }
        return Task::batch(tasks);
    }

    let resolver = state.stream_resolver.clone();
    let resolve_epoch = resolver.begin_foreground_resolve_for(&source);
    let track_id = track.id;
    let track_id_for_msg = track_id.clone();

    tasks.push(Task::perform(
        async move {
            resolver
                .resolve_source_for_playback(&source, resolve_epoch)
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
            // Ignore stale Stopped events emitted while a newer track is actively Loading.
            if pb == PlaybackState::Stopped
                && state.player.playback_state == PlaybackState::Loading
                && let Some(engine) = &state.audio_engine
                && engine.telemetry().generation() != state.playback_generation
            {
                return Task::none();
            }
            state.player.playback_state = pb;
            if let Some(obs) = &mut state.wave_observation {
                obs.playing(pb == PlaybackState::Playing, Instant::now());
            }
            report_listening_status(state);
            // Apply saved playback restoration position once the restored track starts playing.
            if pb == PlaybackState::Playing
                && let Some(restore_ms) = state.pending_restore_seek_ms.take()
                && restore_ms > 200
            {
                let target = Duration::from_millis(restore_ms);
                state.player.position = target;
                state.seek_seq = state.seek_seq.wrapping_add(1);
                let seq = state.seek_seq;
                if let Some(engine) = &state.audio_engine {
                    let _ = engine.try_send(AudioCommand::SeekTo {
                        position: target,
                        seq,
                    });
                }
            }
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
                    // Recompute fresh live room position so download time does not leave the guest
                    // behind the host by several seconds!
                    let (target_ms, should_play) = state
                        .room
                        .state
                        .as_ref()
                        .filter(|st| {
                            st.playback
                                .current_track
                                .as_ref()
                                .is_some_and(|rt| rt.video_id == pending.track_id)
                        })
                        .map(|st| {
                            (
                                rooms::expected_room_position_ms(
                                    &st.playback,
                                    rooms::now_unix_ms(),
                                    state.room.clock_offset_ms,
                                ),
                                st.playback.is_playing,
                            )
                        })
                        .unwrap_or((pending.position_ms, pending.is_playing));

                    if target_ms > state.config.rooms.drift_threshold_ms as i64 {
                        let target = Duration::from_millis(target_ms as u64);
                        state.player.position = target;
                        state.seek_seq = state.seek_seq.wrapping_add(1);
                        let seq = state.seek_seq;
                        if let Some(engine) = &state.audio_engine {
                            let _ = engine.try_send(AudioCommand::SeekTo {
                                position: target,
                                seq,
                            });
                        }
                    }
                    if !should_play && let Some(engine) = &state.audio_engine {
                        let _ = engine.try_send(AudioCommand::Pause);
                    }
                }
            }
            if matches!(pb, PlaybackState::Paused | PlaybackState::Stopped) {
                state.save_session_in_background();
            }
            sync_integrations(state);
            if let Some(scroll_task) = sync_active_lyric_and_scroll(state, false) {
                return scroll_task;
            }
            Task::none()
        }
        AudioEvent::Progress {
            generation,
            position,
            duration,
        } => {
            // Reject stale progress ticks from a superseded track generation or pre-seek pipeline.
            if generation != state.playback_generation {
                return Task::none();
            }
            let seek_settled = state
                .audio_engine
                .as_ref()
                .is_none_or(|e| e.telemetry().applied_seek_seq() == state.seek_seq);
            if state.player.seeking_fraction.is_none() && seek_settled {
                state.player.position = position;
            }
            if duration.is_some() {
                state.player.duration = duration;
            }
            maybe_prefetch_next_track(state);
            // Throttle WinRT SMTC COM position ticks to ~1 Hz during continuous playback.
            let now = Instant::now();
            if state
                .last_smtc_progress_at
                .is_none_or(|prev| now.duration_since(prev) >= Duration::from_secs(1))
            {
                state.last_smtc_progress_at = Some(now);
                state
                    .smtc
                    .update_playback(state.player.playback_state, state.player.position);
            }
            if let Some(scroll_task) = sync_active_lyric_and_scroll(state, false) {
                return scroll_task;
            }
            Task::none()
        }
        AudioEvent::FormatChanged(info) => {
            if info.is_none()
                && state.player.playback_state == PlaybackState::Loading
                && let Some(engine) = &state.audio_engine
                && engine.telemetry().generation() != state.playback_generation
            {
                return Task::none();
            }
            state.player.format_info = info;
            Task::none()
        }
        AudioEvent::GaplessTransition {
            from_track_id,
            to_track_id,
            duration,
            format_info,
        } => {
            // Confirm outgoing listen completed naturally and seamlessly advance queue state
            // without interrupting audio output!
            if state
                .queue
                .current
                .as_ref()
                .is_some_and(|t| t.id == from_track_id || from_track_id.is_empty())
            {
                finish_listen(state, true);
            }
            state.prepared_next_track_id = None;
            state.prefetched_for_track_id = None;

            let next_track = if state.queue.peek_next().is_some_and(|t| t.id == to_track_id) {
                state.queue.next_track(false)
            } else if let Some(idx) = state.queue.up_next.iter().position(|t| t.id == to_track_id) {
                state.queue.jump_to(idx)
            } else {
                state.queue.current.clone()
            };

            let Some(track) = next_track else {
                return Task::none();
            };

            let now = Instant::now();
            let mut obs = crate::ytm::wave::Observation::new(track.clone());
            obs.playing(true, now);
            state.wave_observation = Some(obs);
            state.wave_session.record_play_started(&track);

            state.player.playback_state = PlaybackState::Playing;
            state.player.position = Duration::ZERO;
            state.player.duration =
                duration.or_else(|| track.duration_secs.map(Duration::from_secs));
            state.player.format_info = format_info;
            state.active_lyric_index = None;
            state.lyrics_sync = LyricsSyncSnapshot::default();
            state.lyrics_error = None;
            state.lyrics_auto_scroll = true;
            state.lyrics_needs_initial_scroll = state.lyrics_open;
            state.last_auto_scroll_y = None;
            state.config.playback.last_track_id = Some(track.id.clone());
            state.config.save_in_background();
            state.save_session_in_background();
            state.sync_accent_from_current_track();

            let cover_url_owned = track.best_thumbnail_url().map(str::to_owned);
            let cover_handle = cover_url_owned
                .as_deref()
                .and_then(|u| state.image_cache.peek(u));
            let blurred_handle = cover_url_owned
                .as_deref()
                .and_then(|u| state.image_cache.peek_blurred(u));
            state
                .anim
                .on_track_changed(cover_url_owned, cover_handle, blurred_handle, now);
            sync_integrations(state);

            let mut tasks = Vec::new();
            if let Some(url) = track.best_thumbnail_url() {
                tasks.push(prefetch_images_task(state, vec![url.to_owned()]));
                tasks.push(ensure_blurred_backdrop_task(state, url.to_owned()));
            }
            tasks.push(ensure_lyrics_task(state, &track, false));
            if let Some(scroll_task) = sync_active_lyric_and_scroll(state, true) {
                tasks.push(scroll_task);
            }
            tasks.push(prefetch_and_prepare_upcoming(state));

            // Endless Personal Wave refill check after gapless advance!
            if state.playing_wave
                && state.queue.up_next.len() <= 4
                && !state.wave_loading
                && state.room.state.is_none()
                && matches!(
                    state.source_filter,
                    crate::app::state::SourceFilter::All
                        | crate::app::state::SourceFilter::YouTubeMusic
                )
            {
                let fetch = fetch_wave_tracks_for_mood(state, state.wave_mood);
                state.refill_seq = Some(state.wave_request_seq);
                tasks.push(fetch);
            }

            Task::batch(tasks)
        }
        AudioEvent::VolumeChanged { volume, muted } => {
            state.player.volume = volume;
            state.player.muted = muted;
            Task::none()
        }
        AudioEvent::SpeedChanged(speed) => {
            state.player.playback_speed = sanitize_playback_speed(speed);
            sync_active_lyric_and_scroll(state, false).unwrap_or_else(Task::none)
        }
        AudioEvent::TrackEnded { track_id } => {
            if state.player.playback_state == PlaybackState::Loading {
                return Task::none();
            }
            if let Some(engine) = &state.audio_engine
                && engine.telemetry().generation() != state.playback_generation
            {
                return Task::none();
            }
            let is_current = state
                .queue
                .current
                .as_ref()
                .is_some_and(|t| t.id == track_id);
            if !is_current {
                return Task::none();
            }
            finish_listen(state, true);

            if state.room.state.is_some()
                && (!state.room.is_local_host() || advance_shared_queue(state))
            {
                return Task::none();
            }
            if let Some(next) = state.queue.next_track(false) {
                if state.playing_wave {
                    dispatch_wave_track(state, next)
                } else {
                    dispatch_play_track(state, next)
                }
            } else {
                if state.room.can_broadcast() {
                    state.rooms_client.send(RoomCommand::Pause {
                        position_ms: Some(state.player.position.as_millis() as i64),
                    });
                }
                state.player.playback_state = PlaybackState::Stopped;
                state.player.position = Duration::ZERO;
                state.active_lyric_index = None;
                state.lyrics_sync = LyricsSyncSnapshot::default();
                sync_integrations(state);
                Task::none()
            }
        }
        AudioEvent::Error(err) => {
            let is_transient_seek_err = err.starts_with("Seek failed:");
            if !is_transient_seek_err && let Some(curr) = &state.queue.current {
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
            if state.room.state.is_some() {
                return if state.player.playback_state.is_playing() {
                    Task::none()
                } else {
                    update(state, Message::TogglePlayPause)
                };
            }
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Resume);
            }
            Task::none()
        }
        SmtcAction::Pause => {
            if state.room.state.is_some() {
                return if state.player.playback_state.is_playing() {
                    update(state, Message::TogglePlayPause)
                } else {
                    Task::none()
                };
            }
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Pause);
            }
            Task::none()
        }
        SmtcAction::TogglePlayPause => update(state, Message::TogglePlayPause),
        SmtcAction::Next => update(state, Message::NextTrack),
        SmtcAction::Previous => update(state, Message::PreviousTrack),
        SmtcAction::Stop => {
            if state.room.state.is_some() {
                return handle_smtc_action(state, SmtcAction::Pause);
            }
            stop_playback(state);
            Task::none()
        }
        SmtcAction::SeekRelative(secs) => update(state, Message::SeekRelative(secs)),
        SmtcAction::SetPosition(pos) => seek_to_duration(state, pos),
    }
}

fn handle_tray_action(state: &mut AppState, action: TrayAction) -> Task<Message> {
    match action {
        TrayAction::ShowHide => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            if state.window_visible {
                hide_main_window(state, id)
            } else {
                show_main_window(state, id)
            }
        }
        TrayAction::Show => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            show_main_window(state, id)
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

/// Resolves the next upcoming track (shared room queue head when in a room, otherwise solo queue).
fn peek_upcoming_track(state: &AppState) -> Option<Track> {
    if let Some(st) = &state.room.state {
        return st.queue.first().map(RoomTrack::to_track);
    }
    state.queue.peek_next().cloned()
}

fn clear_prepared_next_audio(state: &mut AppState) {
    if state.prepared_next_track_id.take().is_some()
        && let Some(engine) = &state.audio_engine
    {
        let _ = engine.try_send(AudioCommand::ClearPreparedNext);
    }
}

fn maybe_send_prepare_next_for_ready_file(
    state: &mut AppState,
    track_id: &str,
    path: std::path::PathBuf,
) {
    let Some(next) = peek_upcoming_track(state) else {
        clear_prepared_next_audio(state);
        return;
    };
    if next.id != track_id {
        return;
    }
    if state.prepared_next_track_id.as_deref() == Some(track_id) {
        return;
    }
    // Solo playback enables sample-accurate autonomous gapless chaining (`auto_chain = true`).
    // Listening Rooms keep `prepared_next` hot (`auto_chain = false`) so authoritative server
    // `PLAYBACK_STATE` switches in <5ms without breaking room synchronization!
    let auto_chain = state.room.state.is_none();
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::PrepareNext {
            track: next,
            source: AudioSource::LocalFile(path),
            auto_chain,
        });
        state.prepared_next_track_id = Some(track_id.to_owned());
    }
}

/// Proactively warms the next 3 upcoming tracks in exact queue order AND prepares the very next
/// track's audio stream (`PrepareNext`), cover art, blurred backdrop, and lyrics in parallel!
fn prefetch_and_prepare_upcoming(state: &mut AppState) -> Task<Message> {
    let mut tasks = Vec::new();
    let upcoming: Vec<Track> = if let Some(st) = &state.room.state {
        st.queue.iter().take(3).map(RoomTrack::to_track).collect()
    } else {
        let curr_id = state.queue.current.as_ref().map(|t| t.id.as_str());
        let mut list: Vec<Track> = Vec::with_capacity(3);
        if let Some(first) = state.queue.peek_next() {
            list.push(first.clone());
        }
        for t in state.queue.up_next.iter().take(3) {
            if Some(t.id.as_str()) != curr_id && !list.iter().any(|x| x.id == t.id) {
                list.push(t.clone());
                if list.len() >= 3 {
                    break;
                }
            }
        }
        list
    };

    if upcoming.is_empty() {
        clear_prepared_next_audio(state);
        return Task::none();
    }

    let head = upcoming[0].clone();
    if state.prepared_next_track_id.as_deref() != Some(head.id.as_str()) {
        clear_prepared_next_audio(state);
    }

    // 1. Parallel cover art + blurred backdrop + lyrics preloading for next tracks!
    let cover_urls: Vec<String> = upcoming
        .iter()
        .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
        .collect();
    if !cover_urls.is_empty() {
        tasks.push(prefetch_images_task(state, cover_urls));
    }
    if let Some(head_cover) = head.best_thumbnail_url() {
        tasks.push(ensure_blurred_backdrop_task(state, head_cover.to_owned()));
    }
    // Preload next track's lyrics silently into LyricsCache without hijacking active UI spinner.
    if !state.lyrics_cache.contains(&head.id) {
        let disk_dir = state.lyrics_cache.disk_dir();
        let tid = head.id.clone();
        let artist = head.artist_display();
        let title = head.title.clone();
        let album = head.album.as_ref().map(|a| a.name.clone());
        let duration_secs = head.duration_secs;
        let local_audio_path = match head.resolved_source() {
            TrackSource::LocalFile { path } => Some(std::path::PathBuf::from(path)),
            _ => None,
        };
        tasks.push(Task::perform(
            async move {
                let result = lyrics::fetch_or_load_lyrics_entry(
                    disk_dir,
                    tid.clone(),
                    artist,
                    title,
                    album,
                    duration_secs,
                    local_audio_path,
                    false,
                )
                .await;
                (tid, result)
            },
            |(track_id, result)| Message::LyricsLoaded { track_id, result },
        ));
    }

    // 2. Check instant local Lossless / warm cache hit for `head` first; otherwise prefetch sequentially
    //    and prepare the audio decoder the millisecond `head` finishes caching on disk!
    let head_local = if state.config.audio.prefer_local_lossless {
        local::find_matching_local_lossless(&head, &state.local_library.local_tracks)
    } else {
        None
    }
    .or_else(|| {
        state
            .stream_resolver
            .peek_cached_file(&head.resolved_source())
    });

    let remote_sources: Vec<TrackSource> = upcoming.iter().map(Track::resolved_source).collect();

    if let Some(ready_path) = head_local {
        maybe_send_prepare_next_for_ready_file(state, &head.id, ready_path);
        if remote_sources.len() > 1 {
            state
                .stream_resolver
                .prefetch_queue(remote_sources[1..].to_vec());
        }
    } else {
        let rx = state
            .stream_resolver
            .prefetch_queue_and_notify_head(remote_sources);
        let head_id = head.id;
        tasks.push(Task::perform(
            async move { rx.await.ok().flatten().map(|path| (head_id, path)) },
            |ready| match ready {
                Some((track_id, path)) => Message::NextTrackAudioReady { track_id, path },
                None => Message::Noop,
            },
        ));
    }

    Task::batch(tasks)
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

    if let Some(next) = peek_upcoming_track(state)
        && next.id != curr.id
    {
        if let Some(ready_path) = state
            .stream_resolver
            .peek_cached_file(&next.resolved_source())
        {
            maybe_send_prepare_next_for_ready_file(state, &next.id, ready_path);
        } else {
            state
                .stream_resolver
                .prefetch_source(next.resolved_source());
        }
    }
}

fn stop_playback(state: &mut AppState) {
    finish_listen(state, false);
    state.playing_wave = false;
    state.refill_seq = None;
    state.playback_generation = state.playback_generation.wrapping_add(1);
    state.stream_resolver.cancel_foreground();
    clear_prepared_next_audio(state);
    state.prefetched_for_track_id = None;
    state.player.playback_state = PlaybackState::Stopped;
    state.player.position = Duration::ZERO;
    state.player.seeking_fraction = None;
    state.player.format_info = None;
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::Stop);
    }
    sync_integrations(state);
    report_listening_status(state);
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
            preamp_db: state.config.equalizer.preamp_db,
        });
    }
}

fn navigate_to(state: &mut AppState, route: Route, record_history: bool) -> Task<Message> {
    let now = Instant::now();
    state.anim.now = now;
    if state.lyrics_open {
        state.lyrics_open = false;
        state.anim.fullscreen.go_mut(false, now);
    }
    close_context_menu(state, now);
    state.visible_track_limit = 150;
    if matches!(route, Route::Queue) {
        state.queue_open = true;
    }
    let prev = state.route.clone();
    if record_history && prev != route {
        state.nav_back.push(prev.clone());
        if state.nav_back.len() > 32 {
            state.nav_back.remove(0);
        }
        state.nav_forward.clear();
    }
    if prev != route {
        state.anim.route_transition.trigger(now);
    }
    state.route = route.clone();
    sync_nav_indicator(state);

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
        Route::LikedSongs => {
            let urls: Vec<String> = merged_liked_tracks(state)
                .into_iter()
                .take(60)
                .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                .collect();
            prefetch_images_task(state, urls)
        }
        Route::Queue => prefetch_queue_covers(state, 0, 50),
        Route::History => {
            let urls: Vec<String> = state
                .queue
                .history
                .iter()
                .rev()
                .take(60)
                .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                .collect();
            prefetch_images_task(state, urls)
        }
        Route::SyncedPlaylist { id } => {
            let urls = synced_playlist_image_urls(state, &id);
            prefetch_images_task(state, urls)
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

fn open_fullscreen_overlay(state: &mut AppState) -> Task<Message> {
    let now = Instant::now();
    state.anim.now = now;
    state.lyrics_open = true;
    state.anim.fullscreen.go_mut(true, now);
    state.eq_open = false;
    state.anim.eq_modal.go_mut(false, now);
    state.rooms_open = false;
    state.anim.rooms_modal.go_mut(false, now);
    close_context_menu(state, now);
    state.lyrics_auto_scroll = true;
    state.lyrics_needs_initial_scroll = state.fs_side_panel == FullscreenSidePanel::Lyrics;
    let mut tasks = Vec::new();
    if let Some(track) = state.queue.current.clone() {
        if let Some(url) = track.best_thumbnail_url() {
            tasks.push(ensure_blurred_backdrop_task(state, url.to_owned()));
            // Sync backdrop crossfade handle if already cached in RAM.
            let cover_h = state.image_cache.peek(url);
            let blur_h = state.image_cache.peek_blurred(url);
            if state.anim.backdrop_crossfade.current_url.as_deref() != Some(url) {
                state
                    .anim
                    .backdrop_crossfade
                    .set_target(Some(url.to_owned()), blur_h, now);
            }
            if state.anim.artwork_crossfade.current_url.as_deref() != Some(url) {
                state
                    .anim
                    .artwork_crossfade
                    .set_target(Some(url.to_owned()), cover_h, now);
            }
        }
        tasks.push(ensure_lyrics_task(state, &track, false));
    }
    if let Some(scroll_task) = sync_active_lyric_and_scroll(state, true) {
        tasks.push(scroll_task);
    }
    if state.fs_side_panel == FullscreenSidePanel::Queue {
        tasks.push(prefetch_queue_covers(state, 0, 25));
    }
    Task::batch(tasks)
}

/// Collects tracks for "Моя волна" (filtered by active topbar source pill).
///
/// Uses personalized `state.wave_tracks` exclusively when available; avoids polluting the wave
/// with unpersonalized regional charts from `state.home_sections`.
pub fn collect_wave_tracks(state: &AppState) -> Vec<Track> {
    use crate::app::state::SourceFilter;
    use crate::ytm::models::TrackSource;

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for t in &state.wave_tracks {
        if matches_source_filter(t, state.source_filter) && seen.insert(t.id.clone()) {
            out.push(t.clone());
        }
    }
    if !out.is_empty() {
        return out;
    }

    // While a personalized wave fetch is in flight for YTM/All, show loading state instead of
    // flashing unpersonalized regional charts.
    if state.wave_loading
        && matches!(
            state.source_filter,
            SourceFilter::All | SourceFilter::YouTubeMusic
        )
    {
        return out;
    }

    // Fallback for SoundCloud / Local filters, offline mode, or cold start: personal taste first.
    {
        let mut push = |t: &Track| {
            if matches_source_filter(t, state.source_filter) && seen.insert(t.id.clone()) {
                out.push(t.clone());
            }
        };

        for t in &state.local_library.liked_tracks {
            push(t);
        }
        if let Some(ref liked) = state.liked_songs {
            for t in &liked.tracks {
                push(t);
            }
        }
        for pl in &state.playlists.playlists {
            for t in &pl.tracks {
                push(t);
            }
        }
        if matches!(state.source_filter, SourceFilter::Local | SourceFilter::All) {
            for t in &state.local_library.local_tracks {
                if matches!(t.resolved_source(), TrackSource::LocalFile { .. }) {
                    push(t);
                }
            }
        }
        for t in state.queue.history.iter().rev() {
            push(t);
        }
    }

    // Last-resort cold-start fallback when the user has no personal tracks yet.
    if out.is_empty() {
        for sec in &state.home_sections {
            for item in &sec.items {
                if let HomeItem::Track(t) = item
                    && matches_source_filter(t, state.source_filter)
                    && seen.insert(t.id.clone())
                {
                    out.push(t.clone());
                }
            }
        }
    }

    out
}

fn matches_source_filter(track: &Track, filter: crate::app::state::SourceFilter) -> bool {
    use crate::app::state::SourceFilter;
    use crate::ytm::models::TrackSource;

    match filter {
        SourceFilter::All => true,
        SourceFilter::YouTubeMusic => {
            matches!(track.resolved_source(), TrackSource::YouTubeMusic { .. })
        }
        SourceFilter::SoundCloud => {
            matches!(track.resolved_source(), TrackSource::SoundCloud { .. })
        }
        SourceFilter::Local => matches!(track.resolved_source(), TrackSource::LocalFile { .. }),
    }
}

/// Returns `true` if local likes, playback history, or playlists already contain at least one
/// YouTube Music track that can seed a personalized wave immediately at startup.
pub fn has_personal_wave_seeds(state: &AppState) -> bool {
    state
        .taste_profile
        .listens
        .iter()
        .any(|l| l.weight > 0 && ytm_video_id(&l.track).is_some())
        || state
            .queue
            .listens
            .iter()
            .any(|l| l.weight > 0 && ytm_video_id(&l.track).is_some())
        || state
            .queue
            .current
            .as_ref()
            .and_then(ytm_video_id)
            .is_some()
        || state
            .local_library
            .liked_tracks
            .iter()
            .any(|t| ytm_video_id(t).is_some())
        || state
            .liked_songs
            .as_ref()
            .is_some_and(|pl| pl.tracks.iter().any(|t| ytm_video_id(t).is_some()))
        || state
            .queue
            .history
            .iter()
            .any(|t| ytm_video_id(t).is_some())
        || state
            .playlists
            .playlists
            .iter()
            .any(|pl| pl.tracks.iter().any(|t| ytm_video_id(t).is_some()))
}

fn build_wave_seed_pool(state: &AppState) -> WaveSeedPool {
    let mut recent = Vec::new();
    if let Some(ref curr) = state.queue.current
        && ytm_video_id(curr).is_some()
    {
        recent.push(curr.clone());
    }
    let listen_src = if !state.taste_profile.listens.is_empty() {
        &state.taste_profile.listens
    } else {
        &state.queue.listens
    };
    for t in listen_src
        .iter()
        .rev()
        .filter(|l| l.weight > 0)
        .map(|l| &l.track)
        .chain(
            state
                .queue
                .history
                .iter()
                .rev()
                .take(if listen_src.is_empty() { 30 } else { 0 }),
        )
        .take(40)
    {
        if ytm_video_id(t).is_some() {
            recent.push(t.clone());
        }
    }

    let mut liked = Vec::new();
    for t in state.local_library.liked_tracks.iter().take(80) {
        if ytm_video_id(t).is_some() {
            liked.push(t.clone());
        }
    }
    let has_ytm_liked = state.liked_songs.is_some();
    if let Some(ref ytm_liked) = state.liked_songs {
        for t in ytm_liked.tracks.iter().take(120) {
            if ytm_video_id(t).is_some() {
                liked.push(t.clone());
            }
        }
    }

    let mut playlist_tracks = Vec::new();
    'outer: for pl in &state.playlists.playlists {
        for t in &pl.tracks {
            if ytm_video_id(t).is_some() {
                playlist_tracks.push(t.clone());
                if playlist_tracks.len() >= 120 {
                    break 'outer;
                }
            }
        }
    }

    WaveSeedPool {
        profile: Some(state.taste_profile.clone()),
        session: Some(state.wave_session.clone()),
        listens: state.queue.listens.clone(),
        saved_album_ids: state.saved_albums.iter().map(|a| a.id.clone()).collect(),
        saved_artist_names: state.saved_artists.iter().map(|a| a.name.clone()).collect(),
        exposed: state.wave_tracks.iter().map(|t| t.id.clone()).collect(),
        queued_ids: state
            .queue
            .up_next
            .iter()
            .take(200)
            .chain(&state.queue.current)
            .map(|t| t.id.clone())
            .collect(),
        recent,
        liked,
        playlist_tracks,
        has_ytm_liked,
        authenticated: state.auth_status.has_library_cookies(),
    }
}

pub fn fetch_wave_tracks_for_mood(
    state: &mut AppState,
    mood: crate::app::state::WaveMood,
) -> Task<Message> {
    let filter = state.source_filter;
    let client = state.ytm_client.clone();
    let mode = mood.to_mix_mode();
    if matches!(
        filter,
        crate::app::state::SourceFilter::Local | crate::app::state::SourceFilter::SoundCloud
    ) || client.is_none()
    {
        let mut pool = build_wave_seed_pool(state);
        pool.liked = state
            .local_library
            .liked_tracks
            .iter()
            .take(200)
            .cloned()
            .collect();
        let candidates = state
            .local_library
            .local_tracks
            .iter()
            .chain(&pool.liked)
            .chain(state.playlists.playlists.iter().flat_map(|p| &p.tracks))
            .chain(state.queue.history.iter().rev())
            .filter(|t| matches_source_filter(t, filter))
            .take(2500)
            .cloned()
            .collect();
        state.wave_request_seq = state.wave_request_seq.wrapping_add(1);
        let seq = state.wave_request_seq;
        state.wave_loading = true;
        return Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::ytm::client::WaveGenerationOutput {
                    tracks: crate::ytm::wave::rank_library(&pool, candidates, mode),
                    graph_updates: Vec::new(),
                })
                .await
                .map_err(|e| e.to_string())
            },
            move |result| Message::WaveTracksLoaded { seq, result },
        );
    }
    let Some(client) = client else {
        state.wave_loading = false;
        return Task::none();
    };
    state.wave_request_seq = state.wave_request_seq.wrapping_add(1);
    let seq = state.wave_request_seq;
    state.wave_loading = true;
    let pool = build_wave_seed_pool(state);

    Task::perform(
        async move {
            let result = client
                .generate_wave_enriched(pool, mode, 36)
                .await
                .map_err(|e| e.to_string());
            (seq, result)
        },
        |(seq, result)| Message::WaveTracksLoaded { seq, result },
    )
}

fn collect_quick_pick_count(state: &AppState) -> usize {
    let mut count = 0usize;
    for sec in &state.home_sections {
        for item in &sec.items {
            match item {
                HomeItem::Album(_) | HomeItem::Playlist(_) => count += 1,
                HomeItem::Track(_) => {}
            }
        }
    }
    if count == 0 {
        count = collect_wave_tracks(state).len();
    }
    count
}

fn seek_to_duration(state: &mut AppState, target: Duration) -> Task<Message> {
    if state.room.state.is_some() && !state.room.can_broadcast() {
        return Task::none();
    }
    let clamped = match state.player.duration {
        Some(total) => target.min(total),
        None => target,
    };
    state.player.position = clamped;

    // When stopped (e.g. restored paused session), update pending seek cleanly without sending
    // a failing Seek command to an idle backend.
    if state.player.playback_state == PlaybackState::Stopped {
        if state.queue.current.is_some() {
            state.pending_restore_seek_ms = Some(clamped.as_millis() as u64);
            state.save_session_in_background();
        }
        if let Some(scroll_task) = sync_active_lyric_and_scroll(state, true) {
            return scroll_task;
        }
        return Task::none();
    }

    state.seek_seq = state.seek_seq.wrapping_add(1);
    let seq = state.seek_seq;
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SeekTo {
            position: clamped,
            seq,
        });
    }
    state.save_session_in_background();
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

fn advance_shared_queue(state: &AppState) -> bool {
    let Some(st) = &state.room.state else {
        return false;
    };
    let Some(queue_revision) = st.queue_revision else {
        return false;
    };
    if let Some(head) = st.queue.first()
        && state.room.can_broadcast()
    {
        state.rooms_client.send(RoomCommand::QueueAdvance {
            revision: st.playback.revision,
            queue_revision,
            expected_item_id: head.item_id.clone().or_else(|| Some(head.video_id.clone())),
        });
        return true;
    }
    false
}

fn report_listening_status(state: &mut AppState) {
    if state.room.connecting
        || !state
            .room
            .state
            .as_ref()
            .is_some_and(|st| st.queue_revision.is_some())
    {
        return;
    }
    let status = match state.player.playback_state {
        PlaybackState::Playing => MemberStatus::Playing,
        PlaybackState::Loading | PlaybackState::Buffering => MemberStatus::Buffering,
        PlaybackState::Paused => MemberStatus::Paused,
        PlaybackState::Stopped => MemberStatus::Idle,
    };
    let video_id = state
        .queue
        .current
        .as_ref()
        .filter(|_| status == MemberStatus::Playing)
        .map(|t| t.id.clone());
    let next_sig = (video_id.clone(), status);
    if state.room.last_reported_status.as_ref() == Some(&next_sig) {
        return;
    }
    state.room.last_reported_status = Some(next_sig);
    state.rooms_client.send(RoomCommand::ListeningStatus {
        video_id,
        status: Some(status),
    });
}

fn clear_room_session(state: &mut AppState, error: Option<String>) {
    let restore_speed = state.room.solo_speed.take().unwrap_or(1.0);
    if let Some(engine) = &state.audio_engine
        && (state.player.playback_speed - restore_speed).abs() > 0.005
    {
        let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(restore_speed));
    }
    state.room.connecting = false;
    state.room.error = error;
    state.room.member_id = None;
    state.room.state = None;
    state.room.chat_messages.clear();
    state.room.reactions.clear();
    state.room.clock_offset_ms = 0;
    state.room.rtt_ms = None;
    state.room.copied_feedback = false;
    state.room.pending_playback = None;
    state.room.drift_controller.reset();
    state.room.last_drift_check_at = None;
    state.room.last_reported_status = None;
    state.room_pill_status = None;
    clear_prepared_next_audio(state);
}

fn handle_room_event(state: &mut AppState, event: RoomEvent) -> Task<Message> {
    match event {
        RoomEvent::Connected {
            room_code,
            member_id,
            server_time_ms,
        } => {
            state.room.connecting = false;
            state.room.error = None;
            state.room.last_reported_status = None;
            if let Some(srv_ms) = server_time_ms
                && state.room.rtt_ms.is_none()
            {
                state.room.clock_offset_ms = srv_ms.saturating_sub(rooms::now_unix_ms());
            }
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
            state.room.rtt_ms = None;
            state.room.pending_playback = None;
            state.room.last_reported_status = None;
            state.room.drift_controller.reset();
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
            }
            state.show_toast(
                format!("Reconnecting to room (attempt {attempt}, {delay_secs}s)..."),
                false,
            );
            Task::none()
        }
        RoomEvent::StateSync(room_state) => apply_room_state_sync(state, room_state),
        RoomEvent::PlaybackSync(playback) => apply_room_playback_sync(state, &playback),
        RoomEvent::QueueUpdated(queue, revision) => {
            let mut changed_head = false;
            let covers = queue
                .iter()
                .take(16)
                .filter_map(|rt| rt.cover_url.clone())
                .collect();
            if let Some(st) = &mut state.room.state {
                changed_head = !st.queue.iter().take(3).eq(queue.iter().take(3));
                st.queue = queue;
                st.queue_revision = revision;
            }
            let prep = if changed_head {
                prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            };
            Task::batch([prep, prefetch_images_task(state, covers)])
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
        RoomEvent::Reaction(reaction) => {
            state.room.reactions.push((reaction, Instant::now()));
            if state.room.reactions.len() > 12 {
                let excess = state.room.reactions.len() - 12;
                state.room.reactions.drain(0..excess);
            }
            Task::none()
        }
        RoomEvent::ClockSync { offset_ms, rtt_ms } => {
            state.room.clock_offset_ms = offset_ms;
            state.room.rtt_ms = Some(rtt_ms);
            if !state.room.connecting
                && let Some(pb) = state.room.state.as_ref().map(|st| st.playback.clone())
            {
                return apply_room_playback_sync(state, &pb);
            }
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
    if state.room.rtt_ms.is_none() {
        state.room.clock_offset_ms = room_state
            .playback
            .server_timestamp_ms
            .saturating_sub(rooms::now_unix_ms());
    }
    if was_first_sync {
        state.wave_observation = None;
        state.playing_wave = false;
        state.refill_seq = None;
        clear_prepared_next_audio(state);
        if state.player.playback_speed != 1.0
            && let Some(engine) = &state.audio_engine
        {
            state.room.solo_speed = Some(state.player.playback_speed);
            let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
        }
    }
    if let Some(ref synced_name) = room_state.room_name
        && !synced_name.trim().is_empty()
    {
        state.room.room_name_input = synced_name.clone();
    }
    // Hydrate recent room chat history immediately upon join or reconnect!
    if !room_state.chat_history.is_empty() && state.room.chat_messages.is_empty() {
        state.room.chat_messages = room_state.chat_history.clone();
    }
    state.room_pill_status = Some(RoomPillSummary {
        code: room_state.room_code.clone(),
        member_count: room_state.members.len().max(1),
    });
    let playback = room_state.playback.clone();
    let mut covers: Vec<String> = room_state
        .queue
        .iter()
        .take(16)
        .filter_map(|rt| rt.cover_url.clone())
        .collect();
    if let Some(curr_cover) = playback
        .current_track
        .as_ref()
        .and_then(|t| t.cover_url.clone())
    {
        covers.push(curr_cover);
    }
    state.room.state = Some(room_state);

    let task = if was_first_sync && playback.current_track.is_none() && state.room.is_local_host() {
        if let Some(curr) = &state.queue.current
            && !matches!(curr.resolved_source(), TrackSource::LocalFile { .. })
        {
            let pos_ms = state.player.position.as_millis() as i64;
            state.rooms_client.send(RoomCommand::TrackChanged {
                track: RoomTrack::from_track(curr),
                position_ms: Some(pos_ms),
                is_playing: Some(state.player.playback_state.is_playing()),
            });
        }
        Task::none()
    } else {
        apply_room_playback_sync(state, &playback)
    };

    let prep_task = prefetch_and_prepare_upcoming(state);
    report_listening_status(state);
    Task::batch([task, prep_task, prefetch_images_task(state, covers)])
}

fn apply_two_stage_room_drift_sync(
    state: &mut AppState,
    playback: &RoomPlaybackState,
    now: Instant,
) {
    let Some(engine) = &state.audio_engine else {
        return;
    };
    let expected_ms = rooms::expected_room_position_ms(
        playback,
        rooms::now_unix_ms(),
        state.room.clock_offset_ms,
    );
    let local_ms = engine.telemetry().position().as_millis() as i64;
    let decision = state.room.drift_controller.evaluate_sync(
        local_ms,
        expected_ms,
        playback.is_playing,
        state.config.rooms.drift_threshold_ms,
        now,
    );
    match decision {
        DriftDecision::InSync => {
            if (state.player.playback_speed - 1.0).abs() > 0.005 {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
            }
        }
        DriftDecision::SpeedNudge(target_speed) => {
            if (state.player.playback_speed - target_speed).abs() > 0.005 {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(target_speed));
            }
        }
        DriftDecision::HardSeek { target_ms } => {
            if (state.player.playback_speed - 1.0).abs() > 0.005 {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
            }
            let target = Duration::from_millis(target_ms.max(0) as u64);
            state.player.position = target;
            state.seek_seq = state.seek_seq.wrapping_add(1);
            let seq = state.seek_seq;
            let _ = engine.try_send(AudioCommand::SeekTo {
                position: target,
                seq,
            });
        }
        DriftDecision::CooldownHold => {}
    }
}

fn apply_room_playback_sync(state: &mut AppState, playback: &RoomPlaybackState) -> Task<Message> {
    if let Some(st) = &mut state.room.state {
        if playback.revision < st.playback.revision {
            return Task::none();
        }
        if playback.revision > st.playback.revision {
            state.room.drift_controller.reset();
        }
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
        if let Some(engine) = &state.audio_engine
            && (state.player.playback_speed - 1.0).abs() > 0.005
        {
            let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
        }
        return dispatch_play_track_inner(state, track, false, false);
    }

    // While the matching track is still resolving/loading (no active session in AudioEngine yet),
    // defer seek/play updates into `pending_playback` instead of issuing `Seek` prematurely.
    if matches!(
        state.player.playback_state,
        PlaybackState::Loading | PlaybackState::Buffering
    ) {
        state.room.pending_playback = Some(PendingRoomPlayback {
            track_id: room_track.video_id.clone(),
            position_ms: expected_ms,
            is_playing: playback.is_playing,
        });
        return Task::none();
    }

    if state.player.playback_state == PlaybackState::Stopped {
        if playback.is_playing
            && let Some(curr) = state.queue.current.clone()
        {
            state.room.pending_playback = Some(PendingRoomPlayback {
                track_id: curr.id.clone(),
                position_ms: expected_ms,
                is_playing: true,
            });
            state.room.drift_controller.reset();
            return dispatch_play_track_inner(state, curr, false, false);
        }
        return Task::none();
    }

    if let Some(engine) = &state.audio_engine {
        if playback.is_playing && state.player.playback_state == PlaybackState::Paused {
            let _ = engine.try_send(AudioCommand::Resume);
        } else if !playback.is_playing && state.player.playback_state == PlaybackState::Playing {
            let _ = engine.try_send(AudioCommand::Pause);
        }
    }
    if state.player.seeking_fraction.is_none() {
        apply_two_stage_room_drift_sync(state, playback, Instant::now());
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
    let local_audio_path = match track.resolved_source() {
        TrackSource::LocalFile { path } => Some(std::path::PathBuf::from(path)),
        _ => None,
    };

    Task::perform(
        async move {
            let result = lyrics::fetch_or_load_lyrics_entry(
                disk_dir,
                track_id.clone(),
                artist,
                title,
                album,
                duration_secs,
                local_audio_path,
                force,
            )
            .await;
            (track_id, result)
        },
        |(track_id, result)| Message::LyricsLoaded { track_id, result },
    )
}

/// Evaluates real-time synced lyric line + word-level karaoke state strictly from actual audio
/// playback position, and drives smooth critically-damped scrolling when the active line changes.
fn sync_active_lyric_and_scroll(state: &mut AppState, force_scroll: bool) -> Option<Task<Message>> {
    let curr = state.queue.current.as_ref()?;
    let entry = state.lyrics_cache.peek_entry(&curr.id)?;
    let LyricsData::Synced(lines) = &entry.data else {
        state.active_lyric_index = None;
        state.lyrics_sync = LyricsSyncSnapshot::default();
        return None;
    };

    let snapshot = entry.evaluate(
        state.player.display_position(),
        state.player.playback_speed,
        state.player.duration,
    );
    let prev_idx = state.active_lyric_index;
    let new_idx = snapshot.active_line;
    let changed = new_idx != prev_idx;
    let now = Instant::now();
    state.active_lyric_index = new_idx;
    state.lyrics_sync = snapshot;

    if changed {
        state.anim.on_active_lyric_changed(prev_idx, now);
    }

    if !state.lyrics_open || !state.lyrics_auto_scroll || (!changed && !force_scroll) {
        return None;
    }

    let target_idx = new_idx.or(state.lyrics_sync.next_line)?;
    let target_y = crate::ui::lyrics_renderer::compute_centered_scroll_offset(lines, target_idx);

    if force_scroll {
        state.anim.set_lyrics_scroll_target(target_y, true);
        state.last_auto_scroll_y = Some(target_y);
        state.last_programmatic_scroll_at = Some(now);
        Some(widget::operation::snap_to(
            lyrics_scrollable_id(),
            scrollable::RelativeOffset {
                x: 0.0,
                y: target_y,
            },
        ))
    } else {
        // Drive smooth critically-damped spring scrolling across animation frames!
        state.anim.set_lyrics_scroll_target(target_y, false);
        None
    }
}

fn is_queue_visible(state: &AppState) -> bool {
    matches!(state.route, Route::Queue)
        || (state.lyrics_open && state.fs_side_panel == FullscreenSidePanel::Queue)
}

fn prefetch_queue_covers(state: &AppState, start_index: usize, count: usize) -> Task<Message> {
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

/// Merges locally liked tracks with YouTube Music liked songs (deduplicated by track ID)
/// so `Избранное` works seamlessly both online and offline without requiring Google login.
pub fn merged_liked_tracks(state: &AppState) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for t in &state.local_library.liked_tracks {
        if seen.insert(t.id.clone()) {
            out.push(t.clone());
        }
    }
    if let Some(pl) = &state.liked_songs {
        for t in &pl.tracks {
            if seen.insert(t.id.clone()) {
                out.push(t.clone());
            }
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
        |track| matches_source_filter(track, filter),
    )
}

fn toggle_like_persistent(state: &mut AppState, track: &Track) -> bool {
    let now_liked = state.local_library.toggle_like(track);
    if now_liked {
        state.liked_track_ids.insert(track.id.clone());
    } else {
        state.liked_track_ids.remove(&track.id);
    }
    state.local_library.save_in_background();
    let inferred = state.taste_profile.genres_for_track(track);
    state
        .taste_profile
        .record_like(track, now_liked, rooms::now_unix_ms() / 1000);
    state.wave_session.record_like(track, now_liked, &inferred);
    state.taste_profile.save_in_background();
    now_liked
}

fn find_track_by_id(state: &AppState, track_id: &str) -> Option<Track> {
    if let Some(curr) = &state.queue.current
        && curr.id == track_id
    {
        return Some(curr.clone());
    }
    if let Some(t) = state.queue.up_next.iter().find(|t| t.id == track_id) {
        return Some(t.clone());
    }
    if let Some(t) = state.queue.history.iter().rev().find(|t| t.id == track_id) {
        return Some(t.clone());
    }
    if let Some(t) = state
        .local_library
        .local_tracks
        .iter()
        .find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    if let Some(t) = state
        .local_library
        .liked_tracks
        .iter()
        .find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    if let Some(t) = state.wave_tracks.iter().find(|t| t.id == track_id) {
        return Some(t.clone());
    }
    for sec in &state.home_sections {
        for item in &sec.items {
            if let HomeItem::Track(t) = item
                && t.id == track_id
            {
                return Some(t.clone());
            }
        }
    }
    if let Some(res) = &state.search_results
        && let Some(t) = res.songs.iter().find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    if let Some(detail) = &state.detail_content {
        let slice = match detail {
            DetailContent::Playlist(p) => &p.tracks,
            DetailContent::Album(a) => &a.tracks,
            DetailContent::Artist(a) => &a.top_tracks,
        };
        if let Some(t) = slice.iter().find(|t| t.id == track_id) {
            return Some(t.clone());
        }
    }
    if let Some(pl) = &state.liked_songs
        && let Some(t) = pl.tracks.iter().find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    for pl in &state.playlists.playlists {
        if let Some(t) = pl.tracks.iter().find(|t| t.id == track_id) {
            return Some(t.clone());
        }
    }
    None
}

fn handle_file_dropped(state: &mut AppState, path: std::path::PathBuf) -> Task<Message> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    // Dropping an `.lrc` (or `.txt`) file loads synced lyrics directly for the active track!
    if matches!(ext.as_deref(), Some("lrc" | "txt")) {
        let Some(curr) = state.queue.current.clone() else {
            state.show_toast("Включите трек, чтобы загрузить для него .lrc текст.", true);
            return Task::none();
        };
        let disk_dir = state.lyrics_cache.disk_dir();
        let track_id = curr.id.clone();
        state.lyrics_loading_for = Some(track_id.clone());
        state.lyrics_auto_scroll = true;
        state.show_toast("Загрузка текста из файла...", false);
        return Task::perform(
            async move {
                let result = lyrics::load_local_lrc_file(path, disk_dir, track_id.clone()).await;
                (track_id, result)
            },
            |(track_id, result)| Message::LyricsLoaded { track_id, result },
        );
    }

    // Dropping an audio file or folder scans & adds it directly to the local library.
    if path.is_dir() || local::is_supported_audio_file(&path) {
        if state.local_scanning {
            return Task::none();
        }
        let raw = path.to_string_lossy().into_owned();
        state.local_library.record_scanned_path(&raw);
        state.local_scanning = true;
        state.show_toast("Сканирование локальных аудиофайлов...", false);
        return Task::perform(
            async move {
                tokio::task::spawn_blocking(move || local::scan_local_path(&raw))
                    .await
                    .unwrap_or_else(|e| Err(format!("Ошибка сканирования: {e}")))
            },
            Message::LocalFilesScanned,
        );
    }

    state.show_toast(
        "Поддерживаются аудиофайлы (MP3, FLAC, WAV, OGG, M4A, Opus), папки и файлы .lrc.",
        true,
    );
    Task::none()
}

fn format_playback_error_ru(err: &str) -> String {
    if err.contains("Local audio file is unavailable") {
        "Локальный аудиофайл недоступен или был перемещён.".to_owned()
    } else if err.contains("was not found") && err.contains("yt-dlp") {
        "yt-dlp не найден. Установите его в Настройках → Воспроизведение.".to_owned()
    } else if err.contains("timed out") {
        "Превышено время ожидания загрузки аудиопотока. Попробуйте ещё раз.".to_owned()
    } else {
        err.to_owned()
    }
}

/// Resolves the active route's full track slice on demand so `view()` never clones entire playlists.
fn active_collection_tracks(state: &AppState) -> Option<Vec<Track>> {
    match &state.route {
        Route::LikedSongs => {
            let tracks = merged_liked_tracks(state);
            (!tracks.is_empty()).then_some(tracks)
        }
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
    // Closing the app is not a skip; do not record a negative signal here.
    if let Some(obs) = state.wave_observation.take()
        && let Some(listen) = obs.finish(Instant::now(), rooms::now_unix_ms() / 1000, false)
        && listen.weight > 0
    {
        state.taste_profile.record_listen(listen.clone());
        if state.queue.listens.len() >= 200 {
            state.queue.listens.remove(0);
        }
        state.queue.listens.push(listen);
    }
    tracing::info!("Shutting down Sona cleanly");
    if let Some(paths) = crate::storage::config::SonaPaths::default_root() {
        if state.config.general.continue_where_left_off {
            let session = crate::storage::session::PlaybackSession::from_state(
                &state.queue,
                state.player.position,
                state.player.playback_speed,
            );
            let _ = session.save_to(&paths.queue_file());
        }
        let _ = state.local_library.save_to(&paths.library_file());
        let _ = state.taste_profile.save_to(&paths.taste_profile_file());
    }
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

#[cfg(windows)]
mod native_win {
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn ShowWindow(h: isize, cmd: i32) -> i32;
        pub fn SetForegroundWindow(h: isize) -> i32;
    }
}

fn hide_main_window(state: &mut AppState, id: window::Id) -> Task<Message> {
    state.window_visible = false;
    #[cfg(windows)]
    if let Some(h) = state.main_hwnd {
        unsafe { native_win::ShowWindow(h as isize, 0) }; // SW_HIDE
        return Task::none();
    }
    window::set_mode(id, window::Mode::Hidden)
}

fn show_main_window(state: &mut AppState, id: window::Id) -> Task<Message> {
    state.window_visible = true;
    #[cfg(windows)]
    if let Some(h) = state.main_hwnd {
        unsafe {
            native_win::ShowWindow(h as isize, 9); // SW_RESTORE
            native_win::SetForegroundWindow(h as isize);
        }
        return window::gain_focus(id);
    }
    Task::batch([
        window::set_mode(id, window::Mode::Windowed),
        window::gain_focus(id),
    ])
}
