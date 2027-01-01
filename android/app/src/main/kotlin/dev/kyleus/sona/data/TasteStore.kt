package dev.kyleus.sona.data

import android.content.Context
import dev.kyleus.sona.audio.SmartShuffle
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.SearchTab
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.WaveLanguage
import dev.kyleus.sona.model.WaveMood
import dev.kyleus.sona.network.YtmClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.exp

@Serializable
data class TasteProfile(
    val artistWeights: Map<String, Float> = emptyMap(),
    val dislikedTrackIds: Set<String> = emptySet(),
    val dislikedArtists: Map<String, Float> = emptyMap(),
    val recentTrackIds: List<String> = emptyList(),
    val lastUpdatedMs: Long = System.currentTimeMillis(),
)

/**
 * Sona Personal Wave ("Моя волна") engine for Android.
 *
 * Combines multi-seed InnerTube radio mixes (`RDAMVM<seed>`), mood-aware search expansion,
 * language filtering (`Любой / Русский / English`), artist spacing, and live adaptation on
 * likes, completions, early skips, and dislikes.
 */
class TasteStore(context: Context) {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }
    private val file = File(File(context.filesDir, "sona_data").apply { mkdirs() }, "taste_profile.json")
    private val profileLock = Any()
    private val persistExecutor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "sona-taste-io").apply { isDaemon = true }
    }
    private val pendingSave = AtomicReference<TasteProfile?>(null)
    @Volatile
    private var profile: TasteProfile = load()

    fun recordLike(track: Track, liked: Boolean) {
        val next = synchronized(profileLock) {
            val artistKey = normalizeArtist(track.artist)
            val artists = profile.artistWeights.toMutableMap()
            val delta = if (liked) 3.0f else -1.5f
            artists[artistKey] = ((artists[artistKey] ?: 0f) + delta).coerceIn(-5f, 30f)
            val disliked = profile.dislikedTrackIds.toMutableSet()
            if (liked) disliked.remove(track.id)
            profile.copy(
                artistWeights = artists,
                dislikedTrackIds = disliked,
                lastUpdatedMs = System.currentTimeMillis(),
            ).also { profile = it }
        }
        save(next)
    }

    fun recordPlay(track: Track, completed: Boolean) {
        val next = synchronized(profileLock) {
            val artistKey = normalizeArtist(track.artist)
            val artists = profile.artistWeights.toMutableMap()
            val delta = if (completed) 1.5f else -0.4f
            artists[artistKey] = ((artists[artistKey] ?: 0f) + delta).coerceIn(-5f, 30f)
            val recent = (listOf(track.id) + profile.recentTrackIds.filterNot { it == track.id }).take(60)
            profile.copy(
                artistWeights = artists,
                recentTrackIds = recent,
                lastUpdatedMs = System.currentTimeMillis(),
            ).also { profile = it }
        }
        save(next)
    }

    fun recordDislike(track: Track) {
        val next = synchronized(profileLock) {
            val artistKey = normalizeArtist(track.artist)
            val dislikedArtists = profile.dislikedArtists.toMutableMap()
            dislikedArtists[artistKey] = (dislikedArtists[artistKey] ?: 0f) + 2.5f
            profile.copy(
                dislikedTrackIds = (profile.dislikedTrackIds + track.id).toList().takeLast(500).toSet(),
                dislikedArtists = dislikedArtists,
                lastUpdatedMs = System.currentTimeMillis(),
            ).also { profile = it }
        }
        save(next)
    }

    suspend fun generateWave(
        ytm: YtmClient,
        library: LibraryStore,
        mood: WaveMood,
        waveLanguage: WaveLanguage,
        appLanguage: AppLanguage,
        excludeIds: Set<String> = emptySet(),
        limit: Int = 40,
    ): List<Track> = withContext(Dispatchers.IO) {
        val lib = library.library.value
        // Sample seeds across the ENTIRE liked library & history — one seed per DISTINCT artist
        // so My Wave never gets trapped inside only your 3 most recently liked artists!
        val allPool = (lib.likedTracks + lib.history)
            .filter { it.id.length == 11 }
            .distinctBy { it.id }
            .shuffled()
        val seeds = mutableListOf<Track>()
        val seenSeedArtists = HashSet<String>()
        for (tr in allPool) {
            val aKey = SmartShuffle.normalizePrimaryArtist(tr.artist)
            if (aKey.isNotEmpty() && seenSeedArtists.add(aKey)) {
                seeds += tr
                if (seeds.size >= 6) break
            }
        }
        if (seeds.size < 4) {
            for (tr in allPool) {
                if (seeds.none { it.id == tr.id }) seeds += tr
                if (seeds.size >= 5) break
            }
        }

        val candidates = mutableListOf<Track>()

        coroutineScope {
            val jobs = mutableListOf<kotlinx.coroutines.Deferred<List<Track>>>()

            // 1. Multi-seed radio pulls from up to 5 DIFFERENT artists across user's whole library
            for (seed in seeds.take(5)) {
                jobs += async {
                    ytm.getTrackRadio(seed.id, limit = 16).getOrDefault(emptyList())
                }
            }

            // 2. Mood / language search expansion when tuning mood or when cold-starting
            val hint = if (waveLanguage == WaveLanguage.ENGLISH || (waveLanguage == WaveLanguage.ANY && appLanguage == AppLanguage.EN)) {
                mood.queryHintEn
            } else {
                mood.queryHintRu
            }
            val topArtist = seeds.firstOrNull()?.artist?.split(',', '&')?.firstOrNull()?.trim()

            if (hint.isNotBlank()) {
                val query = when {
                    mood == WaveMood.NICHE || mood == WaveMood.ICEBERG ->
                        if (topArtist != null) "$topArtist $hint" else hint
                    waveLanguage == WaveLanguage.RUSSIAN -> "русская музыка $hint"
                    waveLanguage == WaveLanguage.ENGLISH -> "english music $hint"
                    else -> hint
                }
                jobs += async {
                    ytm.search(query, SearchTab.SONGS).getOrNull()?.songs.orEmpty()
                }
            } else if (seeds.isEmpty()) {
                val coldQuery = when (waveLanguage) {
                    WaveLanguage.RUSSIAN -> "хиты русская музыка 2026"
                    WaveLanguage.ENGLISH -> "top hits indie electronic 2026"
                    WaveLanguage.ANY -> if (appLanguage == AppLanguage.RU) "популярная музыка 2026" else "popular music hits"
                }
                jobs += async {
                    ytm.search(coldQuery, SearchTab.SONGS).getOrNull()?.songs.orEmpty()
                }
            } else if (waveLanguage != WaveLanguage.ANY) {
                val langQuery = if (waveLanguage == WaveLanguage.RUSSIAN) {
                    "${topArtist.orEmpty()} русские треки".trim()
                } else {
                    "${topArtist.orEmpty()} english songs".trim()
                }
                jobs += async {
                    ytm.search(langQuery, SearchTab.SONGS).getOrNull()?.songs.orEmpty()
                }
            }

            for (batch in jobs.awaitAll()) {
                candidates += batch
            }
        }

        // Blend in a diverse slice of user's own liked artists so every session feels rich & personal
        if (lib.likedTracks.isNotEmpty() && mood.discoveryBias < 0.8f) {
            candidates += SmartShuffle.shuffle(lib.likedTracks).take(14)
        }

        // Fallback to local likes/history if offline
        if (candidates.isEmpty()) {
            candidates += lib.likedTracks
            candidates += lib.history
        }

        val currentProfile = profile
        val likedIds = lib.likedTracks.map { it.id }.toSet()
        val recentSet = currentProfile.recentTrackIds.take(15).toSet()

        // Filter & score
        val scored = candidates
            .distinctBy { it.id }
            .filter { tr ->
                tr.id !in currentProfile.dislikedTrackIds &&
                    tr.id !in excludeIds &&
                    matchesLanguage(tr, waveLanguage)
            }
            .map { tr ->
                val aKey = normalizeArtist(tr.artist)
                val affinity = currentProfile.artistWeights[aKey] ?: 0f
                val dislikePenalty = currentProfile.dislikedArtists[aKey] ?: 0f
                val isLiked = tr.id in likedIds
                val isRecent = tr.id in recentSet

                var score = 10f
                score += affinity * (1.0f - mood.discoveryBias * 0.55f)
                score -= dislikePenalty * 4.0f
                if (isLiked) score += if (mood.discoveryBias > 0.7f) -4.0f else 2.2f
                if (isRecent) score -= 5.5f
                // Small organic jitter so every Wave session stays fresh
                score += (Math.random().toFloat() * 3.8f)
                tr to score
            }
            .sortedByDescending { it.second }
            .map { it.first }

        // Spread artists evenly across the entire Wave queue so no 2-3 artists dominate!
        SmartShuffle.shuffle(scored.take(limit * 2)).take(limit)
    }

    private fun matchesLanguage(track: Track, filter: WaveLanguage): Boolean {
        if (filter == WaveLanguage.ANY) return true
        val combined = "${track.title} ${track.artist}"
        val cyrillicCount = combined.count { it in '\u0400'..'\u04FF' }
        val latinCount = combined.count { it in 'A'..'Z' || it in 'a'..'z' }
        return when (filter) {
            WaveLanguage.RUSSIAN -> cyrillicCount >= 2
            WaveLanguage.ENGLISH -> cyrillicCount == 0 && latinCount >= 3
            WaveLanguage.ANY -> true
        }
    }

    private fun normalizeArtist(raw: String): String =
        raw.split(',', '&', '•').firstOrNull()?.trim()?.lowercase().orEmpty()

    private fun load(): TasteProfile =
        runCatching {
            if (file.isFile) {
                val loaded = json.decodeFromString<TasteProfile>(file.readText())
                // Gentle time decay on artist affinity (45-day half-life)
                val days = ((System.currentTimeMillis() - loaded.lastUpdatedMs).coerceAtLeast(0L)) / 86_400_000.0
                if (days > 1.0) {
                    val decay = exp(-days / 45.0).toFloat()
                    loaded.copy(artistWeights = loaded.artistWeights.mapValues { it.value * decay })
                } else {
                    loaded
                }
            } else {
                TasteProfile()
            }
        }.getOrElse { TasteProfile() }

    private fun save(next: TasteProfile) {
        val wasIdle = pendingSave.getAndSet(next) == null
        if (wasIdle) {
            persistExecutor.execute {
                while (true) {
                    val snap = pendingSave.getAndSet(null) ?: break
                    runCatching {
                        val tmp = File(file.parentFile, "${file.name}.${System.nanoTime()}.tmp")
                        val encoded = json.encodeToString(snap)
                        tmp.writeText(encoded)
                        if (!tmp.renameTo(file)) {
                            file.writeText(encoded)
                            tmp.delete()
                        }
                    }
                }
            }
        }
    }
}
