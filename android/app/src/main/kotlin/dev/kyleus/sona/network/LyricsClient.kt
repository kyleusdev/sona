package dev.kyleus.sona.network

import dev.kyleus.sona.BuildConfig

import dev.kyleus.sona.model.LyricLine
import dev.kyleus.sona.model.LyricWord
import dev.kyleus.sona.model.LyricsDocument
import dev.kyleus.sona.model.Track
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.abs
import kotlin.math.roundToLong

/**
 * Desktop-grade synced & word-by-word karaoke lyrics client for Sona Android:
 * 1. **Musixmatch** primary provider (`apic-appmobile.musixmatch.com/ws/1.1` with cached anonymous
 *    mobile token): fetches genuine millisecond word-level **RichSync** (`track.richsync.get`),
 *    falling back to line-synced **Subtitles LRC** (`track.subtitle.get`) or plain lyrics.
 * 2. **LRCLIB** fallback provider with strict artist + title + duration verification so wrong
 *    songs are never displayed.
 * 3. Full Enhanced LRC (`<mm:ss.xx>`), standard LRC (`[mm:ss.xx]`), and `[offset:ms]` support.
 */
class LyricsClient(
    private val http: OkHttpClient,
    private val cacheDir: File? = null,
) {
    private val cache = ConcurrentHashMap<String, LyricsDocument>()
    private val tokenMutex = Mutex()
    private var cachedToken: String? = null
    private var tokenFetchedSecs: Long = 0L
    private var lastTokenAttemptMs: Long = 0L

    fun peekCached(trackId: String): LyricsDocument? = cache[trackId]

    suspend fun fetchLyrics(track: Track): Result<LyricsDocument> = withContext(Dispatchers.IO) {
        cache[track.id]?.let { return@withContext Result.success(it) }

        val cleanTitle = sanitizeTitle(track.title)
        val allowedArtists = extractArtistCredits(track.artist, track.title)
        val primaryArtist = allowedArtists.firstOrNull().orEmpty()

        // 1. Primary provider: Musixmatch (word-level RichSync -> line-synced LRC -> plain)
        var bestPlain: LyricsDocument? = null
        val mxmDoc = runCatching {
            fetchFromMusixmatch(track, cleanTitle, allowedArtists)
        }.getOrNull()

        if (mxmDoc != null) {
            if (mxmDoc.synced) {
                cache[track.id] = mxmDoc
                return@withContext Result.success(mxmDoc)
            }
            bestPlain = mxmDoc
        }

        // 2. Fallback provider: LRCLIB (exact GET -> verified search)
        val lrcDoc = fetchFromLrclib(track, cleanTitle, primaryArtist, allowedArtists)
        val chosen = when {
            lrcDoc != null && lrcDoc.synced -> lrcDoc
            bestPlain != null -> bestPlain
            lrcDoc != null -> lrcDoc
            else -> null
        }

        if (chosen != null) {
            cache[track.id] = chosen
            Result.success(chosen)
        } else {
            Result.failure(NoSuchElementException("Lyrics not found"))
        }
    }

    // -------------------------------------------------------------------------
    // Musixmatch Provider (Word-by-Word RichSync + Line Subtitles + Plain)
    // -------------------------------------------------------------------------

    private data class MxmCandidate(
        val trackId: Long,
        val trackName: String,
        val artistName: String,
        val durationSecs: Long?,
        val hasRichSync: Boolean,
        val hasSubtitles: Boolean,
        val hasLyrics: Boolean,
        val instrumental: Boolean,
    )

    private suspend fun fetchFromMusixmatch(
        track: Track,
        cleanTitle: String,
        allowedArtists: List<String>,
    ): LyricsDocument? {
        if (cleanTitle.isBlank()) return null
        var token = getOrRefreshMxmToken(forceRefresh = false) ?: return null

        val queryPairs = buildList {
            splitArtistTitle(cleanTitle)?.let { (a, t) -> add(a to sanitizeTitle(t)) }
            val primary = allowedArtists.firstOrNull().orEmpty()
            add(primary to cleanTitle)
            if (allowedArtists.size > 1) {
                add(allowedArtists.joinToString(" ") to cleanTitle)
            }
        }.distinct()

        var bestScore = Int.MIN_VALUE
        var bestCand: MxmCandidate? = null

        for ((qArtist, qTitle) in queryPairs) {
            var res = mxmMatcherTrackGet(token, qArtist, qTitle, track.durationSecs)
            if (res.unauthorized) {
                token = getOrRefreshMxmToken(forceRefresh = true) ?: return null
                res = mxmMatcherTrackGet(token, qArtist, qTitle, track.durationSecs)
            }
            val cand = res.value
            if (cand != null) {
                val baseScore = verifyMatchScore(
                    allowedArtists = allowedArtists,
                    targetTitle = qTitle,
                    targetDurationSecs = track.durationSecs,
                    candArtist = cand.artistName,
                    candTitle = cand.trackName,
                    candDurationSecs = cand.durationSecs,
                )
                if (baseScore != null) {
                    val bonus = when {
                        cand.hasRichSync -> 60
                        cand.hasSubtitles -> 40
                        else -> 0
                    }
                    val total = baseScore + bonus
                    if (total > bestScore) {
                        bestScore = total
                        bestCand = cand
                    }
                    if (cand.hasRichSync) break
                }
            }
        }

        // Fallback to track.search if matcher didn't return a synced track
        if (bestCand == null || (!bestCand.hasRichSync && !bestCand.hasSubtitles)) {
            val (qArtist, qTitle) = queryPairs.first()
            val candidates = mxmSearchTracks(token, qArtist, qTitle)
            for (cand in candidates) {
                val baseScore = verifyMatchScore(
                    allowedArtists = allowedArtists,
                    targetTitle = qTitle,
                    targetDurationSecs = track.durationSecs,
                    candArtist = cand.artistName,
                    candTitle = cand.trackName,
                    candDurationSecs = cand.durationSecs,
                ) ?: continue
                val bonus = when {
                    cand.hasRichSync -> 60
                    cand.hasSubtitles -> 40
                    cand.hasLyrics -> 5
                    else -> -50
                }
                val total = baseScore + bonus
                if (total > bestScore) {
                    bestScore = total
                    bestCand = cand
                }
            }
        }

        val chosen = bestCand ?: return null
        if (chosen.instrumental && !chosen.hasRichSync && !chosen.hasSubtitles && !chosen.hasLyrics) {
            return null
        }

        // 1. Word-by-word RichSync karaoke (preferred!)
        if (chosen.hasRichSync) {
            val richBody = mxmFetchRichSyncBody(token, chosen.trackId)
            if (!richBody.isNullOrBlank()) {
                val lines = parseMusixmatchRichsync(richBody)
                if (lines.isNotEmpty()) {
                    return LyricsDocument(
                        trackId = track.id,
                        lines = lines,
                        synced = true,
                        source = "Musixmatch",
                        lrcOffsetMs = 0L,
                    )
                }
            }
        }

        // 2. Line-synced LRC subtitles
        if (chosen.hasSubtitles) {
            val lrcBody = mxmFetchSubtitleLrc(token, chosen.trackId)
            if (!lrcBody.isNullOrBlank()) {
                val (lines, lrcOffset) = parseLrcWithOffset(lrcBody)
                if (lines.isNotEmpty()) {
                    return LyricsDocument(
                        trackId = track.id,
                        lines = lines,
                        synced = true,
                        source = "Musixmatch",
                        lrcOffsetMs = lrcOffset,
                    )
                }
            }
        }

        // 3. Plain text fallback
        if (chosen.hasLyrics) {
            val plain = mxmFetchPlainLyrics(token, chosen.trackId)
            if (!plain.isNullOrEmpty()) {
                val lines = plain.mapIndexed { idx, line ->
                    LyricLine(startMs = idx * 3000L, endMs = (idx + 1) * 3000L, text = line)
                }
                return LyricsDocument(
                    trackId = track.id,
                    lines = lines,
                    synced = false,
                    source = "Musixmatch",
                )
            }
        }
        return null
    }

    private suspend fun getOrRefreshMxmToken(forceRefresh: Boolean): String? = tokenMutex.withLock {
        val nowSecs = System.currentTimeMillis() / 1000L
        if (!forceRefresh) {
            cachedToken?.takeIf { isValidMxmToken(it) && (nowSecs - tokenFetchedSecs) < MXM_TOKEN_TTL_SECS }?.let {
                return it
            }
            if (cachedToken == null && cacheDir != null) {
                val file = File(cacheDir, MXM_TOKEN_FILE)
                if (file.isFile) {
                    runCatching {
                        val obj = JSONObject(file.readText())
                        val tok = obj.optString("token")
                        val fetched = obj.optLong("fetched_unix_secs", 0L)
                        if (isValidMxmToken(tok) && (nowSecs - fetched) < MXM_TOKEN_TTL_SECS) {
                            cachedToken = tok
                            tokenFetchedSecs = fetched
                            return tok
                        }
                    }
                }
            }
        }

        val nowMs = System.currentTimeMillis()
        if (nowMs - lastTokenAttemptMs < MXM_TOKEN_COOLDOWN_MS) {
            return if (!forceRefresh) cachedToken?.takeIf(::isValidMxmToken) else null
        }
        lastTokenAttemptMs = nowMs

        val url = "$MXM_BASE_URL/token.get?app_id=$MXM_APP_ID&format=json"
        val req = Request.Builder()
            .url(url)
            .header("User-Agent", MXM_USER_AGENT)
            .get()
            .build()
        val fresh = runCatching {
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val json = JSONObject(resp.body?.string().orEmpty())
                val status = json.optJSONObject("message")?.optJSONObject("header")?.optInt("status_code") ?: 0
                if (status != 200) return@use null
                json.optJSONObject("message")?.optJSONObject("body")?.optString("user_token")
                    ?.trim()?.takeIf(::isValidMxmToken)
            }
        }.getOrNull() ?: return null

        cachedToken = fresh
        tokenFetchedSecs = nowSecs
        val dirForToken = cacheDir
        if (dirForToken != null) {
            runCatching {
                dirForToken.mkdirs()
                val payload = JSONObject()
                    .put("token", fresh)
                    .put("fetched_unix_secs", nowSecs)
                    .toString()
                File(dirForToken, MXM_TOKEN_FILE).writeText(payload)
            }
        }
        fresh
    }

    private data class MxmResult<T>(val value: T? = null, val unauthorized: Boolean = false)

    private fun mxmGetJson(endpoint: String, params: List<Pair<String, String>>): MxmResult<JSONObject> {
        val builder = "$MXM_BASE_URL/$endpoint".toHttpUrl().newBuilder()
        for ((k, v) in params) builder.addQueryParameter(k, v)
        val req = Request.Builder()
            .url(builder.build())
            .header("User-Agent", MXM_USER_AGENT)
            .get()
            .build()
        return runCatching {
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use MxmResult<JSONObject>()
                val obj = JSONObject(resp.body?.string().orEmpty())
                val code = obj.optJSONObject("message")?.optJSONObject("header")?.optInt("status_code") ?: 0
                when (code) {
                    200 -> MxmResult(value = obj)
                    401, 402 -> MxmResult(unauthorized = true)
                    else -> MxmResult()
                }
            }
        }.getOrDefault(MxmResult())
    }

    private fun mxmMatcherTrackGet(
        token: String,
        artist: String,
        title: String,
        durationSecs: Long?,
    ): MxmResult<MxmCandidate> {
        val params = mutableListOf(
            "format" to "json",
            "app_id" to MXM_APP_ID,
            "usertoken" to token,
            "q_track" to title,
        )
        if (artist.isNotBlank()) params += "q_artist" to artist
        if (durationSecs != null && durationSecs > 0L) {
            params += "f_subtitle_length" to durationSecs.toString()
            params += "f_subtitle_length_max_deviation" to "10"
        }
        val res = mxmGetJson("matcher.track.get", params)
        if (res.unauthorized) return MxmResult(unauthorized = true)
        val trackObj = res.value?.optJSONObject("message")?.optJSONObject("body")?.optJSONObject("track")
        return MxmResult(value = trackObj?.let(::parseMxmCandidate))
    }

    private fun mxmSearchTracks(token: String, artist: String, title: String): List<MxmCandidate> {
        val params = mutableListOf(
            "format" to "json",
            "app_id" to MXM_APP_ID,
            "usertoken" to token,
            "q_track" to title,
            "page_size" to "8",
            "s_track_rating" to "desc",
        )
        if (artist.isNotBlank()) params += "q_artist" to artist
        val res = mxmGetJson("track.search", params)
        val arr = res.value?.optJSONObject("message")?.optJSONObject("body")?.optJSONArray("track_list")
            ?: return emptyList()
        return buildList {
            for (i in 0 until arr.length()) {
                arr.optJSONObject(i)?.optJSONObject("track")?.let(::parseMxmCandidate)?.let(::add)
            }
        }
    }

    private fun mxmFetchRichSyncBody(token: String, trackId: Long): String? {
        val res = mxmGetJson(
            "track.richsync.get",
            listOf(
                "format" to "json",
                "app_id" to MXM_APP_ID,
                "usertoken" to token,
                "track_id" to trackId.toString(),
            ),
        )
        return res.value?.optJSONObject("message")?.optJSONObject("body")
            ?.optJSONObject("richsync")?.optString("richsync_body")?.takeIf { it.isNotBlank() }
    }

    private fun mxmFetchSubtitleLrc(token: String, trackId: Long): String? {
        val res = mxmGetJson(
            "track.subtitle.get",
            listOf(
                "format" to "json",
                "app_id" to MXM_APP_ID,
                "usertoken" to token,
                "track_id" to trackId.toString(),
                "subtitle_format" to "lrc",
            ),
        )
        return res.value?.optJSONObject("message")?.optJSONObject("body")
            ?.optJSONObject("subtitle")?.optString("subtitle_body")?.trim()?.takeIf { it.isNotBlank() }
    }

    private fun mxmFetchPlainLyrics(token: String, trackId: Long): List<String>? {
        val res = mxmGetJson(
            "track.lyrics.get",
            listOf(
                "format" to "json",
                "app_id" to MXM_APP_ID,
                "usertoken" to token,
                "track_id" to trackId.toString(),
            ),
        )
        val raw = res.value?.optJSONObject("message")?.optJSONObject("body")
            ?.optJSONObject("lyrics")?.optString("lyrics_body") ?: return null
        val cleaned = cleanMusixmatchPlainLyrics(raw)
        return cleaned.takeIf { it.isNotEmpty() }
    }

    private fun parseMxmCandidate(obj: JSONObject): MxmCandidate? {
        val id = obj.optLong("track_id", 0L)
        if (id <= 0L) return null
        val name = obj.optString("track_name").trim()
        if (name.isEmpty()) return null
        val artist = obj.optString("artist_name").trim()
        val dur = obj.optLong("track_length", 0L).takeIf { it > 0L }
        fun flag(key: String): Boolean = obj.optInt(key, 0) != 0 || obj.optBoolean(key, false)
        return MxmCandidate(
            trackId = id,
            trackName = name,
            artistName = artist,
            durationSecs = dur,
            hasRichSync = flag("has_richsync"),
            hasSubtitles = flag("has_subtitles"),
            hasLyrics = flag("has_lyrics"),
            instrumental = flag("instrumental"),
        )
    }

    // -------------------------------------------------------------------------
    // LRCLIB Fallback Provider
    // -------------------------------------------------------------------------

    private fun fetchFromLrclib(
        track: Track,
        cleanTitle: String,
        cleanArtist: String,
        allowedArtists: List<String>,
    ): LyricsDocument? {
        // 1. Exact GET match
        val exact = runCatching {
            val urlBuilder = "https://lrclib.net/api/get".toHttpUrl().newBuilder()
                .addQueryParameter("track_name", cleanTitle)
                .addQueryParameter("artist_name", cleanArtist)
            track.album?.takeIf { it.isNotBlank() }?.let { urlBuilder.addQueryParameter("album_name", it) }
            track.durationSecs?.takeIf { it > 0 }?.let { urlBuilder.addQueryParameter("duration", it.toString()) }
            val req = Request.Builder()
                .url(urlBuilder.build())
                .header("User-Agent", LRCLIB_USER_AGENT)
                .get()
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val obj = JSONObject(resp.body?.string().orEmpty())
                val dur = obj.optDouble("duration", -1.0).takeIf { it > 0.0 }?.roundToLong()
                val ok = verifyMatchScore(
                    allowedArtists = allowedArtists,
                    targetTitle = cleanTitle,
                    targetDurationSecs = track.durationSecs,
                    candArtist = obj.optString("artistName"),
                    candTitle = obj.optString("trackName"),
                    candDurationSecs = dur,
                ) != null
                if (!ok) return@use null
                parseLrclibObject(track.id, obj)
            }
        }.getOrNull()

        if (exact != null && exact.synced) return exact

        // 2. Verified search fallback
        val searched = runCatching {
            val url = "https://lrclib.net/api/search".toHttpUrl().newBuilder()
                .addQueryParameter("q", "$cleanArtist $cleanTitle".trim())
                .build()
            val req = Request.Builder()
                .url(url)
                .header("User-Agent", LRCLIB_USER_AGENT)
                .get()
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val arr = JSONArray(resp.body?.string().orEmpty())
                var bestDoc: LyricsDocument? = null
                var bestScore = -1
                for (i in 0 until arr.length()) {
                    val obj = arr.optJSONObject(i) ?: continue
                    val dur = obj.optDouble("duration", -1.0).takeIf { it > 0.0 }?.roundToLong()
                    val base = verifyMatchScore(
                        allowedArtists = allowedArtists,
                        targetTitle = cleanTitle,
                        targetDurationSecs = track.durationSecs,
                        candArtist = obj.optString("artistName"),
                        candTitle = obj.optString("trackName"),
                        candDurationSecs = dur,
                    ) ?: continue
                    val doc = parseLrclibObject(track.id, obj) ?: continue
                    val score = base + (if (doc.hasWordSync) 60 else if (doc.synced) 40 else 0)
                    if (score > bestScore) {
                        bestScore = score
                        bestDoc = doc
                    }
                }
                bestDoc
            }
        }.getOrNull()

        return when {
            searched != null && searched.synced -> searched
            exact != null -> exact
            else -> searched
        }
    }

    private fun parseLrclibObject(trackId: String, obj: JSONObject): LyricsDocument? {
        val syncedRaw = obj.optString("syncedLyrics").takeIf { it.isNotBlank() && it != "null" }
        if (syncedRaw != null) {
            val (parsed, lrcOffset) = parseLrcWithOffset(syncedRaw)
            if (parsed.isNotEmpty()) {
                return LyricsDocument(trackId, parsed, synced = true, source = "LRCLIB", lrcOffsetMs = lrcOffset)
            }
        }
        val plainRaw = obj.optString("plainLyrics").takeIf { it.isNotBlank() && it != "null" }
        if (plainRaw != null) {
            val lines = plainRaw.lines()
                .map { it.trim() }
                .filter { it.isNotEmpty() }
                .mapIndexed { idx, line ->
                    LyricLine(startMs = idx * 3000L, endMs = (idx + 1) * 3000L, text = line)
                }
            if (lines.isNotEmpty()) {
                return LyricsDocument(trackId, lines, synced = false, source = "LRCLIB")
            }
        }
        return null
    }

    companion object {
        private const val MXM_BASE_URL = "https://apic-appmobile.musixmatch.com/ws/1.1"
        private const val MXM_APP_ID = "mac-ios-v2.0"
        private const val MXM_USER_AGENT = "Musixmatch/20240101 CFNetwork/1490.0.4 Darwin/23.2.0"
        private const val MXM_TOKEN_TTL_SECS = 18L * 60L * 60L
        private const val MXM_TOKEN_COOLDOWN_MS = 20_000L
        private const val MXM_TOKEN_FILE = "mxm_token.json"
        private val LRCLIB_USER_AGENT = "Sona-Android/${BuildConfig.VERSION_NAME} (https://github.com/kyleusdev/sona)"

        private val LINE_TS_REGEX = Regex("""\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?]""")
        private val WORD_TS_REGEX = Regex("""<(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?>""")
        private val OFFSET_TAG_REGEX = Regex("""\[offset\s*:\s*([+-]?\d+)\s*]""", RegexOption.IGNORE_CASE)
        private val CLEAN_BRACKETS = Regex(
            """\s*[\[(][^)\]]*(?:official|video|audio|lyric|remaster|feat|ft\.|prod\.|visualizer|hd|4k)[^)\]]*[\])]""",
            RegexOption.IGNORE_CASE,
        )
        private val FEAT_IN_TITLE = Regex(
            """[\[(]\s*(?:feat\.?|ft\.?|with)\s+([^)\]]+)[\])]""",
            RegexOption.IGNORE_CASE,
        )

        fun isValidMxmToken(token: String): Boolean {
            val trimmed = token.trim()
            return trimmed.length >= 16 && !trimmed.all { it == '0' }
        }

        fun sanitizeTitle(raw: String): String =
            raw.replace(CLEAN_BRACKETS, "").trim().ifBlank { raw.trim() }

        fun extractArtistCredits(artist: String, title: String = ""): List<String> {
            val out = mutableListOf<String>()
            val cleaned = artist.trim()
                .removeSuffix(" - Topic")
                .removeSuffix(" – Topic")
            if (cleaned.isNotBlank() && !cleaned.equals("Unknown Artist", ignoreCase = true)) {
                cleaned.split(Regex("""\s*(?:,|&|•|×|feat\.?|ft\.?|и)\s*""", RegexOption.IGNORE_CASE))
                    .map { it.trim() }
                    .filter { it.isNotEmpty() }
                    .forEach { if (out.none { e -> e.equals(it, ignoreCase = true) }) out += it }
            }
            FEAT_IN_TITLE.find(title)?.groupValues?.getOrNull(1)?.let { feat ->
                feat.split(Regex("""\s*(?:,|&|и)\s*""", RegexOption.IGNORE_CASE))
                    .map { it.trim() }
                    .filter { it.isNotEmpty() }
                    .forEach { if (out.none { e -> e.equals(it, ignoreCase = true) }) out += it }
            }
            return out
        }

        fun splitArtistTitle(title: String): Pair<String, String>? {
            for (sep in listOf(" - ", " – ", " — ")) {
                val idx = title.indexOf(sep)
                if (idx > 0 && idx + sep.length < title.length) {
                    val left = title.substring(0, idx).trim()
                    val right = title.substring(idx + sep.length).trim()
                    if (left.isNotEmpty() && right.isNotEmpty()) return left to right
                }
            }
            return null
        }

        fun verifyMatchScore(
            allowedArtists: List<String>,
            targetTitle: String,
            targetDurationSecs: Long?,
            candArtist: String,
            candTitle: String,
            candDurationSecs: Long?,
        ): Int? {
            val qTitle = normalizeText(sanitizeTitle(targetTitle))
            val cTitle = normalizeText(sanitizeTitle(candTitle))
            if (qTitle.isEmpty() || cTitle.isEmpty()) return null

            val minTitleLen = minOf(qTitle.length, cTitle.length)
            val maxTitleLen = maxOf(qTitle.length, cTitle.length).coerceAtLeast(1)
            val titleRatio = minTitleLen.toFloat() / maxTitleLen.toFloat()

            var score = when {
                cTitle == qTitle -> 60
                minTitleLen >= 3 && titleRatio >= 0.68f && (cTitle.contains(qTitle) || qTitle.contains(cTitle)) -> 36
                jaccardOverlap(qTitle, cTitle) >= 0.72f -> 28
                else -> return null
            }

            if (allowedArtists.isNotEmpty()) {
                val cArtistNorm = normalizeText(candArtist)
                if (cArtistNorm.isEmpty()) return null
                val artistMatched = allowedArtists.any { a ->
                    val na = normalizeText(a)
                    val minA = minOf(na.length, cArtistNorm.length)
                    na.length >= 2 && (
                        cArtistNorm == na ||
                            (minA >= 3 && (cArtistNorm.contains(na) || na.contains(cArtistNorm))) ||
                            jaccardOverlap(na, cArtistNorm) >= 0.60f
                        )
                }
                if (!artistMatched) return null
                score += 40
            }

            if (targetDurationSecs != null && targetDurationSecs > 0L && candDurationSecs != null && candDurationSecs > 0L) {
                val diff = abs(targetDurationSecs - candDurationSecs)
                when {
                    diff <= 3L -> score += 24
                    diff <= 8L -> score += 10
                    diff > 18L -> return null
                }
            }
            return score
        }

        private fun normalizeText(s: String): String =
            s.lowercase()
                .replace('ё', 'е')
                .replace(Regex("""[^\p{L}\p{N}\s]"""), " ")
                .replace(Regex("""\s+"""), " ")
                .trim()

        private fun jaccardOverlap(a: String, b: String): Float {
            val ta = a.split(' ').filter { it.isNotEmpty() }.toSet()
            val tb = b.split(' ').filter { it.isNotEmpty() }.toSet()
            if (ta.isEmpty() || tb.isEmpty()) return 0f
            val inter = ta.intersect(tb).size.toFloat()
            val union = ta.union(tb).size.toFloat().coerceAtLeast(1f)
            return inter / union
        }

        /**
         * Parses Musixmatch `richsync_body` JSON directly into word-synchronized [LyricLine]s,
         * matching Desktop Sona's `parse_musixmatch_richsync` 1:1.
         */
        fun parseMusixmatchRichsync(rawJson: String): List<LyricLine> {
            val arr = runCatching { JSONArray(rawJson) }.getOrNull() ?: return emptyList()
            val lines = mutableListOf<LyricLine>()

            for (i in 0 until arr.length()) {
                val item = arr.optJSONObject(i) ?: continue
                val ts = item.optDouble("ts", Double.NaN)
                if (!ts.isFinite() || ts < 0.0) continue
                val te = item.optDouble("te", Double.NaN)
                val lineStartMs = (ts * 1000.0).roundToLong()
                val explicitEndMs = if (te.isFinite() && te > ts) (te * 1000.0).roundToLong() else null
                val text = item.optString("x").trim()

                if (text.isEmpty()) {
                    // Explicit instrumental break marker -> cap previous line's end cleanly
                    val prevIdx = lines.lastIndex
                    if (prevIdx >= 0 && !lines[prevIdx].hasExplicitEnd && lineStartMs > lines[prevIdx].startMs) {
                        lines[prevIdx] = lines[prevIdx].copy(endMs = lineStartMs, hasExplicitEnd = true)
                    }
                    continue
                }

                val tokensArr = item.optJSONArray("l") ?: JSONArray()
                val words = mutableListOf<LyricWord>()
                var lastStartMs = lineStartMs

                for (j in 0 until tokensArr.length()) {
                    val tok = tokensArr.optJSONObject(j) ?: continue
                    val c = tok.optString("c")
                    val offsetSecs = tok.optDouble("o", 0.0).let { if (it.isFinite() && it >= 0.0) it else 0.0 }
                    val tokMs = ((ts + offsetSecs) * 1000.0).roundToLong().coerceAtLeast(lastStartMs)

                    if (c.isNotEmpty() && c.all { it.isWhitespace() }) {
                        if (words.isNotEmpty()) {
                            val prev = words.last()
                            val nextEnd = if (prev.endMs <= prev.startMs && tokMs > prev.startMs) tokMs else prev.endMs
                            words[words.lastIndex] = prev.copy(text = prev.text + c, endMs = nextEnd)
                        }
                        continue
                    }

                    if (words.isNotEmpty()) {
                        val prev = words.last()
                        if (prev.endMs <= prev.startMs && tokMs > prev.startMs) {
                            words[words.lastIndex] = prev.copy(endMs = tokMs)
                        }
                    }
                    lastStartMs = tokMs
                    if (c.isNotEmpty()) {
                        words += LyricWord(text = c, startMs = tokMs, endMs = tokMs)
                    }
                }

                if (words.isNotEmpty()) {
                    val last = words.last()
                    val end = explicitEndMs ?: (last.startMs + 400L)
                    if (last.endMs <= last.startMs && end > last.startMs) {
                        words[words.lastIndex] = last.copy(endMs = end)
                    }
                }

                lines += LyricLine(
                    startMs = lineStartMs,
                    endMs = explicitEndMs ?: (lineStartMs + 4000L),
                    text = text,
                    words = words,
                    hasExplicitEnd = explicitEndMs != null,
                )
            }

            lines.sortBy { it.startMs }
            // Fill synthetic endMs for any line missing explicit endMs
            for (i in lines.indices) {
                val cur = lines[i]
                if (!cur.hasExplicitEnd) {
                    val nextStart = lines.getOrNull(i + 1)?.startMs ?: (cur.startMs + 5000L)
                    lines[i] = cur.copy(endMs = nextStart.coerceAtLeast(cur.startMs + 400L))
                }
            }
            return lines
        }

        fun cleanMusixmatchPlainLyrics(body: String): List<String> {
            val out = mutableListOf<String>()
            for (raw in body.lines()) {
                val trimmed = raw.trim()
                if (trimmed.contains("This Lyrics is NOT for Commercial use") ||
                    trimmed == "..." ||
                    (trimmed.startsWith('(') && trimmed.endsWith(')') && trimmed.length <= 14)
                ) {
                    break
                }
                if (trimmed.isNotEmpty()) out += trimmed
            }
            return out
        }

        fun parseLrc(raw: String): List<LyricLine> = parseLrcWithOffset(raw).first

        fun parseLrcWithOffset(raw: String): Pair<List<LyricLine>, Long> {
            val offsetMs = OFFSET_TAG_REGEX.find(raw)?.groupValues?.getOrNull(1)?.toLongOrNull() ?: 0L
            val entries = mutableListOf<Pair<Long, String>>()
            for (line in raw.lines()) {
                val matches = LINE_TS_REGEX.findAll(line).toList()
                if (matches.isEmpty()) continue
                val text = line.replace(LINE_TS_REGEX, "").trim()
                for (m in matches) {
                    val ms = toMillis(m.groupValues[1], m.groupValues[2], m.groupValues[3])
                    entries += ms to text
                }
            }
            entries.sortBy { it.first }

            val out = mutableListOf<LyricLine>()
            for (idx in entries.indices) {
                val (startMs, rawText) = entries[idx]
                if (rawText.isEmpty()) {
                    // Explicit break timestamp closes previous lyric line cleanly
                    if (out.isNotEmpty() && !out.last().hasExplicitEnd && startMs > out.last().startMs) {
                        out[out.lastIndex] = out.last().copy(endMs = startMs, hasExplicitEnd = true)
                    }
                    continue
                }
                val nextStart = entries.getOrNull(idx + 1)?.first ?: (startMs + 5000L)
                val words = parseEnhancedWords(rawText, startMs, nextStart)
                val display = rawText.replace(WORD_TS_REGEX, "").replace(Regex("\\s+"), " ").trim()
                if (display.isNotEmpty()) {
                    out += LyricLine(
                        startMs = startMs,
                        endMs = nextStart.coerceAtLeast(startMs + 400L),
                        text = display,
                        words = words,
                        hasExplicitEnd = false,
                    )
                }
            }
            return out to offsetMs
        }

        private fun parseEnhancedWords(rawText: String, lineStart: Long, lineEnd: Long): List<LyricWord> {
            val matches = WORD_TS_REGEX.findAll(rawText).toList()
            if (matches.isEmpty()) return emptyList()
            val out = mutableListOf<LyricWord>()
            for (i in matches.indices) {
                val start = toMillis(
                    matches[i].groupValues[1],
                    matches[i].groupValues[2],
                    matches[i].groupValues[3],
                ).coerceAtLeast(lineStart)
                val textStart = matches[i].range.last + 1
                val textEnd = matches.getOrNull(i + 1)?.range?.first ?: rawText.length
                val wordText = rawText.substring(textStart, textEnd).trim()
                val end = if (i + 1 < matches.size) {
                    toMillis(
                        matches[i + 1].groupValues[1],
                        matches[i + 1].groupValues[2],
                        matches[i + 1].groupValues[3],
                    )
                } else {
                    lineEnd
                }
                if (wordText.isNotEmpty()) {
                    out += LyricWord(wordText, start, end.coerceAtLeast(start + 80L))
                }
            }
            return out
        }

        private fun toMillis(minStr: String, secStr: String, fracStr: String): Long {
            val min = minStr.toLongOrNull() ?: 0L
            val sec = secStr.toLongOrNull() ?: 0L
            val frac = when (fracStr.length) {
                0 -> 0L
                1 -> (fracStr.toLongOrNull() ?: 0L) * 100L
                2 -> (fracStr.toLongOrNull() ?: 0L) * 10L
                else -> (fracStr.take(3).toLongOrNull() ?: 0L)
            }
            return min * 60_000L + sec * 1_000L + frac
        }
    }
}
