use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use iced::{Task, Theme, widget, window};

use crate::app::message::{Message, Route};
use crate::app::theme;
use crate::audio::commands::{AudioCommand, PlaybackState};
use crate::audio::engine::{AudioEngineHandle, AudioEventSlot};
use crate::audio::queue::QueueManager;
use crate::integrations::discord_rpc::DiscordRpcWorker;
use crate::integrations::smtc::{SmtcBridge, SmtcEventSlot};
use crate::integrations::tray::{TrayController, TrayEventSlot};
use crate::playlists::store::PlaylistStore;
use crate::rooms::{DriftController, RoomChatMessage, RoomState, RoomsClient, RoomsEventSlot};
use crate::storage::config::{AppConfig, SonaPaths};
use crate::storage::image_cache::{DEFAULT_MEMORY_CACHE_CAPACITY, ImageCache};
use crate::storage::migration::{self, MigrationOutcome, MigrationReport};
use crate::ytm::auth::{self, AuthStatus};
use crate::ytm::client::YtmClient;
use crate::ytm::lyrics::{DEFAULT_LYRICS_RAM_CAPACITY, LyricsCache};
use crate::ytm::models::{
    Album, ArtistDetail, HomeSection, Playlist, SearchResults, SearchTab, Track,
};
use crate::ytm::resolver::StreamResolver;

/// Widget ID for the Search text input (targeted by `Ctrl+F`).
pub fn search_input_id() -> widget::Id {
    widget::Id::new("sona_search_input")
}

/// Widget ID for the Fullscreen Lyrics scrollable list (targeted by smooth auto-scroll).
pub fn lyrics_scrollable_id() -> widget::Id {
    widget::Id::new("sona_lyrics_scroll")
}

/// Non-fatal transient user notification surfaced in the UI without blocking playback.
#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub is_error: bool,
}

/// Unified detail page data rendered by `playlist_view`.
#[derive(Debug, Clone)]
pub enum DetailContent {
    Playlist(Playlist),
    Album(Album),
    Artist(ArtistDetail),
}

/// Status of `yt-dlp` binary detection shown in Settings.
#[derive(Debug, Clone, Default)]
pub enum YtDlpStatus {
    #[default]
    Checking,
    Available(String),
    Missing(String),
}

/// Snapshot of player playback state rendered by the bottom player bar and integrations.
#[derive(Debug, Clone)]
pub struct PlayerSnapshot {
    pub playback_state: PlaybackState,
    pub position: Duration,
    pub duration: Option<Duration>,
    /// Linear UI slider value in `0.0..=1.0`.
    pub volume: f32,
    pub muted: bool,
    /// Temporary scrub fraction while user drags the seek bar.
    pub seeking_fraction: Option<f32>,
}

