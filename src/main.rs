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
use sona::integrations::tray::generate_app_icon_rgba;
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

    tracing::info!("Launching Sona native client");

    let _ = AppConfig::ensure_storage_layout();
    let _ = migration::migrate_legacy_if_needed();

    let initial_cfg = AppConfig::load_or_default();
    let (icon_rgba, icon_size) = generate_app_icon_rgba();
    let window_icon = window::icon::from_rgba(icon_rgba, icon_size, icon_size).ok();

    iced::application(AppState::boot, update::update, view)
        .title(AppState::title)
        .theme(AppState::theme)
        .font(theme::fonts::INTER_REGULAR)
        .font(theme::fonts::INTER_MEDIUM)
        .font(theme::fonts::INTER_SEMIBOLD)
        .font(theme::fonts::INTER_BOLD)
        .default_font(theme::typo::FONT_REGULAR)
        .subscription(subscription::subscribe)
        .window(window::Settings {
            size: Size::new(initial_cfg.window.width, initial_cfg.window.height),
            min_size: Some(Size::new(900.0, 600.0)),
            position: window::Position::Centered,
            resizable: true,
            decorations: false,
            exit_on_close_request: false,
            icon: window_icon,
            ..Default::default()
        })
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

fn view(state: &AppState) -> Element<'_, Message> {
    let main_content: Element<'_, Message> = match &state.route {
        Route::Home => ui::components::home_view(state),
        Route::Search => ui::search_view::view(state),
        Route::Library => ui::components::library_view(state),
        Route::LikedSongs | Route::Playlist { .. } | Route::Album { .. } | Route::Artist { .. } => {
            ui::playlist_view::view(state)
        }
        Route::SyncedPlaylist { id } => ui::playlist_view::synced_view(state, id),
        Route::Queue => ui::queue_view::view(state),
        Route::Settings => ui::settings_view::view(state),
    };

    let content_area = container(main_content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::base_container);

    let workspace = row![
        ui::sidebar::view(state),
        rule::vertical(1).style(theme::hairline_rule),
        content_area,
    ]
    .height(Length::Fill)
    .width(Length::Fill);

    let main_body: Element<'_, Message> = if state.lyrics_open {
        ui::lyrics_view::view(state)
    } else {
        column![
            workspace,
            rule::horizontal(1).style(theme::player_top_rule),
            ui::player_bar::view(state),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    };

    let shell = column![
        ui::topbar::view(state),
        rule::horizontal(1).style(theme::hairline_rule),
        main_body,
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    let has_overlay =
        state.eq_open || state.rooms_open || state.playlist_ui.modal_open || state.toast.is_some();

    let root: Element<'_, Message> = if !has_overlay {
        shell.into()
    } else {
        let mut layers: Vec<Element<'_, Message>> = vec![shell.into()];
        if state.eq_open {
            layers.push(ui::eq_modal::view(state));
        }
        if state.rooms_open {
            layers.push(ui::rooms_view::view(state));
        }
        if state.playlist_ui.modal_open {
            layers.push(ui::playlist_modal::view(state));
        }
        if let Some(toast) = &state.toast {
            layers.push(ui::components::toast_overlay(toast));
        }
        iced::widget::Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    ui::window_frame::wrap(root, state.window_maximized)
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
