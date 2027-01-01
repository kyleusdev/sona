use std::time::{Duration, Instant};

use iced::{Task, widget, window};
use raw_window_handle::RawWindowHandle;

use crate::app::i18n::t;
use crate::app::message::{Message, Route};
use crate::app::state::{AppState, FullscreenSidePanel, TrackContextMenu, search_input_id};
use crate::audio::commands::AudioCommand;
use crate::rooms;
use crate::ytm::{local, lyrics};

use super::{
    lyrics as lyrics_mod, playback, playlists, search_library, update, update_inner, wave,
};

/// Double-click threshold for toggling maximize on the custom frameless topbar.
const TOPBAR_DOUBLE_CLICK_MS: u64 = 350;

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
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
                return wave::fetch_wave_tracks_for_mood(state, state.wave_mood);
            }
            if state.route == Route::Search
                && filter != crate::app::state::SourceFilter::Local
                && !state.search_query.trim().is_empty()
                && state.search_results.is_none()
                && !state.search_loading
            {
                return search_library::trigger_search(state);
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
                return wave::fetch_wave_tracks_for_mood(state, state.wave_mood);
            }
            if state.route == Route::Search
                && filter != crate::app::state::SourceFilter::Local
                && !state.search_query.trim().is_empty()
                && state.search_results.is_none()
                && !state.search_loading
            {
                return search_library::trigger_search(state);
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
            state.anim.fs_split_spring.snap(0.0);
            open_fullscreen_overlay(state)
        }
        Message::OpenFullscreenLyrics => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open && state.fs_side_panel == FullscreenSidePanel::Lyrics {
                state.last_fs_side_panel = FullscreenSidePanel::Lyrics;
                state.fs_side_panel = FullscreenSidePanel::None;
                state.anim.fullscreen_panel.go_mut(false, now);
                state.anim.fs_split_spring.set_target(0.0);
                return Task::none();
            }
            state.fs_side_panel = FullscreenSidePanel::Lyrics;
            state.last_fs_side_panel = FullscreenSidePanel::Lyrics;
            state.anim.fullscreen_panel.go_mut(true, now);
            state.anim.fs_split_spring.set_target(1.0);
            state.anim.fs_panel_swap.trigger(now);
            open_fullscreen_overlay(state)
        }
        Message::OpenFullscreenQueue => {
            let now = Instant::now();
            state.anim.now = now;
            if state.lyrics_open && state.fs_side_panel == FullscreenSidePanel::Queue {
                state.last_fs_side_panel = FullscreenSidePanel::Queue;
                state.fs_side_panel = FullscreenSidePanel::None;
                state.anim.fullscreen_panel.go_mut(false, now);
                state.anim.fs_split_spring.set_target(0.0);
                return Task::none();
            }
            state.fs_side_panel = FullscreenSidePanel::Queue;
            state.last_fs_side_panel = FullscreenSidePanel::Queue;
            state.anim.fullscreen_panel.go_mut(true, now);
            state.anim.fs_split_spring.set_target(1.0);
            state.anim.fs_panel_swap.trigger(now);
            open_fullscreen_overlay(state)
        }
        Message::SetFullscreenPanel(panel) => {
            let now = Instant::now();
            state.anim.now = now;
            let prev = state.fs_side_panel;
            if panel != FullscreenSidePanel::None {
                state.last_fs_side_panel = panel;
                if prev != panel {
                    state.anim.fs_panel_swap.trigger(now);
                }
            } else if prev != FullscreenSidePanel::None {
                state.last_fs_side_panel = prev;
            }
            state.fs_side_panel = panel;
            state
                .anim
                .fullscreen_panel
                .go_mut(panel != FullscreenSidePanel::None, now);
            state
                .anim
                .fs_split_spring
                .set_target(if panel != FullscreenSidePanel::None {
                    1.0
                } else {
                    0.0
                });
            if panel == FullscreenSidePanel::Lyrics {
                state.lyrics_needs_initial_scroll = true;
                let mut tasks = Vec::new();
                if let Some(track) = state.queue.current.clone() {
                    tasks.push(lyrics_mod::ensure_lyrics_task(state, &track, false));
                }
                if let Some(scroll_task) = lyrics_mod::sync_active_lyric_and_scroll(state, true) {
                    tasks.push(scroll_task);
                }
                return Task::batch(tasks);
            }
            if panel == FullscreenSidePanel::Queue {
                return search_library::prefetch_queue_covers(state, 0, 25);
            }
            Task::none()
        }
        Message::FullscreenMouseMoved => {
            let now = Instant::now();
            if now.saturating_duration_since(state.fullscreen_last_mouse_at)
                >= Duration::from_millis(100)
            {
                state.fullscreen_last_mouse_at = now;
                state.anim.now = now;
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
            state.last_fs_side_panel = FullscreenSidePanel::Lyrics;
            state.anim.fullscreen_panel.go_mut(true, now);
            state.anim.fs_split_spring.set_target(1.0);
            state.anim.fs_panel_swap.trigger(now);
            open_fullscreen_overlay(state)
        }
        Message::ToggleEqModal => {
            state.eq_open = !state.eq_open;
            let now = Instant::now();
            state.anim.now = now;
            state.anim.eq_modal.go_mut(state.eq_open, now);
            if state.eq_open {
                state.rooms_open = false;
                state.connect_open = false;
                state.anim.rooms_modal.go_mut(false, now);
                state.anim.connect_modal.go_mut(false, now);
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
                state.connect_open = false;
                state.anim.eq_modal.go_mut(false, now);
                state.anim.connect_modal.go_mut(false, now);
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
            state.connect_open = false;
            state.anim.connect_modal.go_mut(false, now);
            state.playlist_ui.modal_open = false;
            state.wave_config_open = false;
            state.lyrics_import_open = false;
            state.anim.wave_config.go_mut(false, now);
            state.anim.fullscreen.go_mut(false, now);
            state.anim.eq_modal.go_mut(false, now);
            state.anim.rooms_modal.go_mut(false, now);
            state.anim.playlist_modal.go_mut(false, now);
            Task::none()
        }
        Message::OpenTrackMenu(track) => {
            let now = Instant::now();
            state.anim.now = now;
            let menu = TrackContextMenu {
                track,
                playlists_expanded: false,
            };
            state.context_menu = Some(menu.clone());
            state.last_context_menu = Some(menu);
            state.anim.context_menu_playlists.go_mut(false, now);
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
            let now = Instant::now();
            state.anim.now = now;
            if let Some(menu) = &mut state.context_menu {
                menu.playlists_expanded = !menu.playlists_expanded;
                state
                    .anim
                    .context_menu_playlists
                    .go_mut(menu.playlists_expanded, now);
                state.last_context_menu = Some(menu.clone());
            }
            Task::none()
        }
        Message::FileDropped(path) => handle_file_dropped(state, path),
        Message::CopyText(value) => {
            state.show_toast(
                t(
                    state.lang(),
                    "Скопировано в буфер обмена.",
                    "Copied to clipboard.",
                ),
                false,
            );
            iced::clipboard::write(value)
        }
        Message::OpenExternalUrl(url) => {
            open_url_in_browser(&url);
            Task::none()
        }
        Message::ToggleAdvancedCookies => {
            let now = Instant::now();
            state.anim.now = now;
            state.advanced_cookies_open = !state.advanced_cookies_open;
            state
                .anim
                .advanced_cookies
                .go_mut(state.advanced_cookies_open, now);
            Task::none()
        }

        // Frameless Window Controls & Lifecycle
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
        Message::WindowOpened(id) => {
            if state.mini_window_id == Some(id) {
                return Task::none();
            }
            if state.main_window_id.is_none() {
                state.main_window_id = Some(id);
            }
            if state.main_window_id != Some(id) {
                return Task::none();
            }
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
            if let Some(raw_hwnd) = hwnd {
                crate::ui::window_frame::apply_native_taskbar_icon(raw_hwnd);
            }
            state.smtc.attach_window(hwnd);
            playback::sync_integrations(state);
            Task::none()
        }
        Message::WindowResized(id, size) => {
            if state.main_window_id != Some(id) {
                return Task::none();
            }
            if !state.window_maximized && size.width >= 900.0 && size.height >= 600.0 {
                state.config.window.width = size.width;
                state.config.window.height = size.height;
                state.config.save_in_background();
            }
            window::is_maximized(id).map(Message::WindowMaximizedChanged)
        }
        Message::WindowCloseRequested(id) => {
            if state.mini_window_id == Some(id) {
                state.mini_window_id = None;
                return window::close(id);
            }
            if state.config.general.hide_to_tray_on_close && state.tray.is_enabled() {
                hide_main_window(state, id)
            } else {
                graceful_shutdown(state)
            }
        }
        Message::ToggleMiniPlayer => {
            if let Some(mini_id) = state.mini_window_id.take() {
                return window::close(mini_id);
            }
            let app = &state.config.appearance;
            let mini_w = app.mini_player_width.clamp(280.0, 520.0);
            let mini_h = if app.mini_player_compact {
                64.0
            } else {
                crate::ui::mini_player::MINI_PLAYER_HEIGHT
            };
            let (icon_rgba, icon_size) = crate::integrations::tray::generate_window_icon_rgba();
            let window_icon = window::icon::from_rgba(icon_rgba, icon_size, icon_size).ok();
            #[cfg(target_os = "windows")]
            let platform_specific = window::settings::PlatformSpecific {
                skip_taskbar: true,
                undecorated_shadow: true,
                corner_preference: if app.mini_player_rounded {
                    window::settings::platform::CornerPreference::Round
                } else {
                    window::settings::platform::CornerPreference::DoNotRound
                },
                ..Default::default()
            };
            #[cfg(not(target_os = "windows"))]
            let platform_specific = Default::default();

            let position = mini_player_screen_point(app.mini_player_anchor, mini_w, mini_h)
                .map(window::Position::Specific)
                .unwrap_or(window::Position::Default);

            let settings = window::Settings {
                size: iced::Size::new(mini_w, mini_h),
                min_size: Some(iced::Size::new(280.0, 60.0)),
                max_size: Some(iced::Size::new(560.0, 140.0)),
                position,
                resizable: false,
                decorations: false,
                transparent: true,
                level: window::Level::AlwaysOnTop,
                exit_on_close_request: false,
                icon: window_icon,
                platform_specific,
                ..Default::default()
            };
            let (mini_id, open_task) = window::open(settings);
            state.mini_window_id = Some(mini_id);
            open_task.map(|_| Message::Noop)
        }
        Message::CloseMiniPlayer => {
            if let Some(mini_id) = state.mini_window_id.take() {
                window::close(mini_id)
            } else {
                Task::none()
            }
        }
        Message::FocusMainWindow => {
            if let Some(main_id) = state.main_window_id {
                show_main_window(state, main_id)
            } else {
                Task::none()
            }
        }
        Message::MiniWindowDrag => {
            if let Some(mini_id) = state.mini_window_id {
                window::drag(mini_id)
            } else {
                Task::none()
            }
        }
        Message::QuitApp => graceful_shutdown(state),
        _ => Task::none(),
    }
}

