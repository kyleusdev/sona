use std::path::PathBuf;
use std::time::{Duration, Instant};

use iced::{Size, window};

use crate::app::state::{
    FullscreenSidePanel, LibraryTab, RoomTab, SettingsTab, SourceFilter, WaveMood,
};
use crate::audio::commands::{AudioEvent, LoudnessTarget};
use crate::audio::eq::EqPreset;
use crate::audio::visualizer::VisualizerMode;
use crate::connect::ConnectEvent;
use crate::integrations::smtc::SmtcAction;
use crate::integrations::tray::TrayAction;
use crate::playlists::importer::ImportEvent;
use crate::rooms::RoomEvent;
use crate::storage::config::{
    AccentPreset, AudioCachePreset, BackgroundMode, CornerStyle, CoverShape, EffectQuality,
    HeroWaveStyle, Language, NavMode, NavPosition, PlayerDockStyle, PlayerStyle, PlayerTitleAlign,
    QueuePosition, SeekBarStyle, ThemePreset,
};
use crate::updater::{ReleaseInfo, UpdateDownloadEvent};
use crate::ytm::auth::{AuthStatus, PendingOAuthDevice};
use crate::ytm::lyrics::LyricsEntry;
use crate::ytm::models::{
    Album, Artist, ArtistDetail, HomeSection, Playlist, SearchResults, SearchTab, Track,
};
use crate::ytm::resolver::{AudioCacheStats, YtDlpUpdateOutcome};

/// Top-level navigation views in the main content area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    Search,
    Library,
    LikedSongs,
    History,
    Playlist { id: String, title: String },
    Album { id: String, title: String },
    Artist { id: String, name: String },
    SyncedPlaylist { id: String },
    Queue,
    Settings,
}

/// Global Elm/MVU message enum decoupling UI widgets from async backend tasks and system events.
#[derive(Debug, Clone)]
pub enum Message {
    // 60 FPS Animation & Visual Interpolation Frame Tick
    Tick(Instant),

    // Navigation & layout
    Navigate(Route),
    NavigateBack,
    NavigateForward,
    FocusSearch,
    ClearSearch,
    SourceFilterSelected(SourceFilter),
    SourceSlideDrag(f32),
    SourceSlideRelease(SourceFilter),
    ToggleSidebar,
    ToggleSidebarPlaylists,
    ToggleQueueDrawer,
    ToggleLyrics,
    OpenFullscreenNowPlaying,
    OpenFullscreenLyrics,
    OpenFullscreenQueue,
    SetFullscreenPanel(FullscreenSidePanel),
    FullscreenMouseMoved,
    ToggleEqModal,
    ToggleRoomsModal,
    ToggleConnectModal,
    CloseOverlays,

    // Home "Моя волна" & Quick Picks interactivity
    PlayMyWave,
    PlayWaveTrack {
        start_index: usize,
    },
    AddWaveToQueue,
    ToggleWaveConfig,
    WaveMoodSelected(WaveMood),
    WaveLanguageSelected(crate::ytm::client::WaveLanguageFilter),
    WaveMoodSlideDrag(f32),
    WaveMoodSlideRelease(WaveMood),
    WavePageStep(i32),
    QuickPicksPageStep(i32),

    // Track Context Menu popover
    OpenTrackMenu(Track),
    CloseTrackMenu,
    ToggleContextMenuPlaylists,

    // Frameless window controls
    WindowDragOrMaximize,
    WindowDragResize(window::Direction),
    WindowMinimize,
    WindowToggleMaximize,
    WindowMaximizedChanged(bool),
    WindowCloseButtonPressed,

    // Home / Quick Picks
    RefreshHome,
    HomeLoaded(Result<Vec<HomeSection>, String>),
    WaveTracksLoaded {
        seq: u64,
        result: Result<crate::ytm::client::WaveGenerationOutput, String>,
    },
    DislikeTrack(Track),
    NextTrackAudioReady {
        track_id: String,
        path: PathBuf,
    },
    WaveformLoaded {
        track_id: String,
        peaks: Option<Vec<f32>>,
    },

    // Debounced Search
    SearchInputChanged(String),
    SearchDebounced(u64),
    SearchTabSelected(SearchTab),
    SearchSubmit,
    SearchCompleted {
        query: String,
        tab: SearchTab,
        seq: u64,
        result: Result<SearchResults, String>,
    },

    // Detail views (Playlist / Album / Artist)
    OpenPlaylist {
        id: String,
        title: String,
    },
    PlaylistLoaded {
        id: String,
        result: Result<Playlist, String>,
    },
    OpenAlbum {
        id: String,
        title: String,
    },
    AlbumLoaded {
        id: String,
        result: Result<Album, String>,
    },
    OpenArtist {
        id: String,
        name: String,
    },
    ArtistLoaded {
        id: String,
        result: Result<ArtistDetail, String>,
    },

