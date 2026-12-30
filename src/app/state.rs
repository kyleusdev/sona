use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use iced::{Color, Task, Theme, widget, window};

use crate::app::message::{Message, Route};
use crate::app::theme::{self, ThemeTokens, layout};
use crate::audio::commands::{AudioCommand, AudioFormatInfo, PlaybackState};
use crate::audio::engine::{AudioEngineHandle, AudioEventSlot};
use crate::audio::queue::QueueManager;
use crate::audio::visualizer::AudioVisualizerState;
use crate::connect::{ConnectClient, ConnectEventSlot, ConnectState};
use crate::integrations::discord_rpc::DiscordRpcWorker;
use crate::integrations::smtc::{SmtcBridge, SmtcEventSlot};
use crate::integrations::tray::{TrayController, TrayEventSlot};
use crate::playlists::store::PlaylistStore;
use crate::rooms::{
    DriftController, MemberStatus, RoomChatMessage, RoomReaction, RoomState, RoomsClient,
    RoomsEventSlot,
};
use crate::storage::config::{AppConfig, AudioCachePreset, Language, SonaPaths};
use crate::storage::image_cache::{DEFAULT_MEMORY_CACHE_CAPACITY, ImageCache};
use crate::storage::library::LocalLibraryStore;
use crate::storage::migration::{self, MigrationOutcome, MigrationReport};
use crate::storage::session::PlaybackSession;
use crate::ui::animation_manager::{AnimationManager, ToggleTargets};
use crate::updater::UpdateStatus;
use crate::ytm::auth::{self, AuthStatus};
use crate::ytm::client::YtmClient;
use crate::ytm::lyrics::{DEFAULT_LYRICS_RAM_CAPACITY, LyricsCache, LyricsSyncSnapshot};
use crate::ytm::models::{
    Album, Artist, ArtistDetail, HomeSection, Playlist, SearchResults, SearchTab, Track,
};
use crate::ytm::resolver::{AudioCacheStats, StreamResolver};

/// Widget ID for the Search text input (targeted by `Ctrl+K` / `Ctrl+F`).
pub fn search_input_id() -> widget::Id {
    widget::Id::new("sona_search_input")
}

/// Widget ID for the Fullscreen Lyrics scrollable list (targeted by smooth auto-scroll).
pub fn lyrics_scrollable_id() -> widget::Id {
    widget::Id::new("sona_lyrics_scroll")
}

/// Widget ID for the Settings right-pane scrollable (preserves scroll position across layout edits).
pub fn settings_scrollable_id() -> widget::Id {
    widget::Id::new("sona_settings_scroll")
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

/// Topbar source filter pills (`Все`, `YouTube Music`, `SoundCloud`, `Локальные`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SourceFilter {
    #[default]
    All,
    YouTubeMusic,
    SoundCloud,
    Local,
}

impl SourceFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::YouTubeMusic, Self::SoundCloud, Self::Local];

    pub fn label_localized(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::All, Language::Ru) => "Все",
            (Self::All, Language::En) => "All",
            (Self::YouTubeMusic, _) => "YouTube Music",
            (Self::SoundCloud, _) => "SoundCloud",
            (Self::Local, Language::Ru) => "Локальные",
            (Self::Local, Language::En) => "Local",
        }
    }

    pub fn label(self) -> &'static str {
        self.label_localized(Language::Ru)
    }

    pub fn dot_color(self) -> Option<Color> {
        let t = theme::active_tokens();
        match self {
            Self::All => None,
            Self::YouTubeMusic => Some(t.source_ytm),
            Self::SoundCloud => Some(t.source_soundcloud),
            Self::Local => Some(t.source_local),
        }
    }
}

/// Mood / wave tuning presets in Dotify's 3×4 `"Какое настроение?"` grid (`Section 4.3`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WaveMood {
    #[default]
    All,
    Chill,
    Joy,
    Sleep,
    Energy,
    Night,
    Melancholy,
    Rage,
    Focus,
    Summer,
    Discovery,
    Iceberg,
}

impl WaveMood {
    pub const ALL: [Self; 12] = [
        Self::All,
        Self::Chill,
        Self::Joy,
        Self::Sleep,
        Self::Energy,
        Self::Night,
        Self::Melancholy,
        Self::Rage,
        Self::Focus,
        Self::Summer,
        Self::Discovery,
        Self::Iceberg,
    ];

    pub fn label_localized(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::All, Language::Ru) => "Стандарт",
            (Self::Chill, Language::Ru) => "Чилл",
            (Self::Joy, Language::Ru) => "Радость",
            (Self::Sleep, Language::Ru) => "Сон",
            (Self::Energy, Language::Ru) => "Хайп",
            (Self::Night, Language::Ru) => "Ночь",
            (Self::Melancholy, Language::Ru) => "Меланхолия",
            (Self::Rage, Language::Ru) => "Ярость",
            (Self::Focus, Language::Ru) => "Фокус",
            (Self::Summer, Language::Ru) => "Лето",
            (Self::Discovery, Language::Ru) => "Ниша",
            (Self::Iceberg, Language::Ru) => "Айсберг",
            (Self::All, Language::En) => "Standard",
            (Self::Chill, Language::En) => "Chill",
            (Self::Joy, Language::En) => "Joy",
            (Self::Sleep, Language::En) => "Sleep",
            (Self::Energy, Language::En) => "Hype",
            (Self::Night, Language::En) => "Night",
            (Self::Melancholy, Language::En) => "Melancholy",
            (Self::Rage, Language::En) => "Rage",
            (Self::Focus, Language::En) => "Focus",
            (Self::Summer, Language::En) => "Summer",
            (Self::Discovery, Language::En) => "Niche",
            (Self::Iceberg, Language::En) => "Iceberg",
        }
    }

    pub fn label(self) -> &'static str {
        self.label_localized(Language::Ru)
    }

    pub fn to_mix_mode(self) -> crate::ytm::client::WaveMixMode {
        use crate::ytm::client::WaveMixMode;
        match self {
            Self::All => WaveMixMode::Personal,
            Self::Chill => WaveMixMode::Chill,
            Self::Joy => WaveMixMode::Joy,
            Self::Sleep => WaveMixMode::Sleep,
            Self::Energy => WaveMixMode::Energy,
            Self::Night => WaveMixMode::Night,
            Self::Melancholy => WaveMixMode::Melancholy,
            Self::Rage => WaveMixMode::Rage,
            Self::Focus => WaveMixMode::Focus,
            Self::Summer => WaveMixMode::Summer,
            Self::Discovery => WaveMixMode::Discovery,
            Self::Iceberg => WaveMixMode::Iceberg,
        }
    }
}

/// Right-side panel state inside Fullscreen `"Сейчас играет"` mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FullscreenSidePanel {
    #[default]
    None,
    Queue,
    Lyrics,
}

/// Tabs inside the connected Listening Room floating glass card (`Очередь | Чат | Участники`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RoomTab {
    #[default]
    Queue,
    Chat,
    Participants,
}

/// Clean large borderless tabs on the Library screen (`Все | Плейлисты | Альбомы | Исполнители`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LibraryTab {
    #[default]
    All,
    Playlists,
    Albums,
    Artists,
}

impl LibraryTab {
    pub const ALL: [Self; 4] = [Self::All, Self::Playlists, Self::Albums, Self::Artists];

    pub const fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Playlists => 1,
            Self::Albums => 2,
            Self::Artists => 3,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::All, Language::Ru) => "Все",
            (Self::Playlists, Language::Ru) => "Плейлисты",
            (Self::Albums, Language::Ru) => "Альбомы",
            (Self::Artists, Language::Ru) => "Исполнители",
            (Self::All, Language::En) => "All",
            (Self::Playlists, Language::En) => "Playlists",
            (Self::Albums, Language::En) => "Albums",
            (Self::Artists, Language::En) => "Artists",
        }
    }
}

