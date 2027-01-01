package dev.kyleus.sona

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.core.content.ContextCompat
import dev.kyleus.sona.model.PlayerDockStyle
import dev.kyleus.sona.network.YtmAuthHelper
import dev.kyleus.sona.ui.MainTab
import dev.kyleus.sona.ui.SonaViewModel
import dev.kyleus.sona.ui.components.FloatingBottomDock
import dev.kyleus.sona.ui.components.FloatingMiniPlayer
import dev.kyleus.sona.ui.components.GoogleLoginDialog
import dev.kyleus.sona.ui.components.LocalSonaBackdrop
import dev.kyleus.sona.ui.components.LocalSonaGlassConfig
import dev.kyleus.sona.ui.components.SonaBackdropLayer
import dev.kyleus.sona.ui.components.SonaGlassConfig
import dev.kyleus.sona.ui.components.SoundPanelSheet
import dev.kyleus.sona.ui.components.sonaLiquidGlass
import dev.kyleus.sona.ui.screens.DetailScreen
import dev.kyleus.sona.ui.screens.HomeScreen
import dev.kyleus.sona.ui.screens.LibraryScreen
import dev.kyleus.sona.ui.screens.NowPlayingScreen
import dev.kyleus.sona.ui.screens.RoomsScreen
import dev.kyleus.sona.ui.screens.SearchScreen
import dev.kyleus.sona.ui.screens.SettingsScreen
import dev.kyleus.sona.ui.theme.LocalSonaTokens
import dev.kyleus.sona.ui.theme.SonaTheme

class MainActivity : ComponentActivity() {

