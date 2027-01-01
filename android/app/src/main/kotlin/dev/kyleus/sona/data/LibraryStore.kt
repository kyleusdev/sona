package dev.kyleus.sona.data

import android.content.Context
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.cache.SimpleCache
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.CustomEqPreset
import dev.kyleus.sona.model.DownloadedTrackEntry
import dev.kyleus.sona.model.LocalPlaylist
import dev.kyleus.sona.model.SoundSettings
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.network.YtmAuthHelper
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference

@Serializable
data class PersistedLibrary(
    val likedTracks: List<Track> = emptyList(),
    val history: List<Track> = emptyList(),
    val playlists: List<LocalPlaylist> = emptyList(),
    val trackSoundMap: Map<String, SoundSettings> = emptyMap(),
    val customEqPresets: List<CustomEqPreset> = emptyList(),
    val downloadedTracks: Map<String, DownloadedTrackEntry> = emptyMap(),
)

/**
 * Atomic, serialized off-main-thread JSON persistence for Sona Android:
 * liked songs (up to 10,000), history, playlists, per-track DSP memory, custom EQ presets,
 * full appearance/backdrop settings, and YouTube Music session cookies.
 */
class LibraryStore(context: Context) {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        prettyPrint = false
    }

    val dataDir = File(context.filesDir, "sona_data").apply { mkdirs() }
    val mediaDir = File(dataDir, "media").apply { mkdirs() }
    private val libraryFile = File(dataDir, "library.json")
    private val settingsFile = File(dataDir, "settings.json")
    private val soundFile = File(dataDir, "sound.json")
    private val cookiesFile = File(dataDir, "ytm_cookies.txt")

    private val persistExecutor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "sona-library-io").apply { isDaemon = true }
    }
    private val pendingLibrarySnapshot = AtomicReference<PersistedLibrary?>(null)
    private val pendingSettingsSnapshot = AtomicReference<AppSettings?>(null)
    private val pendingSoundSnapshot = AtomicReference<SoundSettings?>(null)
    private val libraryLock = Any()
    private val settingsLock = Any()
    private val soundLock = Any()

    private val _library = MutableStateFlow(loadLibrary())
    val library: StateFlow<PersistedLibrary> = _library.asStateFlow()

    private val _settings = MutableStateFlow(loadSettings())
    val settings: StateFlow<AppSettings> = _settings.asStateFlow()

    private val _sound = MutableStateFlow(loadSound())
    val sound: StateFlow<SoundSettings> = _sound.asStateFlow()

    private val _cookies = MutableStateFlow(loadCookies())
    val cookies: StateFlow<String?> = _cookies.asStateFlow()

    fun isSignedIn(): Boolean = YtmAuthHelper.hasValidSession(_cookies.value)

    fun isLiked(trackId: String): Boolean = _library.value.likedTracks.any { it.id == trackId }

    private inline fun mutateLibrary(transform: (PersistedLibrary) -> PersistedLibrary): PersistedLibrary {
        val updated = synchronized(libraryLock) {
            val next = transform(_library.value)
            _library.value = next
            next
        }
        scheduleLibraryPersist(updated)
        return updated
    }

    fun toggleLike(track: Track): Boolean {
        var nowLiked = false
        mutateLibrary { current ->
            val exists = current.likedTracks.any { it.id == track.id }
            nowLiked = !exists
            val nextLiked = if (exists) {
                current.likedTracks.filterNot { it.id == track.id }
            } else {
                listOf(track) + current.likedTracks.filterNot { it.id == track.id }
            }
            current.copy(likedTracks = nextLiked.take(MAX_LIKED_TRACKS))
        }
        return nowLiked
    }

    fun mergeRemoteLikedTracks(remote: List<Track>) {
        if (remote.isEmpty()) return
        mutateLibrary { current ->
            val merged = (remote + current.likedTracks).distinctBy { it.id }.take(MAX_LIKED_TRACKS)
            current.copy(likedTracks = merged)
        }
    }

    fun recordHistory(track: Track) {
        mutateLibrary { current ->
            val next = (listOf(track) + current.history.filterNot { it.id == track.id }).take(300)
            current.copy(history = next)
        }
    }

    fun createPlaylist(name: String): LocalPlaylist {
        val pl = LocalPlaylist(
            id = "local_${UUID.randomUUID().toString().take(8)}",
            name = name.trim().ifBlank { "Новый плейлист" },
        )
        mutateLibrary { cur -> cur.copy(playlists = listOf(pl) + cur.playlists) }
        return pl
    }

    fun deletePlaylist(playlistId: String) {
        mutateLibrary { cur -> cur.copy(playlists = cur.playlists.filterNot { it.id == playlistId }) }
    }

    fun addTrackToPlaylist(playlistId: String, track: Track): Boolean {
        var added = false
        synchronized(libraryLock) {
            val cur = _library.value
            val nextPlaylists = cur.playlists.map { pl ->
                if (pl.id == playlistId && pl.tracks.none { it.id == track.id }) {
                    added = true
                    pl.copy(tracks = pl.tracks + track)
                } else {
                    pl
                }
            }
            if (added) {
                val updated = cur.copy(playlists = nextPlaylists)
                _library.value = updated
                scheduleLibraryPersist(updated)
            }
        }
        return added
    }

    fun removeTrackFromPlaylist(playlistId: String, trackId: String) {
        mutateLibrary { cur ->
            val nextPlaylists = cur.playlists.map { pl ->
                if (pl.id == playlistId) {
                    pl.copy(tracks = pl.tracks.filterNot { it.id == trackId })
                } else {
                    pl
                }
            }
            cur.copy(playlists = nextPlaylists)
        }
    }

    fun saveCustomEqPreset(name: String, bands: List<Float>, preampDb: Float): CustomEqPreset {
        lateinit var preset: CustomEqPreset
        mutateLibrary { cur ->
            val cleanName = name.trim().take(28).ifBlank { "Пресет ${cur.customEqPresets.size + 1}" }
            preset = CustomEqPreset(
                id = "eq_${UUID.randomUUID().toString().take(8)}",
                name = cleanName,
                bands = bands,
                preampDb = preampDb,
            )
            val filtered = cur.customEqPresets.filterNot { it.name.equals(cleanName, ignoreCase = true) }
            cur.copy(customEqPresets = (listOf(preset) + filtered).take(24))
        }
        return preset
    }

    fun deleteCustomEqPreset(presetId: String) {
        mutateLibrary { cur ->
            cur.copy(customEqPresets = cur.customEqPresets.filterNot { it.id == presetId })
        }
    }

    fun getDownloadedEntry(trackId: String): DownloadedTrackEntry? =
        _library.value.downloadedTracks[trackId]

    fun upsertDownloadedTrack(entry: DownloadedTrackEntry) {
        mutateLibrary { cur ->
            val next = cur.downloadedTracks.toMutableMap()
            next[entry.track.id] = entry
            cur.copy(downloadedTracks = next)
        }
    }

    fun removeDownloadedTrack(trackId: String): DownloadedTrackEntry? {
        var existing: DownloadedTrackEntry? = null
        synchronized(libraryLock) {
            val cur = _library.value
            existing = cur.downloadedTracks[trackId]
            if (existing == null) return null
            val next = cur.downloadedTracks.toMutableMap()
            next.remove(trackId)
            val updated = cur.copy(downloadedTracks = next)
            _library.value = updated
            scheduleLibraryPersist(updated)
        }
        return existing
    }

    fun clearAllDownloadedTracks() {
        mutateLibrary { it.copy(downloadedTracks = emptyMap()) }
    }

    private fun scheduleLibraryPersist(snapshot: PersistedLibrary) {
        val wasIdle = pendingLibrarySnapshot.getAndSet(snapshot) == null
        if (wasIdle) {
            persistExecutor.execute {
                while (true) {
                    val toWrite = pendingLibrarySnapshot.getAndSet(null) ?: break
                    saveAtomically(libraryFile, json.encodeToString(toWrite))
                }
            }
        }
    }

    fun getTrackSound(trackId: String): SoundSettings? = _library.value.trackSoundMap[trackId]

    fun toggleRememberTrackSound(trackId: String, currentSound: SoundSettings): Boolean {
        var remembered = false
        mutateLibrary { cur ->
            val map = cur.trackSoundMap.toMutableMap()
            remembered = if (map.containsKey(trackId)) {
                map.remove(trackId)
                false
            } else {
                map[trackId] = currentSound
                true
            }
            cur.copy(trackSoundMap = map)
        }
        return remembered
    }

    fun updateSettings(transform: (AppSettings) -> AppSettings) {
        val next = synchronized(settingsLock) {
            transform(_settings.value).also { _settings.value = it }
        }
        val wasIdle = pendingSettingsSnapshot.getAndSet(next) == null
        if (wasIdle) {
            persistExecutor.execute {
                while (true) {
                    val toWrite = pendingSettingsSnapshot.getAndSet(null) ?: break
                    saveAtomically(settingsFile, json.encodeToString(toWrite))
                }
            }
        }
    }

    fun updateSound(transform: (SoundSettings) -> SoundSettings) {
        val next = synchronized(soundLock) {
            transform(_sound.value).also { _sound.value = it }
        }
        val wasIdle = pendingSoundSnapshot.getAndSet(next) == null
        if (wasIdle) {
            persistExecutor.execute {
                while (true) {
                    val toWrite = pendingSoundSnapshot.getAndSet(null) ?: break
                    saveAtomically(soundFile, json.encodeToString(toWrite))
                }
            }
        }
    }

    fun saveCookies(rawCookies: String?) {
        val clean = rawCookies?.trim()?.takeIf { it.isNotEmpty() }
        _cookies.value = clean
        persistExecutor.execute {
            if (clean == null) {
                runCatching { cookiesFile.delete() }
            } else {
                saveAtomically(cookiesFile, clean)
            }
        }
    }

    /**
     * Safely evicts every entry from a live ExoPlayer [SimpleCache] without deleting files
     * underneath its open SQLite index.
     */
    @OptIn(UnstableApi::class)
    suspend fun clearAudioCache(audioCache: SimpleCache, cacheDir: File): Long = withContext(Dispatchers.IO) {
        val before = dirSize(cacheDir)
        runCatching {
            val keys = audioCache.keys.toList()
            for (k in keys) {
                runCatching { audioCache.removeResource(k) }
            }
        }
        val after = dirSize(cacheDir)
        (before - after).coerceAtLeast(0L)
    }

    fun measureAudioCacheBytes(cacheDir: File): Long = dirSize(cacheDir)

    private fun dirSize(dir: File): Long {
        if (!dir.exists()) return 0L
        return dir.walkTopDown().filter { it.isFile }.sumOf { it.length() }
    }

    private fun loadLibrary(): PersistedLibrary =
        runCatching {
            if (libraryFile.isFile) json.decodeFromString<PersistedLibrary>(libraryFile.readText())
            else PersistedLibrary()
        }.getOrElse { PersistedLibrary() }

    private fun loadSettings(): AppSettings =
        runCatching {
            if (settingsFile.isFile) json.decodeFromString<AppSettings>(settingsFile.readText())
            else AppSettings()
        }.getOrElse { AppSettings() }

    private fun loadSound(): SoundSettings =
        runCatching {
            if (soundFile.isFile) json.decodeFromString<SoundSettings>(soundFile.readText())
            else SoundSettings()
        }.getOrElse { SoundSettings() }

    private fun loadCookies(): String? =
        runCatching {
            if (cookiesFile.isFile) cookiesFile.readText().trim().takeIf { it.isNotEmpty() }
            else null
        }.getOrNull()

    private fun saveAtomically(target: File, content: String) {
        runCatching {
            val tmp = File(target.parentFile, "${target.name}.${System.nanoTime()}.tmp")
            tmp.writeText(content)
            if (!tmp.renameTo(target)) {
                target.writeText(content)
                tmp.delete()
            }
        }
    }

    companion object {
        const val MAX_LIKED_TRACKS = 10_000
    }
}
