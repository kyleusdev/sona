use std::time::Duration;

use iced::{Size, window};

use crate::audio::commands::AudioEvent;
use crate::audio::eq::EqPreset;
use crate::integrations::smtc::SmtcAction;
use crate::integrations::tray::TrayAction;
use crate::playlists::importer::ImportEvent;
use crate::rooms::RoomEvent;
use crate::ytm::auth::{AuthStatus, PendingOAuthDevice};
use crate::ytm::lyrics::LyricsData;
use crate::ytm::models::{
    Album, ArtistDetail, HomeSection, Playlist, SearchResults, SearchTab, Track,
};

/// Top-level navigation views in the main content area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    Search,
    Library,
    LikedSongs,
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
    // Navigation & layout
    Navigate(Route),
    FocusSearch,
    ClearSearch,
    ToggleSidebar,
    ToggleQueueDrawer,
    ToggleLyrics,
    ToggleEqModal,
    ToggleRoomsModal,
    CloseOverlays,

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

    // Local audio files (Phase 6)
    LocalPathInputChanged(String),
    ScanLocalPathSubmit,
    LocalFilesScanned(Result<Vec<Track>, String>),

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

    // Listening Rooms (Phase 4)
    RoomDisplayNameChanged(String),
    RoomServerUrlChanged(String),
    RoomJoinCodeChanged(String),
    RoomCreateClicked,
    RoomCreated(Result<String, String>),
    RoomJoinClicked,
    RoomLeaveClicked,
    RoomCloseClicked,
    RoomSyncRequest,
    RoomCopyCode,
    RoomToggleCollaborative(bool),
    RoomToggleGuestQueue(bool),
    RoomChatInputChanged(String),
    RoomChatSubmit,
    RoomEvent(RoomEvent),

    // Equalizer (Phase 3)
    ToggleEqEnabled(bool),
    SelectEqPreset(EqPreset),
    EqBandChanged {
        band: usize,
        gain_db: f32,
    },
    ResetEq,

    // Synced Lyrics (Phase 2 & 4)
    RetryLyrics,
    LyricsScrolled(f32),
    ResumeLyricsAutoScroll,
    LyricsLoaded {
        track_id: String,
        result: Result<LyricsData, String>,
    },

    // Playback controls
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
    LikedSongsLoaded(Result<Playlist, String>),
    SavedPlaylistsLoaded(Result<Vec<Playlist>, String>),
    SavedAlbumsLoaded(Result<Vec<Album>, String>),

    // Settings (Phase 5)
    YtDlpPathInputChanged(String),
    ApplyYtDlpPath,
    YtDlpProbeResult(Result<String, String>),
    ToggleDiscordRpc(bool),
    ToggleSmtc(bool),
    ToggleTray(bool),
    ToggleHideToTrayOnClose(bool),
    ToggleContinueWhereLeftOff(bool),
    ClearImageCache,
    ImageCacheCleared(usize),

    // Backend & native Windows events (Phase 3 & 6)
    AudioEvent(AudioEvent),
    SmtcEvent(SmtcAction),
    TrayEvent(TrayAction),
    WindowOpened(window::Id),
    WindowHwndReady(Option<usize>),
    WindowResized(Size),
    WindowCloseRequested(window::Id),
    QuitApp,

    // Notifications / toasts
    DismissToast,
    Noop,
}