    // Cover Art Cache & Blurred Lyrics Backdrop
    ImageLoaded {
        url: String,
        ok: bool,
    },
    BackdropBlurred {
        url: String,
        ok: bool,
    },

    // Local audio files & library management (Phase 6)
    LocalPathInputChanged(String),
    ScanLocalPathSubmit,
    LocalFilesScanned(Result<Vec<Track>, String>),
    PlayLocalTrack {
        start_index: usize,
    },
    RemoveLocalTrack(String),
    PruneMissingLocalFiles,
    OpenLocalAlbum(Album),
    PlaySearchSong {
        start_index: usize,
    },
    PlayLibrarySearchTrack {
        start_index: usize,
    },
    FileDropped(PathBuf),

    // Auth & utility helpers
    CopyText(String),
    OpenExternalUrl(String),
    ToggleAdvancedCookies,

    // Unified playlists (Sona)
    OpenPlaylistModal,
    ClosePlaylistModal,
    PlaylistModalTabSelected(crate::app::state::PlaylistModalTab),
    PlaylistUrlChanged(String),
    PlaylistNameChanged(String),
    PlaylistImportSubmit,
    CancelPlaylistImport,
    PlaylistCreateLocal,
    PlaylistImportEvent(ImportEvent),
    OpenSyncedPlaylist(String),
    SyncPlaylist(String),
    DeletePlaylist(String),
    AddTrackToPlaylist {
        playlist_id: String,
        track: Track,
    },
    RemoveTrackFromPlaylist {
        playlist_id: String,
        index: usize,
    },
    PlaylistSearchChanged(String),
    ClearPlaylistSearch,

