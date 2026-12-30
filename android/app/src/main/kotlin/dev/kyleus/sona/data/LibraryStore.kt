package dev.kyleus.sona.data

import android.content.Context
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.CustomEqPreset
import dev.kyleus.sona.model.DownloadedTrackEntry
import dev.kyleus.sona.model.LocalPlaylist
import dev.kyleus.sona.model.SoundSettings
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.network.YtmAuthHelper
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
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
 * Atomic JSON-backed local persistence for Sona Android:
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
    private val libraryLock = Any()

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

    fun toggleLike(track: Track): Boolean {
        val current = _library.value
        val exists = current.likedTracks.any { it.id == track.id }
        val nextLiked = if (exists) {
            current.likedTracks.filterNot { it.id == track.id }
        } else {
            listOf(track) + current.likedTracks.filterNot { it.id == track.id }
        }
        val updated = current.copy(likedTracks = nextLiked.take(MAX_LIKED_TRACKS))
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
        return !exists
    }

    fun mergeRemoteLikedTracks(remote: List<Track>) {
        if (remote.isEmpty()) return
        val current = _library.value
        val merged = (remote + current.likedTracks).distinctBy { it.id }.take(MAX_LIKED_TRACKS)
        val updated = current.copy(likedTracks = merged)
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
    }

    fun recordHistory(track: Track) {
        val current = _library.value
        val next = (listOf(track) + current.history.filterNot { it.id == track.id }).take(300)
        val updated = current.copy(history = next)
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
    }

    fun createPlaylist(name: String): LocalPlaylist {
        val pl = LocalPlaylist(
            id = "local_${UUID.randomUUID().toString().take(8)}",
            name = name.trim().ifBlank { "Новый плейлист" },
        )
        val updated = _library.value.copy(playlists = listOf(pl) + _library.value.playlists)
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
        return pl
    }

    fun deletePlaylist(playlistId: String) {
        val updated = _library.value.copy(
            playlists = _library.value.playlists.filterNot { it.id == playlistId },
        )
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
    }

    fun addTrackToPlaylist(playlistId: String, track: Track): Boolean {
        var added = false
        val nextPlaylists = _library.value.playlists.map { pl ->
            if (pl.id == playlistId && pl.tracks.none { it.id == track.id }) {
                added = true
                pl.copy(tracks = pl.tracks + track)
            } else {
                pl
            }
        }
        if (added) {
            val updated = _library.value.copy(playlists = nextPlaylists)
            _library.value = updated
            saveAtomically(libraryFile, json.encodeToString(updated))
        }
        return added
    }

    fun removeTrackFromPlaylist(playlistId: String, trackId: String) {
        val nextPlaylists = _library.value.playlists.map { pl ->
            if (pl.id == playlistId) {
                pl.copy(tracks = pl.tracks.filterNot { it.id == trackId })
            } else {
                pl
            }
        }
        val updated = _library.value.copy(playlists = nextPlaylists)
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
    }

    fun saveCustomEqPreset(name: String, bands: List<Float>, preampDb: Float): CustomEqPreset {
        val cleanName = name.trim().take(28).ifBlank { "Пресет ${_library.value.customEqPresets.size + 1}" }
        val preset = CustomEqPreset(
            id = "eq_${UUID.randomUUID().toString().take(8)}",
            name = cleanName,
            bands = bands,
            preampDb = preampDb,
        )
        val filtered = _library.value.customEqPresets.filterNot { it.name.equals(cleanName, ignoreCase = true) }
        val updated = _library.value.copy(customEqPresets = (listOf(preset) + filtered).take(24))
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
        return preset
    }

    fun deleteCustomEqPreset(presetId: String) {
        val updated = _library.value.copy(
            customEqPresets = _library.value.customEqPresets.filterNot { it.id == presetId },
        )
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
    }

    fun getDownloadedEntry(trackId: String): DownloadedTrackEntry? =
        _library.value.downloadedTracks[trackId]

    fun upsertDownloadedTrack(entry: DownloadedTrackEntry) {
        val updated = synchronized(libraryLock) {
            val cur = _library.value
            val next = cur.downloadedTracks.toMutableMap()
            next[entry.track.id] = entry
            cur.copy(downloadedTracks = next).also { _library.value = it }
        }
        scheduleLibraryPersist(updated)
    }

    fun removeDownloadedTrack(trackId: String): DownloadedTrackEntry? {
        var existing: DownloadedTrackEntry? = null
        val updated = synchronized(libraryLock) {
            val cur = _library.value
            existing = cur.downloadedTracks[trackId]
            if (existing == null) return null
            val next = cur.downloadedTracks.toMutableMap()
            next.remove(trackId)
            cur.copy(downloadedTracks = next).also { _library.value = it }
        }
        scheduleLibraryPersist(updated)
        return existing
    }

    fun clearAllDownloadedTracks() {
        val updated = synchronized(libraryLock) {
            _library.value.copy(downloadedTracks = emptyMap()).also { _library.value = it }
        }
        scheduleLibraryPersist(updated)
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
        val map = _library.value.trackSoundMap.toMutableMap()
        val remembered = if (map.containsKey(trackId)) {
            map.remove(trackId)
            false
        } else {
            map[trackId] = currentSound
            true
        }
        val updated = _library.value.copy(trackSoundMap = map)
        _library.value = updated
        saveAtomically(libraryFile, json.encodeToString(updated))
        return remembered
    }

    fun updateSettings(transform: (AppSettings) -> AppSettings) {
        val next = transform(_settings.value)
        _settings.value = next
        saveAtomically(settingsFile, json.encodeToString(next))
    }

    fun updateSound(transform: (SoundSettings) -> SoundSettings) {
        val next = transform(_sound.value)
        _sound.value = next
        saveAtomically(soundFile, json.encodeToString(next))
    }

    fun saveCookies(rawCookies: String?) {
        val clean = rawCookies?.trim()?.takeIf { it.isNotEmpty() }
        _cookies.value = clean
        if (clean == null) {
            cookiesFile.delete()
        } else {
            saveAtomically(cookiesFile, clean)
        }
    }

    suspend fun clearAudioCache(cacheDir: File): Long = withContext(Dispatchers.IO) {
        val bytes = dirSize(cacheDir)
        cacheDir.listFiles()?.forEach { it.deleteRecursively() }
        bytes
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
            val tmp = File(target.parentFile, "${target.name}.tmp")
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
