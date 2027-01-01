package dev.kyleus.sona.audio

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import android.os.SystemClock
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import dev.kyleus.sona.data.LibraryStore
import dev.kyleus.sona.data.OfflineDownloadManager
import dev.kyleus.sona.data.TasteStore
import dev.kyleus.sona.model.RepeatMode
import dev.kyleus.sona.model.SoundSettings
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.network.StreamResolver
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class PlaybackUiState(
    val currentTrack: Track? = null,
    val queue: List<Track> = emptyList(),
    val currentIndex: Int = -1,
    val isPlaying: Boolean = false,
    val isBuffering: Boolean = false,
    val positionMs: Long = 0L,
    val positionUpdatedAtElapsedMs: Long = 0L,
    val durationMs: Long = 0L,
    val playbackSpeed: Float = 1.0f,
    val shuffle: Boolean = false,
    val repeatMode: RepeatMode = RepeatMode.OFF,
    val playingWave: Boolean = false,
    val formatLabel: String? = null,
    val error: String? = null,
)

/**
 * Coordinates Sona's queue, sub-second stream resolution, gapless next-track URL prefetching,
 * 64-bit DSP settings, playback speed, and background [SonaPlaybackService] control.
 */
class PlaybackController(
    private val context: Context,
    private val resolver: StreamResolver,
    private val libraryStore: LibraryStore,
    private val offlineManager: OfflineDownloadManager,
    private val tasteStore: TasteStore,
    private val dspProcessor: SonaDspAudioProcessor,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private var player: ExoPlayer? = null
    private var controllerBound = false
    private var resolveJob: Job? = null
    private var progressJob: Job? = null
    private var onWaveNeedRefill: (() -> Unit)? = null
    private var onBroadcastTrack: ((Track, Boolean, Long) -> Unit)? = null
    private var onBroadcastPlayPause: ((Boolean, Long) -> Unit)? = null
    private var onBroadcastSeek: ((Long) -> Unit)? = null
    private var onConnectSync: ((Boolean) -> Unit)? = null
    private var suppressRoomBroadcast = false
    private var trackStartedAtMs = 0L
    private var handoffProtectedUntilElapsedMs = 0L
    private var retriedTrackId: String? = null
    private var originalQueue: List<Track> = emptyList()

    private val _state = MutableStateFlow(PlaybackUiState())
    val state: StateFlow<PlaybackUiState> = _state.asStateFlow()

    private val playerListener = object : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            val pos = player?.currentPosition?.coerceAtLeast(0L) ?: _state.value.positionMs
            _state.value = _state.value.copy(
                isPlaying = isPlaying,
                positionMs = pos,
                positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
            )
            if (isPlaying) startProgressLoop() else progressJob?.cancel()
            if (!suppressRoomBroadcast) {
                onBroadcastPlayPause?.invoke(isPlaying, pos)
            }
            // Don't prematurely push `isPlaying = false` while a Connect handoff is still spinning up
            val inHandoffGrace = SystemClock.elapsedRealtime() < handoffProtectedUntilElapsedMs
            if (isPlaying || !inHandoffGrace) {
                onConnectSync?.invoke(true)
            }
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            val buffering = playbackState == Player.STATE_BUFFERING
            val dur = player?.duration?.takeIf { it > 0L } ?: _state.value.durationMs
            _state.value = _state.value.copy(isBuffering = buffering, durationMs = dur)
            if (playbackState == Player.STATE_ENDED) {
                handleTrackEnded()
            }
        }

        override fun onPlayerError(error: PlaybackException) {
            val track = _state.value.currentTrack
            if (track != null && track.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
                resolver.invalidate(track.id)
                // Remove potentially corrupt/partial SimpleCache resource off the Main thread
                val cacheKey = "sona_${track.id}"
                scope.launch(Dispatchers.IO) {
                    runCatching {
                        dev.kyleus.sona.SonaApplication.instance.audioCache.removeResource(cacheKey)
                    }
                }
                // Automatic 1x silent retry using fallback InnerTube client (IOS <-> VISIONOS)
                if (retriedTrackId != track.id) {
                    retriedTrackId = track.id
                    val resumePos = _state.value.positionMs.coerceAtLeast(0L)
                    _state.value = _state.value.copy(isBuffering = true, error = null)
                    loadAndPlayTrack(
                        track = track,
                        startPosMs = resumePos,
                        autoPlay = true,
                        pushConnectBeforePlaying = true,
                        preferFallback = true,
                    )
                    return
                }
            }
            _state.value = _state.value.copy(
                isBuffering = false,
                isPlaying = false,
                error = error.localizedMessage ?: "Ошибка воспроизведения",
            )
        }
    }

    fun setCallbacks(
        onWaveRefill: () -> Unit,
        onRoomTrack: (Track, Boolean, Long) -> Unit,
        onRoomPlayPause: (Boolean, Long) -> Unit,
        onRoomSeek: (Long) -> Unit,
        onConnectSync: (force: Boolean) -> Unit = {},
    ) {
        onWaveNeedRefill = onWaveRefill
        onBroadcastTrack = onRoomTrack
        onBroadcastPlayPause = onRoomPlayPause
        onBroadcastSeek = onRoomSeek
        this.onConnectSync = onConnectSync
    }

    private var controllerFuture: com.google.common.util.concurrent.ListenableFuture<MediaController>? = null
    @Volatile
    private var appInForeground: Boolean = true

    fun setAppForeground(foreground: Boolean) {
        if (appInForeground == foreground) return
        appInForeground = foreground
        if (foreground) {
            if (_state.value.isPlaying) startProgressLoop()
        } else {
            progressJob?.cancel()
            progressJob = null
        }
    }

    fun ensureServiceStarted() {
        if (controllerBound) return
        controllerBound = true
        val token = SessionToken(context, ComponentName(context, SonaPlaybackService::class.java))
        val future = MediaController.Builder(context, token).buildAsync()
        controllerFuture = future
        future.addListener(
            {
                if (runCatching { future.get() }.isFailure) {
                    controllerBound = false
                    controllerFuture = null
                }
            },
            ContextCompat.getMainExecutor(context),
        )
    }

    internal fun attachPlayer(exo: ExoPlayer) {
        player?.removeListener(playerListener)
        player = exo
        exo.addListener(playerListener)
        applySound(libraryStore.sound.value)
        // If user clicked Play or received a Connect handoff while service was spinning up,
        // only start loading if `loadAndPlayTrack` isn't already waiting for `player`, AND preserve positionMs!
        _state.value.currentTrack?.let { pending ->
            if (exo.mediaItemCount == 0 && _state.value.isBuffering && resolveJob?.isActive != true) {
                loadAndPlayTrack(pending, startPosMs = _state.value.positionMs, autoPlay = true)
            }
        }
    }

    internal fun detachPlayer() {
        progressJob?.cancel()
        player?.removeListener(playerListener)
        player = null
        controllerFuture?.let { MediaController.releaseFuture(it) }
        controllerFuture = null
        controllerBound = false
    }

    fun playTracks(tracks: List<Track>, startIndex: Int, isWave: Boolean = false) {
        if (tracks.isEmpty()) return
        val idx = startIndex.coerceIn(0, tracks.lastIndex)
        ensureServiceStarted()
        recordCompletionForOutgoing(completed = false)
        val target = tracks[idx]
        originalQueue = tracks

        val (effectiveQueue, effectiveIndex) = if (_state.value.shuffle && tracks.size > 1) {
            SmartShuffle.shuffle(tracks, anchorTrack = target) to 0
        } else {
            tracks to idx
        }

        _state.value = _state.value.copy(
            currentTrack = target,
            queue = effectiveQueue,
            currentIndex = effectiveIndex,
            playingWave = isWave,
            isBuffering = true,
            positionMs = 0L,
            positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
            durationMs = (target.durationSecs ?: 0L) * 1000L,
            error = null,
        )
        loadAndPlayTrack(target, startPosMs = 0L, autoPlay = true)
        prefetchUpcoming(effectiveQueue, effectiveIndex)
    }

    /**
     * Starts a playlist/collection in true Shuffle mode: enables `shuffle = true`, preserves the
     * unshuffled `originalQueue` for toggling back off, picks a random opening track, and shuffles
     * the entire queue so both playback and the Queue sheet reflect the exact random order.
     */
    fun playShuffled(tracks: List<Track>) {
        if (tracks.isEmpty()) return
        ensureServiceStarted()
        recordCompletionForOutgoing(completed = false)
        originalQueue = tracks
        val shuffled = SmartShuffle.shuffle(tracks)
        val target = shuffled.first()
        _state.value = _state.value.copy(
            currentTrack = target,
            queue = shuffled,
            currentIndex = 0,
            shuffle = true,
            playingWave = false,
            isBuffering = true,
            positionMs = 0L,
            positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
            durationMs = (target.durationSecs ?: 0L) * 1000L,
            error = null,
        )
        loadAndPlayTrack(target, startPosMs = 0L, autoPlay = true)
        prefetchUpcoming(shuffled, 0)
    }

    fun playFromHandoff(
        tracks: List<Track>,
        startIndex: Int,
        positionMs: Long,
        autoPlay: Boolean,
        shuffle: Boolean? = null,
        repeatMode: RepeatMode? = null,
    ) {
        if (tracks.isEmpty()) return
        val idx = startIndex.coerceIn(0, tracks.lastIndex)
        ensureServiceStarted()
        handoffProtectedUntilElapsedMs = SystemClock.elapsedRealtime() + 3_500L
        val target = tracks[idx]
        originalQueue = tracks
        val safePos = positionMs.coerceAtLeast(0L)
        val cur = _state.value
        _state.value = cur.copy(
            currentTrack = target,
            queue = tracks,
            currentIndex = idx,
            shuffle = shuffle ?: cur.shuffle,
            repeatMode = repeatMode ?: cur.repeatMode,
            playingWave = false,
            isBuffering = true,
            positionMs = safePos,
            positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
            durationMs = (target.durationSecs ?: 0L) * 1000L,
            error = null,
        )
        loadAndPlayTrack(target, startPosMs = safePos, autoPlay = autoPlay, pushConnectBeforePlaying = false)
        prefetchUpcoming(tracks, idx)
    }

    fun pauseForHandoff() {
        handoffProtectedUntilElapsedMs = 0L
        player?.pause()
        _state.value = _state.value.copy(
            isPlaying = false,
            positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
        )
    }

    fun setPlaying(play: Boolean) {
        val exo = player
        if (exo == null) {
            if (play) {
                _state.value.currentTrack?.let {
                    ensureServiceStarted()
                    loadAndPlayTrack(it, _state.value.positionMs, autoPlay = true)
                }
            }
            return
        }
        if (play) {
            if (exo.mediaItemCount == 0) {
                _state.value.currentTrack?.let { loadAndPlayTrack(it, _state.value.positionMs, true) }
            } else {
                exo.play()
            }
        } else {
            exo.pause()
        }
    }

    fun appendToQueue(tracks: List<Track>) {
        if (tracks.isEmpty()) return
        val current = _state.value
        val existingIds = current.queue.map { it.id }.toSet()
        val fresh = tracks.filterNot { it.id in existingIds }
        if (fresh.isEmpty()) return
        originalQueue = originalQueue + fresh
        val toAdd = if (current.shuffle) SmartShuffle.shuffle(fresh) else fresh
        _state.value = current.copy(queue = current.queue + toAdd)
    }

    fun playNextInQueue(track: Track) {
        val current = _state.value
        if (current.currentTrack == null) {
            playTracks(listOf(track), 0)
            return
        }
        val list = current.queue.toMutableList()
        val insertAt = (current.currentIndex + 1).coerceIn(0, list.size)
        list.add(insertAt, track)
        originalQueue = originalQueue + track
        _state.value = current.copy(queue = list)
        scope.launch {
            if (track.sourceType == TrackSourceType.YOUTUBE_MUSIC && !offlineManager.isDownloaded(track.id)) {
                resolver.prewarmTrack(track.id)
            }
        }
    }

    fun playFromRemoteRoom(track: Track?, isPlaying: Boolean, positionMs: Long) {
        if (track == null) return
        ensureServiceStarted()
        val cur = _state.value
        suppressRoomBroadcast = true
        if (cur.currentTrack?.id != track.id) {
            _state.value = cur.copy(
                currentTrack = track,
                queue = if (cur.queue.any { it.id == track.id }) cur.queue else listOf(track) + cur.queue,
                currentIndex = 0,
                playingWave = false,
                isBuffering = true,
                positionMs = positionMs,
                error = null,
            )
            loadAndPlayTrack(track, startPosMs = positionMs, autoPlay = isPlaying)
        } else {
            val exo = player
            if (exo != null) {
                val drift = kotlin.math.abs(exo.currentPosition - positionMs)
                if (drift > 1500L) exo.seekTo(positionMs)
                exo.playWhenReady = isPlaying
            }
        }
        scope.launch {
            delay(400)
            suppressRoomBroadcast = false
        }
    }

    fun togglePlayPause() {
        val exo = player
        if (exo == null) {
            _state.value.currentTrack?.let {
                ensureServiceStarted()
                loadAndPlayTrack(it, _state.value.positionMs, autoPlay = true)
            }
            return
        }
        if (exo.isPlaying) {
            exo.pause()
        } else {
            if (exo.mediaItemCount == 0) {
                _state.value.currentTrack?.let { loadAndPlayTrack(it, 0L, true) }
            } else {
                exo.play()
            }
        }
    }

    fun next() {
        val cur = _state.value
        if (cur.queue.isEmpty()) return
        recordCompletionForOutgoing(completed = false)
        val nextIdx = computeNextIndex(cur, manual = true) ?: return
        jumpToQueueIndex(nextIdx)
    }

    fun previous() {
        val cur = _state.value
        val exo = player
        if (exo != null && exo.currentPosition > 3_500L) {
            seekTo(0L)
            return
        }
        if (cur.queue.isEmpty()) return
        val prevIdx = if (cur.currentIndex > 0) cur.currentIndex - 1 else cur.queue.lastIndex
        jumpToQueueIndex(prevIdx)
    }

    fun jumpToQueueIndex(index: Int) {
        val cur = _state.value
        if (index !in cur.queue.indices) return
        val target = cur.queue[index]
        _state.value = cur.copy(
            currentTrack = target,
            currentIndex = index,
            isBuffering = true,
            positionMs = 0L,
            durationMs = (target.durationSecs ?: 0L) * 1000L,
            error = null,
        )
        loadAndPlayTrack(target, startPosMs = 0L, autoPlay = true)
        prefetchUpcoming(cur.queue, index)
        if (cur.playingWave && cur.queue.size - index <= 4) {
            onWaveNeedRefill?.invoke()
        }
    }

    fun removeFromQueue(index: Int) {
        val cur = _state.value
        if (index !in cur.queue.indices || index == cur.currentIndex) return
        val nextList = cur.queue.toMutableList().apply { removeAt(index) }
        val nextIdx = if (index < cur.currentIndex) cur.currentIndex - 1 else cur.currentIndex
        _state.value = cur.copy(queue = nextList, currentIndex = nextIdx)
    }

    fun seekTo(positionMs: Long) {
        val clamped = positionMs.coerceAtLeast(0L)
        player?.seekTo(clamped)
        _state.value = _state.value.copy(
            positionMs = clamped,
            positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
        )
        if (!suppressRoomBroadcast) {
            onBroadcastSeek?.invoke(clamped)
        }
        onConnectSync?.invoke(true)
    }

    /**
     * True Spotify-style shuffle: actually shuffles the live queue (keeping current track first)
     * so the Queue drawer always reflects the real play order AND next tracks prefetch accurately!
     */
    fun toggleShuffle() {
        val cur = _state.value
        val nextShuffle = !cur.shuffle
        if (cur.queue.size <= 1 && originalQueue.size <= 1) {
            _state.value = cur.copy(shuffle = nextShuffle)
            onConnectSync?.invoke(true)
            return
        }
        val current = cur.currentTrack ?: cur.queue.getOrNull(cur.currentIndex)
        if (nextShuffle) {
            if (originalQueue.isEmpty()) originalQueue = cur.queue
            // Always draw from the full `originalQueue` with Spotify-style artist-spread shuffle
            // so EVERY artist in the playlist appears evenly and every toggle yields a fresh order!
            val sourcePool = if (originalQueue.size >= cur.queue.size) originalQueue else cur.queue
            val shuffled = SmartShuffle.shuffle(sourcePool, anchorTrack = current)
            _state.value = cur.copy(shuffle = true, queue = shuffled, currentIndex = 0)
            prefetchUpcoming(shuffled, 0)
        } else {
            val restored = if (originalQueue.isNotEmpty()) originalQueue else cur.queue
            val restoredIdx = current?.let { c -> restored.indexOfFirst { it.id == c.id } }
                ?.takeIf { it >= 0 } ?: 0
            _state.value = cur.copy(shuffle = false, queue = restored, currentIndex = restoredIdx)
            prefetchUpcoming(restored, restoredIdx)
        }
        onConnectSync?.invoke(true)
    }

    fun cycleRepeat() {
        _state.value = _state.value.copy(repeatMode = _state.value.repeatMode.next())
        onConnectSync?.invoke(true)
    }

    fun applySound(sound: SoundSettings) {
        dspProcessor.updateSettings(sound)
        val spd = sound.speed.coerceIn(0.5f, 2.0f)
        player?.playbackParameters = PlaybackParameters(spd, spd)
        if (_state.value.playbackSpeed != spd) {
            _state.value = _state.value.copy(playbackSpeed = spd)
        }
    }

    private fun loadAndPlayTrack(
        track: Track,
        startPosMs: Long,
        autoPlay: Boolean,
        pushConnectBeforePlaying: Boolean = true,
        preferFallback: Boolean = false,
    ) {
        resolveJob?.cancel()
        if (!preferFallback) {
            retriedTrackId = null
            libraryStore.recordHistory(track)
            trackStartedAtMs = System.currentTimeMillis()
        }

        // Apply per-track remembered sound settings if present, else global
        val effectiveSound = libraryStore.getTrackSound(track.id) ?: libraryStore.sound.value
        applySound(effectiveSound)

        resolveJob = scope.launch {
            val mediaUri: Uri
            val formatLabel: String
            val isOfflineOrLocal: Boolean
            val offlineEntry = libraryStore.getDownloadedEntry(track.id)
            val offlineFile = offlineManager.getOfflineAudioFile(track.id)

            if (track.sourceType == TrackSourceType.LOCAL_FILE && !track.localUri.isNullOrBlank()) {
                mediaUri = Uri.parse(track.localUri)
                formatLabel = "LOCAL"
                isOfflineOrLocal = true
            } else if (offlineFile != null) {
                // Instant zero-network offline playback!
                mediaUri = Uri.fromFile(offlineFile)
                formatLabel = "ОФФЛАЙН · ${offlineEntry?.formatLabel ?: "AUDIO"}"
                isOfflineOrLocal = true
            } else {
                val resolved = resolver.resolve(track.id, preferFallback = preferFallback)
                if (resolved.isFailure) {
                    _state.value = _state.value.copy(
                        isBuffering = false,
                        isPlaying = false,
                        error = resolved.exceptionOrNull()?.message ?: "Не удалось загрузить трек",
                    )
                    return@launch
                }
                val stream = resolved.getOrThrow()
                mediaUri = Uri.parse(stream.url)
                val codec = if (stream.mimeType.contains("webm") || stream.mimeType.contains("opus")) "OPUS" else "AAC"
                formatLabel = "$codec ${stream.bitrateKbps}k"
                isOfflineOrLocal = false
            }

            // Wait briefly if MediaSessionService is still spinning up on cold start (up to 4s)
            var waitCount = 0
            while (player == null && waitCount < 80) {
                delay(50)
                waitCount++
            }
            val exo = player ?: return@launch

            val localCover = offlineManager.getOfflineCoverFile(track.id)
            val metadata = MediaMetadata.Builder()
                .setTitle(track.title)
                .setArtist(track.artist)
                .setAlbumTitle(track.album)
                .apply {
                    when {
                        localCover != null -> setArtworkUri(Uri.fromFile(localCover))
                        track.highResThumbnail() != null -> setArtworkUri(Uri.parse(track.highResThumbnail()))
                    }
                }
                .build()

            val itemBuilder = MediaItem.Builder()
                .setMediaId(track.id)
                .setUri(mediaUri)
                .setMediaMetadata(metadata)
            if (!isOfflineOrLocal) {
                itemBuilder.setCustomCacheKey("sona_${track.id}")
            }
            val item = itemBuilder.build()

            _state.value = _state.value.copy(
                formatLabel = formatLabel,
                playbackSpeed = effectiveSound.speed.coerceIn(0.5f, 2.0f),
                positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
                error = null,
            )
            val spd = effectiveSound.speed.coerceIn(0.5f, 2.0f)
            exo.playbackParameters = PlaybackParameters(spd, spd)
            exo.setMediaItem(item, startPosMs)
            exo.prepare()
            exo.playWhenReady = autoPlay

            if (!suppressRoomBroadcast) {
                onBroadcastTrack?.invoke(track, autoPlay, startPosMs)
            }
            if (pushConnectBeforePlaying) {
                onConnectSync?.invoke(true)
            }
        }
    }

    private fun handleTrackEnded() {
        val cur = _state.value
        recordCompletionForOutgoing(completed = true)
        if (cur.repeatMode == RepeatMode.ONE) {
            player?.seekTo(0L)
            player?.play()
            return
        }
        val nextIdx = computeNextIndex(cur, manual = false)
        if (nextIdx != null) {
            jumpToQueueIndex(nextIdx)
        } else {
            _state.value = cur.copy(isPlaying = false, positionMs = 0L)
        }
    }

    private fun computeNextIndex(cur: PlaybackUiState, manual: Boolean): Int? {
        if (cur.queue.isEmpty()) return null
        val next = cur.currentIndex + 1
        return when {
            next < cur.queue.size -> next
            cur.repeatMode == RepeatMode.ALL || manual -> 0
            else -> null
        }
    }

    private fun prefetchUpcoming(queue: List<Track>, currentIndex: Int) {
        // Pre-warm the next 2 tracks in exact play order (including shuffled order!) so Next is ~0.3s
        for (offset in 1..2) {
            val upcoming = queue.getOrNull(currentIndex + offset) ?: continue
            if (upcoming.sourceType == TrackSourceType.YOUTUBE_MUSIC && !offlineManager.isDownloaded(upcoming.id)) {
                scope.launch { resolver.prewarmTrack(upcoming.id) }
            }
        }
    }

    private fun recordCompletionForOutgoing(completed: Boolean) {
        val outgoing = _state.value.currentTrack ?: return
        val heardMs = System.currentTimeMillis() - trackStartedAtMs
        if (completed || heardMs >= 20_000L) {
            tasteStore.recordPlay(outgoing, completed = true)
        } else if (heardMs in 1_500L..12_000L) {
            tasteStore.recordPlay(outgoing, completed = false)
        }
    }

    private fun startProgressLoop() {
        progressJob?.cancel()
        if (!appInForeground) return
        progressJob = scope.launch {
            while (appInForeground) {
                val exo = player
                if (exo != null) {
                    val pos = exo.currentPosition.coerceAtLeast(0L)
                    val dur = exo.duration.takeIf { it > 0L } ?: _state.value.durationMs
                    _state.value = _state.value.copy(
                        positionMs = pos,
                        positionUpdatedAtElapsedMs = SystemClock.elapsedRealtime(),
                        durationMs = dur,
                    )
                }
                delay(100)
            }
        }
    }
}
