mod connect;
mod lyrics;
mod navigation;
mod playback;
mod playlists;
mod rooms;
mod search_library;
mod settings;
mod wave;

use std::time::{Duration, Instant};

use iced::widget::scrollable;
use iced::{Task, widget};

use crate::app::message::Message;
use crate::app::state::{AppState, FullscreenSidePanel, lyrics_scrollable_id};
use crate::audio::commands::PlaybackState;

pub use playback::filter_collection_tracks;
pub use search_library::{merged_liked_tracks, search_local_library};
pub use wave::{collect_wave_tracks, fetch_wave_tracks_for_mood, has_personal_wave_seeds};

/// Pure MVU state transitions + async `Task` dispatching.
pub fn update(state: &mut AppState, message: Message) -> Task<Message> {
    let prev_toast_seq = state.toast_seq;
    let task = update_inner(state, message);
    navigation::sync_nav_indicator(state);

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

pub(super) fn update_inner(state: &mut AppState, message: Message) -> Task<Message> {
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
                | Message::PlayFilteredCollectionTrack { .. }
                | Message::PreviousTrack
                | Message::JumpToQueueIndex(_)
                | Message::SeekTo(_)
                | Message::SeekPreview(_)
        )
    {
        state.show_toast(
            crate::app::i18n::t(
                state.lang(),
                "Управление воспроизведением сейчас недоступно",
                "Playback controls are currently unavailable in this room",
            ),
            false,
        );
        return Task::none();
    }

    match message {
        Message::Tick(now) => handle_tick(state, now),

        // Navigation, layout, overlays, frameless window & file drop
        msg @ (Message::Navigate(_)
        | Message::NavigateBack
        | Message::NavigateForward
        | Message::FocusSearch
        | Message::ClearSearch
        | Message::SourceFilterSelected(_)
        | Message::SourceSlideDrag(_)
        | Message::SourceSlideRelease(_)
        | Message::ToggleSidebar
        | Message::ToggleSidebarPlaylists
        | Message::ToggleQueueDrawer
        | Message::ToggleLyrics
        | Message::OpenFullscreenNowPlaying
        | Message::OpenFullscreenLyrics
        | Message::OpenFullscreenQueue
        | Message::SetFullscreenPanel(_)
        | Message::FullscreenMouseMoved
        | Message::ToggleEqModal
        | Message::ToggleRoomsModal
        | Message::CloseOverlays
        | Message::OpenTrackMenu(_)
        | Message::CloseTrackMenu
        | Message::ToggleContextMenuPlaylists
        | Message::WindowDragOrMaximize
        | Message::WindowDragResize(_)
        | Message::WindowMinimize
        | Message::WindowToggleMaximize
        | Message::WindowMaximizedChanged(_)
        | Message::WindowCloseButtonPressed
        | Message::WindowOpened(_)
        | Message::WindowHwndReady(_)
        | Message::WindowResized(_, _)
        | Message::WindowCloseRequested(_)
        | Message::ToggleMiniPlayer
        | Message::CloseMiniPlayer
        | Message::FocusMainWindow
        | Message::MiniWindowDrag
        | Message::QuitApp
        | Message::FileDropped(_)
        | Message::CopyText(_)
        | Message::OpenExternalUrl(_)
        | Message::ToggleAdvancedCookies) => navigation::handle(state, msg),

        // Home "Моя волна" & Quick Picks
        msg @ (Message::PlayMyWave
        | Message::PlayWaveTrack { .. }
        | Message::AddWaveToQueue
        | Message::ToggleWaveConfig
        | Message::WaveMoodSelected(_)
        | Message::WaveLanguageSelected(_)
        | Message::WaveMoodSlideDrag(_)
        | Message::WaveMoodSlideRelease(_)
        | Message::WavePageStep(_)
        | Message::QuickPicksPageStep(_)
        | Message::WaveTracksLoaded { .. }
        | Message::DislikeTrack(_)) => wave::handle(state, msg),

        // Unified synced & local playlists
        msg @ (Message::OpenPlaylistModal
        | Message::ClosePlaylistModal
        | Message::PlaylistModalTabSelected(_)
        | Message::PlaylistUrlChanged(_)
        | Message::PlaylistNameChanged(_)
        | Message::PlaylistImportSubmit
        | Message::CancelPlaylistImport
        | Message::PlaylistCreateLocal
        | Message::PlaylistImportEvent(_)
        | Message::OpenSyncedPlaylist(_)
        | Message::SyncPlaylist(_)
        | Message::DeletePlaylist(_)
        | Message::AddTrackToPlaylist { .. }
        | Message::RemoveTrackFromPlaylist { .. }
        | Message::PlaylistSearchChanged(_)
        | Message::ClearPlaylistSearch) => playlists::handle(state, msg),

        // Home feed, search, detail views, local library, auth & cover cache
        msg @ (Message::RefreshHome
        | Message::HomeLoaded(_)
        | Message::SearchInputChanged(_)
        | Message::SearchDebounced(_)
        | Message::SearchTabSelected(_)
        | Message::SearchSubmit
        | Message::SearchCompleted { .. }
        | Message::OpenPlaylist { .. }
        | Message::PlaylistLoaded { .. }
        | Message::OpenAlbum { .. }
        | Message::AlbumLoaded { .. }
        | Message::OpenArtist { .. }
        | Message::ArtistLoaded { .. }
        | Message::ImageLoaded { .. }
        | Message::BackdropBlurred { .. }
        | Message::LocalPathInputChanged(_)
        | Message::ScanLocalPathSubmit
        | Message::LocalFilesScanned(_)
        | Message::PlayLocalTrack { .. }
        | Message::RemoveLocalTrack(_)
        | Message::PruneMissingLocalFiles
        | Message::OpenLocalAlbum(_)
        | Message::PlaySearchSong { .. }
        | Message::PlayLibrarySearchTrack { .. }
        | Message::AuthRestored(_)
        | Message::CookiesInputChanged(_)
        | Message::ImportCookiesSubmit
        | Message::CookiesImported(_)
        | Message::StartGoogleWebLogin
        | Message::GoogleWebLoginCompleted(_)
        | Message::StartOAuthDeviceFlow
        | Message::OAuthCodeReceived(_)
        | Message::OAuthCompleted(_)
        | Message::SignOut
        | Message::SignedOut(_)
        | Message::RefreshLibrary
        | Message::SelectLibraryTab(_)
        | Message::CycleLibrarySort
        | Message::ToggleLibrarySearch
        | Message::LibrarySearchChanged(_)
        | Message::ToggleLibraryLocalPanel
        | Message::LikedSongsLoaded(_)
        | Message::SavedPlaylistsLoaded(_)
        | Message::SavedAlbumsLoaded(_)
        | Message::SavedArtistsLoaded(_)) => search_library::handle(state, msg),

        // Listening Rooms
        msg @ (Message::RoomDisplayNameChanged(_)
        | Message::RoomNameChanged(_)
        | Message::RoomServerUrlChanged(_)
        | Message::RoomJoinCodeChanged(_)
        | Message::RoomTabSelected(_)
        | Message::ToggleRoomSettings
        | Message::ToggleRoomServerConfig
        | Message::RoomCreateClicked
        | Message::RoomCreated(_)
        | Message::RoomJoinClicked
        | Message::RoomCancelConnect
        | Message::RoomLeaveClicked
        | Message::RoomCloseClicked
        | Message::RoomSyncRequest
        | Message::RoomCopyCode
        | Message::RoomToggleCollaborative(_)
        | Message::RoomToggleGuestQueue(_)
        | Message::RoomAddTrackToQueue(_)
        | Message::RoomPlayQueueItem(_)
        | Message::RoomRemoveQueueIndex(_)
        | Message::RoomMoveQueueItem { .. }
        | Message::RoomClearQueue
        | Message::RoomTransferHost(_)
        | Message::RoomChatInputChanged(_)
        | Message::RoomChatSubmit
        | Message::RoomReaction(_)
        | Message::RoomEvent(_, _)) => rooms::handle(state, msg),

        // Sona Connect
        msg @ (Message::ToggleConnectModal
        | Message::ConnectPairKeyInputChanged(_)
        | Message::ConnectDeviceNameChanged(_)
        | Message::ConnectGeneratePairKey
        | Message::ConnectPairKeyGenerated(_)
        | Message::ConnectJoinClicked
        | Message::ConnectJoinLanPeer(_)
        | Message::ToggleConnectManualKey
        | Message::ConnectDisconnectClicked
        | Message::ConnectCopyKey
        | Message::ConnectTransferToDevice(_)
        | Message::ConnectRemoteCommand(_)
        | Message::ConnectRemoteVolume(_)
        | Message::ConnectEvent(_, _)) => connect::handle(state, msg),

        // Synced lyrics
        msg @ (Message::RetryLyrics
        | Message::LyricsScrolled { .. }
        | Message::ResumeLyricsAutoScroll
        | Message::CopyCurrentLyrics
        | Message::LyricsOffsetAdjust(_)
        | Message::LyricsOffsetReset
        | Message::ToggleLyricsWordHighlight
        | Message::ToggleLyricsImportPanel
        | Message::LyricsImportInputChanged(_)
        | Message::LyricsImportSubmit
        | Message::LyricsLoaded { .. }) => lyrics::handle(state, msg),

        // Playback, queue, equalizer, visualizer, SMTC & tray events
        msg @ (Message::SetPlaybackSpeed(_)
        | Message::CyclePlaybackSpeed
        | Message::PlayTrack(_)
        | Message::PlayTrackList { .. }
        | Message::PlayActiveCollection { .. }
        | Message::PlayFilteredCollectionTrack { .. }
        | Message::AddActiveCollectionToQueue
        | Message::ShowMoreTracks
        | Message::StreamResolved { .. }
        | Message::NextTrackAudioReady { .. }
        | Message::WaveformLoaded { .. }
        | Message::TogglePlayPause
        | Message::NextTrack
        | Message::PreviousTrack
        | Message::ToggleShuffle
        | Message::CycleRepeat
        | Message::ToggleLikeCurrent
        | Message::ToggleLikeTrack(_)
        | Message::YtmLikeSyncFinished { .. }
        | Message::SeekPreview(_)
        | Message::SeekCommit
        | Message::SeekTo(_)
        | Message::SeekRelative(_)
        | Message::VolumeChanged(_)
        | Message::VolumeStep(_)
        | Message::ToggleMute
        | Message::AddToQueue(_)
        | Message::AddTracksToQueue(_)
        | Message::PlayNext(_)
        | Message::JumpToQueueIndex(_)
        | Message::MoveQueueItem { .. }
        | Message::RemoveFromQueue(_)
        | Message::ClearQueue
        | Message::StartQueueDrag(_)
        | Message::HoverQueueDrag(_)
        | Message::CommitQueueDrag
        | Message::QueueScrolled { .. }
        | Message::ToggleEqEnabled(_)
        | Message::SelectEqPreset(_)
        | Message::EqBandChanged { .. }
        | Message::EqPreampChanged(_)
        | Message::ResetEq
        | Message::SelectVisualizerMode(_)
        | Message::ToggleEqViewMode
        | Message::EqPresetNameChanged(_)
        | Message::SaveCustomEqPreset
        | Message::SelectCustomEqPreset(_)
        | Message::DeleteCustomEqPreset(_)
        | Message::SelectSpatialMode(_)
        | Message::SelectReverbPreset(_)
        | Message::ToggleRememberTrackSound
        | Message::AudioEvent(_)
        | Message::SmtcEvent(_)
        | Message::TrayEvent(_)) => playback::handle(state, msg),

        // Settings, appearance, cache & auto-updater
        msg @ (Message::SelectSettingsTab(_)
        | Message::SettingsScrolled(_)
        | Message::SettingsSearchChanged(_)
        | Message::SelectThemeFilter(_)
        | Message::SelectFontFilter(_)
        | Message::SelectUiScale(_)
        | Message::ToggleCustomSlotPicker(_)
        | Message::ToggleCustomUrlInput
        | Message::TogglePresetSavePanel
        | Message::BrowseMediaFile(_)
        | Message::MediaFilePicked { .. }
        | Message::BrowseFontFile
        | Message::FontFilePicked(_)
        | Message::BrowseImportPresetFile
        | Message::ImportPresetFilePicked(_)
        | Message::BrowseExportPresetFile
        | Message::ExportPresetFilePicked(_)
        | Message::ToggleMiniPlayerCompact(_)
        | Message::ToggleMiniPlayerRounded(_)
        | Message::SelectMiniPlayerAnchor(_)
        | Message::SetMiniPlayerOpacity(_)
        | Message::SetMiniPlayerWidth(_)
        | Message::ToggleSettingsAdvanced
        | Message::OpenDataFolder
        | Message::SelectLanguage(_)
        | Message::YtDlpPathInputChanged(_)
        | Message::ApplyYtDlpPath
        | Message::DownloadYtDlp
        | Message::YtDlpProbeResult(_)
        | Message::ToggleAutoUpdateYtDlp(_)
        | Message::CheckYtDlpUpdate { .. }
        | Message::YtDlpUpdateFinished { .. }
        | Message::ToggleDiscordRpc(_)
        | Message::ToggleSmtc(_)
        | Message::ToggleTray(_)
        | Message::ToggleHideToTrayOnClose(_)
        | Message::ToggleContinueWhereLeftOff(_)
        | Message::ToggleSincResampler(_)
        | Message::ToggleTruePeakLimiter(_)
        | Message::TogglePreferNativeSampleRate(_)
        | Message::TogglePreferLocalLossless(_)
        | Message::ToggleUseYtmPremiumCookies(_)
        | Message::ToggleLoudnessNormalization(_)
        | Message::SelectLoudnessTarget(_)
        | Message::SelectAudioCachePreset(_)
        | Message::ClearAudioCache
        | Message::AudioCacheCleared(_)
        | Message::AudioCacheStatsLoaded(_)
        | Message::SelectThemePreset(_)
        | Message::SelectAccentPreset(_)
        | Message::SelectSeekBarStyle(_)
        | Message::SeekBarHoverChanged(_)
        | Message::SeekPreviewEntered(_)
        | Message::SeekPreviewExited(_)
        | Message::SelectHeroWaveStyle(_)
        | Message::SelectCornerStyle(_)
        | Message::SelectNavMode(_)
        | Message::SelectNavPosition(_)
        | Message::OpenAccountSettings
        | Message::SelectPlayerStyle(_)
        | Message::SelectPlayerTitleAlign(_)
        | Message::ToggleShowArtistAvatars(_)
        | Message::SelectCoverShape(_)
        | Message::SelectQueuePosition(_)
        | Message::ToggleShowTracksListened(_)
        | Message::ToggleLyricsCentered(_)
        | Message::ToggleLyricsActivePill(_)
        | Message::SelectPlayerDockStyle(_)
        | Message::ToggleReduceAnimations(_)
        | Message::SelectEffectQuality(_)
        | Message::ToggleCoverAdaptiveTheme(_)
        | Message::SelectBackgroundMode(_)
        | Message::SetBackgroundDim(_)
        | Message::SetBackgroundBlur(_)
        | Message::ToggleGlassEnabled(_)
        | Message::SetGlassOpacity(_)
        | Message::SetGlassBlur(_)
        | Message::BackgroundImageDecoded(_)
        | Message::ToggleCustomThemeEditor
        | Message::CustomThemeColorChanged { .. }
        | Message::ToggleCustomThemeLight(_)
        | Message::SelectFontFamily(_)
        | Message::SelectFontWeight(_)
        | Message::SelectNunitoRoundedBold
        | Message::FontPathInputChanged(_)
        | Message::LoadCustomFontSubmit
        | Message::CustomFontLoaded(_)
        | Message::SystemFontsLoaded(_)
        | Message::MediaInputChanged(_)
        | Message::AddMediaSubmit
        | Message::MediaIngested { .. }
        | Message::StoredMediaLoaded(_)
        | Message::ToggleMediaItemMenu(_)
        | Message::AssignMediaToSlot { .. }
        | Message::ClearMediaSlot(_)
        | Message::DeleteMediaItem(_)
        | Message::PresetNameChanged(_)
        | Message::PresetImportPathChanged(_)
        | Message::TogglePresetSection(_)
        | Message::SavePresetSubmit
        | Message::ApplySavedPreset(_)
        | Message::ExportPresetSubmit
        | Message::ImportPresetSubmit
        | Message::DeleteSavedPreset(_)
        | Message::SelectParticleMode(_)
        | Message::SetParticleDensity(_)
        | Message::ToggleParticleParallax(_)
        | Message::SelectVisualizerStyle(_)
        | Message::ToggleCoverVisualizer(_)
        | Message::ToggleQueueCarouselMode
        | Message::ResetAppearance
        | Message::ClearImageCache
        | Message::ImageCacheCleared(_)
        | Message::CheckForUpdates { .. }
        | Message::UpdateCheckFinished { .. }
        | Message::StartAppUpdate
        | Message::AppUpdateDownloadEvent { .. }) => settings::handle(state, msg),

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

fn handle_tick(state: &mut AppState, now: Instant) -> Task<Message> {
    let target_vol = state.effective_volume();
    let toggle_targets = state.toggle_targets();
    let prev_accent = state.anim.display_accent;
    let dt = state.anim.tick(
        now,
        &state.config.equalizer.bands,
        state.config.equalizer.preamp_db,
        target_vol,
        toggle_targets,
    );
    if state.anim.display_accent != prev_accent {
        state.refresh_tokens();
    }

    // Feed real PCM samples from lock-free AudioAnalysisTap into zero-alloc FFT/waveform analyzer
    // and smoothly integrate the Home wave mesh phase by dt * speed(rms).
    let is_playing = state.player.playback_state.is_playing();
    let decorative_on = !state.config.appearance.reduce_animations
        && state.config.appearance.effect_quality != crate::storage::config::EffectQuality::Off;
    let tap = state
        .audio_engine
        .as_ref()
        .map(|engine| engine.telemetry().analysis_tap());
    state
        .visualizer
        .update_from_tap(tap, is_playing && decorative_on, dt);
    state
        .anim
        .advance_wave(dt, is_playing && decorative_on, state.visualizer.rms_energy);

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
                if let Some(task) = lyrics::sync_active_lyric_and_scroll(state, false) {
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
        if let Some(task) = lyrics::sync_active_lyric_and_scroll(state, true) {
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
        rooms::apply_two_stage_room_drift_sync(state, &pb, now);
    }

    if state.connect.connected && state.player.playback_state.is_playing() {
        connect::push_local_state_if_active(state, false);
    }

    if tasks.is_empty() {
        Task::none()
    } else {
        Task::batch(tasks)
    }
}
