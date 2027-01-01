package dev.kyleus.sona.audio

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.TransferListener
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import dev.kyleus.sona.MainActivity
import dev.kyleus.sona.SonaApplication
import kotlin.math.min

/**
 * Background Media3 `MediaSessionService` driving Sona's audio engine on Android 15 / One UI 7:
 * - Integrates seamlessly with Samsung Now Bar, Lock Screen, Quick Panel, and Galaxy Buds AVRCP
 * - Runs Sona's custom 64-bit [SonaDspAudioProcessor] (10-band EQ, 8D/16D Spatial, Reverb, Limiter)
 * - Plays offline downloaded & local audio files directly with zero network calls or cache duplication
 * - Streams remote `googlevideo.com` audio in 512 KiB HTTP `Range` chunks to bypass YouTube's
 *   plain-GET throttle and keep startup & seek latency sub-second
 * - Cleanly stops playback & removes the One UI Now Bar / notification when the user swipes Sona
 *   out of Recent Apps (`onTaskRemoved`).
 */
@OptIn(UnstableApi::class)
class SonaPlaybackService : MediaSessionService() {

    private var mediaSession: MediaSession? = null
    private var player: ExoPlayer? = null

    override fun onCreate() {
        super.onCreate()
        val app = SonaApplication.instance

        val renderersFactory = object : DefaultRenderersFactory(this) {
            override fun buildAudioSink(
                context: Context,
                enableFloatOutput: Boolean,
                enableAudioTrackPlaybackParams: Boolean,
            ): AudioSink {
                return DefaultAudioSink.Builder(context)
                    .setAudioProcessors(arrayOf(app.dspProcessor))
                    .build()
            }
        }.setExtensionRendererMode(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_PREFER)

        // Match each googlevideo stream's exact InnerTube User-Agent (VISIONOS vs IOS vs ANDROID_VR)
        val streamClientWithDynamicUa = app.streamOkHttp.newBuilder()
            .addInterceptor { chain ->
                val orig = chain.request()
                val urlStr = orig.url.toString()
                val desiredUa = app.streamResolver.userAgentForUrl(urlStr)
                val req = orig.newBuilder().header("User-Agent", desiredUa).build()
                chain.proceed(req)
            }
            .build()

        val okHttpFactory = OkHttpDataSource.Factory(streamClientWithDynamicUa)
        val chunkedRemoteFactory = DataSource.Factory {
            GooglevideoChunkedDataSource(okHttpFactory.createDataSource())
        }
        val localFactory = DefaultDataSource.Factory(this)
        val cacheDataSourceFactory = CacheDataSource.Factory()
            .setCache(app.audioCache)
            .setUpstreamDataSourceFactory(chunkedRemoteFactory)
            .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)

        val routingFactory = DataSource.Factory {
            SchemeRoutingDataSource(
                local = localFactory.createDataSource(),
                remote = cacheDataSourceFactory.createDataSource(),
            )
        }

        val audioAttrs = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()

        // Fast-start LoadControl: begin audio playback after 400 ms buffered instead of 2500 ms default!
        val loadControl = DefaultLoadControl.Builder()
            .setBufferDurationsMs(
                /* minBufferMs = */ 15_000,
                /* maxBufferMs = */ 50_000,
                /* bufferForPlaybackMs = */ 400,
                /* bufferForPlaybackAfterRebufferMs = */ 1_000,
            )
            .build()

