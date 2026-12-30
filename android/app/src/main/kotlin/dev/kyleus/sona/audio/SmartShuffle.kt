package dev.kyleus.sona.audio

import dev.kyleus.sona.model.Track
import kotlin.random.Random

/**
 * Spotify / Martin Fiedler balanced artist-spread shuffle algorithm:
 *
 * Instead of naive uniform `List.shuffled()` (which clusters prolific artists in streaks and makes
 * the top of a playlist feel dominated by 2-3 artists), this algorithm:
 * 1. Groups tracks by normalized primary artist and Fisher-Yates shuffles inside each bucket.
 * 2. Places each artist's `k` tracks across `[0.0, 1.0)` at evenly spaced slots `(i + phase + jitter) / k`
 *    with randomized per-artist phase, ensuring EVERY artist in the playlist appears evenly from track #1.
 * 3. Runs a strict anti-clustering pass (window up to 4 recent artists) so the same artist never
 *    plays back-to-back whenever other artists are available.
 */
object SmartShuffle {

    fun normalizePrimaryArtist(raw: String): String {
        val cleaned = raw.trim()
            .removeSuffix(" - Topic")
            .removeSuffix(" – Topic")
        return cleaned
            .split(Regex("""\s*(?:,|&|•|×|feat\.?|ft\.?|\bи\b)\s*""", RegexOption.IGNORE_CASE))
            .firstOrNull()
            ?.trim()
            ?.lowercase()
            .orEmpty()
    }

    /**
     * Shuffles [tracks] using balanced artist-spread ordering.
     * If [anchorTrack] is provided, it is placed at index 0 and its artist seeds the anti-clustering
     * window so the immediately following tracks always feature different artists.
     */
    fun shuffle(
        tracks: List<Track>,
        anchorTrack: Track? = null,
        rng: Random = Random.Default,
    ): List<Track> {
        if (tracks.size <= 1) return tracks.toList()

        val pool = if (anchorTrack != null) {
            var skippedAnchor = false
            tracks.filter { tr ->
                if (!skippedAnchor && tr.id == anchorTrack.id) {
                    skippedAnchor = true
                    false
                } else {
                    true
                }
            }
        } else {
            tracks
        }

        if (pool.size <= 1) {
            return if (anchorTrack != null) listOf(anchorTrack) + pool else pool.toList()
        }

        // 1. Group by primary artist and shuffle each artist's songs internally
        val byArtist = LinkedHashMap<String, MutableList<Track>>()
        for (tr in pool) {
            val key = normalizePrimaryArtist(tr.artist).ifBlank { "id_${tr.id}" }
            byArtist.getOrPut(key) { mutableListOf() }.add(tr)
        }

        // 2. Stratified placement across [0.0, 1.0) with random phase + organic jitter
        val positioned = ArrayList<Pair<Double, Track>>(pool.size)
        for ((_, bucket) in byArtist) {
            bucket.shuffle(rng)
            val k = bucket.size
            if (k == 1) {
                positioned.add(rng.nextDouble() to bucket[0])
            } else {
                val step = 1.0 / k.toDouble()
                val phase = rng.nextDouble() * step
                for (i in 0 until k) {
                    val jitter = (rng.nextDouble() - 0.5) * step * 0.44
                    val pos = ((i * step) + phase + jitter).coerceIn(0.0, 0.999999)
                    positioned.add(pos to bucket[i])
                }
            }
        }

        positioned.sortBy { it.first }
        val ordered = positioned.mapTo(ArrayList(pool.size)) { it.second }

        // 3. Anti-clustering pass: avoid repeating any of the last `windowSize` artists
        val uniqueArtistCount = byArtist.size
        val windowSize = (uniqueArtistCount - 1).coerceIn(0, 4)
        if (windowSize > 0) {
            val recent = ArrayDeque<String>()
            if (anchorTrack != null) {
                val anchorArtist = normalizePrimaryArtist(anchorTrack.artist)
                if (anchorArtist.isNotEmpty()) recent.addLast(anchorArtist)
            }
            for (i in ordered.indices) {
                val curArtist = normalizePrimaryArtist(ordered[i].artist)
                if (curArtist.isNotEmpty() && curArtist in recent) {
                    // Find nearest upcoming track with an artist outside the recent window
                    var swapIdx = -1
                    for (j in (i + 1) until ordered.size) {
                        val candArtist = normalizePrimaryArtist(ordered[j].artist)
                        if (candArtist !in recent) {
                            swapIdx = j
                            break
                        }
                    }
                    if (swapIdx > i) {
                        val tmp = ordered[i]
                        ordered[i] = ordered[swapIdx]
                        ordered[swapIdx] = tmp
                    }
                }
                val finalArtist = normalizePrimaryArtist(ordered[i].artist)
                if (finalArtist.isNotEmpty()) {
                    recent.addLast(finalArtist)
                    while (recent.size > windowSize) recent.removeFirst()
                }
            }
        }

        return if (anchorTrack != null) listOf(anchorTrack) + ordered else ordered
    }
}
