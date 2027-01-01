package dev.kyleus.sona.network

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.util.LinkedHashMap

/**
 * Resolved direct audio stream descriptor returned by [StreamResolver].
 */
data class ResolvedStream(
    val url: String,
    val userAgent: String,
    val mimeType: String,
    val bitrateKbps: Int,
    val itag: Int,
    val contentLength: Long = -1L,
    val resolvedAtMs: Long = System.currentTimeMillis(),
) {
    fun isFresh(nowMs: Long = System.currentTimeMillis()): Boolean =
        (nowMs - resolvedAtMs) < STREAM_URL_TTL_MS

    companion object {
        const val STREAM_URL_TTL_MS = 4L * 60L * 60L * 1000L // 4 hours
    }
}

/**
 * Sub-second YouTube Music direct audio stream resolver matching Sona Desktop's Stage 0 fast path.
 *
 * Uses YouTube InnerTube's `VISIONOS` client (no JS challenge, no ad-wait sleep, ~150-300 ms
 * resolution for 48 kHz Opus `itag 251` and AAC `itag 140`) with automatic fallback to `IOS`,
 * authenticated `VISIONOS`/`IOS`, and `ANDROID_VR`.
 *
 * Tracks per-URL `User-Agent` so ExoPlayer's `OkHttpDataSource` always sends the exact User-Agent
 * bound to whichever InnerTube client resolved that URL (preventing HTTP 403 on fallbacks).
 */
