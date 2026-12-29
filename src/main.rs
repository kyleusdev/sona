#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use iced::{
    Element, Length, Size,
    widget::{column, container, row, rule},
    window,
};
use tracing_subscriber::EnvFilter;

use sona::app::message::{Message, Route};
use sona::app::state::AppState;
use sona::app::{subscription, theme, update};
use sona::integrations::tray::generate_window_icon_rgba;
use sona::storage::config::AppConfig;
use sona::storage::migration;
use sona::ui;
use sona::ytm::client::{DEFAULT_PLAYLIST_TRACK_LIMIT, YtmClient};
use sona::ytm::models::SearchTab;
use sona::ytm::resolver::StreamResolver;

fn main() -> iced::Result {
    init_tracing();
    install_panic_hook();

    let mut args = std::env::args().skip(1);
    let first_arg = args.next();
    if matches!(
        first_arg.as_deref(),
        Some("google-login" | "--google-login")
    ) {
        if let Err(err) = sona::integrations::google_login::run_login_window() {
            eprintln!("Google sign-in failed: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if matches!(first_arg.as_deref(), Some("probe" | "--probe")) {
        let query = args.collect::<Vec<_>>().join(" ");
        let query = if query.trim().is_empty() {
            "Daft Punk Instant Crush".to_owned()
        } else {
            query
        };

        if let Err(err) = run_cli_probe(&query) {
            eprintln!("Probe failed: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // When relaunched by the self-updater (`--wait-pid <pid>`), wait deterministically for the
    // exiting previous process so our single-instance lock never races against the dying instance.
    let relaunch_wait_pid = if matches!(first_arg.as_deref(), Some("--wait-pid")) {
        args.next().and_then(|s| s.parse::<u32>().ok())
    } else {
        None
    };

    #[cfg(windows)]
    let _instance_guard = {
        if let Some(pid) = relaunch_wait_pid {
            single_instance::wait_for_pid_exit(pid, 6_000);
        }
        match single_instance::acquire_with_retry(relaunch_wait_pid.is_some()) {
            Some(g) => g,
            None => return Ok(()),
        }
    };

    tracing::info!("Launching Sona native client");

    sona::updater::cleanup_old_binary();
    let _ = AppConfig::ensure_storage_layout();
    let _ = migration::migrate_legacy_if_needed();

    let initial_cfg = AppConfig::load_or_default();
    let initial_weight = match initial_cfg.appearance.font_weight {
        500 => iced::font::Weight::Medium,
        600 => iced::font::Weight::Semibold,
        700 => iced::font::Weight::Bold,
        _ => iced::font::Weight::Normal,
    };
    let initial_font = iced::Font {
        family: theme::fonts_mgr::intern_family_name(&initial_cfg.appearance.font_family),
        weight: initial_weight,
        ..iced::Font::DEFAULT
    };
    let (icon_rgba, icon_size) = generate_window_icon_rgba();
    let window_icon = window::icon::from_rgba(icon_rgba, icon_size, icon_size).ok();
    let main_window_settings = window::Settings {
        size: Size::new(initial_cfg.window.width, initial_cfg.window.height),
        min_size: Some(Size::new(900.0, 600.0)),
        position: window::Position::Centered,
        resizable: true,
        decorations: false,
        exit_on_close_request: false,
        icon: window_icon,
        ..Default::default()
    };

    iced::daemon(
        move || AppState::boot_with_window(main_window_settings.clone()),
        update::update,
        view_window,
    )
    .title(AppState::title_for)
    .theme(AppState::theme_for)
    .scale_factor(AppState::scale_factor_for)
    .font(theme::fonts::INTER_REGULAR)
    .font(theme::fonts::INTER_MEDIUM)
    .font(theme::fonts::INTER_SEMIBOLD)
    .font(theme::fonts::INTER_BOLD)
    .font(theme::fonts_mgr::NUNITO_REGULAR)
    .font(theme::fonts_mgr::NUNITO_MEDIUM)
    .font(theme::fonts_mgr::NUNITO_SEMIBOLD)
    .font(theme::fonts_mgr::NUNITO_BOLD)
    .font(theme::fonts_mgr::PIXELIFY_REGULAR)
    .default_font(initial_font)
    .subscription(subscription::subscribe)
    .run()
}

/// CLI verification utility (`cargo run -- probe "<query>"`) to test InnerTube search,
/// playlist fetching, and `yt-dlp` stream URL resolution without opening a GUI window.
fn run_cli_probe(query: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    rt.block_on(async {
        let storage_dir =
            sona::storage::config::SonaPaths::default_root().map(|p| p.rustypipe_dir());
        let client = YtmClient::with_storage_dir(storage_dir)?;
        let resolver = StreamResolver::new(None);

        println!("=== Sona Probe ===");
        println!("Query: {query}");

        let song_results = client.search(query, SearchTab::Songs).await?;
        println!("\nTop Songs ({} found):", song_results.songs.len());
        for (i, track) in song_results.songs.iter().take(5).enumerate() {
            println!(
                "  {}. [{}] {} — {} ({})",
                i + 1,
                track.id,
                track.title,
                track.artist_display(),
                track.format_duration()
            );
        }

        let playlist_results = client.search(query, SearchTab::Playlists).await?;
        println!(
            "\nTop Playlists ({} found):",
            playlist_results.playlists.len()
        );
        for (i, pl) in playlist_results.playlists.iter().take(3).enumerate() {
            println!(
                "  {}. [{}] {} (by {})",
                i + 1,
                pl.id,
                pl.title,
                pl.author.as_deref().unwrap_or("Unknown")
            );
        }

        if let Some(first_pl) = playlist_results.playlists.first() {
            println!(
                "\nFetching tracks for playlist '{}' [{}]...",
                first_pl.title, first_pl.id
            );
            match client
                .get_playlist(&first_pl.id, DEFAULT_PLAYLIST_TRACK_LIMIT.min(25))
                .await
            {
                Ok(full_pl) => {
                    println!("  Loaded {} tracks (first 3):", full_pl.tracks.len());
                    for track in full_pl.tracks.iter().take(3) {
                        println!(
                            "    - [{}] {} — {}",
                            track.id,
                            track.title,
                            track.artist_display()
                        );
                    }
                }
                Err(err) => println!("  Playlist fetch warning: {err}"),
            }
        }

        if let Some(first_song) = song_results.songs.first() {
            println!(
                "\nResolving audio stream URL via yt-dlp for '{}' [{}]...",
                first_song.title, first_song.id
            );
            match resolver.check_available().await {
                Ok(ver) => println!("  yt-dlp version: {ver}"),
                Err(err) => println!("  yt-dlp probe: {err}"),
            }
            match resolver.resolve(&first_song.id).await {
                Ok(url) => {
                    let preview: String = url.chars().take(96).collect();
                    println!("  Resolved URL ({} chars): {preview}...", url.len());
                    let cached_hit = resolver.get_cached(&first_song.id).is_some();
                    println!("  TTL cache populated: {cached_hit}");
                }
                Err(err) => println!("  Stream resolve failed: {err}"),
            }
        }

        Ok(())
    })
}

fn view_window(state: &AppState, window_id: window::Id) -> Element<'_, Message> {
    theme::set_active_tokens(state.tokens);
    theme::set_active_font_family(theme::fonts_mgr::intern_family_name(
        &state.config.appearance.font_family,
    ));
    theme::set_active_font_weight(state.config.appearance.font_weight);
    theme::set_active_card_radius(state.config.appearance.corner_style.card_radius());
    if state.mini_window_id == Some(window_id) {
        return ui::mini_player::view(state);
    }
    view(state)
}

fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.tokens.accent;
    let main_content: Element<'_, Message> = match &state.route {
        Route::Home => ui::components::home_view(state),
        Route::Search => ui::search_view::view(state),
        Route::Library => ui::components::library_view(state),
        Route::History => ui::components::history_view(state),
        Route::LikedSongs | Route::Playlist { .. } | Route::Album { .. } | Route::Artist { .. } => {
            ui::playlist_view::view(state)
        }
        Route::SyncedPlaylist { id } => ui::playlist_view::synced_view(state, id),
        Route::Queue => ui::queue_view::view(state),
        Route::Settings => ui::settings_view::view(state),
    };

    let route_t = state.anim.route_transition.progress(state.anim.now);
    let scroll_soft = if state.config.appearance.reduce_animations {
        0.0
    } else {
        state.anim.scroll_motion_blur.clamp(0.0, 1.0)
    };
    let scroll_veil_slot: Element<'_, Message> = if scroll_soft > 0.015 {
        let bg = state.tokens.background;
        let edge_a = 0.52 * scroll_soft;
        let mid_a = 0.035 * scroll_soft;
        container(iced::widget::space::horizontal())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| {
                let grad = iced::gradient::Linear::new(iced::Radians(0.0))
                    .add_stop(0.0, theme::with_alpha(bg, edge_a))
                    .add_stop(0.11, theme::with_alpha(bg, mid_a))
                    .add_stop(0.89, theme::with_alpha(bg, mid_a))
                    .add_stop(1.0, theme::with_alpha(bg, edge_a));
                container::Style {
                    background: Some(iced::Background::Gradient(iced::Gradient::Linear(grad))),
                    ..Default::default()
                }
            })
            .into()
    } else {
        iced::widget::space::horizontal()
            .width(Length::Fixed(0.0))
            .height(Length::Fixed(0.0))
            .into()
    };

    let content_area = container(
        iced::widget::Stack::with_children(vec![
            ui::animated_controls::animated_fade_slide(route_t, 10.0, main_content),
            scroll_veil_slot,
        ])
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::base_container);

    let workspace: Element<'_, Message> = match state.config.appearance.nav_position {
        sona::storage::config::NavPosition::Left => {
            let right_pane = column![
                ui::topbar::view(state),
                rule::horizontal(1).style(theme::hairline_rule),
                content_area,
            ]
            .width(Length::Fill)
            .height(Length::Fill);

            row![
                ui::sidebar::view_vertical(state),
                rule::vertical(1).style(theme::hairline_rule),
                right_pane,
            ]
            .height(Length::Fill)
            .width(Length::Fill)
            .into()
        }
        sona::storage::config::NavPosition::Right => column![
            ui::topbar::view(state),
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                content_area,
                rule::vertical(1).style(theme::hairline_rule),
                ui::sidebar::view_vertical(state),
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        sona::storage::config::NavPosition::Top => column![
            ui::topbar::view(state),
            rule::horizontal(1).style(theme::hairline_rule),
            ui::sidebar::view_horizontal(state),
            rule::horizontal(1).style(theme::hairline_rule),
            content_area,
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        sona::storage::config::NavPosition::Bottom => column![
            ui::topbar::view(state),
            rule::horizontal(1).style(theme::hairline_rule),
            content_area,
            rule::horizontal(1).style(theme::hairline_rule),
            ui::sidebar::view_horizontal(state),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
    };

    let main_body: Element<'_, Message> = column![workspace, ui::player_bar::view(state)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into();

    let empty_slot = || -> Element<'_, Message> {
        iced::widget::space::horizontal()
            .width(Length::Fixed(0.0))
            .height(Length::Fixed(0.0))
            .into()
    };

    let show_fullscreen = state.lyrics_open || state.anim.fullscreen.is_animating(state.anim.now);

    // Keep a fixed 2-slot Stack `[workspace_slot, fullscreen_slot]` so opening, settling
    // (`fs_progress >= 0.995`), or closing fullscreen NEVER shifts widget indices or wipes
    // nested `scrollable` states (such as Fullscreen Lyrics auto-scroll).
    let body_stack: Element<'_, Message> = {
        let fs_progress = state
            .anim
            .fullscreen
            .interpolate(0.0_f32, 1.0_f32, state.anim.now);
        let behind_layer: Element<'_, Message> =
            if show_fullscreen && fs_progress >= 0.995 && state.lyrics_open {
                // Obscured workspace behind fully-opened fullscreen costs zero draw work.
                empty_slot()
            } else {
                main_body
            };
        let fs_layer: Element<'_, Message> = if show_fullscreen {
            ui::lyrics_view::view(state)
        } else {
            empty_slot()
        };
        iced::widget::Stack::with_children(vec![behind_layer, fs_layer])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let app_cfg = &state.config.appearance;
    let use_shader_backdrop = (app_cfg.glass_enabled
        || !matches!(
            app_cfg.background_mode,
            sona::storage::config::BackgroundMode::Solid
        ))
        && app_cfg.effect_quality != sona::storage::config::EffectQuality::Off;

    let particles_active = app_cfg.particle_mode != sona::storage::config::ParticleMode::Off
        && app_cfg.effect_quality != sona::storage::config::EffectQuality::Off
        && !app_cfg.reduce_animations;

    // Keep a fixed 3-slot Stack `[bg_layer, particles_layer, foreground_body]` so toggling
    // background modes, glass, or particles NEVER replaces the shell widget type or resets
    // scroll offsets in Settings or any other view.
    let bg_layer: Element<'_, Message> = if use_shader_backdrop {
        let scroll_blur_boost = if app_cfg.reduce_animations {
            0.0
        } else {
            state.anim.scroll_motion_blur * 7.5
        };
        let custom_bg_px = state.active_background_pixels();
        let live_cover_px = if app_cfg.glass_enabled && custom_bg_px.is_none() {
            state.current_cover_backdrop_pixels()
        } else {
            None
        };
        let backdrop_px = custom_bg_px.or(live_cover_px);
        let shader_mode = match app_cfg.background_mode {
            sona::storage::config::BackgroundMode::Image if backdrop_px.is_some() => {
                ui::shaders::glass::BackdropShaderMode::Image
            }
            _ if app_cfg.glass_enabled && backdrop_px.is_some() => {
                ui::shaders::glass::BackdropShaderMode::Image
            }
            _ => ui::shaders::glass::BackdropShaderMode::CoverColors,
        };
        let eff_blur = if app_cfg.glass_enabled {
            if matches!(
                app_cfg.background_mode,
                sona::storage::config::BackgroundMode::Image
            ) {
                app_cfg.background_blur.max(app_cfg.glass_blur) + scroll_blur_boost
            } else {
                app_cfg.glass_blur + scroll_blur_boost
            }
        } else {
            app_cfg.background_blur + scroll_blur_boost
        };
        let eff_dim = if app_cfg.glass_enabled
            && matches!(
                app_cfg.background_mode,
                sona::storage::config::BackgroundMode::Solid
            ) {
            // Keep frosted cover backdrop rich and clearly legible behind translucent panels.
            app_cfg.background_dim.clamp(0.28, 0.56)
        } else {
            app_cfg.background_dim
        };
        let drift_time = if state.player.playback_state.is_playing() && !app_cfg.reduce_animations {
            state.anim.time
        } else {
            0.0
        };
        ui::shaders::glass::backdrop(
            shader_mode,
            backdrop_px,
            eff_blur,
            eff_dim,
            state.tokens.background,
            accent,
            drift_time,
            state.tokens.is_light,
            app_cfg.glass_enabled,
        )
    } else {
        container(iced::widget::space::horizontal())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::ambient_shell_container(accent))
            .into()
    };

    let particles_layer: Element<'_, Message> = if particles_active {
        let p_time = if state.player.playback_state.is_playing() {
            state.anim.time
        } else {
            0.0
        };
        let custom_sprite = state
            .active_media_frame(sona::storage::media_library::MediaSlot::Particles)
            .map(|f| f.pixels.clone());
        let tint = theme::with_alpha(
            if theme::is_monochrome_color(accent) {
                state.tokens.text
            } else {
                theme::mix(state.tokens.text, accent, 0.40)
            },
            0.55,
        );
        ui::shaders::particles::overlay(
            app_cfg.particle_mode,
            app_cfg.particle_density,
            app_cfg.particle_parallax,
            app_cfg.effect_quality,
            p_time,
            tint,
            custom_sprite,
        )
    } else {
        empty_slot()
    };

    let body_container: Element<'_, Message> = container(body_stack)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::base_container)
        .into();

    let shell: Element<'_, Message> =
        iced::widget::Stack::with_children(vec![bg_layer, particles_layer, body_container])
            .width(Length::Fill)
            .height(Length::Fill)
            .into();

    let show_eq = state.eq_open || state.anim.eq_modal.is_animating(state.anim.now);
    let show_rooms = state.rooms_open || state.anim.rooms_modal.is_animating(state.anim.now);
    let show_pl_modal =
        state.playlist_ui.modal_open || state.anim.playlist_modal.is_animating(state.anim.now);
    let active_context_menu = state.context_menu.as_ref().or_else(|| {
        state
            .anim
            .context_menu
            .is_animating(state.anim.now)
            .then_some(state.last_context_menu.as_ref())
            .flatten()
    });
    let active_toast = state.toast.as_ref().or_else(|| {
        state
            .anim
            .toast
            .is_animating(state.anim.now)
            .then_some(state.last_toast.as_ref())
            .flatten()
    });

    // Keep a fixed 6-slot overlay Stack `[shell, eq, rooms, playlist_modal, context_menu, toast]`
    // so showing/hiding any toast or modal NEVER swaps `root` between Container and Stack or
    // resets scroll positions in Settings / Home / Lyrics!
    let root: Element<'_, Message> = iced::widget::Stack::with_children(vec![
        shell,
        if show_eq {
            ui::eq_modal::view(state)
        } else {
            empty_slot()
        },
        if show_rooms {
            ui::rooms_view::view(state)
        } else {
            empty_slot()
        },
        if show_pl_modal {
            ui::playlist_modal::view(state)
        } else {
            empty_slot()
        },
        if let Some(menu) = active_context_menu {
            ui::context_menu::view(state, menu)
        } else {
            empty_slot()
        },
        if let Some(toast) = active_toast {
            let toast_progress = state
                .anim
                .toast
                .interpolate(0.0_f32, 1.0_f32, state.anim.now);
            ui::components::toast_overlay(toast, accent, toast_progress)
        } else {
            empty_slot()
        },
    ])
    .width(Length::Fill)
    .height(Length::Fill)
    .into();

    let root = ui::custom_cursor::wrap(
        root,
        state.active_media_handle(sona::storage::media_library::MediaSlot::Cursor),
    );

    ui::window_frame::wrap(
        root,
        state.window_maximized,
        state.config.appearance.corner_style,
        state.native_dwm_rounded,
    )
}