/// Sort order for Library collections.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LibrarySort {
    #[default]
    Default,
    NameAsc,
    TrackCount,
}

impl LibrarySort {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::NameAsc,
            Self::NameAsc => Self::TrackCount,
            Self::TrackCount => Self::Default,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Default, Language::Ru) => "По умолчанию",
            (Self::NameAsc, Language::Ru) => "По названию (А–Я)",
            (Self::TrackCount, Language::Ru) => "По количеству треков",
            (Self::Default, Language::En) => "Default order",
            (Self::NameAsc, Language::En) => "Name (A–Z)",
            (Self::TrackCount, Language::En) => "Track count",
        }
    }
}

/// Dotify-inspired grouped sidebar pages inside Settings (`Приложение` & `Интерфейс`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Audio,
    Storage,
    Integrations,
    Account,
    About,
    Appearance,
    Player,
    MiniPlayer,
    Custom,
}

impl SettingsTab {
    pub const APP_GROUP: [Self; 6] = [
        Self::General,
        Self::Audio,
        Self::Storage,
        Self::Integrations,
        Self::Account,
        Self::About,
    ];

    pub const INTERFACE_GROUP: [Self; 4] = [
        Self::Appearance,
        Self::Player,
        Self::MiniPlayer,
        Self::Custom,
    ];

    pub const ALL: [Self; 10] = [
        Self::General,
        Self::Audio,
        Self::Storage,
        Self::Integrations,
        Self::Account,
        Self::About,
        Self::Appearance,
        Self::Player,
        Self::MiniPlayer,
        Self::Custom,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::General, Language::Ru) => "Общее",
            (Self::Audio, Language::Ru) => "Аудио",
            (Self::Storage, Language::Ru) => "Хранилище",
            (Self::Integrations, Language::Ru) => "Интеграции",
            (Self::Account, Language::Ru) => "Аккаунт",
            (Self::About, Language::Ru) => "О программе",
            (Self::Appearance, Language::Ru) => "Вид",
            (Self::Player, Language::Ru) => "Плеер",
            (Self::MiniPlayer, Language::Ru) => "Мини плеер",
            (Self::Custom, Language::Ru) => "Кастом",
            (Self::General, Language::En) => "General",
            (Self::Audio, Language::En) => "Audio",
            (Self::Storage, Language::En) => "Storage",
            (Self::Integrations, Language::En) => "Integrations",
            (Self::Account, Language::En) => "Account",
            (Self::About, Language::En) => "About",
            (Self::Appearance, Language::En) => "Appearance",
            (Self::Player, Language::En) => "Player",
            (Self::MiniPlayer, Language::En) => "Mini Player",
            (Self::Custom, Language::En) => "Custom",
        }
    }
}

/// Floating glass track context menu state (opened by clicking `•••` on any track).
#[derive(Debug, Clone)]
pub struct TrackContextMenu {
    pub track: Track,
    pub playlists_expanded: bool,
}

/// Status of `yt-dlp` binary detection shown in Settings.
#[derive(Debug, Clone, Default)]
pub enum YtDlpStatus {
    #[default]
    Checking,
    Downloading,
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
    /// Real-time playback speed multiplier (`0.5..=2.0`, default `1.0`).
    pub playback_speed: f32,
    /// Temporary scrub fraction while user drags the seek bar.
    pub seeking_fraction: Option<f32>,
    /// Real decoded codec, sample rate, bit depth, and DAC output chain of the active track.
    pub format_info: Option<AudioFormatInfo>,
}

impl PlayerSnapshot {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            playback_state: PlaybackState::Stopped,
            position: Duration::ZERO,
            duration: None,
            volume: config.playback.volume.clamp(0.0, 1.0),
            muted: config.playback.muted,
            playback_speed: 1.0,
            seeking_fraction: None,
            format_info: None,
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

#[derive(Debug, Clone, Default)]
pub struct ConnectUiState {
    pub pair_key_input: String,
    pub device_name_input: String,
    pub connected: bool,
    pub connecting: bool,
    pub error: Option<String>,
    pub state: Option<ConnectState>,
    pub lan_peers: Vec<crate::connect::LanPeer>,
    pub show_manual_key: bool,
    pub last_prewarmed_track_id: Option<String>,
    pub last_push_at: Option<Instant>,
}

impl ConnectUiState {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            pair_key_input: config.connect.pair_key.clone(),
            device_name_input: config.connect.device_name.clone(),
            connected: false,
            connecting: false,
            error: None,
            state: None,
            lan_peers: Vec::new(),
            show_manual_key: false,
            last_prewarmed_track_id: None,
            last_push_at: None,
        }
    }
}

/// UI + synchronization state for the Real-Time Listening Rooms drawer.
#[derive(Debug, Clone)]
pub struct RoomUiState {
    pub display_name_input: String,
    pub room_name_input: String,
    pub server_url_input: String,
    pub join_code_input: String,
    pub chat_input: String,
    pub active_tab: RoomTab,
    pub allow_guest_queue: bool,
    pub settings_open: bool,
    pub server_expanded: bool,
    pub connecting: bool,
    pub error: Option<String>,
    pub member_id: Option<String>,
    pub state: Option<RoomState>,
    pub chat_messages: Vec<RoomChatMessage>,
    pub reactions: Vec<(RoomReaction, Instant)>,
    pub clock_offset_ms: i64,
    pub rtt_ms: Option<i64>,
    pub solo_speed: Option<f32>,
    pub copied_feedback: bool,
    pub pending_playback: Option<PendingRoomPlayback>,
    pub drift_controller: DriftController,
    pub last_drift_check_at: Option<Instant>,
    pub last_reported_status: Option<(Option<String>, MemberStatus)>,
}

impl RoomUiState {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            display_name_input: config.rooms.display_name.clone(),
            room_name_input: String::new(),
            server_url_input: config.rooms.server_url.clone(),
            join_code_input: String::new(),
            chat_input: String::new(),
            active_tab: RoomTab::Queue,
            allow_guest_queue: true,
            settings_open: false,
            server_expanded: false,
            connecting: false,
            error: None,
            member_id: None,
            state: None,
            chat_messages: Vec::new(),
            reactions: Vec::new(),
            clock_offset_ms: 0,
            rtt_ms: None,
            solo_speed: None,
            copied_feedback: false,
            pending_playback: None,
            drift_controller: DriftController::new(),
            last_drift_check_at: None,
            last_reported_status: None,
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
        !self.connecting && (st.settings.collaborative || self.is_local_host())
    }
}

/// Root Iced application state.
pub struct AppState {
    pub config: AppConfig,
    pub tokens: ThemeTokens,
    pub route: Route,
    pub nav_back: Vec<Route>,
    pub nav_forward: Vec<Route>,
    pub source_filter: SourceFilter,
    pub sidebar_collapsed: bool,
    pub sidebar_playlists_expanded: bool,
    pub queue_open: bool,

    // Centralized Quiet Precision Animation Manager, Real Audio Visualizer & Fullscreen Panel State
    pub anim: AnimationManager,
    pub visualizer: AudioVisualizerState,
    pub fs_side_panel: FullscreenSidePanel,
    /// Last non-`None` fullscreen side panel kept visible during smooth close-slide animations.
    pub last_fs_side_panel: FullscreenSidePanel,