    private val vm: SonaViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            SonaRootApp(
                vm = vm,
                onApplySystemBars = { isLight ->
                    val style = if (isLight) {
                        SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
                    } else {
                        SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
                    }
                    enableEdgeToEdge(statusBarStyle = style, navigationBarStyle = style)
                },
            )
        }
    }

    override fun onStart() {
        super.onStart()
        vm.onAppForegroundChanged(true)
    }

    override fun onStop() {
        if (!isChangingConfigurations) {
            vm.onAppForegroundChanged(false)
        }
        super.onStop()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SonaRootApp(
    vm: SonaViewModel,
    onApplySystemBars: (isLight: Boolean) -> Unit,
) {
    val ui by vm.ui.collectAsState()
    val playback by vm.effectivePlayback.collectAsState()
    val library by vm.library.collectAsState()
    val settings by vm.settings.collectAsState()
    val sound by vm.sound.collectAsState()
    val cookies by vm.cookies.collectAsState()
    val room by vm.roomState.collectAsState()
    val connect by vm.connectState.collectAsState()
    val lanPeers by vm.lanPeers.collectAsState()
    val downloads by vm.downloads.collectAsState()

    val context = LocalContext.current
    val lang = settings.language
    val isSignedIn = YtmAuthHelper.hasValidSession(cookies)

    // Request notification permission once on Android 13+ for One UI 7 Now Bar / Media Notification
    val notifPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) {}
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
                PackageManager.PERMISSION_GRANTED
            ) {
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }

    val audioPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) vm.scanLocalMusic()
    }

    val triggerLocalScan: () -> Unit = {
        val perm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Manifest.permission.READ_MEDIA_AUDIO
        } else {
            Manifest.permission.READ_EXTERNAL_STORAGE
        }
        if (ContextCompat.checkSelfPermission(context, perm) == PackageManager.PERMISSION_GRANTED) {
            vm.scanLocalMusic()
        } else {
            audioPermissionLauncher.launch(perm)
        }
    }

    // Photo / GIF / Video background picker (copies into private storage so it always persists)
    val mediaPickerLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) vm.importCustomBackground(uri)
    }

    // Predictive Back navigation hierarchy
    BackHandler(enabled = ui.nowPlayingOpen || ui.detail != null || ui.activeTab != MainTab.HOME) {
        when {
            ui.lyricsOpen -> vm.toggleLyrics()
            ui.nowPlayingOpen -> vm.closeNowPlaying()
            ui.detail != null -> vm.closeDetail()
            ui.activeTab != MainTab.HOME -> vm.selectTab(MainTab.HOME)
        }
    }

    SonaTheme(
        settings = settings,
        dynamicCoverColor = ui.dynamicAccent,
    ) {
        val tk = LocalSonaTokens.current
        LaunchedEffect(tk.isLight, ui.nowPlayingOpen) {
            onApplySystemBars(tk.isLight && !ui.nowPlayingOpen)
        }

        val dockHeight = if (settings.dockCompactIcons) 66.dp else 78.dp
        val miniHeight = if (settings.miniPlayerCompact) 58.dp else 74.dp
        val bottomDockReserved = if (playback.currentTrack != null) dockHeight + miniHeight + 8.dp else dockHeight + 8.dp
        val contentBottomPadding = PaddingValues(bottom = bottomDockReserved)

        // Live GPU backdrop recorder powering Apple iOS 26-style Liquid Glass refraction on Dock, Mini-Player & Pills!
        val mainBackdrop = rememberLayerBackdrop { drawContent() }
        val glassConfig = SonaGlassConfig(
            enabled = settings.glassEnabled,
            opacity = settings.glassOpacity,
            blurDp = settings.glassBlur,
            lensStrength = settings.liquidGlassLens,
            reduceAnimations = settings.reduceAnimations,
            isLight = tk.isLight,
            surfaceColor = tk.surface.copy(alpha = 1f),
            borderColor = tk.border,
        )

        CompositionLocalProvider(
            LocalSonaBackdrop provides mainBackdrop,
            LocalSonaGlassConfig provides glassConfig,
        ) {
        Box(modifier = Modifier.fillMaxSize()) {
            // Backdrop + Scrolling Screens captured into `mainBackdrop` so Liquid Glass refracts real covers & video!
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .layerBackdrop(mainBackdrop),
            ) {
                // Global Theme / Cover Colors / Photo / Looping Video Wallpaper + 120 Hz Particles
                SonaBackdropLayer(
                    settings = settings,
                    coverColor = ui.dynamicAccent,
                )

                // Smoothly crossfading Main Tab Screens
                AnimatedContent(
                    targetState = ui.activeTab,
                    transitionSpec = {
                        if (settings.reduceAnimations) {
                            fadeIn(tween(80)) togetherWith fadeOut(tween(60))
                        } else {
                            (fadeIn(tween(190)) + scaleIn(initialScale = 0.985f, animationSpec = tween(200))) togetherWith
                                fadeOut(tween(120))
                        }
                    },
                    label = "main_tab_transition",
                ) { tab ->
                when (tab) {
                MainTab.HOME -> HomeScreen(
                    ui = ui,
                    playback = playback,
                    library = library,
                    downloads = downloads,
                    connectConnected = connect.connected,
                    settings = settings,
                    bottomPadding = contentBottomPadding,
                    onPlayWave = vm::playMyWave,
                    onPlayWaveAt = { idx -> vm.playTrackList(ui.waveTracks, idx, isWave = true) },
                    onToggleWaveConfig = vm::toggleWaveConfig,
                    onSelectMood = vm::selectWaveMood,
                    onSelectWaveLang = vm::selectWaveLanguage,
                    onPlayTracks = { tracks, idx -> vm.playTrackList(tracks, idx) },
                    onOpenCollection = vm::openRemoteCollection,
                    onToggleLike = vm::toggleLike,
                    onToggleDownload = vm::toggleTrackDownload,
                    onPlayNext = vm::playNextInQueue,
                    onAddToPlaylist = vm::setAddToPlaylistTrack,
                    onDislike = vm::dislikeTrack,
                    onOpenSoundPanel = { vm.setSoundPanelOpen(true) },
                    onOpenConnect = { vm.selectTab(MainTab.ROOMS) },
                    onRefresh = vm::refreshHomeAndWave,
                )
                MainTab.SEARCH -> SearchScreen(
                    ui = ui,
                    playback = playback,
                    library = library,
                    downloads = downloads,
                    lang = lang,
                    bottomPadding = contentBottomPadding,
                    onQueryChanged = vm::onSearchQueryChanged,
                    onSubmit = vm::submitSearch,
                    onSelectTab = vm::selectSearchTab,
                    onPlayTracks = { tracks, idx -> vm.playTrackList(tracks, idx) },
                    onOpenCollection = vm::openRemoteCollection,
                    onToggleLike = vm::toggleLike,
                    onToggleDownload = vm::toggleTrackDownload,
                    onPlayNext = vm::playNextInQueue,
                    onAddToPlaylist = vm::setAddToPlaylistTrack,
                )
                MainTab.LIBRARY -> LibraryScreen(
                    ui = ui,
                    playback = playback,
                    library = library,
                    downloads = downloads,
                    isSignedIn = isSignedIn,
                    lang = lang,
                    bottomPadding = contentBottomPadding,
                    onOpenLiked = vm::openLikedSongs,
                    onOpenHistory = vm::openHistory,
                    onOpenOffline = vm::openDownloadedTracks,
                    onOpenCollection = vm::openRemoteCollection,
                    onCreatePlaylist = vm::createLocalPlaylist,
                    onScanLocal = triggerLocalScan,
                    onPlayTracks = { tracks, idx -> vm.playTrackList(tracks, idx) },
                    onToggleLike = vm::toggleLike,
                    onPlayNext = vm::playNextInQueue,
                    onAddToPlaylist = vm::setAddToPlaylistTrack,
                    onOpenGoogleLogin = { vm.setGoogleLoginOpen(true) },
                )
                MainTab.ROOMS -> RoomsScreen(
                    room = room,
                    connect = connect,
                    lanPeers = lanPeers,
                    displayName = settings.roomDisplayName,
                    connectPairKeySaved = settings.connectPairKey,
                    connectDeviceName = settings.connectDeviceName,
                    lang = lang,
                    bottomPadding = contentBottomPadding,
                    onDisplayNameChange = vm::setRoomDisplayName,
                    onCreateRoom = vm::createRoom,
                    onJoinRoom = vm::joinRoom,
                    onLeaveRoom = vm::leaveRoom,
                    onSendChat = vm::sendRoomChat,
                    onCopiedCode = {
                        vm.showToast(lang.t("Код скопирован", "Code copied"))
                    },
                    onConnectDeviceNameChange = vm::setConnectDeviceName,
                    onGenerateConnectKey = vm::generateConnectPairKey,
                    onConnectWithKey = vm::connectWithPairKey,
                    onProbeLan = vm::probeLanDevices,
                    onDisconnectConnect = vm::disconnectConnect,
                    onTransferConnectTo = vm::transferConnectToDevice,
                    onConnectRemoteCommand = vm::sendConnectRemoteCommand,
                    onConnectRemoteVolume = vm::sendConnectRemoteVolume,
                )
                MainTab.SETTINGS -> SettingsScreen(
                    settings = settings,
                    isSignedIn = isSignedIn,
                    likedCount = library.likedTracks.size,
                    remotePlaylistCount = ui.remotePlaylists.size,
                    syncingLibrary = ui.syncingLibrary,
                    offlineTrackCount = library.downloadedTracks.size,
                    offlineBytes = ui.offlineBytes,
                    audioCacheBytes = ui.audioCacheBytes,
                    bottomPadding = contentBottomPadding,
                    onOpenGoogleLogin = { vm.setGoogleLoginOpen(true) },
                    onSyncGoogle = { vm.syncGoogleLibrary(showSummaryToast = true) },
                    onSignOutGoogle = vm::signOutGoogle,
                    onUpdateSettings = vm::updateSettings,
                    onResetAppearance = vm::resetAppearance,
                    onPickBackgroundMedia = { mediaPickerLauncher.launch(arrayOf("image/*", "video/*")) },
                    onClearBackgroundMedia = vm::clearCustomBackground,
                    onClearAllDownloads = vm::clearAllDownloads,
                    onClearCache = vm::clearAudioCache,
                    onOpenSoundPanel = { vm.setSoundPanelOpen(true) },
                )
                }
                }

                // Smoothly sliding Playlist / Album / Artist / Liked / Offline Detail Overlay
                AnimatedVisibility(
                    visible = ui.detail != null,
                    enter = slideInHorizontally(tween(220)) { it / 5 } + fadeIn(tween(180)),
                    exit = slideOutHorizontally(tween(180)) { it / 5 } + fadeOut(tween(140)),
                ) {
                    val activeDetail = ui.detail
                    if (activeDetail != null) {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .background(if (settings.glassEnabled) tk.background.copy(alpha = 0.86f) else tk.background),
                        ) {
                            DetailScreen(
                                detail = activeDetail,
                                loading = ui.detailLoading,
                                playback = playback,
                                library = library,
                                downloads = downloads,
                                lang = lang,
                                bottomPadding = contentBottomPadding,
                                onBack = vm::closeDetail,
                                onPlayTracks = { tracks, idx -> vm.playTrackList(tracks, idx) },
                                onPlayShuffled = vm::playShuffled,
                                onToggleLike = vm::toggleLike,
                                onToggleDownload = vm::toggleTrackDownload,
                                onDownloadAll = vm::downloadAllTracks,
                                onCancelAllDownloads = vm::cancelAllDownloads,
                                onPlayNext = vm::playNextInQueue,
                                onAddToPlaylist = vm::setAddToPlaylistTrack,
                            )
                        }
                    }
                }
            }

            // Whisper-soft bottom fade when Liquid Glass is active (so album covers visibly refract!),
            // or deeper scrim when glass is turned off.
            val scrimColor = if (tk.isLight) tk.background else Color(0xFF09090B)
            if (!settings.glassEnabled) {
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .height(if (playback.currentTrack != null) 186.dp else 112.dp)
                        .background(
                            Brush.verticalGradient(
                                colors = listOf(
                                    Color.Transparent,
                                    scrimColor.copy(alpha = 0.88f),
                                    scrimColor.copy(alpha = 0.98f),
                                ),
                            ),
                        ),
                )
            }

            // Glass Mini-Player + Bottom Dock (Floating Capsule or Edge-to-Edge)
            val isFloating = settings.dockStyle == PlayerDockStyle.FLOATING
            Column(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(bottom = if (isFloating) 10.dp else 0.dp),
                verticalArrangement = Arrangement.spacedBy(if (isFloating) 8.dp else 0.dp),
            ) {
                // Slim Spotify-style Sona Connect strip above the mini-player when audio plays on PC
                AnimatedVisibility(
                    visible = connect.isRemoteActive,
                    enter = slideInVertically { it } + fadeIn(),
                    exit = slideOutVertically { it } + fadeOut(),
                ) {
                    val activeName = connect.activeDevice?.name ?: "Windows PC"
                    Surface(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = if (isFloating) 14.dp else 0.dp)
                            .clickable { vm.selectTab(MainTab.ROOMS) },
                        shape = RoundedCornerShape(if (isFloating) 14.dp else 0.dp),
                        color = tk.accent,
                        shadowElevation = 6.dp,
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(Icons.Rounded.Computer, null, tint = tk.onAccent, modifier = Modifier.size(15.dp))
                            Spacer(Modifier.width(7.dp))
                            Text(
                                text = lang.t("Играет на $activeName", "Playing on $activeName"),
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                                color = tk.onAccent,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            Surface(
                                modifier = Modifier.clickable { vm.transferConnectToDevice() },
                                shape = CircleShape,
                                color = tk.onAccent.copy(alpha = 0.18f),
                            ) {
                                Text(
                                    text = lang.t("На телефон", "This phone"),
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = tk.onAccent,
                                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 3.dp),
                                )
                            }
                        }
                    }
                }

                // Unified Mini-Player (works for BOTH local phone playback AND remote PC via Sona Connect!)
                AnimatedVisibility(
                    visible = playback.currentTrack != null,
                    enter = slideInVertically { it } + fadeIn(),
                    exit = slideOutVertically { it } + fadeOut(),
                ) {
                    val cur = playback.currentTrack
                    FloatingMiniPlayer(
                        playback = playback,
                        isLiked = cur != null && library.likedTracks.any { it.id == cur.id },
                        localCoverPath = cur?.let { library.downloadedTracks[it.id]?.coverPath },
                        settings = settings,
                        onExpand = vm::openNowPlaying,
                        onTogglePlayPause = vm::togglePlayPause,
                        onToggleLike = { cur?.let(vm::toggleLike) },
                        onNext = vm::nextTrack,
                        onPrevious = vm::previousTrack,
                    )
                }

                FloatingBottomDock(
                    activeTab = ui.activeTab,
                    settings = settings,
                    roomConnected = room.connected || connect.connected,
                    onSelect = vm::selectTab,
                )
            }

            // Fullscreen Now Playing + Synced Lyrics overlay
            AnimatedVisibility(
                visible = ui.nowPlayingOpen && playback.currentTrack != null,
                enter = slideInVertically { it / 2 } + fadeIn(),
                exit = slideOutVertically { it / 2 } + fadeOut(),
            ) {
                val cur = playback.currentTrack
                NowPlayingScreen(
                    playback = playback,
                    connect = connect,
                    lyrics = ui.lyrics,
                    lyricsLoading = ui.lyricsLoading,
                    lyricsOpen = ui.lyricsOpen,
                    queueSheetOpen = ui.queueSheetOpen,
                    isLiked = cur != null && library.likedTracks.any { it.id == cur.id },
                    isDownloaded = cur != null && library.downloadedTracks.containsKey(cur.id),
                    downloadTask = cur?.let { downloads[it.id] },
                    localCoverPath = cur?.let { library.downloadedTracks[it.id]?.coverPath },
                    settings = settings,
                    onCollapse = vm::closeNowPlaying,
                    onTogglePlayPause = vm::togglePlayPause,
                    onNext = vm::nextTrack,
                    onPrevious = vm::previousTrack,
                    onSeek = vm::seekTo,
                    onToggleShuffle = vm::toggleShuffle,
                    onCycleRepeat = vm::cycleRepeat,
                    onToggleLike = { cur?.let(vm::toggleLike) },
                    onToggleDownload = { cur?.let(vm::toggleTrackDownload) },
                    onDislike = { cur?.let(vm::dislikeTrack) },
                    onToggleLyrics = vm::toggleLyrics,
                    onOpenSoundPanel = { vm.setSoundPanelOpen(true) },
                    onOpenConnect = {
                        vm.closeNowPlaying()
                        vm.selectTab(MainTab.ROOMS)
                    },
                    onUpdateSettings = vm::updateSettings,
                    onSetQueueSheetOpen = vm::setQueueSheetOpen,
                    onJumpToQueueIndex = vm::jumpToQueueIndex,
                    onRemoveFromQueue = vm::removeFromQueue,
                )
            }

            // Crisp Floating Liquid Glass Toast Pill (safely below S25 Ultra status bar / punch-hole)
            AnimatedVisibility(
                visible = ui.toastMessage != null,
                enter = fadeIn(tween(150)) + slideInVertically(tween(190)) { -it },
                exit = fadeOut(tween(130)) + slideOutVertically(tween(160)) { -it },
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .statusBarsPadding()
                    .padding(top = 12.dp, start = 20.dp, end = 20.dp),
            ) {
                ui.toastMessage?.let { msg ->
                    Box(
                        modifier = Modifier.sonaLiquidGlass(
                            shape = CircleShape,
                            opacityScale = 1.75f,
                            lensScale = 0.80f,
                        ),
                    ) {
                        Text(
                            text = msg,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Medium,
                            color = tk.text,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(horizontal = 18.dp, vertical = 10.dp),
                        )
                    }
                }
            }
        }
        }

        // Sound Panel Modal Sheet (10-band EQ / Custom Presets / Speed / 8D / Reverb)
        if (ui.soundPanelOpen) {
            val curId = playback.currentTrack?.id
            SoundPanelSheet(
                sound = sound,
                customPresets = library.customEqPresets,
                hasCurrentTrack = curId != null,
                isTrackRemembered = curId != null && library.trackSoundMap.containsKey(curId),
                lang = lang,
                onDismiss = { vm.setSoundPanelOpen(false) },
                onToggleEq = vm::setEqEnabled,
                onSelectPreset = vm::selectEqPreset,
                onSaveCustomPreset = vm::saveCustomEqPreset,
                onApplyCustomPreset = vm::applyCustomEqPreset,
                onDeleteCustomPreset = vm::deleteCustomEqPreset,
                onBandChange = vm::setEqBand,
                onPreampChange = vm::setPreampDb,
                onSpeedChange = vm::setPlaybackSpeed,
                onSelectSpatial = vm::setSpatialMode,
                onSelectReverb = vm::setReverbPreset,
                onToggleRemember = vm::toggleRememberTrackSound,
                onReset = vm::resetSound,
            )
        }

        // Add-to-Playlist Sheet
        ui.addToPlaylistTrack?.let { targetTrack ->
            ModalBottomSheet(
                onDismissRequest = { vm.setAddToPlaylistTrack(null) },
                sheetState = rememberModalBottomSheetState(),
                containerColor = tk.surface,
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .navigationBarsPadding()
                        .padding(horizontal = 20.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = lang.t("Добавить в плейлист", "Add to playlist"),
                        fontSize = 17.sp,
                        fontWeight = FontWeight.Bold,
                        color = tk.text,
                    )
                    if (library.playlists.isEmpty()) {
                        Text(
                            text = lang.t(
                                "Сначала создай плейлист в Медиатеке (+)",
                                "Create a playlist in Library (+) first",
                            ),
                            fontSize = 13.sp,
                            color = tk.muted,
                        )
                    } else {
                        LazyColumn(modifier = Modifier.height(220.dp)) {
                            items(library.playlists, key = { it.id }) { pl ->
                                Surface(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(vertical = 4.dp)
                                        .clickable { vm.addTrackToLocalPlaylist(pl.id, targetTrack) },
                                    shape = RoundedCornerShape(14.dp),
                                    color = tk.raised,
                                ) {
                                    Row(
                                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                    ) {
                                        Text(pl.name, fontSize = 14.sp, fontWeight = FontWeight.Medium, color = tk.text)
                                        Text("${pl.tracks.size}", fontSize = 12.sp, color = tk.muted)
                                    }
                                }
                            }
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                }
            }
        }

        // Google / YouTube Music Sign-In WebView Dialog
        if (ui.googleLoginOpen) {
            GoogleLoginDialog(
                lang = lang,
                onCookiesCaptured = vm::onGoogleCookiesCaptured,
                onDismiss = { vm.setGoogleLoginOpen(false) },
            )
        }
    }
}