const MAX_LOG_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Bounded rotating file writer for `%APPDATA%\Sona\logs\sona.log`.
/// Rotates to `sona.log.1` when exceeding 2 MiB so logs never grow unbounded.
struct RotatingLogWriter {
    path: std::path::PathBuf,
    backup_path: std::path::PathBuf,
    file: std::sync::Mutex<Option<std::fs::File>>,
}

impl RotatingLogWriter {
    fn open(dir: &std::path::Path) -> Option<Self> {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join("sona.log");
        let backup_path = dir.join("sona.log.1");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok()?;
        Some(Self {
            path,
            backup_path,
            file: std::sync::Mutex::new(Some(file)),
        })
    }

    fn write_bytes(&self, buf: &[u8]) {
        let Ok(mut guard) = self.file.lock() else {
            return;
        };
        if let Some(f) = guard.as_mut() {
            use std::io::Write;
            let _ = f.write_all(buf);
            if let Ok(meta) = f.metadata()
                && meta.len() >= MAX_LOG_FILE_BYTES
            {
                *guard = None;
                let _ = std::fs::remove_file(&self.backup_path);
                let _ = std::fs::rename(&self.path, &self.backup_path);
                *guard = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.path)
                    .ok();
            }
        }
    }
}

struct SharedLogWriter(std::sync::Arc<RotatingLogWriter>);