    // Home "Моя волна" & Personal Taste Engine state
    pub wave_tracks: Vec<Track>,
    pub taste_profile: crate::ytm::wave::TasteProfile,
    pub wave_session: crate::ytm::wave::SessionContext,
    pub wave_observation: Option<crate::ytm::wave::Observation>,
    pub playing_wave: bool,
    pub refill_seq: Option<u64>,
    pub wave_loading: bool,
    pub wave_request_seq: u64,
    pub wave_page: usize,
    pub quick_picks_page: usize,
    pub wave_mood: WaveMood,
    pub wave_language: crate::ytm::client::WaveLanguageFilter,
    pub wave_config_open: bool,

    // Track context menu popover (cached last menu for smooth close fade) & local liked set
    pub context_menu: Option<TrackContextMenu>,
    pub last_context_menu: Option<TrackContextMenu>,
    pub liked_track_ids: HashSet<String>,

    // Overlays & feature panels (Phases 1-5)
    pub lyrics_open: bool,
    pub lyrics_cache: LyricsCache,
    pub lyrics_loading_for: Option<String>,
    pub lyrics_error: Option<String>,
    pub active_lyric_index: Option<usize>,
    pub lyrics_sync: LyricsSyncSnapshot,
    pub lyrics_word_highlight_enabled: bool,
    pub lyrics_import_open: bool,
    pub lyrics_import_input: String,
    pub lyrics_auto_scroll: bool,
    pub lyrics_needs_initial_scroll: bool,
    pub lyrics_current_scroll_y: f32,
    pub last_auto_scroll_y: Option<f32>,
    pub last_programmatic_scroll_at: Option<Instant>,
    pub fullscreen_last_mouse_at: Instant,
    pub eq_open: bool,
    pub eq_graph_mode: bool,
    pub eq_preset_name_input: String,
    pub track_sound_store: crate::storage::track_sound::TrackSoundStore,
    pub global_sound_baseline: Option<crate::storage::track_sound::TrackSoundProfile>,
    pub rooms_open: bool,
    pub room_pill_status: Option<RoomPillSummary>,
    pub room: RoomUiState,
    pub rooms_client: RoomsClient,
    pub rooms_events: RoomsEventSlot,
    pub connect_open: bool,
    pub connect: ConnectUiState,
    pub connect_client: ConnectClient,
    pub connect_events: ConnectEventSlot,
    pub playlists: PlaylistStore,
    pub playlist_ui: PlaylistUiState,

    // Window lifecycle
    pub main_window_id: Option<window::Id>,
    pub mini_window_id: Option<window::Id>,
    pub main_hwnd: Option<usize>,
    pub native_dwm_rounded: bool,
    pub window_visible: bool,
    pub window_maximized: bool,
    pub last_topbar_press: Option<Instant>,

    // Playback & queue
    pub player: PlayerSnapshot,
    pub pending_restore_seek_ms: Option<u64>,
    pub queue: QueueManager,
    pub audio_engine: Option<AudioEngineHandle>,
    pub audio_events: Option<AudioEventSlot>,
    pub playback_generation: u64,
    pub seek_seq: u64,
    pub last_smtc_progress_at: Option<Instant>,
    pub prefetched_for_track_id: Option<String>,
    pub prepared_next_track_id: Option<String>,
    pub waveform_cache: std::collections::HashMap<String, Vec<f32>>,
    pub waveform_seq: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub queue_drag_from: Option<usize>,
    pub queue_drag_hover: Option<usize>,
    pub background_pixels: Option<std::sync::Arc<crate::ui::shaders::glass::BackgroundPixels>>,
    pub background_generation: u64,

    // Stage 7: Customization Media Library, Fonts, Custom Theme Editor & Presets
    pub media_library: crate::storage::media_library::MediaLibraryStore,
    pub decoded_media:
        std::collections::HashMap<String, crate::storage::media_library::DecodedMediaAsset>,
    pub video_backdrop: crate::storage::video_player::VideoBackdropPlayer,
    pub media_input: String,
    pub media_loading: bool,
    pub media_menu_open_id: Option<String>,
    pub system_fonts: Vec<String>,
    pub font_path_input: String,
    pub custom_theme_open: bool,
    pub preset_name_input: String,
    pub preset_import_path_input: String,
    pub preset_sections: crate::storage::presets::PresetSections,
    pub saved_presets: Vec<(
        std::path::PathBuf,
        crate::storage::presets::AppearancePreset,
    )>,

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
    /// Instant live filter query applied inside playlists, albums, and Liked Songs.
    pub playlist_search_query: String,

    // Local audio library & persistent favorites
    pub local_path_input: String,
    pub local_scanning: bool,
    pub local_library: LocalLibraryStore,

    // Authenticated Library state
    pub library_tab: LibraryTab,
    pub library_sort: LibrarySort,
    pub library_search_open: bool,
    pub library_search_query: String,
    pub library_local_open: bool,
    pub liked_songs: Option<Playlist>,
    pub liked_loading: bool,
    pub user_playlists: Vec<Playlist>,
    pub saved_albums: Vec<Album>,
    pub saved_artists: Vec<Artist>,
    pub library_loading: bool,

    // Auth & Settings inputs
    pub settings_tab: SettingsTab,
    pub settings_scroll_y: f32,
    pub settings_search_query: String,
    pub theme_filter_mode: u8,
    pub font_filter_mode: u8,
    pub custom_slot_picker: Option<crate::storage::media_library::MediaSlot>,
    pub custom_url_open: bool,
    pub preset_save_open: bool,
    pub settings_advanced_open: bool,
    pub auth_status: AuthStatus,
    pub auth_busy: bool,
    pub cookies_input: String,
    pub advanced_cookies_open: bool,
    pub yt_dlp_path_input: String,
    pub yt_dlp_status: YtDlpStatus,
    pub yt_dlp_updating: bool,
    pub audio_cache_stats: AudioCacheStats,
    pub update_status: UpdateStatus,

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

    // Subtle toast banner (with exit-fade snapshot & async auto-dismiss sequence) & migration summary
    pub toast: Option<Toast>,
    pub last_toast: Option<Toast>,
    pub toast_seq: u64,
    pub migration_report: Option<MigrationReport>,
}