impl PlayerSnapshot {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            playback_state: PlaybackState::Stopped,
            position: Duration::ZERO,
            duration: None,
            volume: config.playback.volume.clamp(0.0, 1.0),
            muted: config.playback.muted,
            seeking_fraction: None,
        }
    }

    /// Progress fraction in `0.0..=1.0` for the seek bar.
    pub fn progress_fraction(&self) -> f32 {
        if let Some(scrub) = self.seeking_fraction {
            return scrub.clamp(0.0, 1.0);
        }
        match self.duration {
            Some(total) if !total.is_zero() => {
                (self.position.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    /// Elapsed duration shown on the seek bar (tracks scrub preview smoothly while dragging).
    pub fn display_position(&self) -> Duration {
        if let (Some(scrub), Some(total)) = (self.seeking_fraction, self.duration) {
            total.mul_f32(scrub.clamp(0.0, 1.0))
        } else {
            self.position
        }
    }
}

/// Lightweight status shown in the topbar Room pill when connected to a Listening Room.
#[derive(Debug, Clone)]
pub struct RoomPillSummary {
    pub code: String,
    pub member_count: usize,
}

/// Tabs in the Import / Create Playlist modal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaylistModalTab {
    #[default]
    Link,
    Local,
}

/// UI + progress state for linking external playlists and creating local ones.
#[derive(Debug, Clone, Default)]
pub struct PlaylistUiState {
    pub modal_open: bool,
    pub tab: PlaylistModalTab,
    pub url_input: String,
    pub name_input: String,
    pub importing: bool,
    pub syncing_id: Option<String>,
    pub navigate_on_finish: bool,
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub error: Option<String>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
}

/// Pending playback seek/pause target applied once a remotely-synced room track begins playing.
#[derive(Debug, Clone)]
pub struct PendingRoomPlayback {
    pub track_id: String,
    pub position_ms: i64,
    pub is_playing: bool,
}

/// UI + synchronization state for the Real-Time Listening Rooms drawer.
#[derive(Debug, Clone)]
pub struct RoomUiState {
    pub display_name_input: String,
    pub server_url_input: String,
    pub join_code_input: String,
    pub chat_input: String,
    pub connecting: bool,
    pub error: Option<String>,
    pub member_id: Option<String>,
    pub state: Option<RoomState>,
    pub chat_messages: Vec<RoomChatMessage>,
    pub clock_offset_ms: i64,
    pub rtt_ms: Option<i64>,
    pub copied_feedback: bool,
    pub pending_playback: Option<PendingRoomPlayback>,
    pub drift_controller: DriftController,
}

impl RoomUiState {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            display_name_input: config.rooms.display_name.clone(),
            server_url_input: config.rooms.server_url.clone(),
            join_code_input: String::new(),
            chat_input: String::new(),
            connecting: false,
            error: None,
            member_id: None,
            state: None,
            chat_messages: Vec::new(),
            clock_offset_ms: 0,
            rtt_ms: None,
            copied_feedback: false,
            pending_playback: None,
            drift_controller: DriftController::new(),
        }
    }

    pub fn is_local_host(&self) -> bool {
        match (&self.member_id, &self.state) {
            (Some(my_id), Some(st)) => st.host_id.as_deref() == Some(my_id.as_str()),
            _ => false,
        }
    }

    pub fn can_broadcast(&self) -> bool {
        let Some(st) = &self.state else {
            return false;
        };
        st.settings.collaborative || self.is_local_host()
    }
}

/// Root Iced application state.
pub struct AppState {
    pub config: AppConfig,
    pub route: Route,
    pub sidebar_collapsed: bool,
    pub queue_open: bool,

    // Overlays & feature panels (Phases 2-4)
    pub lyrics_open: bool,
    pub lyrics_cache: LyricsCache,
    pub lyrics_loading_for: Option<String>,
    pub lyrics_error: Option<String>,
    pub active_lyric_index: Option<usize>,
    pub lyrics_auto_scroll: bool,
    pub last_auto_scroll_y: Option<f32>,
    pub eq_open: bool,
    pub rooms_open: bool,
    pub room_pill_status: Option<RoomPillSummary>,
    pub room: RoomUiState,
    pub rooms_client: RoomsClient,
    pub rooms_events: RoomsEventSlot,
    pub playlists: PlaylistStore,
    pub playlist_ui: PlaylistUiState,

    // Window lifecycle
    pub main_window_id: Option<window::Id>,
    pub window_visible: bool,
    pub window_maximized: bool,
    pub last_topbar_press: Option<Instant>,

    // Playback & queue
    pub player: PlayerSnapshot,
    pub queue: QueueManager,
    pub audio_engine: Option<AudioEngineHandle>,
    pub audio_events: Option<AudioEventSlot>,
    pub playback_generation: u64,
    pub prefetched_for_track_id: Option<String>,

    // Home feed
    pub home_sections: Vec<HomeSection>,
    pub home_loading: bool,
    pub home_error: Option<String>,

    // Debounced Search state
    pub search_query: String,
    pub search_tab: SearchTab,
    pub search_debounce_seq: u64,
    pub search_loading: bool,
    pub search_results: Option<SearchResults>,

