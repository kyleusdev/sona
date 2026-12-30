package dev.kyleus.sona

import android.app.Application
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import dev.kyleus.sona.audio.PlaybackController
import dev.kyleus.sona.audio.SonaDspAudioProcessor
import dev.kyleus.sona.data.LibraryStore
import dev.kyleus.sona.data.OfflineDownloadManager
import dev.kyleus.sona.data.TasteStore
import dev.kyleus.sona.network.LyricsClient
import dev.kyleus.sona.network.StreamResolver
import dev.kyleus.sona.network.YtmClient
import okhttp3.ConnectionPool
import okhttp3.Dns
import okhttp3.OkHttpClient
import java.io.File
import java.net.Inet4Address
import java.net.InetAddress
import java.util.concurrent.TimeUnit

@OptIn(UnstableApi::class)
class SonaApplication : Application() {

    lateinit var okHttp: OkHttpClient
        private set
    lateinit var streamOkHttp: OkHttpClient
        private set
    lateinit var libraryStore: LibraryStore
        private set
    lateinit var tasteStore: TasteStore
        private set
    lateinit var ytmClient: YtmClient
        private set
    lateinit var streamResolver: StreamResolver
        private set
    lateinit var lyricsClient: LyricsClient
        private set
    lateinit var offlineManager: OfflineDownloadManager
        private set
    lateinit var dspProcessor: SonaDspAudioProcessor
        private set
    lateinit var audioCacheDir: File
        private set
    lateinit var audioCache: SimpleCache
        private set
    lateinit var playbackController: PlaybackController
        private set

    override fun onCreate() {
        super.onCreate()
        instance = this

        // Prefer IPv4 addresses first so InnerTube player API & googlevideo streams always match IP family
        val ipv4PreferredDns = object : Dns {
            override fun lookup(hostname: String): List<InetAddress> {
                val all = Dns.SYSTEM.lookup(hostname)
                val v4 = all.filterIsInstance<Inet4Address>()
                return if (v4.isNotEmpty()) v4 + all.filterNot { it is Inet4Address } else all
            }
        }

        okHttp = OkHttpClient.Builder()
            .dns(ipv4PreferredDns)
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(20, TimeUnit.SECONDS)
            .connectionPool(ConnectionPool(8, 90, TimeUnit.SECONDS))
            .build()

        streamOkHttp = okHttp.newBuilder()
            .readTimeout(45, TimeUnit.SECONDS)
            .build()

        libraryStore = LibraryStore(this)
        tasteStore = TasteStore(this)
        ytmClient = YtmClient(okHttp) { libraryStore.cookies.value }
        streamResolver = StreamResolver(streamOkHttp) { libraryStore.cookies.value }
        lyricsClient = LyricsClient(okHttp, libraryStore.dataDir)
        offlineManager = OfflineDownloadManager(
            context = this,
            streamHttp = streamOkHttp,
            generalHttp = okHttp,
            resolver = streamResolver,
            lyricsClient = lyricsClient,
            libraryStore = libraryStore,
        )
        dspProcessor = SonaDspAudioProcessor()

        audioCacheDir = File(cacheDir, "sona_audio_cache").apply { mkdirs() }
        val maxCacheBytes = libraryStore.settings.value.audioCacheMaxMb.toLong().coerceIn(64L, 5120L) * 1024L * 1024L
        audioCache = SimpleCache(
            audioCacheDir,
            LeastRecentlyUsedCacheEvictor(maxCacheBytes),
            StandaloneDatabaseProvider(this),
        )

        playbackController = PlaybackController(
            context = this,
            resolver = streamResolver,
            libraryStore = libraryStore,
            offlineManager = offlineManager,
            tasteStore = tasteStore,
            dspProcessor = dspProcessor,
        )
    }

    companion object {
        lateinit var instance: SonaApplication
            private set
    }
}