impl AppState {
    /// Initializes root application state and schedules non-blocking startup tasks
    /// so cold startup stays fast and responsive.
    pub fn boot() -> (Self, Task<Message>) {
        let _ = AppConfig::ensure_storage_layout();
        let mut migration_toast: Option<(bool, String)> = None;

        let migration_report = match migration::migrate_legacy_if_needed() {
            MigrationOutcome::Migrated(report) => {
                migration_toast = Some((false, String::new()));
                Some(report)
            }
            MigrationOutcome::Failed { error, .. } => {
                migration_toast = Some((true, error));
                None
            }
            MigrationOutcome::NotNeeded => {
                SonaPaths::default_root().and_then(|p| migration::load_saved_report(&p))
            }
        };

        let mut config = AppConfig::load_or_default();
        let boot_lang = config.general.language;

        let mut init_toast: Option<Toast> = migration_toast.map(|(is_err, detail)| {
            if is_err {
                Toast {
                    message: match boot_lang {
                        Language::Ru => format!("Миграция YTMD пропущена: {detail}"),
                        Language::En => format!("YTMD migration skipped: {detail}"),
                    },
                    is_error: true,
                }
            } else {
                Toast {
                    message: crate::app::i18n::t(
                        boot_lang,
                        "Настройки YTMD перенесены в Sona (исходные файлы сохранены).",
                        "YTMD settings imported into Sona (original files preserved).",
                    )
                    .to_owned(),
                    is_error: false,
                }
            }
        });

        let (audio_engine, audio_events) =
            match AudioEngineHandle::spawn(config.playback.volume, config.playback.muted) {
                Ok((handle, rx)) => {
                    let _ = handle.try_send(AudioCommand::SetEq {
                        enabled: config.equalizer.enabled,
                        bands: config.equalizer.bands,
                        preamp_db: config.equalizer.preamp_db,
                    });
                    let _ = handle.try_send(AudioCommand::SetAudioQuality(
                        config.audio.to_engine_settings(),
                    ));
                    let _ = handle.try_send(AudioCommand::SetSoundEffects(
                        config.equalizer.sound_effects,
                    ));
                    (Some(handle), Some(AudioEventSlot::new(rx)))
                }
                Err(err) => {
                    tracing::error!(error = %err, "Failed to start audio engine");
                    init_toast = Some(Toast {
                        message: match boot_lang {
                            Language::Ru => format!("Аудиодвижок недоступен: {err}"),
                            Language::En => format!("Audio engine unavailable: {err}"),
                        },
                        is_error: true,
                    });
                    (None, None)
                }
            };

        let mut queue = QueueManager::new();
        queue.set_shuffle(config.playback.shuffle);
        queue.set_repeat(config.playback.repeat_mode);

        let mut player = PlayerSnapshot::from_config(&config);
        let mut pending_restore_seek_ms: Option<u64> = None;

        // Restore previous playback session (current track, queue, history, speed, position)
        // when `continue_where_left_off` is enabled — stays cleanly paused until user presses Play.
        if config.general.continue_where_left_off
            && let Some(session) = PlaybackSession::load_default()
        {
            queue.current = session.current;
            queue.up_next = session.up_next;
            queue.history = session.history;
            queue.listens = session.listens.into_iter().rev().take(200).collect();
            queue.listens.reverse();
            player.playback_speed = session.playback_speed;
            if let Some(ref curr) = queue.current {
                player.duration = curr.duration_secs.map(Duration::from_secs);
                let restored_pos = Duration::from_millis(session.position_ms);
                player.position = match player.duration {
                    Some(total) => restored_pos.min(total),
                    None => restored_pos,
                };
                if session.position_ms > 0 {
                    pending_restore_seek_ms = Some(session.position_ms);
                }
            }
            if let Some(ref engine) = audio_engine
                && (session.playback_speed - 1.0).abs() > 0.01
            {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(session.playback_speed));
            }
        }

        let rp_storage_dir = SonaPaths::default_root().map(|p| p.rustypipe_dir());
        let ytm_client = match YtmClient::with_storage_dir(rp_storage_dir) {
            Ok(client) => Some(client),
            Err(err) => {
                tracing::error!(error = %err, "Failed to initialize YtmClient");
                if init_toast.is_none() {
                    init_toast = Some(Toast {
                        message: match boot_lang {
                            Language::Ru => format!("Ошибка инициализации YouTube Music: {err}"),
                            Language::En => format!("Failed to initialize YouTube Music: {err}"),
                        },
                        is_error: true,
                    });
                }
                None
            }
        };

        let stream_resolver = StreamResolver::new(config.general.yt_dlp_path.clone());
        stream_resolver.set_auto_bootstrap(true);
        stream_resolver.set_auto_update_yt_dlp(config.general.auto_update_yt_dlp);
        stream_resolver.set_audio_cache_limits(
            config.general.audio_cache_max_files,
            config.general.audio_cache_max_mb,
        );
        stream_resolver.set_use_ytm_cookies(config.audio.use_ytm_premium_cookies);
        if let Some(client) = &ytm_client {
            stream_resolver.set_ytm_client(client.clone());
        }
        let yt_dlp_needs_bootstrap = config.general.yt_dlp_path.is_none()
            && crate::ytm::resolver::discover_yt_dlp_binary().is_none();
        let image_cache = ImageCache::new(AppConfig::cache_dir(), DEFAULT_MEMORY_CACHE_CAPACITY);
        let lyrics_dir = SonaPaths::default_root().map(|p| p.lyrics_cache_dir());
        let lyrics_cache = LyricsCache::new(lyrics_dir, DEFAULT_LYRICS_RAM_CAPACITY);

        let discord_rpc = DiscordRpcWorker::spawn(config.integrations.discord_rpc_enabled);
        let (smtc, smtc_events) = SmtcBridge::new(config.integrations.smtc_enabled);
        let (tray, tray_events) = TrayController::with_language(
            config.integrations.tray_enabled,
            config.general.language,
        );
        let (rooms_client, rooms_events) = RoomsClient::new();
        let room = RoomUiState::from_config(&config);
        let (mut connect_client, connect_events) = ConnectClient::new();
        if config.connect.auto_connect && config.connect.pair_key.replace('-', "").len() < 4 {
            // Auto-provision a persistent local pair key so Windows Sona is immediately
            // discoverable over home Wi-Fi with zero setup or code entry!
            config.connect.pair_key = crate::connect::generate_local_pair_key();
            config.save_in_background();
        }
        let mut connect = ConnectUiState::from_config(&config);
        if config.connect.auto_connect && config.connect.pair_key.replace('-', "").len() >= 4 {
            connect.connecting = true;
            connect_client.connect(
                config.rooms.server_url.clone(),
                config.connect.pair_key.clone(),
                config.connect.device_name.clone(),
            );
        }

        let yt_dlp_path_input = config.general.yt_dlp_path.clone().unwrap_or_default();
        let now = Instant::now();
        let effective_vol = if player.muted { 0.0 } else { player.volume };
        let initial_toggles = ToggleTargets {
            eq_enabled: config.equalizer.enabled,
            room_guest_queue: room.allow_guest_queue,
            room_collaborative: config.rooms.collaborative,
            continue_where_left_off: config.general.continue_where_left_off,
            auto_update_yt_dlp: config.general.auto_update_yt_dlp,
            loudness_normalization: config.audio.loudness_normalization,
            sinc_resampler: config.audio.sinc_resampler,
            true_peak_limiter: config.audio.true_peak_limiter,
            prefer_native_sample_rate: config.audio.prefer_native_sample_rate,
            prefer_local_lossless: config.audio.prefer_local_lossless,
            use_ytm_premium_cookies: config.audio.use_ytm_premium_cookies,
            smtc_enabled: config.integrations.smtc_enabled,
            discord_rpc_enabled: config.integrations.discord_rpc_enabled,
            tray_enabled: config.integrations.tray_enabled,
            hide_to_tray_on_close: config.general.hide_to_tray_on_close,
            reduce_animations: config.appearance.reduce_animations,
            show_tracks_listened: config.appearance.show_tracks_listened,
            lyrics_centered: config.appearance.lyrics_centered,
            lyrics_active_pill: config.appearance.lyrics_active_pill,
            cover_adaptive_theme: config.appearance.cover_adaptive_theme,
            glass_enabled: config.appearance.glass_enabled,
            cover_visualizer_enabled: config.appearance.cover_visualizer_enabled,
            particle_parallax: config.appearance.particle_parallax,
            artist_avatars: config.appearance.show_artist_avatars,
        };
        let mut anim = AnimationManager::new(
            now,
            effective_vol,
            config.equalizer.bands,
            config.equalizer.preamp_db,
            initial_toggles,
            config.equalizer.preset,
        );
        anim.queue_carousel = iced::Animation::new(config.appearance.queue_carousel_mode)
            .duration(crate::ui::animation_presets::presets::SLIDE_PANEL.duration)
            .easing(
                crate::ui::animation_presets::presets::SLIDE_PANEL
                    .curve
                    .to_iced_easing(),
            );
        anim.particle_controls = iced::Animation::new(
            config.appearance.particle_mode != crate::storage::config::ParticleMode::Off,
        )
        .duration(crate::ui::animation_presets::presets::DISCLOSURE_SLIDE.duration)
        .easing(
            crate::ui::animation_presets::presets::DISCLOSURE_SLIDE
                .curve
                .to_iced_easing(),
        );
        let initial_accent = match config.appearance.accent {
            crate::storage::config::AccentPreset::Monochrome => {
                config.appearance.theme.hint_accent_rgb()
            }
            other => other
                .fixed_rgb()
                .unwrap_or_else(|| config.appearance.theme.hint_accent_rgb()),
        };
        anim.display_accent = initial_accent;
        anim.target_accent = initial_accent;
        anim.wave_style_pill
            .snap(config.appearance.wave_style.index() as f32);
        anim.corner_style_pill
            .snap(config.appearance.corner_style.index() as f32);
        anim.dock_style_pill
            .snap(config.appearance.player_dock_style.index() as f32);
        anim.language_pill
            .snap(config.general.language.index() as f32);
        anim.loudness_target_pill
            .snap(config.audio.loudness_target.index() as f32);
        anim.audio_cache_pill
            .snap(AudioCachePreset::from_mb(config.general.audio_cache_max_mb).index() as f32);
        if init_toast.is_some() {
            anim.toast.go_mut(true, now);
        }