pub(super) fn close_context_menu(state: &mut AppState, now: Instant) {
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

fn top_tabs_route_index(route: &Route) -> Option<usize> {
    match route {
        Route::Queue => Some(0),
        Route::Search => Some(1),
        Route::Library
        | Route::Playlist { .. }
        | Route::SyncedPlaylist { .. }
        | Route::Album { .. }
        | Route::Artist { .. } => Some(2),
        Route::LikedSongs => Some(3),
        Route::History => Some(4),
        Route::Settings => Some(5),
        Route::Home => None,
    }
}

fn icon_rail_route_index(route: &Route) -> Option<usize> {
    match route {
        Route::Home => Some(0),
        Route::Search => Some(1),
        Route::Library
        | Route::Playlist { .. }
        | Route::SyncedPlaylist { .. }
        | Route::Album { .. }
        | Route::Artist { .. } => Some(2),
        Route::LikedSongs => Some(3),
        Route::Queue => Some(4),
        Route::History => Some(5),
        Route::Settings => None,
    }
}

fn horiz_rail_route_index(route: &Route) -> Option<usize> {
    match route {
        Route::Home => Some(0),
        Route::Queue => Some(1),
        Route::Search => Some(2),
        Route::Library
        | Route::Playlist { .. }
        | Route::SyncedPlaylist { .. }
        | Route::Album { .. }
        | Route::Artist { .. } => Some(3),
        Route::LikedSongs => Some(4),
        Route::History => Some(5),
        // Index 6 is the Equalizer modal button; Settings sits at index 7.
        Route::Settings => Some(7),
    }
}

pub(super) fn sync_nav_indicator(state: &mut AppState) {
    state.anim.sync_nav_pills(
        primary_route_index(&state.route),
        top_tabs_route_index(&state.route),
        icon_rail_route_index(&state.route),
        horiz_rail_route_index(&state.route),
        state.config.appearance.reduce_animations,
    );
}

pub(super) fn apply_window_chrome(state: &mut AppState) {
    if let Some(hwnd) = state.main_hwnd {
        let tk = state.tokens;
        let bg = tk.background;
        let br = tk.border;
        let a = br.a.clamp(0.0, 1.0);
        let blend =
            |b: f32, c: f32| ((b * (1.0 - a) + c * a).clamp(0.0, 1.0) * 255.0).round() as u8;
        let border_rgb = [blend(bg.r, br.r), blend(bg.g, br.g), blend(bg.b, br.b)];
        state.native_dwm_rounded = crate::ui::window_frame::apply_native_window_corners(
            hwnd,
            state.window_maximized,
            state.config.appearance.corner_style,
            border_rgb,
            !tk.is_light,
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

pub(super) fn navigate_to(
    state: &mut AppState,
    route: Route,
    record_history: bool,
) -> Task<Message> {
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
        state.playlist_search_query.clear();
        state.anim.hovered_seek_preview = None;
        state.anim.route_transition.trigger(now);
    }
    state.route = route.clone();
    sync_nav_indicator(state);

    match route {
        Route::Home if state.home_sections.is_empty() && !state.home_loading => {
            search_library::fetch_home_task(state)
        }
        Route::Search => widget::operation::focus(search_input_id()),
        Route::Playlist { id, title }
            if prev
                != (Route::Playlist {
                    id: id.clone(),
                    title: title.clone(),
                }) =>
        {
            search_library::fetch_playlist_task(state, id, title)
        }
        Route::Album { id, title } => search_library::fetch_album_task(state, id, title),
        Route::Artist { id, name } => search_library::fetch_artist_task(state, id, name),
        Route::LikedSongs
            if state.liked_songs.is_none()
                && !state.liked_loading
                && state.auth_status.has_library_cookies() =>
        {
            search_library::fetch_liked_songs_task(state)
        }
        Route::LikedSongs => {
            let liked_tracks = search_library::merged_liked_tracks(state);
            if !state.player.playback_state.is_playing()
                && state.player.playback_state != crate::audio::commands::PlaybackState::Loading
                && state.room.state.is_none()
                && let Some(first) = liked_tracks.first()
            {
                state
                    .stream_resolver
                    .prewarm_idle_track(first.resolved_source());
            }
            let urls: Vec<String> = liked_tracks
                .into_iter()
                .take(60)
                .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                .collect();
            search_library::prefetch_images_task(state, urls)
        }
        Route::Queue => search_library::prefetch_queue_covers(state, 0, 50),
        Route::History => {
            let urls: Vec<String> = state
                .queue
                .history
                .iter()
                .rev()
                .take(60)
                .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                .collect();
            search_library::prefetch_images_task(state, urls)
        }
        Route::SyncedPlaylist { id } => {
            let urls = playlists::synced_playlist_image_urls(state, &id);
            search_library::prefetch_images_task(state, urls)
        }
        Route::Library
            if state.user_playlists.is_empty()
                && state.saved_albums.is_empty()
                && !state.library_loading
                && state.auth_status.has_library_cookies() =>
        {
            search_library::fetch_library_tasks(state)
        }
        Route::Settings => super::settings::refresh_audio_cache_stats_task(),
        _ => Task::none(),
    }
}

fn open_fullscreen_overlay(state: &mut AppState) -> Task<Message> {
    let now = Instant::now();
    state.anim.now = now;
    state.fullscreen_last_mouse_at = now;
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
            tasks.push(lyrics_mod::ensure_blurred_backdrop_task(
                state,
                url.to_owned(),
            ));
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
        tasks.push(lyrics_mod::ensure_lyrics_task(state, &track, false));
    }
    if let Some(scroll_task) = lyrics_mod::sync_active_lyric_and_scroll(state, true) {
        tasks.push(scroll_task);
    }
    if state.fs_side_panel == FullscreenSidePanel::Queue {
        tasks.push(search_library::prefetch_queue_covers(state, 0, 25));
    }
    Task::batch(tasks)
}

fn handle_file_dropped(state: &mut AppState, path: std::path::PathBuf) -> Task<Message> {
    let lang = state.lang();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    // Dropping an `.lrc` (or `.txt`) file loads synced lyrics directly for the active track!
    if matches!(ext.as_deref(), Some("lrc" | "txt")) {
        let Some(curr) = state.queue.current.clone() else {
            state.show_toast(
                t(
                    lang,
                    "Включите трек, чтобы загрузить для него .lrc текст.",
                    "Play a track first to load an .lrc lyrics file for it.",
                ),
                true,
            );
            return Task::none();
        };
        let disk_dir = state.lyrics_cache.disk_dir();
        let track_id = curr.id.clone();
        state.lyrics_loading_for = Some(track_id.clone());
        state.lyrics_auto_scroll = true;
        state.show_toast(
            t(
                lang,
                "Загрузка текста из файла...",
                "Loading lyrics from file...",
            ),
            false,
        );
        return Task::perform(
            async move {
                let result = lyrics::load_local_lrc_file(path, disk_dir, track_id.clone()).await;
                (track_id, result)
            },
            |(track_id, result)| Message::LyricsLoaded { track_id, result },
        );
    }

    // Dropping a video file imports it directly into the Media Library and sets it as the live background!
    if crate::storage::video_player::is_video_extension(&path) {
        if state.media_loading {
            return Task::none();
        }
        let Some(paths) = crate::storage::config::SonaPaths::default_root() else {
            return Task::none();
        };
        let raw = path.to_string_lossy().into_owned();
        state.media_loading = true;
        state.background_generation = state.background_generation.wrapping_add(128);
        let gen_base = state.background_generation;
        let media_dir = paths.media_dir();
        state.show_toast(
            t(
                lang,
                "Загрузка видео на фон...",
                "Loading background video...",
            ),
            false,
        );
        return Task::perform(
            async move {
                let result =
                    crate::storage::media_library::ingest_media_source(raw, media_dir, gen_base)
                        .await;
                (
                    result,
                    Some(crate::storage::media_library::MediaSlot::Background),
                )
            },
            |(result, auto_slot)| Message::MediaIngested { result, auto_slot },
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
        state.show_toast(
            t(
                lang,
                "Сканирование локальных аудиофайлов...",
                "Scanning local audio files...",
            ),
            false,
        );
        return Task::perform(
            async move {
                tokio::task::spawn_blocking(move || local::scan_local_path(&raw))
                    .await
                    .unwrap_or_else(|e| Err(format!("Scan failed: {e}")))
            },
            Message::LocalFilesScanned,
        );
    }

    state.show_toast(
        t(
            lang,
            "Поддерживаются аудиофайлы (MP3, FLAC, WAV, OGG, M4A, Opus), видео на фон (MP4, WebM, MOV, MKV), папки и .lrc.",
            "Supported drops: audio files (MP3, FLAC, WAV, OGG, M4A, Opus), background videos (MP4, WebM, MOV, MKV), folders, and .lrc.",
        ),
        true,
    );
    Task::none()
}

/// Opens an HTTP/HTTPS URL in the user's default system browser without spawning a console window.
pub(super) fn open_url_in_browser(url: &str) {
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
pub(super) fn graceful_shutdown(state: &mut AppState) -> Task<Message> {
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
    state.connect_client.disconnect();
    state.video_backdrop.stop();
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
        pub fn GetSystemMetrics(index: i32) -> i32;
    }
}

/// Computes the top-left screen position for the AlwaysOnTop Mini-Player from a 3×3 anchor index
/// (`0` = top-left, `1` = top-center, `2` = top-right, ..., `8` = bottom-right).
pub(super) fn mini_player_screen_point(anchor: u8, w: f32, h: f32) -> Option<iced::Point> {
    #[cfg(windows)]
    {
        let sw = unsafe { native_win::GetSystemMetrics(0) } as f32; // SM_CXSCREEN
        let sh = unsafe { native_win::GetSystemMetrics(1) } as f32; // SM_CYSCREEN
        if sw < 320.0 || sh < 240.0 {
            return None;
        }
        const MARGIN: f32 = 24.0;
        const TASKBAR_RESERVE: f32 = 56.0;
        let col = anchor.min(8) % 3;
        let row = anchor.min(8) / 3;
        let x = match col {
            0 => MARGIN,
            1 => ((sw - w) * 0.5).max(MARGIN),
            _ => (sw - w - MARGIN).max(MARGIN),
        };
        let y = match row {
            0 => MARGIN,
            1 => ((sh - TASKBAR_RESERVE - h) * 0.5).max(MARGIN),
            _ => (sh - TASKBAR_RESERVE - h - MARGIN).max(MARGIN),
        };
        Some(iced::Point::new(x, y))
    }
    #[cfg(not(windows))]
    {
        let _ = (anchor, w, h);
        None
    }
}

pub(super) fn hide_main_window(state: &mut AppState, id: window::Id) -> Task<Message> {
    state.window_visible = false;
    state.sync_video_backdrop();
    #[cfg(windows)]
    if let Some(h) = state.main_hwnd {
        unsafe { native_win::ShowWindow(h as isize, 0) }; // SW_HIDE
        return Task::none();
    }
    window::set_mode(id, window::Mode::Hidden)
}

pub(super) fn show_main_window(state: &mut AppState, id: window::Id) -> Task<Message> {
    state.window_visible = true;
    state.sync_video_backdrop();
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