    // Listening Rooms (Phase 4)
    RoomDisplayNameChanged(String),
    RoomNameChanged(String),
    RoomServerUrlChanged(String),
    RoomJoinCodeChanged(String),
    RoomTabSelected(RoomTab),
    ToggleRoomSettings,
    ToggleRoomServerConfig,
    RoomCreateClicked,
    RoomCreated(Result<String, String>),
    RoomJoinClicked,
    RoomCancelConnect,
    RoomLeaveClicked,
    RoomCloseClicked,
    RoomSyncRequest,
    RoomCopyCode,
    RoomToggleCollaborative(bool),
    RoomToggleGuestQueue(bool),
    RoomAddTrackToQueue(Track),
    RoomPlayQueueItem(usize),
    RoomRemoveQueueIndex(usize),
    RoomMoveQueueItem {
        from: usize,
        to: usize,
    },
    RoomClearQueue,
    RoomTransferHost(String),
    RoomChatInputChanged(String),
    RoomChatSubmit,
    RoomReaction(&'static str),
    RoomEvent(u64, RoomEvent),

    // Sona Connect (Spotify Connect-style multi-device control & handoff)
    ConnectPairKeyInputChanged(String),
    ConnectDeviceNameChanged(String),
    ConnectGeneratePairKey,
    ConnectPairKeyGenerated(Result<String, String>),
    ConnectJoinClicked,
    ConnectJoinLanPeer(String),
    ToggleConnectManualKey,
    ConnectDisconnectClicked,
    ConnectCopyKey,
    ConnectTransferToDevice(String),
    ConnectRemoteCommand(String),
    ConnectRemoteVolume(f32),
    ConnectEvent(u64, ConnectEvent),

    // Equalizer & Sound Panel (Phase 3 & Stage 9)
    ToggleEqEnabled(bool),
    SelectEqPreset(EqPreset),
    EqBandChanged {
        band: usize,
        gain_db: f32,
    },
    EqPreampChanged(f32),
    ResetEq,
    SelectVisualizerMode(VisualizerMode),
    ToggleEqViewMode,
    EqPresetNameChanged(String),
    SaveCustomEqPreset,
    SelectCustomEqPreset(String),
    DeleteCustomEqPreset(String),
    SelectSpatialMode(crate::audio::commands::SpatialMode),
    SelectReverbPreset(crate::audio::commands::ReverbPreset),
    ToggleRememberTrackSound,

    // Synced Lyrics (Phase 2 & 4)
    RetryLyrics,
    LyricsScrolled {
        relative_y: f32,
        scrollable_height: f32,
    },
    QueueScrolled {
        relative_y: f32,
    },
    ResumeLyricsAutoScroll,
    CopyCurrentLyrics,
    LyricsOffsetAdjust(i64),
    LyricsOffsetReset,
    ToggleLyricsWordHighlight,
    ToggleLyricsImportPanel,
    LyricsImportInputChanged(String),
    LyricsImportSubmit,
    LyricsLoaded {
        track_id: String,
        result: Result<LyricsEntry, String>,
    },

    // Playback controls
    SetPlaybackSpeed(f32),
    CyclePlaybackSpeed,
    PlayTrack(Track),
    PlayTrackList {
        tracks: Vec<Track>,
        start_index: usize,
        shuffle: bool,
    },
    PlayActiveCollection {
        start_index: usize,
        shuffle: bool,
    },
    PlayFilteredCollectionTrack {
        track_id: String,
    },
    AddActiveCollectionToQueue,
    ShowMoreTracks,
    StreamResolved {
        track_id: String,
        generation: u64,
        result: Result<String, String>,
    },
    TogglePlayPause,
    NextTrack,
    PreviousTrack,
    ToggleShuffle,
    CycleRepeat,
    ToggleLikeCurrent,
    ToggleLikeTrack(String),
    YtmLikeSyncFinished {
        track: Track,
        liked: bool,
        result: Result<(), String>,
    },
    SeekPreview(f32),
    SeekCommit,
    SeekTo(Duration),
    SeekRelative(i64),
    VolumeChanged(f32),
    VolumeStep(f32),
    ToggleMute,

    // Queue management
    AddToQueue(Track),
    AddTracksToQueue(Vec<Track>),
    PlayNext(Track),
    JumpToQueueIndex(usize),
    MoveQueueItem {
        from: usize,
        to: usize,
    },
    RemoveFromQueue(usize),
    ClearQueue,
    StartQueueDrag(usize),
    HoverQueueDrag(usize),
    CommitQueueDrag,

    // Auth & Library (Phase 5)
    AuthRestored(AuthStatus),
    CookiesInputChanged(String),
    ImportCookiesSubmit,
    CookiesImported(Result<AuthStatus, String>),
    StartGoogleWebLogin,
    GoogleWebLoginCompleted(Result<AuthStatus, String>),
    StartOAuthDeviceFlow,
    OAuthCodeReceived(Result<PendingOAuthDevice, String>),
    OAuthCompleted(Result<AuthStatus, String>),
    SignOut,
    SignedOut(AuthStatus),
    RefreshLibrary,
    SelectLibraryTab(LibraryTab),
    CycleLibrarySort,
    ToggleLibrarySearch,
    LibrarySearchChanged(String),
    ToggleLibraryLocalPanel,
    LikedSongsLoaded(Result<Playlist, String>),
    SavedPlaylistsLoaded(Result<Vec<Playlist>, String>),
    SavedAlbumsLoaded(Result<Vec<Album>, String>),
    SavedArtistsLoaded(Result<Vec<Artist>, String>),

    // Settings (Phase 5)
    SelectSettingsTab(SettingsTab),
    SettingsScrolled(f32),
    SettingsSearchChanged(String),
    SelectThemeFilter(u8),
    SelectFontFilter(u8),
    SelectUiScale(f32),
    ToggleCustomSlotPicker(crate::storage::media_library::MediaSlot),
    ToggleCustomUrlInput,
    TogglePresetSavePanel,
    BrowseMediaFile(Option<crate::storage::media_library::MediaSlot>),
    MediaFilePicked {
        path: Option<String>,
        auto_slot: Option<crate::storage::media_library::MediaSlot>,
    },
    BrowseFontFile,
    FontFilePicked(Option<String>),
    BrowseImportPresetFile,
    ImportPresetFilePicked(Option<String>),
    BrowseExportPresetFile,
    ExportPresetFilePicked(Option<String>),
    ToggleMiniPlayerCompact(bool),
    ToggleMiniPlayerRounded(bool),
    SelectMiniPlayerAnchor(u8),
    SetMiniPlayerOpacity(f32),
    SetMiniPlayerWidth(f32),
    ToggleSettingsAdvanced,
    OpenDataFolder,
    SelectLanguage(Language),
    YtDlpPathInputChanged(String),
    ApplyYtDlpPath,
    DownloadYtDlp,
    YtDlpProbeResult(Result<String, String>),
    ToggleAutoUpdateYtDlp(bool),
    CheckYtDlpUpdate {
        silent: bool,
    },
    YtDlpUpdateFinished {
        silent: bool,
        result: Result<YtDlpUpdateOutcome, String>,
    },
    ToggleDiscordRpc(bool),
    ToggleSmtc(bool),
    ToggleTray(bool),
    ToggleHideToTrayOnClose(bool),
    ToggleContinueWhereLeftOff(bool),
    ToggleSincResampler(bool),
    ToggleTruePeakLimiter(bool),
    TogglePreferNativeSampleRate(bool),
    TogglePreferLocalLossless(bool),
    ToggleUseYtmPremiumCookies(bool),
    ToggleLoudnessNormalization(bool),
    SelectLoudnessTarget(LoudnessTarget),
    SelectAudioCachePreset(AudioCachePreset),
    ClearAudioCache,
    AudioCacheCleared(usize),
    AudioCacheStatsLoaded(AudioCacheStats),
    SelectThemePreset(ThemePreset),
    SelectAccentPreset(AccentPreset),
    SelectSeekBarStyle(SeekBarStyle),
    SeekBarHoverChanged(bool),
    SeekPreviewEntered(SeekBarStyle),
    SeekPreviewExited(SeekBarStyle),
    SelectHeroWaveStyle(HeroWaveStyle),
    SelectCornerStyle(CornerStyle),
    SelectNavMode(NavMode),
    SelectNavPosition(NavPosition),
    OpenAccountSettings,
    SelectPlayerStyle(PlayerStyle),
    SelectPlayerTitleAlign(PlayerTitleAlign),
    ToggleShowArtistAvatars(bool),
    SelectCoverShape(CoverShape),
    SelectQueuePosition(QueuePosition),
    ToggleShowTracksListened(bool),
    ToggleLyricsCentered(bool),
    ToggleLyricsActivePill(bool),
    SelectPlayerDockStyle(PlayerDockStyle),
    ToggleReduceAnimations(bool),
    SelectEffectQuality(EffectQuality),
    ToggleCoverAdaptiveTheme(bool),
    SelectBackgroundMode(BackgroundMode),
    SetBackgroundDim(f32),
    SetBackgroundBlur(f32),
    ToggleGlassEnabled(bool),
    SetGlassOpacity(f32),
    SetGlassBlur(f32),
    BackgroundImageDecoded(Option<std::sync::Arc<crate::ui::shaders::glass::BackgroundPixels>>),

    // Stage 7: Custom Theme Editor, Fonts, Media Library & Appearance Presets
    ToggleCustomThemeEditor,
    CustomThemeColorChanged {
        field: &'static str,
        channel: usize,
        value: u8,
    },
    ToggleCustomThemeLight(bool),
    SelectFontFamily(String),
    SelectFontWeight(u16),
    SelectNunitoRoundedBold,
    FontPathInputChanged(String),
    LoadCustomFontSubmit,
    CustomFontLoaded(Result<(String, String, Vec<u8>), String>),
    SystemFontsLoaded(Vec<String>),
    MediaInputChanged(String),
    AddMediaSubmit,
    MediaIngested {
        result: Result<
            (
                crate::storage::media_library::MediaItem,
                crate::storage::media_library::DecodedMediaAsset,
            ),
            String,
        >,
        auto_slot: Option<crate::storage::media_library::MediaSlot>,
    },
    StoredMediaLoaded(Vec<crate::storage::media_library::DecodedMediaAsset>),
    ToggleMediaItemMenu(String),
    AssignMediaToSlot {
        item_id: String,
        slot: crate::storage::media_library::MediaSlot,
    },
    ClearMediaSlot(crate::storage::media_library::MediaSlot),
    DeleteMediaItem(String),
    PresetNameChanged(String),
    PresetImportPathChanged(String),
    TogglePresetSection(&'static str),
    SavePresetSubmit,
    ApplySavedPreset(usize),
    ExportPresetSubmit,
    ImportPresetSubmit,
    DeleteSavedPreset(usize),

    // Stage 8: Particles, Visualizers, 3D Carousel & AlwaysOnTop Mini-Player
    SelectParticleMode(crate::storage::config::ParticleMode),
    SetParticleDensity(f32),
    ToggleParticleParallax(bool),
    SelectVisualizerStyle(crate::storage::config::VisualizerStyle),
    ToggleCoverVisualizer(bool),
    ToggleQueueCarouselMode,
    ToggleMiniPlayer,
    CloseMiniPlayer,
    FocusMainWindow,
    MiniWindowDrag,

    ResetAppearance,
    ClearImageCache,
    ImageCacheCleared(usize),

    // Auto-updater (GitHub Releases)
    CheckForUpdates {
        silent: bool,
    },
    UpdateCheckFinished {
        silent: bool,
        result: Result<Option<ReleaseInfo>, String>,
    },
    StartAppUpdate,
    AppUpdateDownloadEvent {
        version: String,
        event: UpdateDownloadEvent,
    },

    // Backend & native Windows events (Phase 3 & 6)
    AudioEvent(AudioEvent),
    SmtcEvent(SmtcAction),
    TrayEvent(TrayAction),
    WindowOpened(window::Id),
    WindowHwndReady(Option<usize>),
    WindowResized(window::Id, Size),
    WindowCloseRequested(window::Id),
    QuitApp,

    // Notifications / toasts
    DismissToast,
    AutoDismissToast(u64),
    Noop,
}