        // Dispatch non-blocking startup tasks in parallel (Home feed, Auth restore, yt-dlp check,
        // InnerTube visitorData warm-up, restored track cover & lyrics warm-up).
        let mut boot_tasks: Vec<Task<Message>> = Vec::new();
        {
            let warm_resolver = stream_resolver.clone();
            boot_tasks.push(Task::perform(
                async move {
                    warm_resolver.warm_visitor_data().await;
                },
                |()| Message::Noop,
            ));
        }

        if let Some(ref restored_track) = queue.current
            && let Some(url) = restored_track.best_thumbnail_url().map(str::to_owned)
        {
            let cache = image_cache.clone();
            if cache.claim_fetch(&url) {
                let u = url.clone();
                boot_tasks.push(Task::perform(
                    async move {
                        let ok = cache.fetch(u.clone()).await.is_ok();
                        (u, ok)
                    },
                    |(url, ok)| Message::ImageLoaded { url, ok },
                ));
            }
            let blur_cache = image_cache.clone();
            if blur_cache.claim_blurred(&url) {
                boot_tasks.push(Task::perform(
                    async move {
                        let ok = blur_cache.fetch_blurred(url.clone()).await.is_ok();
                        (url, ok)
                    },
                    |(url, ok)| Message::BackdropBlurred { url, ok },
                ));
            }
        }