        val exo = ExoPlayer.Builder(this, renderersFactory)
            .setMediaSourceFactory(DefaultMediaSourceFactory(routingFactory))
            .setLoadControl(loadControl)
            .setAudioAttributes(audioAttrs, true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()

        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        player = exo
        // Expose Next / Previous queue controls to Bluetooth AVRCP headphones, Lock Screen,
        // One UI Now Bar, and Android Auto even though ExoPlayer holds a single active MediaItem.
        val sessionPlayer = object : ForwardingPlayer(exo) {
            override fun getAvailableCommands(): Player.Commands {
                val base = super.getAvailableCommands()
                val hasQueue = app.playbackController.state.value.queue.isNotEmpty()
                return if (hasQueue) {
                    base.buildUpon()
                        .addAll(
                            COMMAND_SEEK_TO_NEXT,
                            COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                            COMMAND_SEEK_TO_PREVIOUS,
                            COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                        )
                        .build()
                } else {
                    base
                }
            }

            override fun isCommandAvailable(command: Int): Boolean {
                val hasQueue = app.playbackController.state.value.queue.isNotEmpty()
                if (hasQueue && (
                        command == COMMAND_SEEK_TO_NEXT ||
                            command == COMMAND_SEEK_TO_NEXT_MEDIA_ITEM ||
                            command == COMMAND_SEEK_TO_PREVIOUS ||
                            command == COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM
                        )
                ) {
                    return true
                }
                return super.isCommandAvailable(command)
            }

            override fun hasNextMediaItem(): Boolean =
                app.playbackController.state.value.queue.isNotEmpty()

            override fun hasPreviousMediaItem(): Boolean =
                app.playbackController.state.value.queue.isNotEmpty()

            override fun seekToNext() {
                app.playbackController.next()
            }

            override fun seekToNextMediaItem() {
                app.playbackController.next()
            }

            override fun seekToPrevious() {
                app.playbackController.previous()
            }

            override fun seekToPreviousMediaItem() {
                app.playbackController.previous()
            }
        }
        mediaSession = MediaSession.Builder(this, sessionPlayer)
            .setSessionActivity(sessionActivity)
            .build()

        app.playbackController.attachPlayer(exo)
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? =
        mediaSession

    override fun onTaskRemoved(rootIntent: Intent?) {
        // User explicitly closed Sona from Recents -> pause, clear session, and dismiss Now Bar island!
        player?.run {
            playWhenReady = false
            pause()
            stop()
            clearMediaItems()
        }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        SonaApplication.instance.playbackController.detachPlayer()
        mediaSession?.run {
            player.release()
            release()
        }
        mediaSession = null
        player = null
        super.onDestroy()
    }
}

/**
 * Wraps upstream HTTP DataSource to split unbounded `googlevideo.com` audio requests into
 * 512 KiB HTTP `Range` chunks so YouTube never applies its ~33 KB/s full-stream throttle during
 * online playback and seeks.
 */
@OptIn(UnstableApi::class)
private class GooglevideoChunkedDataSource(
    private val upstream: DataSource,
) : DataSource {
    private var baseSpec: DataSpec? = null
    private var chunkedMode = false
    private var nextPos = 0L
    private var bytesRemaining = C.LENGTH_UNSET.toLong()
    private var chunkRemaining = 0L
    private var upstreamOpen = false

    override fun addTransferListener(transferListener: TransferListener) {
        upstream.addTransferListener(transferListener)
    }

    override fun open(dataSpec: DataSpec): Long {
        baseSpec = dataSpec
        val host = dataSpec.uri.host?.lowercase().orEmpty()
        val isGoogleVideo = host.contains("googlevideo.com")
        if (!isGoogleVideo) {
            chunkedMode = false
            upstreamOpen = true
            return upstream.open(dataSpec)
        }

        chunkedMode = true
        nextPos = dataSpec.position
        val requestedLen = dataSpec.length
        val firstChunkLen = if (requestedLen != C.LENGTH_UNSET.toLong()) {
            min(requestedLen, STREAM_CHUNK_BYTES)
        } else {
            STREAM_CHUNK_BYTES
        }

        val opened = openChunk(dataSpec, nextPos, firstChunkLen)
        val totalSize = parseTotalFromHeaders()
        // If upstream ignored Range and returned 200 OK (no Content-Range), stream it once
        // without opening further chunked range requests.
        if (totalSize == null) {
            chunkedMode = false
            return opened
        }
        val available = (totalSize - dataSpec.position).coerceAtLeast(0L)
        bytesRemaining = if (requestedLen != C.LENGTH_UNSET.toLong()) {
            min(requestedLen, available)
        } else {
            available
        }
        chunkRemaining = when {
            opened != C.LENGTH_UNSET.toLong() && bytesRemaining != C.LENGTH_UNSET.toLong() ->
                min(opened, bytesRemaining)
            opened != C.LENGTH_UNSET.toLong() -> opened
            else -> firstChunkLen
        }
        return bytesRemaining
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (!chunkedMode) return upstream.read(buffer, offset, length)
        if (length == 0) return 0
        if (bytesRemaining == 0L) return C.RESULT_END_OF_INPUT

        val spec = baseSpec ?: return C.RESULT_END_OF_INPUT
        while (true) {
            if (!upstreamOpen) {
                if (bytesRemaining == 0L) return C.RESULT_END_OF_INPUT
                val nextChunkLen = if (bytesRemaining != C.LENGTH_UNSET.toLong()) {
                    min(bytesRemaining, STREAM_CHUNK_BYTES)
                } else {
                    STREAM_CHUNK_BYTES
                }
                val opened = try {
                    openChunk(spec, nextPos, nextChunkLen)
                } catch (e: androidx.media3.datasource.HttpDataSource.InvalidResponseCodeException) {
                    // HTTP 416 after we already read data means clean EOF!
                    if (e.responseCode == 416 && nextPos > spec.position) {
                        bytesRemaining = 0L
                        return C.RESULT_END_OF_INPUT
                    }
                    throw e
                }
                if (opened == 0L) return C.RESULT_END_OF_INPUT
                chunkRemaining = if (opened != C.LENGTH_UNSET.toLong()) opened else nextChunkLen
            }

            val toRead = if (bytesRemaining != C.LENGTH_UNSET.toLong()) {
                min(length.toLong(), bytesRemaining).toInt()
            } else {
                length
            }
            val n = upstream.read(buffer, offset, toRead)
            if (n == C.RESULT_END_OF_INPUT) {
                closeUpstreamQuietly()
                if (bytesRemaining == 0L) return C.RESULT_END_OF_INPUT
                if (bytesRemaining == C.LENGTH_UNSET.toLong() && chunkRemaining > 0L) {
                    return C.RESULT_END_OF_INPUT
                }
                continue
            }
            nextPos += n
            if (bytesRemaining != C.LENGTH_UNSET.toLong()) {
                bytesRemaining = (bytesRemaining - n).coerceAtLeast(0L)
            }
            if (chunkRemaining > 0L) {
                chunkRemaining = (chunkRemaining - n).coerceAtLeast(0L)
            }
            return n
        }
    }

    override fun getUri(): Uri? = upstream.uri ?: baseSpec?.uri

    override fun getResponseHeaders(): Map<String, List<String>> = upstream.responseHeaders

    override fun close() {
        closeUpstreamQuietly()
        baseSpec = null
        chunkedMode = false
        bytesRemaining = C.LENGTH_UNSET.toLong()
        chunkRemaining = 0L
    }

    private fun openChunk(spec: DataSpec, position: Long, length: Long): Long {
        closeUpstreamQuietly()
        val chunkSpec = spec.buildUpon()
            .setPosition(position)
            .setLength(length)
            .build()
        val res = upstream.open(chunkSpec)
        upstreamOpen = true
        return res
    }

    private fun parseTotalFromHeaders(): Long? {
        val header = upstream.responseHeaders.entries
            .firstOrNull { it.key.equals("Content-Range", ignoreCase = true) }
            ?.value?.firstOrNull()
            ?: return null
        val slash = header.lastIndexOf('/')
        if (slash < 0 || slash == header.lastIndex) return null
        return header.substring(slash + 1).trim().toLongOrNull()?.takeIf { it > 0L }
    }

    private fun closeUpstreamQuietly() {
        if (upstreamOpen) {
            runCatching { upstream.close() }
            upstreamOpen = false
        }
    }

    companion object {
        private const val STREAM_CHUNK_BYTES = 512L * 1024L
    }
}

/**
 * Routes `file://` and `content://` directly to Android's local DataSource (avoiding duplicating
 * already-downloaded offline tracks into SimpleCache) while keeping `http(s)://` cached.
 */
@OptIn(UnstableApi::class)
private class SchemeRoutingDataSource(
    private val local: DataSource,
    private val remote: DataSource,
) : DataSource {
    private var active: DataSource? = null

    override fun addTransferListener(transferListener: TransferListener) {
        local.addTransferListener(transferListener)
        remote.addTransferListener(transferListener)
    }

    override fun open(dataSpec: DataSpec): Long {
        val scheme = dataSpec.uri.scheme?.lowercase()
        val chosen = if (scheme == "http" || scheme == "https") remote else local
        active = chosen
        return chosen.open(dataSpec)
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int =
        active?.read(buffer, offset, length) ?: C.RESULT_END_OF_INPUT

    override fun getUri(): Uri? = active?.uri

    override fun getResponseHeaders(): Map<String, List<String>> =
        active?.responseHeaders ?: emptyMap()

    override fun close() {
        active?.close()
        active = null
    }
}