impl std::io::Write for SharedLogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write_bytes(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("sona=info,warn"));

    let log_dir = sona::storage::config::SonaPaths::default_root().map(|p| p.logs_dir());
    if let Some(writer) = log_dir.as_deref().and_then(RotatingLogWriter::open) {
        let shared = std::sync::Arc::new(writer);
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .with_ansi(false)
            .compact()
            .with_writer(move || SharedLogWriter(std::sync::Arc::clone(&shared)))
            .try_init();
        return;
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .compact()
        .try_init();
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        tracing::error!(%panic_info, "Unhandled panic in Sona");
        default_hook(panic_info);
    }));
}

#[cfg(windows)]
mod single_instance {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(attrs: *mut c_void, owner: i32, name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
        fn GetCurrentProcessId() -> u32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(*mut c_void, isize) -> i32, lp: isize) -> i32;
        fn GetWindowTextW(h: *mut c_void, buf: *mut u16, max: i32) -> i32;
        fn GetWindowThreadProcessId(h: *mut c_void, pid: *mut u32) -> u32;
        fn ShowWindow(h: *mut c_void, cmd: i32) -> i32;
        fn SetForegroundWindow(h: *mut c_void) -> i32;
    }

    pub struct Guard(#[allow(dead_code)] *mut c_void);

    unsafe extern "system" fn find(h: *mut c_void, _: isize) -> i32 {
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), 256) };
        if n <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        if title == "Sona" || title.ends_with(" · Sona") {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if pid != unsafe { GetCurrentProcessId() } {
                unsafe {
                    ShowWindow(h, 9); // SW_RESTORE (also un-hides)
                    SetForegroundWindow(h);
                }
                return 0;
            }
        }
        1
    }

    /// Waits up to `timeout_ms` for an exiting previous Sona PID to terminate cleanly.
    pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
        if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
            return;
        }
        const SYNCHRONIZE: u32 = 0x0010_0000;
        let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
        if !handle.is_null() {
            unsafe {
                WaitForSingleObject(handle, timeout_ms);
                CloseHandle(handle);
            }
        }
    }

    /// Acquires the single-instance lock, retrying briefly during self-update relaunches so a
    /// slowly closing previous process never prevents the updated binary from launching.
    pub fn acquire_with_retry(is_relaunch: bool) -> Option<Guard> {
        let attempts = if is_relaunch { 30 } else { 1 };
        let name: Vec<u16> = "Local\\SonaSingleInstance\0".encode_utf16().collect();
        for attempt in 0..attempts {
            let h = unsafe { CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr()) };
            if unsafe { GetLastError() } != 183 {
                return Some(Guard(h));
            }
            if !h.is_null() {
                unsafe { CloseHandle(h) };
            }
            if attempt + 1 < attempts {
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        }
        unsafe { EnumWindows(find, 0) };
        None
    }
}