    // Active Detail View (Playlist / Album / Artist)
    pub detail_loading: bool,
    pub detail_content: Option<DetailContent>,
    pub visible_track_limit: usize,

    // Local audio library (Phase 6)
    pub local_path_input: String,
    pub local_scanning: bool,
    pub local_tracks: Vec<Track>,

    // Authenticated Library state
    pub liked_songs: Option<Playlist>,
    pub liked_loading: bool,
    pub user_playlists: Vec<Playlist>,
    pub saved_albums: Vec<Album>,
    pub library_loading: bool,

    // Auth & Settings inputs
    pub auth_status: AuthStatus,
    pub auth_busy: bool,
    pub cookies_input: String,
    pub advanced_cookies_open: bool,
    pub yt_dlp_path_input: String,
    pub yt_dlp_status: YtDlpStatus,

    // Backend & cache handles
    pub ytm_client: Option<YtmClient>,
    pub stream_resolver: StreamResolver,
    pub image_cache: ImageCache,

    // Windows integrations
    pub discord_rpc: DiscordRpcWorker,
    pub smtc: SmtcBridge,
    pub smtc_events: SmtcEventSlot,
    pub tray: TrayController,
    pub tray_events: TrayEventSlot,

    // Subtle toast banner & migration summary
    pub toast: Option<Toast>,
    pub migration_report: Option<MigrationReport>,
}