        // Prefetch sidebar playlist covers and initial restored queue covers on startup.
        let playlists = PlaylistStore::load_or_default();
        let mut startup_cover_urls: Vec<String> = playlists
            .playlists
            .iter()
            .filter_map(|pl| {
                pl.cover_url
                    .as_deref()
                    .or_else(|| pl.tracks.first().and_then(|t| t.best_thumbnail_url()))
                    .map(str::to_owned)
            })
            .collect();
        startup_cover_urls.extend(
            queue
                .up_next
                .iter()
                .take(25)
                .filter_map(|t| t.best_thumbnail_url().map(str::to_owned)),
        );
        for url in startup_cover_urls {
            let cache = image_cache.clone();
            if cache.claim_fetch(&url) {
                boot_tasks.push(Task::perform(
                    async move {
                        let ok = cache.fetch(url.clone()).await.is_ok();
                        (url, ok)
                    },
                    |(url, ok)| Message::ImageLoaded { url, ok },
                ));
            }
        }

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
                    .ensure_managed_tools(false)
                    .await
                    .map_err(|e| e.to_string())
            },
            Message::YtDlpProbeResult,
        ));

        // Silent background yt-dlp auto-update (throttled to once every 24 hours).
        if config.general.auto_update_yt_dlp && !yt_dlp_needs_bootstrap {
            let upd_resolver = stream_resolver.clone();
            boot_tasks.push(Task::perform(
                async move {
                    upd_resolver
                        .check_and_update_yt_dlp(false)
                        .await
                        .map_err(|e| e.to_string())
                },
                |result| Message::YtDlpUpdateFinished {
                    silent: true,
                    result,
                },
            ));
        }

        // Measure audio disk cache stats off-thread for Settings display.
        boot_tasks.push(Task::perform(
            async move {
                tokio::task::spawn_blocking(StreamResolver::audio_cache_stats)
                    .await
                    .unwrap_or_default()
            },
            Message::AudioCacheStatsLoaded,
        ));

        let last_toast = init_toast.clone();
        let toast_seq = if init_toast.is_some() { 1 } else { 0 };
        if let Some(ref t) = init_toast {
            let ttl = if t.is_error {
                Duration::from_secs(6)
            } else {
                Duration::from_millis(3400)
            };
            boot_tasks.push(Task::perform(
                async move {
                    tokio::time::sleep(ttl).await;
                    toast_seq
                },
                Message::AutoDismissToast,
            ));
        }

        let local_library = LocalLibraryStore::load_or_default();
        let liked_track_ids = local_library.liked_id_set();
        let track_sound_store = crate::storage::track_sound::TrackSoundStore::load_or_default();
        let media_library = SonaPaths::default_root()
            .map(|p| {
                crate::storage::media_library::MediaLibraryStore::load_from(&p.media_library_file())
            })
            .unwrap_or_default();
        let bg_controls_initial = media_library
            .item_for_slot(crate::storage::media_library::MediaSlot::Background)
            .is_some()
            || config.appearance.background_mode != crate::storage::config::BackgroundMode::Solid;
        anim.bg_controls = iced::Animation::new(bg_controls_initial)
            .duration(crate::ui::animation_presets::presets::DISCLOSURE_SLIDE.duration)
            .easing(
                crate::ui::animation_presets::presets::DISCLOSURE_SLIDE
                    .curve
                    .to_iced_easing(),
            );
        anim.glass_controls = iced::Animation::new(config.appearance.glass_enabled)
            .duration(crate::ui::animation_presets::presets::DISCLOSURE_SLIDE.duration)
            .easing(
                crate::ui::animation_presets::presets::DISCLOSURE_SLIDE
                    .curve
                    .to_iced_easing(),
            );
        let saved_presets = SonaPaths::default_root()
            .map(|p| crate::storage::presets::list_saved_presets(&p.presets_dir()))
            .unwrap_or_default();
        let mut taste_profile = crate::ytm::wave::TasteProfile::load_or_default();
        taste_profile.bootstrap_from_legacy_listens(&queue.listens);
        let pl_lists: Vec<Vec<Track>> = playlists
            .playlists
            .iter()
            .map(|p| p.tracks.clone())
            .collect();
        if !pl_lists.is_empty() {
            taste_profile.ingest_library_signals(&[], &[], &pl_lists);
        }
        tokio::task::spawn_blocking(StreamResolver::cleanup_orphan_temp_files);

        let mut state = Self {
            player,
            pending_restore_seek_ms,
            window_visible: !config.general.start_minimized,
            tokens: ThemeTokens::dark_default(),
            config,
            route: Route::Home,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            source_filter: SourceFilter::All,
            sidebar_collapsed: false,
            sidebar_playlists_expanded: true,
            queue_open: false,
            anim,
            visualizer: AudioVisualizerState::new(),
            fs_side_panel: FullscreenSidePanel::None,
            last_fs_side_panel: FullscreenSidePanel::Lyrics,
            wave_tracks: Vec::new(),
            taste_profile,
            wave_session: crate::ytm::wave::SessionContext::default(),
            wave_observation: None,
            playing_wave: false,
            refill_seq: None,
            wave_loading: ytm_client.is_some(),
            wave_request_seq: 0,
            wave_page: 0,
            quick_picks_page: 0,
            wave_mood: WaveMood::All,
            wave_language: crate::ytm::client::WaveLanguageFilter::Any,
            wave_config_open: false,
            context_menu: None,
            last_context_menu: None,
            liked_track_ids,
            lyrics_open: false,
            lyrics_cache,
            lyrics_loading_for: None,
            lyrics_error: None,
            active_lyric_index: None,
            lyrics_sync: LyricsSyncSnapshot::default(),
            lyrics_word_highlight_enabled: true,
            lyrics_import_open: false,
            lyrics_import_input: String::new(),
            lyrics_auto_scroll: true,
            lyrics_needs_initial_scroll: false,
            lyrics_current_scroll_y: 0.0,
            last_auto_scroll_y: None,
            last_programmatic_scroll_at: None,
            fullscreen_last_mouse_at: now,
            eq_open: false,
            eq_graph_mode: false,
            eq_preset_name_input: String::new(),
            track_sound_store,
            global_sound_baseline: None,
            rooms_open: false,
            room_pill_status: None,
            room,
            rooms_client,
            rooms_events,
            connect_open: false,
            connect,
            connect_client,
            connect_events,
            playlists,
            playlist_ui: PlaylistUiState::default(),
            main_window_id: None,
            mini_window_id: None,
            main_hwnd: None,
            native_dwm_rounded: false,
            window_maximized: false,
            last_topbar_press: None,
            queue,
            audio_engine,
            audio_events,
            playback_generation: 0,
            seek_seq: 0,
            last_smtc_progress_at: None,
            prefetched_for_track_id: None,
            prepared_next_track_id: None,
            waveform_cache: std::collections::HashMap::new(),
            waveform_seq: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            queue_drag_from: None,
            queue_drag_hover: None,
            background_pixels: None,
            background_generation: 1,
            media_library,
            decoded_media: std::collections::HashMap::new(),
            video_backdrop: crate::storage::video_player::VideoBackdropPlayer::new(),
            media_input: String::new(),
            media_loading: false,
            media_menu_open_id: None,
            system_fonts: Vec::new(),
            font_path_input: String::new(),
            custom_theme_open: false,
            preset_name_input: String::new(),
            preset_import_path_input: String::new(),
            preset_sections: crate::storage::presets::PresetSections::default(),
            saved_presets,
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
            playlist_search_query: String::new(),
            local_path_input: String::new(),
            local_scanning: false,
            local_library,
            library_tab: LibraryTab::All,
            library_sort: LibrarySort::Default,
            library_search_open: false,
            library_search_query: String::new(),
            library_local_open: false,
            liked_songs: None,
            liked_loading: false,
            user_playlists: Vec::new(),
            saved_albums: Vec::new(),
            saved_artists: Vec::new(),
            library_loading: false,
            settings_tab: SettingsTab::General,
            settings_scroll_y: 0.0,
            settings_search_query: String::new(),
            theme_filter_mode: 0,
            font_filter_mode: 0,
            custom_slot_picker: None,
            custom_url_open: false,
            preset_save_open: false,
            settings_advanced_open: false,
            auth_status: AuthStatus::SignedOut,
            auth_busy: false,
            cookies_input: String::new(),
            advanced_cookies_open: false,
            yt_dlp_path_input,
            yt_dlp_status: if yt_dlp_needs_bootstrap {
                YtDlpStatus::Downloading
            } else {
                YtDlpStatus::Checking
            },
            yt_dlp_updating: false,
            audio_cache_stats: AudioCacheStats::default(),
            update_status: UpdateStatus::Idle,
            ytm_client,
            stream_resolver,
            image_cache,
            discord_rpc,
            smtc,
            smtc_events,
            tray,
            tray_events,
            toast: init_toast,
            last_toast,
            toast_seq,
            migration_report,
        };

        // Kick off a personalized wave immediately from local likes/history/playlists while
        state.refresh_tokens();
        // Enumerate installed OS fonts in background for Settings -> Font picker.
        boot_tasks.push(Task::perform(
            async {
                tokio::task::spawn_blocking(theme::fonts_mgr::enumerate_system_font_families)
                    .await
                    .unwrap_or_default()
            },
            Message::SystemFontsLoaded,
        ));
        // Preload any user-installed custom font file (.ttf/.otf) into Iced's FontSystem.
        if let Some(ref custom_font) = state.config.appearance.custom_font_file
            && let Some(paths) = SonaPaths::default_root()
            && let Some(font_path) =
                theme::fonts_mgr::safe_font_path(&paths.fonts_dir(), custom_font)
            && theme::fonts_mgr::mark_font_loaded_once(custom_font)
            && let Ok(bytes) = std::fs::read(&font_path)
        {
            boot_tasks.push(iced::font::load(bytes).map(|_| Message::Noop));
        }
        // Decode stored Media Library images/GIFs in background off the UI thread.
        if !state.media_library.items.is_empty()
            && let Some(paths) = SonaPaths::default_root()
        {
            let items = state.media_library.items.clone();
            let media_dir = paths.media_dir();
            boot_tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let mut out = Vec::with_capacity(items.len());
                        for (idx, it) in items.iter().enumerate() {
                            let gen_base = 10_000_u64.saturating_add((idx as u64) * 200);
                            if let Some(asset) =
                                crate::storage::media_library::decode_stored_media_item(
                                    it, &media_dir, gen_base,
                                )
                            {
                                out.push(asset);
                            }
                        }
                        out
                    })
                    .await
                    .unwrap_or_default()
                },
                Message::StoredMediaLoaded,
            ));
        }
        if let Some(bg_path) = state.config.appearance.background_image_path.clone() {
            let gen_id = state.background_generation;
            boot_tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::ui::shaders::glass::decode_background_image_file(
                            std::path::Path::new(&bg_path),
                            gen_id,
                        )
                    })
                    .await
                    .ok()
                    .flatten()
                },
                Message::BackgroundImageDecoded,
            ));
        }
        // Google session restoration runs in parallel (which upgrades it if cookies are active).
        if state.ytm_client.is_some() && crate::app::update::has_personal_wave_seeds(&state) {
            boot_tasks.push(crate::app::update::fetch_wave_tracks_for_mood(
                &mut state,
                WaveMood::All,
            ));
        }

        // Silent background check for GitHub Releases updates.
        boot_tasks.push(Task::perform(
            async {
                crate::updater::check_for_update()
                    .await
                    .map_err(|e| e.to_string())
            },
            |result| Message::UpdateCheckFinished {
                silent: true,
                result,
            },
        ));

        (state, Task::batch(boot_tasks))
    }

    /// Daemon boot entry point: opens the primary Sona window explicitly and tracks its `window::Id`
    /// synchronously so secondary windows (such as the AlwaysOnTop Mini-Player) stay cleanly isolated.
    pub fn boot_with_window(main_settings: window::Settings) -> (Self, Task<Message>) {
        let (mut state, boot_task) = Self::boot();
        let (main_id, open_task) = window::open(main_settings);
        state.main_window_id = Some(main_id);
        (
            state,
            Task::batch([open_task.map(Message::WindowOpened), boot_task]),
        )
    }

    pub fn lang(&self) -> Language {
        self.config.general.language
    }

    pub fn title(&self) -> String {
        match &self.queue.current {
            Some(track) => format!("{} — {} · Sona", track.title, track.artist_display()),
            None => "Sona".to_owned(),
        }
    }

    pub fn title_for(&self, id: window::Id) -> String {
        if self.mini_window_id == Some(id) {
            return match &self.queue.current {
                Some(track) => format!("{} — Sona Mini", track.title),
                None => "Sona Mini".to_owned(),
            };
        }
        self.title()
    }

    pub fn theme(&self) -> Theme {
        theme::iced_theme_from_tokens(
            format!("Sona {}", self.config.appearance.theme.label_ru()),
            self.tokens,
        )
    }

    pub fn theme_for(&self, _id: window::Id) -> Theme {
        self.theme()
    }

    pub fn scale_factor_for(&self, id: window::Id) -> f32 {
        if self.mini_window_id == Some(id) {
            return 1.0;
        }
        self.config.appearance.ui_scale.clamp(0.75, 1.25)
    }

    /// Computes resolved [`ThemeTokens`] from the active theme preset/custom definition,
    /// adaptive cover-art colors, accent preset, and glass settings.
    pub fn compute_tokens(&self) -> ThemeTokens {
        let app = &self.config.appearance;
        if app.cover_adaptive_theme {
            return ThemeTokens::from_cover_color(
                self.anim.display_accent,
                app.theme.is_light(),
                app.glass_enabled,
                app.glass_opacity,
            );
        }
        let def = if app.theme == crate::storage::config::ThemePreset::Custom {
            app.custom_theme.clone()
        } else {
            app.theme.definition()
        };
        let accent_override = match app.accent {
            crate::storage::config::AccentPreset::Monochrome => None,
            _ => Some(self.accent_color()),
        };
        def.to_tokens(accent_override, app.glass_enabled, app.glass_opacity)
    }

    /// Recomputes `self.tokens` and pushes it into the active UI-thread theme & font slots.
    pub fn refresh_tokens(&mut self) {
        self.tokens = self.compute_tokens();
        theme::set_active_tokens(self.tokens);
        theme::set_active_font_family(theme::fonts_mgr::intern_family_name(
            &self.config.appearance.font_family,
        ));
        theme::set_active_font_weight(self.config.appearance.font_weight);
        theme::set_active_card_radius(self.config.appearance.corner_style.card_radius());
    }

    /// Returns the active decoded media frame for `slot` (freezing GIFs on pause or reduce_animations).
    pub fn active_media_frame(
        &self,
        slot: crate::storage::media_library::MediaSlot,
    ) -> Option<&crate::storage::media_library::DecodedMediaFrame> {
        let item_id = self.media_library.assignments.get(&slot)?;
        let asset = self.decoded_media.get(item_id)?;
        let animate_gif = asset.is_animated()
            && !self.config.appearance.reduce_animations
            && self.config.appearance.effect_quality != crate::storage::config::EffectQuality::Off
            && (self.player.playback_state.is_playing()
                || (matches!(self.route, Route::Settings)
                    && matches!(
                        self.settings_tab,
                        SettingsTab::Appearance | SettingsTab::Custom
                    )));
        let elapsed_ms = if animate_gif {
            (self.anim.time * 1000.0).max(0.0) as u64
        } else {
            0
        };
        asset.frame_at(elapsed_ms)
    }

    /// Returns the active image handle assigned to `slot` (if any).
    pub fn active_media_handle(
        &self,
        slot: crate::storage::media_library::MediaSlot,
    ) -> Option<iced::widget::image::Handle> {
        self.active_media_frame(slot).map(|f| f.handle.clone())
    }

    /// Returns `true` when a background video is assigned and actively streaming frames.
    pub fn is_video_backdrop_playing(&self) -> bool {
        if !self.window_visible
            || self.config.appearance.reduce_animations
            || self.config.appearance.effect_quality == crate::storage::config::EffectQuality::Off
        {
            return false;
        }
        let mode_uses_bg = matches!(
            self.config.appearance.background_mode,
            crate::storage::config::BackgroundMode::Image
        ) || self.config.appearance.glass_enabled;
        if !mode_uses_bg {
            return false;
        }
        self.media_library
            .assignments
            .get(&crate::storage::media_library::MediaSlot::Background)
            .and_then(|id| self.decoded_media.get(id))
            .is_some_and(|asset| asset.is_video())
    }

    /// Synchronizes the dedicated streaming video decoder thread with the active background slot
    /// and window/animation visibility (sleeping at 0% CPU whenever paused or hidden).
    pub fn sync_video_backdrop(&mut self) {
        let bg_video = self
            .media_library
            .assignments
            .get(&crate::storage::media_library::MediaSlot::Background)
            .and_then(|id| {
                let asset = self.decoded_media.get(id)?;
                let path = asset.video_path.clone()?;
                let initial = asset.frames.first().map(|f| f.pixels.clone());
                Some((id.clone(), path, initial))
            });
        if let Some((id, path, initial)) = bg_video {
            let playing = self.is_video_backdrop_playing();
            self.video_backdrop.sync_source(&id, path, initial, playing);
        } else {
            self.video_backdrop.stop();
        }
    }

    /// Returns the active background RGBA pixels (prioritizing live video and `MediaSlot::Background` over legacy path).
    pub fn active_background_pixels(
        &self,
    ) -> Option<Arc<crate::ui::shaders::glass::BackgroundPixels>> {
        if let Some(bg_id) = self
            .media_library
            .assignments
            .get(&crate::storage::media_library::MediaSlot::Background)
            && let Some(asset) = self.decoded_media.get(bg_id)
            && asset.is_video()
        {
            if let Some(live) = self.video_backdrop.latest_frame() {
                return Some(live);
            }
            if let Some(preview) = asset.frames.first() {
                return Some(preview.pixels.clone());
            }
        }
        if let Some(frame) =
            self.active_media_frame(crate::storage::media_library::MediaSlot::Background)
        {
            return Some(frame.pixels.clone());
        }
        self.background_pixels.clone()
    }

    /// Returns cached RGBA pixels for the currently playing track's cover art so frosted glass
    /// mode can run real GPU Dual-Kawase blur behind panels even without a custom wallpaper.
    pub fn current_cover_backdrop_pixels(
        &self,
    ) -> Option<Arc<crate::ui::shaders::glass::BackgroundPixels>> {
        let url = self
            .queue
            .current
            .as_ref()
            .and_then(|tr| tr.best_thumbnail_url())?;
        self.image_cache.peek_backdrop_pixels(url)
    }

    /// Current smoothly interpolated ambient accent color (tracks selected preset or album artwork).
    pub fn accent_color(&self) -> Color {
        self.anim.accent_color()
    }

    /// Smoothly animated sidebar width in logical pixels (`224px` <-> `66px`).
    pub fn sidebar_width(&self) -> f32 {
        self.anim.sidebar.interpolate(
            layout::SIDEBAR_WIDTH,
            layout::SIDEBAR_COLLAPSED_WIDTH,
            self.anim.now,
        )
    }

    /// Returns `true` if track is currently liked (authoritative across YouTube Music & local likes).
    pub fn is_track_liked(&self, track: &Track) -> bool {
        self.liked_track_ids.contains(&track.id)
    }

    /// Updates `target_accent` according to the user's chosen `AccentPreset`:
    /// - Fixed accent presets transition smoothly to their exact color
    /// - `DynamicCover` tracks the active track's album artwork palette (falling back to theme hint)
    pub fn sync_accent_from_current_track(&mut self) {
        let app = &self.config.appearance;
        if app.cover_adaptive_theme
            || app.accent == crate::storage::config::AccentPreset::DynamicCover
        {
            if let Some(url) = self
                .queue
                .current
                .as_ref()
                .and_then(|t| t.best_thumbnail_url())
                && let Some(rgb) = self.image_cache.peek_accent(url)
            {
                self.anim.target_accent = rgb;
                self.refresh_tokens();
                return;
            }
            self.anim.target_accent = app.theme.hint_accent_rgb();
            self.refresh_tokens();
            return;
        }
        if app.accent == crate::storage::config::AccentPreset::Monochrome {
            self.anim.target_accent = app.theme.hint_accent_rgb();
            self.refresh_tokens();
            return;
        }
        if let Some(fixed) = app.accent.fixed_rgb() {
            self.anim.target_accent = fixed;
            self.refresh_tokens();
            return;
        }
        self.anim.target_accent = app.theme.hint_accent_rgb();
        self.refresh_tokens();
    }

    /// Effective volume target (`0.0` when muted) used by smooth volume animation.
    pub fn effective_volume(&self) -> f32 {
        if self.player.muted {
            0.0
        } else {
            self.player.volume.clamp(0.0, 1.0)
        }
    }

    /// Authoritative boolean targets for every animated toggle switch in the interface.
    pub fn toggle_targets(&self) -> ToggleTargets {
        let (room_guest_queue, room_collaborative) = match &self.room.state {
            Some(st) => (st.settings.allow_guest_queue, st.settings.collaborative),
            None => (self.room.allow_guest_queue, self.config.rooms.collaborative),
        };
        ToggleTargets {
            eq_enabled: self.config.equalizer.enabled,
            room_guest_queue,
            room_collaborative,
            continue_where_left_off: self.config.general.continue_where_left_off,
            auto_update_yt_dlp: self.config.general.auto_update_yt_dlp,
            loudness_normalization: self.config.audio.loudness_normalization,
            sinc_resampler: self.config.audio.sinc_resampler,
            true_peak_limiter: self.config.audio.true_peak_limiter,
            prefer_native_sample_rate: self.config.audio.prefer_native_sample_rate,
            prefer_local_lossless: self.config.audio.prefer_local_lossless,
            use_ytm_premium_cookies: self.config.audio.use_ytm_premium_cookies,
            smtc_enabled: self.config.integrations.smtc_enabled,
            discord_rpc_enabled: self.config.integrations.discord_rpc_enabled,
            tray_enabled: self.config.integrations.tray_enabled,
            hide_to_tray_on_close: self.config.general.hide_to_tray_on_close,
            reduce_animations: self.config.appearance.reduce_animations,
            show_tracks_listened: self.config.appearance.show_tracks_listened,
            lyrics_centered: self.config.appearance.lyrics_centered,
            lyrics_active_pill: self.config.appearance.lyrics_active_pill,
            cover_adaptive_theme: self.config.appearance.cover_adaptive_theme,
            glass_enabled: self.config.appearance.glass_enabled,
            cover_visualizer_enabled: self.config.appearance.cover_visualizer_enabled,
            particle_parallax: self.config.appearance.particle_parallax,
            artist_avatars: self.config.appearance.show_artist_avatars,
        }
    }

    /// Opacity (`0.0..=1.0`) for auto-hiding service controls in fullscreen player & lyrics.
    pub fn fullscreen_controls_opacity(&self) -> f32 {
        if self.lyrics_import_open || self.config.appearance.reduce_animations {
            return 1.0;
        }
        let idle_secs = self
            .anim
            .now
            .saturating_duration_since(self.fullscreen_last_mouse_at)
            .as_secs_f32();
        if idle_secs <= 2.4 {
            1.0
        } else {
            (1.0 - (idle_secs - 2.4) / 0.45).clamp(0.0, 1.0)
        }
    }

    /// Returns cached decoded waveform peaks for the currently active track, if already extracted.
    pub fn current_waveform_peaks(&self) -> Option<&[f32]> {
        let id = self.queue.current.as_ref()?.id.as_str();
        self.waveform_cache.get(id).map(Vec::as_slice)
    }

    /// Returns `true` strictly when an animation, real-time playback visual, or loading indicator
    /// actively needs display frames. Drops cleanly to `false` (~0% idle GUI CPU!) when hidden in
    /// tray, paused with settled transitions, or idling on Home.
    pub fn needs_animation_frames(&self) -> bool {
        if !self.window_visible && self.mini_window_id.is_none() {
            return false;
        }
        if self.player.playback_state.is_playing() {
            return true;
        }
        // Smoothly flatten wavy / equalizer seek bars to rest after pausing, then drop to 0% CPU.
        if self.anim.seek_bar_play_blend > 0.004 {
            return true;
        }
        // Keep decaying visualizer bars smoothly down to rest after pause/stop, then settle to 0% CPU.
        if !self.visualizer.is_settled() {
            return true;
        }
        if self.anim.has_active_transitions(
            &self.config.equalizer.bands,
            self.config.equalizer.preamp_db,
            self.effective_volume(),
            self.toggle_targets(),
        ) {
            return true;
        }
        // Only run pulse animations while a visible loading spinner is actively shown.
        if matches!(
            self.player.playback_state,
            PlaybackState::Loading | PlaybackState::Buffering
        ) {
            return true;
        }
        if self.lyrics_open
            && !self.config.appearance.reduce_animations
            && self
                .anim
                .now
                .saturating_duration_since(self.fullscreen_last_mouse_at)
                .as_secs_f32()
                <= 2.95
        {
            return true;
        }
        if self.lyrics_open
            && self.fs_side_panel == FullscreenSidePanel::Lyrics
            && (self.lyrics_loading_for.is_some() || self.lyrics_needs_initial_scroll)
        {
            return true;
        }
        if self.rooms_open && (self.room.connecting || !self.room.reactions.is_empty()) {
            return true;
        }
        // Keep display frames flowing smoothly while a live background video is playing.
        if self.is_video_backdrop_playing() {
            return true;
        }
        // Tick animated GIFs only when visible, effects enabled, and either playing or previewing in Settings.
        if !self.config.appearance.reduce_animations
            && self.config.appearance.effect_quality != crate::storage::config::EffectQuality::Off
            && matches!(self.route, Route::Settings)
            && matches!(
                self.settings_tab,
                SettingsTab::Appearance | SettingsTab::Custom
            )
            && self
                .media_library
                .assignments
                .values()
                .any(|id| self.decoded_media.get(id).is_some_and(|a| a.is_animated()))
        {
            return true;
        }
        if (matches!(self.route, Route::Home) && (self.home_loading || self.wave_loading))
            || (matches!(self.route, Route::Search) && self.search_loading)
            || (matches!(
                self.route,
                Route::Playlist { .. } | Route::Album { .. } | Route::Artist { .. }
            ) && self.detail_loading)
            || (matches!(self.route, Route::Library) && self.local_scanning)
        {
            return true;
        }
        false
    }

    /// Persists the current queue/position snapshot off-thread when `continue_where_left_off` is on.
    pub fn save_session_in_background(&self) {
        if !self.config.general.continue_where_left_off {
            return;
        }
        PlaybackSession::from_state(
            &self.queue,
            self.player.position,
            self.player.playback_speed,
        )
        .save_in_background();
    }

    /// Shows a transient toast with smooth entrance animation and returns a one-shot async dismiss
    /// task (avoiding unnecessary 60 FPS ticking during the toast's static display window).
    pub fn show_toast_task(&mut self, message: impl Into<String>, is_error: bool) -> Task<Message> {
        let toast = Toast {
            message: message.into(),
            is_error,
        };
        let now = Instant::now();
        self.anim.now = now;
        self.anim.toast.go_mut(true, now);
        self.toast = Some(toast.clone());
        self.last_toast = Some(toast);
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        let ttl = if is_error {
            Duration::from_secs(6)
        } else {
            Duration::from_millis(3400)
        };
        Task::perform(
            async move {
                tokio::time::sleep(ttl).await;
                seq
            },
            Message::AutoDismissToast,
        )
    }

    pub fn show_toast(&mut self, message: impl Into<String>, is_error: bool) {
        let toast = Toast {
            message: message.into(),
            is_error,
        };
        let now = Instant::now();
        self.anim.now = now;
        self.anim.toast.go_mut(true, now);
        self.toast = Some(toast.clone());
        self.last_toast = Some(toast);
        self.toast_seq = self.toast_seq.wrapping_add(1);
    }
}
