package dev.kyleus.sona.ui

import android.app.Application
import android.content.Context
import android.graphics.drawable.BitmapDrawable
import android.media.AudioManager
import android.net.Uri
import android.os.SystemClock
import android.webkit.CookieManager
import android.webkit.MimeTypeMap
import android.webkit.WebStorage
import androidx.annotation.OptIn
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.util.UnstableApi
import androidx.palette.graphics.Palette
import coil.Coil
import coil.request.ImageRequest
import coil.request.SuccessResult
import dev.kyleus.sona.SonaApplication
import dev.kyleus.sona.audio.PlaybackUiState
import dev.kyleus.sona.audio.SmartShuffle
import dev.kyleus.sona.data.LocalMusicScanner
import dev.kyleus.sona.data.PersistedLibrary
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.BackgroundMode
import dev.kyleus.sona.model.CollectionDetail
import dev.kyleus.sona.model.CollectionSummary
import dev.kyleus.sona.model.ConnectSessionState
import dev.kyleus.sona.model.CustomEqPreset
import dev.kyleus.sona.model.DownloadStatus
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.EqPreset
import dev.kyleus.sona.model.HomeSection
import dev.kyleus.sona.model.LyricsDocument
import dev.kyleus.sona.model.ReverbPreset
import dev.kyleus.sona.model.RoomSessionState
import dev.kyleus.sona.model.SearchResults
import dev.kyleus.sona.model.SearchTab
import dev.kyleus.sona.model.SoundSettings
import dev.kyleus.sona.model.SpatialMode
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.model.WaveLanguage
import dev.kyleus.sona.model.WaveMood
import dev.kyleus.sona.network.ConnectClient
import dev.kyleus.sona.network.LanDiscoveryClient
import dev.kyleus.sona.network.LanPeer
import dev.kyleus.sona.network.RoomsClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

enum class MainTab { HOME, SEARCH, LIBRARY, ROOMS, SETTINGS }

data class SonaUiState(
    val activeTab: MainTab = MainTab.HOME,
    val detail: CollectionDetail? = null,
    val detailLoading: Boolean = false,
    val nowPlayingOpen: Boolean = false,
    val lyricsOpen: Boolean = false,
    val queueSheetOpen: Boolean = false,
    val soundPanelOpen: Boolean = false,
    val googleLoginOpen: Boolean = false,
    val addToPlaylistTrack: Track? = null,
    val waveMood: WaveMood = WaveMood.STANDARD,
    val waveLanguage: WaveLanguage = WaveLanguage.ANY,
    val waveConfigOpen: Boolean = false,
    val waveTracks: List<Track> = emptyList(),
    val waveLoading: Boolean = false,
    val homeSections: List<HomeSection> = emptyList(),
    val homeLoading: Boolean = false,
    val searchQuery: String = "",
    val searchTab: SearchTab = SearchTab.SONGS,
    val searchResults: SearchResults = SearchResults(),
    val searchLoading: Boolean = false,
    val remotePlaylists: List<CollectionSummary> = emptyList(),
    val syncingLibrary: Boolean = false,
    val localTracks: List<Track> = emptyList(),
    val lyrics: LyricsDocument? = null,
    val lyricsLoading: Boolean = false,
    val dynamicAccent: Color? = null,
    val audioCacheBytes: Long = 0L,
    val offlineBytes: Long = 0L,
    val toastMessage: String? = null,
)

class SonaViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as SonaApplication
    private val imageLoader get() = Coil.imageLoader(app)

    val playback: StateFlow<PlaybackUiState> = app.playbackController.state
    val library: StateFlow<PersistedLibrary> = app.libraryStore.library
    val settings: StateFlow<AppSettings> = app.libraryStore.settings
    val sound: StateFlow<SoundSettings> = app.libraryStore.sound
    val cookies: StateFlow<String?> = app.libraryStore.cookies
    val downloads: StateFlow<Map<String, DownloadTaskState>> = app.offlineManager.tasks

    private val persistedConnectDeviceId: String = run {
        val existing = app.libraryStore.settings.value.connectDeviceId.trim()
        if (existing.isNotEmpty()) {
            existing
        } else {
            ConnectClient.generateDeviceId().also { generated ->
                app.libraryStore.updateSettings { it.copy(connectDeviceId = generated) }
            }
        }
    }

    val roomsClient = RoomsClient(app.okHttp) { track, isPlaying, posMs ->
        viewModelScope.launch {
            app.playbackController.playFromRemoteRoom(track, isPlaying, posMs)
        }
    }
    val roomState: StateFlow<RoomSessionState> = roomsClient.state

    val connectClient = ConnectClient(
        http = app.okHttp,
        persistedDeviceId = persistedConnectDeviceId,
        onPauseHandoff = { newActiveName ->
            viewModelScope.launch {
                app.playbackController.pauseForHandoff()
                val lang = settings.value.language
                showToast(
                    lang.t(
                        "Звук переключён на $newActiveName",
                        "Playback moved to $newActiveName",
                    ),
                )
            }
        },
        onActivateHandoff = { pb ->
            viewModelScope.launch {
                val track = pb.track ?: return@launch
                val tracks = if (pb.queue.isNotEmpty()) pb.queue else listOf(track)
                val idx = tracks.indexOfFirst { it.id == track.id }.coerceAtLeast(0)
                app.playbackController.playFromHandoff(
                    tracks = tracks,
                    startIndex = idx,
                    positionMs = pb.positionMs,
                    autoPlay = pb.isPlaying,
                    shuffle = pb.shuffle,
                    repeatMode = pb.repeat,
                )
                val lang = settings.value.language
                showToast(lang.t("Воспроизведение перенесено на телефон", "Playback transferred to this phone"))
            }
        },
        onRemoteCommand = { cmd, payload ->
            viewModelScope.launch { handleConnectRemoteCommand(cmd, payload) }
        },
    )
    val connectState: StateFlow<ConnectSessionState> = connectClient.state

    val lanDiscovery = LanDiscoveryClient(
        context = app,
        myDeviceId = connectClient.deviceId,
        deviceNameProvider = { settings.value.connectDeviceName },
        pairKeyProvider = { connectState.value.pairKey.ifBlank { settings.value.connectPairKey } },
        onWindowsPeerDiscovered = { peer ->
            viewModelScope.launch {
                val s = settings.value
                val cs = connectState.value
                // Only auto-reconnect using OUR OWN saved pair key when a Windows peer advertises a
                // matching non-reversible pair_hint. Never adopt an untrusted pair key from UDP!
                val savedKey = ConnectClient.normalizePairKey(s.connectPairKey)
                val savedHint = LanDiscoveryClient.pairKeyHint(savedKey)
                if (s.connectAutoConnect &&
                    savedHint.isNotEmpty() &&
                    peer.pairHint == savedHint &&
                    !cs.connected &&
                    !cs.connecting
                ) {
                    connectClient.connect(s.roomServerUrl, savedKey, s.connectDeviceName)
                    showToast(
                        s.language.t(
                            "Найден по Wi-Fi: ${peer.name} — подключено",
                            "Found on Wi-Fi: ${peer.name} — connected",
                        ),
                    )
                }
            }
        },
    )
    val lanPeers: StateFlow<List<LanPeer>> = lanDiscovery.peers

    /**
     * Unified Spotify Connect-style playback state: mirrors Windows PC's live track/progress/queue
     * whenever PC is the active output device, and mirrors local ExoPlayer when this phone is active.
     */
    val effectivePlayback: StateFlow<PlaybackUiState> = combine(playback, connectState) { local, cs ->
        val remoteTrack = cs.playback.track
        if (cs.isRemoteActive && remoteTrack != null) {
            val remoteQueue = cs.playback.queue.ifEmpty { listOf(remoteTrack) }
            val remoteIdx = remoteQueue.indexOfFirst { it.id == remoteTrack.id }.coerceAtLeast(0)
            val ageMs = (System.currentTimeMillis() - cs.playback.updatedAtMs).coerceIn(0L, 10_000L)
            val estPos = if (cs.playback.isPlaying) {
                (cs.playback.positionMs + ageMs).let { p ->
                    if (cs.playback.durationMs > 0L) p.coerceAtMost(cs.playback.durationMs) else p
                }
            } else {
                cs.playback.positionMs
            }
            PlaybackUiState(
                currentTrack = remoteTrack,
                queue = remoteQueue,
                currentIndex = remoteIdx,
                isPlaying = cs.playback.isPlaying,
                isBuffering = false,
                positionMs = estPos,
                positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
                durationMs = cs.playback.durationMs.takeIf { it > 0L } ?: ((remoteTrack.durationSecs ?: 0L) * 1000L),
                playbackSpeed = 1.0f,
                shuffle = cs.playback.shuffle,
                repeatMode = cs.playback.repeat,
                playingWave = false,
                formatLabel = "Connect · ${cs.activeDevice?.name ?: "PC"}",
                error = null,
            )
        } else {
            local
        }
    }.stateIn(viewModelScope, SharingStarted.Eagerly, playback.value)

    private var lastConnectPushMs = 0L
    private var lastRemoteVolumeSetMs = 0L
    private var lastShownError: String? = null
    private var lastRemotePrewarmId: String? = null

    private val _ui = MutableStateFlow(SonaUiState())
    val ui: StateFlow<SonaUiState> = _ui.asStateFlow()

    private var searchJob: Job? = null
    private var lyricsJob: Job? = null
    private var toastJob: Job? = null
    private var syncJob: Job? = null
    private var lastObservedTrackId: String? = null

    init {
        app.playbackController.setCallbacks(
            onWaveRefill = { refillWaveQueue() },
            onRoomTrack = { tr, playing, pos ->
                if (roomState.value.connected) roomsClient.broadcastTrackChange(tr, playing, pos)
            },
            onRoomPlayPause = { playing, pos ->
                if (roomState.value.connected) roomsClient.broadcastPlayPause(playing, pos)
            },
            onRoomSeek = { pos ->
                if (roomState.value.connected) roomsClient.broadcastSeek(pos)
            },
            onConnectSync = { force -> pushConnectState(force) },
        )

        // Periodic 3s Sona Connect state sync while playing locally
        viewModelScope.launch {
            while (true) {
                delay(3_000)
                if (connectState.value.connected && playback.value.isPlaying) {
                    pushConnectState(force = false)
                }
            }
        }

        // Auto-reconnect Sona Connect if pair key was saved previously
        val initSettings = settings.value
        if (initSettings.connectAutoConnect &&
            initSettings.connectPairKey.replace("-", "").length >= ConnectClient.MIN_PAIR_KEY_CHARS
        ) {
            connectClient.connect(
                serverUrl = initSettings.roomServerUrl,
                pairKey = initSettings.connectPairKey,
                deviceName = initSettings.connectDeviceName,
            )
        }

        // Observe effective track changes (local OR PC via Sona Connect) -> lyrics & cover color
        viewModelScope.launch {
            effectivePlayback.collect { pb ->
                val cur = pb.currentTrack
                if (cur == null) {
                    if (lastObservedTrackId != null) {
                        lastObservedTrackId = null
                        lyricsJob?.cancel()
                        _ui.value = _ui.value.copy(lyrics = null, lyricsLoading = false)
                    }
                } else if (cur.id != lastObservedTrackId) {
                    lastObservedTrackId = cur.id
                    loadLyricsForTrack(cur)
                    extractAccentFromTrack(cur)
                }
            }
        }

        // Instant PC -> Phone handoff: silently pre-resolve the stream URL of whatever is playing
        // on Windows PC so tapping "На телефон" starts audio in ~200 ms with 0 ms resolve latency!
        viewModelScope.launch {
            connectState.collect { cs ->
                val remoteTrack = cs.playback.track
                if (cs.isRemoteActive && remoteTrack != null && remoteTrack.id != lastRemotePrewarmId) {
                    lastRemotePrewarmId = remoteTrack.id
                    if (remoteTrack.sourceType == TrackSourceType.YOUTUBE_MUSIC && !app.offlineManager.isDownloaded(remoteTrack.id)) {
                        launch { app.streamResolver.prewarmTrack(remoteTrack.id) }
                    }
                }
            }
        }

        // Surface real playback errors clearly instead of failing silently
        viewModelScope.launch {
            playback.collect { pb ->
                val err = pb.error
                if (err != null && err != lastShownError) {
                    lastShownError = err
                    showToast(err)
                } else if (err == null) {
                    lastShownError = null
                }
            }
        }

        // Observe library downloadedTracks changes (only when downloads actually change!)
        viewModelScope.launch {
            library
                .map { it.downloadedTracks }
                .distinctUntilChanged()
                .collect { downloaded ->
                    refreshOfflineSize()
                    _ui.update { cur ->
                        if (cur.detail?.id == "sona_offline") {
                            val tracks = downloaded.values
                                .sortedByDescending { it.downloadedAtMs }
                                .map { it.track }
                            cur.copy(
                                detail = cur.detail.copy(
                                    tracks = tracks,
                                    subtitle = "${tracks.size}",
                                ),
                            )
                        } else {
                            cur
                        }
                    }
                }
        }

        // Boot startup tasks in parallel: visitorData warm-up, Home feed, Personal Wave, YTM Library
        viewModelScope.launch { app.streamResolver.warmVisitorData() }
        refreshHomeAndWave()
        refreshCacheSize()
        refreshOfflineSize()
        if (app.libraryStore.isSignedIn()) {
            syncGoogleLibrary(showSummaryToast = false)
        }
    }

    fun onAppForegroundChanged(foreground: Boolean) {
        app.playbackController.setAppForeground(foreground)
        connectClient.setAppForeground(foreground)
        if (foreground) {
            lanDiscovery.start()
        } else {
            lanDiscovery.stop()
        }
    }

    fun selectTab(tab: MainTab) {
        _ui.value = _ui.value.copy(activeTab = tab, detail = null)
        if (tab == MainTab.SETTINGS) refreshCacheSize()
        if (tab == MainTab.ROOMS) lanDiscovery.probeNow()
    }

    fun probeLanDevices() {
        lanDiscovery.probeNow()
        showToast(settings.value.language.t("Ищем устройства Sona в Wi-Fi сети…", "Scanning Wi-Fi for Sona devices…"))
    }

    fun closeDetail() {
        _ui.value = _ui.value.copy(detail = null, detailLoading = false)
    }

    fun openNowPlaying() {
        _ui.value = _ui.value.copy(nowPlayingOpen = true)
    }

    fun closeNowPlaying() {
        _ui.value = _ui.value.copy(nowPlayingOpen = false, lyricsOpen = false)
    }

    fun toggleLyrics() {
        val next = !_ui.value.lyricsOpen
        _ui.value = _ui.value.copy(lyricsOpen = next)
        if (next) {
            val cur = effectivePlayback.value.currentTrack
            if (cur != null && _ui.value.lyrics?.trackId != cur.id) {
                loadLyricsForTrack(cur)
            }
        }
    }

    fun setQueueSheetOpen(open: Boolean) {
        _ui.value = _ui.value.copy(queueSheetOpen = open)
    }

    fun setSoundPanelOpen(open: Boolean) {
        _ui.value = _ui.value.copy(soundPanelOpen = open)
    }

    fun setGoogleLoginOpen(open: Boolean) {
        _ui.value = _ui.value.copy(googleLoginOpen = open)
    }

    fun setAddToPlaylistTrack(track: Track?) {
        _ui.value = _ui.value.copy(addToPlaylistTrack = track)
    }

    fun toggleWaveConfig() {
        _ui.value = _ui.value.copy(waveConfigOpen = !_ui.value.waveConfigOpen)
    }

    fun selectWaveMood(mood: WaveMood) {
        _ui.value = _ui.value.copy(waveMood = mood)
        val lang = settings.value.language
        showToast(lang.t("Волна настроена: ${mood.labelRu}", "Wave tuned: ${mood.labelEn}"))
        loadWaveTracks()
    }

    fun selectWaveLanguage(waveLang: WaveLanguage) {
        _ui.value = _ui.value.copy(waveLanguage = waveLang)
        loadWaveTracks()
    }

    fun refreshHomeAndWave() {
        loadHomeFeed()
        loadWaveTracks()
    }

    private fun loadHomeFeed() {
        viewModelScope.launch {
            _ui.value = _ui.value.copy(homeLoading = true)
            val hl = if (settings.value.language == AppLanguage.RU) "ru" else "en"
            val res = app.ytmClient.getHomeSections(hl = hl)
            _ui.value = _ui.value.copy(
                homeLoading = false,
                homeSections = res.getOrDefault(_ui.value.homeSections),
            )
        }
    }

    private fun loadWaveTracks() {
        viewModelScope.launch {
            _ui.value = _ui.value.copy(waveLoading = true)
            val tracks = app.tasteStore.generateWave(
                ytm = app.ytmClient,
                library = app.libraryStore,
                mood = _ui.value.waveMood,
                waveLanguage = _ui.value.waveLanguage,
                appLanguage = settings.value.language,
            )
            _ui.value = _ui.value.copy(waveLoading = false, waveTracks = tracks)
            if (!playback.value.isPlaying && tracks.isNotEmpty()) {
                val first = tracks.first()
                if (first.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
                    app.streamResolver.prewarmTrack(first.id)
                }
            }
        }
    }

    private fun refillWaveQueue() {
        viewModelScope.launch {
            val exclude = playback.value.queue.map { it.id }.toSet()
            val more = app.tasteStore.generateWave(
                ytm = app.ytmClient,
                library = app.libraryStore,
                mood = _ui.value.waveMood,
                waveLanguage = _ui.value.waveLanguage,
                appLanguage = settings.value.language,
                excludeIds = exclude,
                limit = 20,
            )
            app.playbackController.appendToQueue(more)
        }
    }

    fun playMyWave() {
        val pb = playback.value
        if (pb.playingWave && pb.currentTrack != null) {
            app.playbackController.togglePlayPause()
            return
        }
        val tracks = _ui.value.waveTracks
        if (tracks.isNotEmpty()) {
            app.playbackController.playTracks(tracks, 0, isWave = true)
        } else {
            showToast(settings.value.language.t("Волна загружается…", "Loading wave…"))
            loadWaveTracks()
        }
    }

    fun playTrackList(tracks: List<Track>, startIndex: Int, isWave: Boolean = false) {
        val cs = connectState.value
        // Spotify Connect behavior: if PC is actively playing right now, tapping a track plays on PC;
        // if PC is paused/idle or phone is active, play right here on the phone!
        if (cs.isRemoteActive && cs.playback.isPlaying && tracks.isNotEmpty()) {
            val idx = startIndex.coerceIn(0, tracks.lastIndex)
            val target = tracks[idx]
            if (target.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
                val ordered = listOf(target) + tracks.filterIndexed { i, _ -> i != idx }.take(35)
                connectClient.sendPlayTrackRemote(target, ordered)
                val targetName = cs.activeDevice?.name ?: "PC"
                showToast(
                    settings.value.language.t(
                        "На $targetName: ${target.title}",
                        "Playing on $targetName: ${target.title}",
                    ),
                )
                return
            }
        }
        app.playbackController.playTracks(tracks, startIndex, isWave = isWave)
    }

    fun playShuffled(tracks: List<Track>) {
        if (tracks.isEmpty()) return
        val cs = connectState.value
        if (cs.isRemoteActive && cs.playback.isPlaying) {
            val shuffled = SmartShuffle.shuffle(tracks)
            val target = shuffled.first()
            if (target.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
                connectClient.sendPlayTrackRemote(target, shuffled.take(60))
                val targetName = cs.activeDevice?.name ?: "PC"
                showToast(settings.value.language.t("Микс на $targetName: ${target.title}", "Shuffling on $targetName"))
                return
            }
        }
        app.playbackController.playShuffled(tracks)
    }

    fun playNextInQueue(track: Track) {
        app.playbackController.playNextInQueue(track)
        showToast(settings.value.language.t("Следующим: ${track.title}", "Playing next: ${track.title}"))
    }

    fun togglePlayPause() {
        if (connectState.value.isRemoteActive) connectClient.sendCommand("TOGGLE")
        else app.playbackController.togglePlayPause()
    }

    fun nextTrack() {
        if (connectState.value.isRemoteActive) connectClient.sendCommand("NEXT")
        else app.playbackController.next()
    }

    fun previousTrack() {
        if (connectState.value.isRemoteActive) connectClient.sendCommand("PREV")
        else app.playbackController.previous()
    }

    fun seekTo(ms: Long) {
        if (connectState.value.isRemoteActive) sendConnectRemoteSeek(ms)
        else app.playbackController.seekTo(ms)
    }

    fun toggleShuffle() {
        val lang = settings.value.language
        if (connectState.value.isRemoteActive) {
            val desired = !connectState.value.playback.shuffle
            connectClient.sendCommand("SET_SHUFFLE", org.json.JSONObject().put("enabled", desired))
            showToast(
                if (desired) lang.t("Перемешивание включено", "Shuffle on")
                else lang.t("Обычный порядок", "Shuffle off"),
            )
        } else {
            app.playbackController.toggleShuffle()
            val nowOn = playback.value.shuffle
            showToast(
                if (nowOn) lang.t("Очередь перемешана", "Queue shuffled")
                else lang.t("Обычный порядок очереди", "Original queue order"),
            )
        }
    }

    fun cycleRepeat() {
        if (connectState.value.isRemoteActive) connectClient.sendCommand("CYCLE_REPEAT")
        else app.playbackController.cycleRepeat()
    }

    fun jumpToQueueIndex(idx: Int) {
        val cs = connectState.value
        if (cs.isRemoteActive) {
            val list = cs.playback.queue
            if (idx in list.indices) {
                val target = list[idx]
                connectClient.sendPlayTrackRemote(target, list.drop(idx))
            }
        } else {
            app.playbackController.jumpToQueueIndex(idx)
        }
    }

    fun removeFromQueue(idx: Int) = app.playbackController.removeFromQueue(idx)

    fun toggleLike(track: Track) {
        val nowLiked = app.libraryStore.toggleLike(track)
        app.tasteStore.recordLike(track, nowLiked)
        if (app.libraryStore.isSignedIn() && track.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
            viewModelScope.launch {
                app.ytmClient.setTrackLike(track.id, nowLiked)
            }
        }
    }

    fun dislikeTrack(track: Track) {
        app.tasteStore.recordDislike(track)
        _ui.value = _ui.value.copy(waveTracks = _ui.value.waveTracks.filterNot { it.id == track.id })
        showToast(settings.value.language.t("Учтём — будем реже предлагать похожее", "Noted — less like this"))
        if (playback.value.currentTrack?.id == track.id) {
            app.playbackController.next()
        }
    }

    // Search
    fun onSearchQueryChanged(query: String) {
        _ui.value = _ui.value.copy(searchQuery = query)
        searchJob?.cancel()
        if (query.isBlank()) {
            _ui.value = _ui.value.copy(searchResults = SearchResults(), searchLoading = false)
            return
        }
        searchJob = viewModelScope.launch {
            delay(320)
            executeSearch(query, _ui.value.searchTab)
        }
    }

    fun selectSearchTab(tab: SearchTab) {
        _ui.value = _ui.value.copy(searchTab = tab)
        val q = _ui.value.searchQuery
        if (q.isNotBlank()) {
            searchJob?.cancel()
            searchJob = viewModelScope.launch { executeSearch(q, tab) }
        }
    }

    fun submitSearch() {
        val q = _ui.value.searchQuery.trim()
        if (q.isEmpty()) return
        searchJob?.cancel()
        searchJob = viewModelScope.launch { executeSearch(q, _ui.value.searchTab) }
    }

    private suspend fun executeSearch(query: String, tab: SearchTab) {
        _ui.value = _ui.value.copy(searchLoading = true)
        val res = app.ytmClient.search(query, tab)
        val incoming = res.getOrNull()
        if (incoming != null) {
            val prev = _ui.value.searchResults
            val merged = if (prev.query == incoming.query) {
                when (tab) {
                    SearchTab.SONGS -> prev.copy(songs = incoming.songs)
                    SearchTab.ALBUMS -> prev.copy(albums = incoming.albums)
                    SearchTab.ARTISTS -> prev.copy(artists = incoming.artists)
                    SearchTab.PLAYLISTS -> prev.copy(playlists = incoming.playlists)
                }
            } else {
                incoming
            }
            _ui.value = _ui.value.copy(searchLoading = false, searchResults = merged)
        } else {
            _ui.value = _ui.value.copy(searchLoading = false)
        }
    }

    // Detail screens (Playlists / Albums / Artists / Liked / History / Local Playlist)
    fun openRemoteCollection(summary: CollectionSummary) {
        if (summary.isLocalPlaylist) {
            val pl = library.value.playlists.find { it.id == summary.id } ?: return
            _ui.value = _ui.value.copy(
                detail = CollectionDetail(
                    id = pl.id,
                    title = pl.name,
                    subtitle = "${pl.tracks.size}",
                    thumbnailUrl = pl.tracks.firstOrNull()?.thumbnailUrl,
                    tracks = pl.tracks,
                    isLocalPlaylist = true,
                ),
            )
            prewarmFirstTrack(pl.tracks)
            return
        }
        viewModelScope.launch {
            _ui.value = _ui.value.copy(
                detailLoading = true,
                detail = CollectionDetail(
                    id = summary.id,
                    title = summary.title,
                    subtitle = summary.subtitle,
                    thumbnailUrl = summary.thumbnailUrl,
                    isAlbum = summary.isAlbum,
                    isArtist = summary.isArtist,
                ),
            )
            var prewarmed = false
            val res = app.ytmClient.getCollectionDetail(
                browseOrPlaylistId = summary.id,
                isAlbum = summary.isAlbum,
                isArtist = summary.isArtist,
                onBatchLoaded = { batch ->
                    var shouldPrewarm = false
                    _ui.update { cur ->
                        val detail = cur.detail
                        if (detail != null && detail.id == summary.id) {
                            if (!prewarmed && batch.isNotEmpty()) {
                                prewarmed = true
                                shouldPrewarm = true
                            }
                            cur.copy(detail = detail.copy(tracks = batch))
                        } else {
                            cur
                        }
                    }
                    if (shouldPrewarm) prewarmFirstTrack(batch)
                },
            )
            res.onSuccess { detail ->
                if (_ui.value.detail?.id == summary.id) {
                    _ui.value = _ui.value.copy(detailLoading = false, detail = detail)
                }
                if (!prewarmed) prewarmFirstTrack(detail.tracks)
            }.onFailure { err ->
                _ui.value = _ui.value.copy(detailLoading = false)
                showToast(err.message ?: "Не удалось открыть")
            }
        }
    }

    fun openLikedSongs() {
        val lang = settings.value.language
        val tracks = library.value.likedTracks
        _ui.value = _ui.value.copy(
            detail = CollectionDetail(
                id = "sona_liked",
                title = lang.t("Избранное", "Liked Songs"),
                subtitle = "${tracks.size}",
                thumbnailUrl = tracks.firstOrNull()?.thumbnailUrl,
                tracks = tracks,
            ),
        )
        prewarmFirstTrack(tracks)
    }

    fun openHistory() {
        val lang = settings.value.language
        val tracks = library.value.history
        _ui.value = _ui.value.copy(
            detail = CollectionDetail(
                id = "sona_history",
                title = lang.t("История", "History"),
                subtitle = "${tracks.size}",
                thumbnailUrl = tracks.firstOrNull()?.thumbnailUrl,
                tracks = tracks,
            ),
        )
    }

    fun openDownloadedTracks() {
        val lang = settings.value.language
        val entries = library.value.downloadedTracks.values.sortedByDescending { it.downloadedAtMs }
        val tracks = entries.map { it.track }
        _ui.value = _ui.value.copy(
            detail = CollectionDetail(
                id = "sona_offline",
                title = lang.t("Скачанные (Оффлайн)", "Downloaded (Offline)"),
                subtitle = "${tracks.size}",
                thumbnailUrl = tracks.firstOrNull()?.thumbnailUrl,
                tracks = tracks,
            ),
        )
    }

    // Offline Downloads
    fun toggleTrackDownload(track: Track) {
        val lang = settings.value.language
        val active = downloads.value[track.id]
        when {
            active != null && active.status != DownloadStatus.FAILED -> {
                app.offlineManager.cancelDownload(track.id)
                showToast(lang.t("Загрузка отменена", "Download cancelled"))
            }
            app.offlineManager.isDownloaded(track.id) -> {
                app.offlineManager.deleteDownload(track.id)
                refreshOfflineSize()
                showToast(lang.t("Удалено из оффлайна: ${track.title}", "Removed download: ${track.title}"))
            }
            else -> {
                app.offlineManager.downloadTrack(track)
                showToast(lang.t("Скачиваем: ${track.title}", "Downloading: ${track.title}"))
            }
        }
    }

    fun downloadAllTracks(tracks: List<Track>) {
        val lang = settings.value.language
        val count = app.offlineManager.downloadTracks(tracks)
        if (count > 0) {
            showToast(lang.t("Поставлено на загрузку: $count треков", "Queued $count tracks for offline"))
        } else {
            showToast(lang.t("Все треки уже скачаны оффлайн", "All tracks are already downloaded"))
        }
    }

    fun cancelAllDownloads() {
        app.offlineManager.cancelAllDownloads()
        showToast(settings.value.language.t("Загрузки остановлены", "Downloads cancelled"))
    }

    fun clearAllDownloads() {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { app.offlineManager.deleteAllDownloads() }
            refreshOfflineSize()
            showToast(settings.value.language.t("Все оффлайн-треки удалены", "All offline downloads removed"))
        }
    }

    fun refreshOfflineSize() {
        viewModelScope.launch {
            val bytes = withContext(Dispatchers.IO) { app.offlineManager.totalOfflineBytes() }
            _ui.update { it.copy(offlineBytes = bytes) }
        }
    }

    private fun prewarmFirstTrack(tracks: List<Track>) {
        if (!playback.value.isPlaying && tracks.isNotEmpty()) {
            val first = tracks.first()
            if (first.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
                viewModelScope.launch { app.streamResolver.prewarmTrack(first.id) }
            }
        }
    }

    // Playlists & Local Audio
    fun createLocalPlaylist(name: String) {
        val pl = app.libraryStore.createPlaylist(name)
        showToast(settings.value.language.t("Плейлист «${pl.name}» создан", "Created \"${pl.name}\""))
    }

    fun addTrackToLocalPlaylist(playlistId: String, track: Track) {
        val added = app.libraryStore.addTrackToPlaylist(playlistId, track)
        val lang = settings.value.language
        showToast(
            if (added) lang.t("Добавлено в плейлист", "Added to playlist")
            else lang.t("Трек уже в плейлисте", "Already in playlist"),
        )
        _ui.value = _ui.value.copy(addToPlaylistTrack = null)
    }

    fun scanLocalMusic() {
        viewModelScope.launch {
            val found = LocalMusicScanner.scan(app)
            _ui.value = _ui.value.copy(localTracks = found)
            val lang = settings.value.language
            showToast(lang.t("Найдено локальных треков: ${found.size}", "Found ${found.size} local tracks"))
        }
    }

    // Google Account Sign-In & Full Paginated Library Sync (100..10,000+ tracks!)
    fun onGoogleCookiesCaptured(rawCookies: String) {
        app.libraryStore.saveCookies(rawCookies)
        _ui.value = _ui.value.copy(googleLoginOpen = false)
        showToast(settings.value.language.t("Аккаунт Google подключён — загружаем всю медиатеку...", "Google connected — syncing full library..."))
        syncGoogleLibrary(showSummaryToast = true)
    }

    fun signOutGoogle() {
        syncJob?.cancel()
        app.libraryStore.saveCookies(null)
        runCatching {
            val cm = CookieManager.getInstance()
            cm.removeAllCookies(null)
            cm.flush()
            WebStorage.getInstance().deleteAllData()
        }
        _ui.update { it.copy(remotePlaylists = emptyList(), syncingLibrary = false) }
        showToast(settings.value.language.t("Вы вышли из аккаунта Google", "Signed out of Google"))
    }

    fun syncGoogleLibrary(showSummaryToast: Boolean = true) {
        syncJob?.cancel()
        syncJob = viewModelScope.launch {
            _ui.update { it.copy(syncingLibrary = true) }
            val lang = settings.value.language
            val likedResult = app.ytmClient.getLikedSongs { batch ->
                app.libraryStore.mergeRemoteLikedTracks(batch)
                // If user is currently viewing Liked Songs detail, refresh it live!
                val curTracks = app.libraryStore.library.value.likedTracks
                _ui.update { cur ->
                    if (cur.detail?.id == "sona_liked") {
                        cur.copy(
                            detail = cur.detail.copy(
                                tracks = curTracks,
                                subtitle = "${curTracks.size}",
                            ),
                        )
                    } else {
                        cur
                    }
                }
            }
            val liked = likedResult.getOrNull().orEmpty()
            if (liked.isNotEmpty()) {
                app.libraryStore.mergeRemoteLikedTracks(liked)
            }
            val playlists = app.ytmClient.getSavedPlaylists().getOrDefault(emptyList())
            _ui.value = _ui.value.copy(
                remotePlaylists = playlists,
                syncingLibrary = false,
            )
            if (showSummaryToast) {
                val totalLiked = app.libraryStore.library.value.likedTracks.size
                showToast(
                    lang.t(
                        "Синхронизировано: $totalLiked треков и ${playlists.size} плейлистов",
                        "Synced: $totalLiked liked tracks & ${playlists.size} playlists",
                    ),
                )
            }
        }
    }

    // Sound Panel & DSP + Custom EQ Presets
    fun setEqEnabled(enabled: Boolean) = updateSoundAndApply { it.copy(eqEnabled = enabled) }

    fun selectEqPreset(preset: EqPreset) = updateSoundAndApply {
        it.copy(
            preset = preset,
            bands = preset.bands,
            preampDb = preset.preampDb,
            eqEnabled = preset != EqPreset.FLAT || it.eqEnabled,
        )
    }

    fun saveCustomEqPreset(name: String) {
        val s = sound.value
        val saved = app.libraryStore.saveCustomEqPreset(name, s.bands, s.preampDb)
        showToast(settings.value.language.t("Пресет «${saved.name}» сохранён", "Saved EQ preset \"${saved.name}\""))
    }

    fun applyCustomEqPreset(preset: CustomEqPreset) {
        updateSoundAndApply {
            it.copy(
                eqEnabled = true,
                preset = EqPreset.CUSTOM,
                bands = preset.bands,
                preampDb = preset.preampDb,
            )
        }
        showToast(settings.value.language.t("Пресет: ${preset.name}", "Applied: ${preset.name}"))
    }

    fun deleteCustomEqPreset(presetId: String) {
        app.libraryStore.deleteCustomEqPreset(presetId)
    }

    fun setEqBand(index: Int, gainDb: Float) = updateSoundAndApply { cur ->
        val next = cur.bands.toMutableList()
        if (index in next.indices) next[index] = gainDb.coerceIn(-12f, 12f)
        cur.copy(eqEnabled = true, preset = EqPreset.CUSTOM, bands = next)
    }

    fun setPreampDb(db: Float) = updateSoundAndApply {
        it.copy(preampDb = db.coerceIn(-12f, 12f), eqEnabled = true)
    }

    fun setPlaybackSpeed(speed: Float) = updateSoundAndApply {
        it.copy(speed = speed.coerceIn(0.5f, 2.0f))
    }

    fun setSpatialMode(mode: SpatialMode) = updateSoundAndApply { it.copy(spatialMode = mode) }

    fun setReverbPreset(preset: ReverbPreset) = updateSoundAndApply { it.copy(reverbPreset = preset) }

    fun resetSound() = updateSoundAndApply { SoundSettings() }

    fun toggleRememberTrackSound() {
        val track = playback.value.currentTrack ?: return
        val remembered = app.libraryStore.toggleRememberTrackSound(track.id, sound.value)
        val lang = settings.value.language
        showToast(
            if (remembered) lang.t("Настройки звука запомнены для трека", "Saved sound profile for track")
            else lang.t("Профиль звука для трека удалён", "Cleared track sound profile"),
        )
    }

    private fun updateSoundAndApply(transform: (SoundSettings) -> SoundSettings) {
        app.libraryStore.updateSound(transform)
        app.playbackController.applySound(app.libraryStore.sound.value)
    }

    // Listen Together Rooms
    fun createRoom(roomName: String) {
        viewModelScope.launch {
            val s = settings.value
            val res = roomsClient.createRoom(s.roomServerUrl, s.roomDisplayName, roomName)
            res.onSuccess { code ->
                showToast(s.language.t("Комната создана: $code", "Room created: $code"))
            }.onFailure { err ->
                showToast(err.message ?: "Не удалось создать комнату")
            }
        }
    }

    fun joinRoom(code: String) {
        val s = settings.value
        roomsClient.joinRoom(s.roomServerUrl, code, s.roomDisplayName)
    }

    fun leaveRoom() = roomsClient.disconnect()
    fun sendRoomChat(text: String) = roomsClient.sendChat(text)

    // Sona Connect (Spotify Connect-style multi-device control & handoff)
    fun setConnectDeviceName(name: String) = updateSettings {
        it.copy(connectDeviceName = name.take(32))
    }

    fun generateConnectPairKey() {
        viewModelScope.launch {
            val s = settings.value
            val res = connectClient.createPairKey(s.roomServerUrl)
            res.onSuccess { key ->
                app.libraryStore.updateSettings {
                    it.copy(connectPairKey = key, connectAutoConnect = true)
                }
                connectClient.connect(s.roomServerUrl, key, s.connectDeviceName)
                showToast(
                    s.language.t(
                        "Ключ Sona Connect: $key — введи его на ПК",
                        "Sona Connect key: $key — enter it on PC",
                    ),
                )
            }.onFailure { err ->
                showToast(err.message ?: "Не удалось создать ключ")
            }
        }
    }

    fun connectWithPairKey(rawKey: String) {
        val key = ConnectClient.normalizePairKey(rawKey)
        if (key.replace("-", "").length < ConnectClient.MIN_PAIR_KEY_CHARS) {
            showToast(settings.value.language.t("Введите ключ (от 8 символов)", "Enter a pair key (8+ chars)"))
            return
        }
        val s = settings.value
        app.libraryStore.updateSettings {
            it.copy(connectPairKey = key, connectAutoConnect = true)
        }
        connectClient.connect(s.roomServerUrl, key, s.connectDeviceName)
    }

    fun disconnectConnect() {
        connectClient.disconnect()
        app.libraryStore.updateSettings { it.copy(connectAutoConnect = false) }
        showToast(settings.value.language.t("Sona Connect отключён", "Sona Connect disconnected"))
    }

    fun transferConnectToDevice(targetDeviceId: String = connectClient.deviceId) {
        val pb = playback.value
        if (targetDeviceId != connectClient.deviceId) {
            // Moving audio to another device: push our live state first so the hub has the track.
            pushConnectState(force = true)
            connectClient.transferToDevice(
                targetDeviceId,
                fallbackTrack = pb.currentTrack,
                fallbackQueue = pb.queue.drop(pb.currentIndex.coerceAtLeast(0)),
                fallbackPositionMs = pb.positionMs,
                fallbackDurationMs = pb.durationMs,
            )
        } else {
            connectClient.transferToDevice(targetDeviceId)
        }
    }

    fun sendConnectRemoteCommand(command: String) {
        connectClient.sendCommand(command)
    }

    fun sendConnectRemoteVolume(volume: Float) {
        val v = volume.coerceIn(0f, 1f)
        connectClient.sendCommand(
            command = "SET_VOLUME",
            payload = org.json.JSONObject().put("volume", v.toDouble()),
        )
    }

    fun sendConnectRemoteSeek(positionMs: Long) {
        connectClient.sendCommand(
            command = "SEEK",
            payload = org.json.JSONObject().put("position_ms", positionMs.coerceAtLeast(0L)),
        )
    }

    private fun readDeviceMusicVolume(): Float {
        val am = app.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return 0.8f
        val max = am.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
        val cur = am.getStreamVolume(AudioManager.STREAM_MUSIC)
        return (cur.toFloat() / max.toFloat()).coerceIn(0f, 1f)
    }

    private fun setDeviceMusicVolume(fraction: Float) {
        val am = app.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return
        val max = am.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
        val target = (fraction.coerceIn(0f, 1f) * max).toInt().coerceIn(0, max)
        am.setStreamVolume(AudioManager.STREAM_MUSIC, target, 0)
    }

    private fun handleConnectRemoteCommand(command: String, payload: org.json.JSONObject) {
        when (command.uppercase()) {
            "PLAY" -> app.playbackController.setPlaying(true)
            "PAUSE" -> app.playbackController.setPlaying(false)
            "TOGGLE" -> app.playbackController.togglePlayPause()
            "NEXT" -> app.playbackController.next()
            "PREV" -> app.playbackController.previous()
            "SEEK" -> app.playbackController.seekTo(payload.optLong("position_ms", 0L))
            "SET_VOLUME" -> {
                val vol = payload.optDouble("volume", 0.8).toFloat()
                lastRemoteVolumeSetMs = SystemClock.elapsedRealtime()
                setDeviceMusicVolume(vol)
            }
            "SET_SHUFFLE" -> {
                val desired = payload.optBoolean("enabled", !playback.value.shuffle)
                if (desired != playback.value.shuffle) app.playbackController.toggleShuffle()
            }
            "CYCLE_REPEAT" -> app.playbackController.cycleRepeat()
            "PLAY_TRACK" -> {
                val trObj = payload.optJSONObject("track") ?: return
                val track = ConnectClient.jsonToTrack(trObj) ?: return
                val qArr = payload.optJSONArray("queue")
                val list = buildList {
                    if (qArr != null) {
                        for (i in 0 until qArr.length()) {
                            qArr.optJSONObject(i)?.let(ConnectClient::jsonToTrack)?.let(::add)
                        }
                    }
                }.ifEmpty { listOf(track) }
                val idx = list.indexOfFirst { it.id == track.id }.coerceAtLeast(0)
                app.playbackController.playTracks(list, idx, isWave = false)
            }
        }
    }

    private fun pushConnectState(force: Boolean) {
        val cs = connectState.value
        if (!cs.connected) return
        val pb = playback.value
        val isActive = cs.activeDeviceId == null || cs.activeDeviceId == connectClient.deviceId
        if (!isActive && !pb.isPlaying) return

        val now = System.currentTimeMillis()
        if (!force && (now - lastConnectPushMs) < 2800L) return
        if (!force && (SystemClock.elapsedRealtime() - lastRemoteVolumeSetMs) < 1500L) return
        lastConnectPushMs = now

        val orderedQueue = buildList {
            pb.currentTrack?.let(::add)
            if (pb.currentIndex in pb.queue.indices) {
                for (i in (pb.currentIndex + 1) until pb.queue.size) {
                    add(pb.queue[i])
                    if (size >= 60) break
                }
            }
        }
        connectClient.pushStateUpdate(
            track = pb.currentTrack,
            queue = orderedQueue,
            queueIndex = 0,
            isPlaying = pb.isPlaying,
            positionMs = pb.positionMs,
            durationMs = pb.durationMs,
            shuffle = pb.shuffle,
            repeatMode = pb.repeatMode,
            volume = readDeviceMusicVolume(),
            forceClaim = force && pb.isPlaying,
        )
    }

    // Settings & Customization Studio
    fun updateSettings(transform: (AppSettings) -> AppSettings) {
        val prevLang = settings.value.language
        app.libraryStore.updateSettings(transform)
        val next = settings.value
        if (next.language != prevLang) {
            loadHomeFeed()
        }
        if (ui.value.dynamicAccent == null) {
            playback.value.currentTrack?.let(::extractAccentFromTrack)
        }
    }

    fun resetAppearance() {
        val cur = settings.value
        clearCustomBackgroundFiles()
        app.libraryStore.updateSettings {
            AppSettings(
                language = cur.language,
                audioCacheMaxMb = cur.audioCacheMaxMb,
                roomServerUrl = cur.roomServerUrl,
                roomDisplayName = cur.roomDisplayName,
                connectPairKey = cur.connectPairKey,
                connectDeviceName = cur.connectDeviceName,
                connectDeviceId = cur.connectDeviceId,
                connectAutoConnect = cur.connectAutoConnect,
            )
        }
        showToast(cur.language.t("Оформление сброшено", "Appearance reset to defaults"))
    }

    /**
     * Copies a user-selected image, GIF, or MP4/WebM video from Android's document picker into
     * app-private `sona_data/media/` so the custom wallpaper persists forever across reboots.
     */
    fun importCustomBackground(uri: Uri) {
        viewModelScope.launch {
            val lang = settings.value.language
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val mime = app.contentResolver.getType(uri).orEmpty().lowercase()
                    val isVideo = mime.startsWith("video/")
                    val ext = MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)
                        ?.takeIf { it.isNotBlank() }
                        ?: if (isVideo) "mp4" else "jpg"
                    clearCustomBackgroundFiles()
                    val dest = File(app.libraryStore.mediaDir, "custom_bg_${System.currentTimeMillis()}.$ext")
                    app.contentResolver.openInputStream(uri)?.use { input ->
                        dest.outputStream().use { output -> input.copyTo(output) }
                    } ?: error("Cannot read selected file")
                    dest.absolutePath to isVideo
                }
            }
            result.onSuccess { (path, isVideo) ->
                app.libraryStore.updateSettings {
                    it.copy(
                        backgroundMode = BackgroundMode.MEDIA,
                        backgroundMediaPath = path,
                        backgroundIsVideo = isVideo,
                        glassEnabled = true,
                    )
                }
                showToast(
                    if (isVideo) lang.t("Видео-фон установлен", "Video wallpaper set")
                    else lang.t("Фон установлен", "Wallpaper set"),
                )
            }.onFailure { err ->
                showToast(err.message ?: lang.t("Не удалось загрузить файл", "Failed to load media"))
            }
        }
    }

    fun clearCustomBackground() {
        clearCustomBackgroundFiles()
        app.libraryStore.updateSettings {
            it.copy(
                backgroundMode = BackgroundMode.SOLID,
                backgroundMediaPath = null,
                backgroundIsVideo = false,
            )
        }
        showToast(settings.value.language.t("Фон удалён", "Background removed"))
    }

    private fun clearCustomBackgroundFiles() {
        runCatching {
            app.libraryStore.mediaDir.listFiles()?.forEach { it.delete() }
        }
    }

    fun setRoomDisplayName(name: String) = updateSettings { it.copy(roomDisplayName = name.take(28)) }

    fun refreshCacheSize() {
        viewModelScope.launch {
            val bytes = withContext(Dispatchers.IO) {
                app.libraryStore.measureAudioCacheBytes(app.audioCacheDir)
            }
            _ui.update { it.copy(audioCacheBytes = bytes) }
        }
    }

    @OptIn(UnstableApi::class)
    fun clearAudioCache() {
        viewModelScope.launch {
            app.libraryStore.clearAudioCache(app.audioCache, app.audioCacheDir)
            refreshCacheSize()
            showToast(settings.value.language.t("Аудио-кэш очищен", "Audio cache cleared"))
        }
    }

    // Lyrics & Dynamic Cover Color extraction
    private fun loadLyricsForTrack(track: Track) {
        lyricsJob?.cancel()
        app.lyricsClient.peekCached(track.id)?.takeIf { it.trackId == track.id }?.let { cached ->
            _ui.value = _ui.value.copy(lyrics = cached, lyricsLoading = false)
            return
        }
        // Check offline downloaded lyrics first (works completely without internet!)
        app.offlineManager.getOfflineLyrics(track.id)?.takeIf { it.trackId == track.id }?.let { offlineDoc ->
            _ui.value = _ui.value.copy(lyrics = offlineDoc, lyricsLoading = false)
            return
        }
        _ui.value = _ui.value.copy(lyrics = null, lyricsLoading = true)
        lyricsJob = viewModelScope.launch {
            val doc = app.lyricsClient.fetchLyrics(track).getOrNull()?.takeIf { it.trackId == track.id }
            if (effectivePlayback.value.currentTrack?.id == track.id) {
                _ui.value = _ui.value.copy(lyrics = doc, lyricsLoading = false)
            }
        }
    }

    private fun extractAccentFromTrack(track: Track) {
        val offlineCover = app.offlineManager.getOfflineCoverFile(track.id)
        val source: Any = offlineCover ?: track.thumbnailUrl ?: return
        viewModelScope.launch {
            val req = ImageRequest.Builder(app)
                .data(source)
                .allowHardware(false)
                .size(128)
                .build()
            val result = runCatching { imageLoader.execute(req) }.getOrNull()
            val bmp = ((result as? SuccessResult)?.drawable as? BitmapDrawable)?.bitmap ?: return@launch
            val swatch = withContext(Dispatchers.Default) {
                val palette = Palette.from(bmp).generate()
                palette.lightVibrantSwatch
                    ?: palette.vibrantSwatch
                    ?: palette.lightMutedSwatch
                    ?: palette.dominantSwatch
            }
            if (swatch != null && effectivePlayback.value.currentTrack?.id == track.id) {
                _ui.update { it.copy(dynamicAccent = Color(swatch.rgb)) }
            }
        }
    }

    fun showToast(message: String) {
        toastJob?.cancel()
        _ui.value = _ui.value.copy(toastMessage = message)
        toastJob = viewModelScope.launch {
            delay(2800)
            _ui.value = _ui.value.copy(toastMessage = null)
        }
    }

    override fun onCleared() {
        lanDiscovery.stop()
        roomsClient.disconnect()
        connectClient.disconnect()
        super.onCleared()
    }
}