impl AppState {
    /// Initializes root application state and schedules non-blocking startup tasks
    /// so cold startup stays fast and responsive.
    pub fn boot() -> (Self, Task<Message>) {
        let _ = AppConfig::ensure_storage_layout();
        let mut init_toast: Option<Toast> = None;

        let migration_report = match migration::migrate_legacy_if_needed() {
            MigrationOutcome::Migrated(report) => {
                init_toast = Some(Toast {
                    message:
                        "Migrated legacy YTMD configuration to Sona (original files preserved)."
                            .to_owned(),
                    is_error: false,
                });
                Some(report)
            }
            MigrationOutcome::Failed { error, .. } => {
                init_toast = Some(Toast {
                    message: format!("Legacy YTMD migration skipped: {error}"),
                    is_error: true,
                });
                None
            }
            MigrationOutcome::NotNeeded => {
                SonaPaths::default_root().and_then(|p| migration::load_saved_report(&p))
            }
        };

        let config = AppConfig::load_or_default();

        let (audio_engine, audio_events) =
            match AudioEngineHandle::spawn(config.playback.volume, config.playback.muted) {
                Ok((handle, rx)) => {
                    let _ = handle.try_send(AudioCommand::SetEq {
                        enabled: config.equalizer.enabled,
                        bands: config.equalizer.bands,
                    });
                    (Some(handle), Some(AudioEventSlot::new(rx)))
                }
                Err(err) => {
                    tracing::error!(error = %err, "Failed to start audio engine");
                    init_toast = Some(Toast {
                        message: format!("Audio engine unavailable: {err}"),
                        is_error: true,
                    });
                    (None, None)
                }
            };

        let mut queue = QueueManager::new();
        queue.set_shuffle(config.playback.shuffle);
        queue.set_repeat(config.playback.repeat_mode);

        let rp_storage_dir = SonaPaths::default_root().map(|p| p.rustypipe_dir());
        let ytm_client = match YtmClient::with_storage_dir(rp_storage_dir) {
            Ok(client) => Some(client),
            Err(err) => {
                tracing::error!(error = %err, "Failed to initialize YtmClient");
                if init_toast.is_none() {
                    init_toast = Some(Toast {
                        message: format!("YouTube Music client failed to initialize: {err}"),
                        is_error: true,
                    });
                }
                None
            }
        };

        let stream_resolver = StreamResolver::new(config.general.yt_dlp_path.clone());
        if let Some(client) = &ytm_client {
            stream_resolver.set_ytm_client(client.clone());
        }
        let image_cache = ImageCache::new(AppConfig::cache_dir(), DEFAULT_MEMORY_CACHE_CAPACITY);
        let lyrics_dir = SonaPaths::default_root().map(|p| p.lyrics_cache_dir());
        let lyrics_cache = LyricsCache::new(lyrics_dir, DEFAULT_LYRICS_RAM_CAPACITY);

        let discord_rpc = DiscordRpcWorker::spawn(config.integrations.discord_rpc_enabled);
        let (smtc, smtc_events) = SmtcBridge::new(config.integrations.smtc_enabled);
        let (tray, tray_events) = TrayController::new(config.integrations.tray_enabled);
        let (rooms_client, rooms_events) = RoomsClient::new();
        let room = RoomUiState::from_config(&config);

        let yt_dlp_path_input = config.general.yt_dlp_path.clone().unwrap_or_default();

        // Dispatch non-blocking startup tasks in parallel (Home feed, Auth restore, yt-dlp check).
        let mut boot_tasks: Vec<Task<Message>> = Vec::new();

        if let Some(client) = ytm_client.clone() {
            let home_client = client.clone();
            boot_tasks.push(Task::perform(
                async move {
                    home_client
                        .get_home_sections()
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::HomeLoaded,
            ));

            boot_tasks.push(Task::perform(
                async move { auth::restore_session(&client).await },
                Message::AuthRestored,
            ));
        }

        let probe_resolver = stream_resolver.clone();
        boot_tasks.push(Task::perform(
            async move {
                probe_resolver
                    .check_available()
                    .await
                    .map_err(|e| e.to_string())
            },
            Message::YtDlpProbeResult,
        ));

        let state = Self {
            player: PlayerSnapshot::from_config(&config),
            window_visible: !config.general.start_minimized,
            config,
            route: Route::Home,
            sidebar_collapsed: false,
            queue_open: false,
            lyrics_open: false,
            lyrics_cache,
            lyrics_loading_for: None,
            lyrics_error: None,
            active_lyric_index: None,
            lyrics_auto_scroll: true,
            last_auto_scroll_y: None,
            eq_open: false,
            rooms_open: false,
            room_pill_status: None,
            room,
            rooms_client,
            rooms_events,
            playlists: PlaylistStore::load_or_default(),
            playlist_ui: PlaylistUiState::default(),
            main_window_id: None,
            window_maximized: false,
            last_topbar_press: None,
            queue,
            audio_engine,
            audio_events,
            playback_generation: 0,
            prefetched_for_track_id: None,
            home_sections: Vec::new(),
            home_loading: ytm_client.is_some(),
            home_error: None,
            search_query: String::new(),
            search_tab: SearchTab::Songs,
            search_debounce_seq: 0,
            search_loading: false,
            search_results: None,
            detail_loading: false,
            detail_content: None,
            visible_track_limit: 150,
            local_path_input: String::new(),
            local_scanning: false,
            local_tracks: Vec::new(),
            liked_songs: None,
            liked_loading: false,
            user_playlists: Vec::new(),
            saved_albums: Vec::new(),
            library_loading: false,
            auth_status: AuthStatus::SignedOut,
            auth_busy: false,
            cookies_input: String::new(),
            advanced_cookies_open: false,
            yt_dlp_path_input,
            yt_dlp_status: YtDlpStatus::Checking,
            ytm_client,
            stream_resolver,
            image_cache,
            discord_rpc,
            smtc,
            smtc_events,
            tray,
            tray_events,
            toast: init_toast,
            migration_report,
        };

        (state, Task::batch(boot_tasks))
    }

    pub fn title(&self) -> String {
        match &self.queue.current {
            Some(track) => format!("{} — {} · Sona", track.title, track.artist_display()),
            None => "Sona".to_owned(),
        }
    }

    pub fn theme(&self) -> Theme {
        theme::quiet_precision()
    }

    pub fn show_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: message.into(),
            is_error,
        });
    }
}