class StreamResolver(
    private val http: OkHttpClient,
    private val cookiesProvider: () -> String?,
) {
    private val cacheLock = Any()
    private val urlCache = object : LinkedHashMap<String, ResolvedStream>(64, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ResolvedStream>?): Boolean =
            size > MAX_CACHED_STREAMS
    }
    private val urlUserAgents = object : LinkedHashMap<String, String>(128, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?): Boolean =
            size > MAX_CACHED_USER_AGENTS
    }
    private val visitorMutex = Mutex()
    @Volatile
    private var cachedVisitorData: Pair<String, Long>? = null

    fun peekCached(videoId: String): ResolvedStream? = synchronized(cacheLock) {
        val entry = urlCache[videoId] ?: return null
        if (entry.isFresh()) {
            entry
        } else {
            urlCache.remove(videoId)
            null
        }
    }

    fun userAgentForUrl(url: String): String = synchronized(cacheLock) {
        urlUserAgents[url] ?: VISIONOS_UA
    }

    fun invalidate(videoId: String) {
        synchronized(cacheLock) {
            urlCache.remove(videoId)?.let { urlUserAgents.remove(it.url) }
        }
    }

    suspend fun warmVisitorData() {
        getOrFetchVisitorData(forceRefresh = false)
    }

    suspend fun prewarmTrack(videoId: String) {
        if (videoId.isBlank() || peekCached(videoId) != null) return
        runCatching { resolve(videoId) }
    }

    suspend fun resolve(
        videoId: String,
        preferFallback: Boolean = false,
    ): Result<ResolvedStream> = withContext(Dispatchers.IO) {
        val id = videoId.trim()
        if (id.isEmpty()) return@withContext Result.failure(IllegalArgumentException("Empty videoId"))

        if (!preferFallback) {
            peekCached(id)?.let { return@withContext Result.success(it) }
        } else {
            invalidate(id)
        }

        val visitorData = getOrFetchVisitorData(forceRefresh = preferFallback)
        val cookies = cookiesProvider()?.takeIf { it.isNotBlank() }

        fun cacheAndReturn(stream: ResolvedStream): Result<ResolvedStream> {
            synchronized(cacheLock) {
                urlCache[id] = stream
                urlUserAgents[stream.url] = stream.userAgent
            }
            return Result.success(stream)
        }

        fun tryVisionOs(useCookies: Boolean): Result<ResolvedStream> = queryPlayer(
            videoId = id,
            clientName = "VISIONOS",
            clientNameHeader = "101",
            clientVersion = "1.02",
            userAgent = VISIONOS_UA,
            extraClientFields = mapOf(
                "deviceMake" to "Apple",
                "deviceModel" to "RealityDevice17,1",
                "osName" to "visionOS",
                "osVersion" to "26.5.23O471",
            ),
            visitorData = visitorData,
            cookies = if (useCookies) cookies else null,
        )

        fun tryIos(useCookies: Boolean): Result<ResolvedStream> = queryPlayer(
            videoId = id,
            clientName = "IOS",
            clientNameHeader = "5",
            clientVersion = "20.10.4",
            userAgent = IOS_UA,
            extraClientFields = mapOf(
                "deviceMake" to "Apple",
                "deviceModel" to "iPhone16,2",
                "osName" to "iPhone",
                "osVersion" to "18.3.2.22D82",
            ),
            visitorData = visitorData,
            cookies = if (useCookies) cookies else null,
        )

        fun tryAndroidVr(): Result<ResolvedStream> = queryPlayer(
            videoId = id,
            clientName = "ANDROID_VR",
            clientNameHeader = "28",
            clientVersion = "1.71.26",
            userAgent = ANDROID_VR_UA,
            extraClientFields = mapOf(
                "deviceMake" to "Oculus",
                "deviceModel" to "Quest 3",
                "osName" to "Android",
                "osVersion" to "12L",
                "androidSdkVersion" to 32,
            ),
            visitorData = visitorData,
            cookies = cookies,
        )

        val attempts: List<() -> Result<ResolvedStream>> = if (preferFallback) {
            // On retry after playback/403 error, lead with IOS (clean + auth), then fresh VISIONOS
            buildList {
                add { tryIos(useCookies = false) }
                if (cookies != null) add { tryIos(useCookies = true) }
                add { tryVisionOs(useCookies = false) }
                if (cookies != null) add { tryVisionOs(useCookies = true) }
                add { tryAndroidVr() }
            }
        } else {
            // Normal fast path: unauthenticated VISIONOS (~180 ms), then IOS, then authenticated
            buildList {
                add { tryVisionOs(useCookies = false) }
                add { tryIos(useCookies = false) }
                if (cookies != null) {
                    add { tryVisionOs(useCookies = true) }
                    add { tryIos(useCookies = true) }
                }
                add { tryAndroidVr() }
            }
        }

        var lastError: Result<ResolvedStream>? = null
        for (attempt in attempts) {
            val res = attempt()
            if (res.isSuccess) return@withContext cacheAndReturn(res.getOrThrow())
            if (lastError == null) lastError = res
        }

        // If visitorData might have gone stale, force-refresh it once and retry VISIONOS + IOS
        if (!preferFallback) {
            val freshVd = getOrFetchVisitorData(forceRefresh = true)
            if (freshVd != null && freshVd != visitorData) {
                val retryVision = queryPlayer(
                    videoId = id,
                    clientName = "VISIONOS",
                    clientNameHeader = "101",
                    clientVersion = "1.02",
                    userAgent = VISIONOS_UA,
                    extraClientFields = mapOf(
                        "deviceMake" to "Apple",
                        "deviceModel" to "RealityDevice17,1",
                        "osName" to "visionOS",
                        "osVersion" to "26.5.23O471",
                    ),
                    visitorData = freshVd,
                    cookies = null,
                )
                if (retryVision.isSuccess) return@withContext cacheAndReturn(retryVision.getOrThrow())
            }
        }

        lastError ?: Result.failure(IllegalStateException("No playable audio stream found"))
    }

    private suspend fun getOrFetchVisitorData(forceRefresh: Boolean): String? =
        visitorMutex.withLock {
            val existing = cachedVisitorData
            val now = System.currentTimeMillis()
            if (!forceRefresh && existing != null && (now - existing.second) < VISITOR_DATA_TTL_MS) {
                return existing.first
            }
            val fetched = withContext(Dispatchers.IO) {
                runCatching {
                    val req = Request.Builder()
                        .url("https://www.youtube.com/sw.js_data")
                        .header("User-Agent", VISIONOS_UA)
                        .header("Cookie", "PREF=hl=en&tz=UTC; SOCS=CAI")
                        .get()
                        .build()
                    http.newCall(req).execute().use { resp ->
                        if (!resp.isSuccessful) return@use null
                        val body = resp.body?.string().orEmpty()
                        extractVisitorData(body)
                    }
                }.getOrNull()
            }
            if (fetched != null) {
                cachedVisitorData = fetched to now
                fetched
            } else {
                existing?.first
            }
        }

    private fun queryPlayer(
        videoId: String,
        clientName: String,
        clientNameHeader: String,
        clientVersion: String,
        userAgent: String,
        extraClientFields: Map<String, Any>,
        visitorData: String?,
        cookies: String?,
    ): Result<ResolvedStream> {
        val clientObj = JSONObject().apply {
            put("clientName", clientName)
            put("clientVersion", clientVersion)
            put("userAgent", userAgent)
            put("hl", "en")
            put("timeZone", "UTC")
            put("utcOffsetMinutes", 0)
            for ((k, v) in extraClientFields) {
                put(k, v)
            }
        }
        val payload = JSONObject().apply {
            put("context", JSONObject().put("client", clientObj))
            put("videoId", videoId)
            put(
                "playbackContext",
                JSONObject().put(
                    "contentPlaybackContext",
                    JSONObject().put("html5Preference", "HTML5_PREF_WANTS"),
                ),
            )
            put("contentCheckOk", true)
            put("racyCheckOk", true)
        }

        val reqBuilder = Request.Builder()
            .url("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("Content-Type", "application/json")
            .header("User-Agent", userAgent)
            .header("X-Youtube-Client-Name", clientNameHeader)
            .header("X-Youtube-Client-Version", clientVersion)
            .header("Origin", "https://www.youtube.com")
            .post(payload.toString().toRequestBody(JSON_MEDIA_TYPE))

        if (!visitorData.isNullOrBlank()) {
            reqBuilder.header("X-Goog-Visitor-Id", visitorData)
        }
        if (!cookies.isNullOrBlank()) {
            reqBuilder.header("Cookie", cookies)
            YtmAuthHelper.buildSapisidHashHeader(cookies, "https://www.youtube.com")?.let {
                reqBuilder.header("Authorization", it)
            }
        }

        return runCatching {
            http.newCall(reqBuilder.build()).execute().use { resp ->
                if (!resp.isSuccessful) {
                    error("InnerTube player HTTP ${resp.code}")
                }
                val json = JSONObject(resp.body?.string().orEmpty())
                val status = json.optJSONObject("playabilityStatus")?.optString("status").orEmpty()
                if (status != "OK" && status.isNotEmpty()) {
                    val reason = json.optJSONObject("playabilityStatus")?.optString("reason").orEmpty()
                    error("$status: $reason")
                }
                val streamingData = json.optJSONObject("streamingData")
                    ?: error("Missing streamingData")
                val formats = streamingData.optJSONArray("adaptiveFormats") ?: JSONArray()
                val best = selectBestAudioFormat(formats, userAgent)
                    ?: error("No direct audio stream available")
                best
            }
        }
    }

    companion object {
        const val VISIONOS_UA =
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15"
        private const val IOS_UA =
            "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)"
        private const val ANDROID_VR_UA =
            "com.google.android.apps.youtube.vr.oculus/1.71.26 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip"
        private const val VISITOR_DATA_TTL_MS = 30L * 60L * 1000L
        private const val MAX_CACHED_STREAMS = 256
        private const val MAX_CACHED_USER_AGENTS = 512
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()

        /**
         * Extracts YouTube's protobuf `visitorData` token (`"Cgt..."`, `"Cgs..."`, `"Cgk..."`, etc.)
         * from `sw.js_data`. YouTube rotates the 3rd base64 character depending on the random ID!
         */
        fun extractVisitorData(raw: String): String? {
            var pos = 0
            while (true) {
                val idx = raw.indexOf("\"Cg", pos)
                if (idx < 0) return null
                val start = idx + 1
                val end = raw.indexOf('"', start)
                if (end < 0) return null
                val token = raw.substring(start, end)
                if (token.length in 16..1024 && token.all {
                        it.isLetterOrDigit() || it in "_-%=."
                    }
                ) {
                    return token
                }
                pos = end + 1
            }
        }

        fun selectBestAudioFormat(formats: JSONArray, userAgent: String): ResolvedStream? {
            var best: ResolvedStream? = null
            var bestScore = -1L

            for (i in 0 until formats.length()) {
                val f = formats.optJSONObject(i) ?: continue
                val mime = f.optString("mimeType")
                if (!mime.startsWith("audio/")) continue
                val url = f.optString("url").trim()
                if (!url.startsWith("https://") && !url.startsWith("http://")) continue

                val lowerMime = mime.lowercase()
                // Reject 5.1 surround / non-standard codecs (AC-3, EC-3, IAMF) that break mobile PCM DSP
                val isOpus = lowerMime.contains("opus")
                val isAac = lowerMime.contains("mp4a")
                if (!isOpus && !isAac) continue
                val channels = f.optInt("audioChannels", 2)
                if (channels > 2) continue

                val itag = f.optInt("itag", 0)
                val bitrate = f.optLong("averageBitrate", f.optLong("bitrate", 0L))
                val isDrc = f.optBoolean("isDrc", false)
                val isHighBitratePremium = bitrate >= 220_000
                // Prefer non-DRC 256k Premium > Opus 48kHz (itag 251) > AAC M4A (itag 140), highest bitrate
                val score = (if (isHighBitratePremium) 10_000_000L else 0L) +
                    (if (isOpus) 1_000_000L else 0L) +
                    (if (!isDrc) 50_000L else 0L) + bitrate

                if (score > bestScore) {
                    bestScore = score
                    val clen = f.optString("contentLength").toLongOrNull()
                        ?: f.optLong("contentLength", -1L).takeIf { it > 0L }
                        ?: -1L
                    best = ResolvedStream(
                        url = url,
                        userAgent = userAgent,
                        mimeType = mime.substringBefore(';'),
                        bitrateKbps = (bitrate / 1000L).toInt().coerceAtLeast(64),
                        itag = itag,
                        contentLength = clen,
                    )
                }
            }
            return best
        }
    }
}
