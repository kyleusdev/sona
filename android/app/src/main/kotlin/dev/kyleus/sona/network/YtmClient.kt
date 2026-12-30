package dev.kyleus.sona.network

import dev.kyleus.sona.model.CollectionDetail
import dev.kyleus.sona.model.CollectionSummary
import dev.kyleus.sona.model.HomeSection
import dev.kyleus.sona.model.SearchResults
import dev.kyleus.sona.model.SearchTab
import dev.kyleus.sona.model.Track
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest

object YtmAuthHelper {
    fun extractCookieValue(cookieHeader: String, names: List<String>): String? {
        val parts = cookieHeader.split(';')
        for (target in names) {
            for (part in parts) {
                val trimmed = part.trim()
                val eq = trimmed.indexOf('=')
                if (eq > 0 && trimmed.substring(0, eq).trim() == target) {
                    val value = trimmed.substring(eq + 1).trim()
                    if (value.isNotEmpty()) return value
                }
            }
        }
        return null
    }

    fun buildSapisidHashHeader(
        cookieHeader: String,
        origin: String = "https://music.youtube.com",
    ): String? {
        val sapisid = extractCookieValue(
            cookieHeader,
            listOf("__Secure-3PAPISID", "SAPISID", "__Secure-1PAPISID"),
        ) ?: return null
        val timestamp = System.currentTimeMillis() / 1000L
        val input = "$timestamp $sapisid $origin"
        val digest = MessageDigest.getInstance("SHA-1").digest(input.toByteArray(Charsets.UTF_8))
        val hex = digest.joinToString("") { "%02x".format(it) }
        return "SAPISIDHASH ${timestamp}_$hex"
    }

    fun hasValidSession(cookieHeader: String?): Boolean {
        if (cookieHeader.isNullOrBlank()) return false
        return extractCookieValue(
            cookieHeader,
            listOf("__Secure-3PAPISID", "SAPISID", "__Secure-1PAPISID"),
        ) != null
    }
}

data class ContinuationToken(
    val token: String,
    val isCommandToken: Boolean,
)

/**
 * Pure-Kotlin YouTube Music InnerTube (`WEB_REMIX`) client for Home, Search, Radio/Wave seeds,
 * Playlists, Albums, Artists, full paginated Liked Music sync (100..10,000+ tracks), and Like/Unlike.
 */
class YtmClient(
    private val http: OkHttpClient,
    private val cookiesProvider: () -> String?,
) {
    private val jsonMediaType = "application/json; charset=utf-8".toMediaType()

    private fun buildContext(hl: String = "ru", gl: String = "RU"): JSONObject =
        JSONObject().put(
            "client",
            JSONObject()
                .put("clientName", "WEB_REMIX")
                .put("clientVersion", "1.20260401.01.00")
                .put("hl", hl)
                .put("gl", gl),
        )

    private fun postInnerTube(
        endpoint: String,
        body: JSONObject,
        useAuth: Boolean = true,
        queryParams: Map<String, String> = emptyMap(),
    ): JSONObject {
        val urlBuilder = "https://music.youtube.com/youtubei/v1/$endpoint".toHttpUrl().newBuilder()
            .addQueryParameter("prettyPrint", "false")
        for ((k, v) in queryParams) {
            urlBuilder.addQueryParameter(k, v)
        }
        val reqBuilder = Request.Builder()
            .url(urlBuilder.build())
            .header("Content-Type", "application/json")
            .header("User-Agent", DESKTOP_CHROME_UA)
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", "1.20260401.01.00")
            .post(body.toString().toRequestBody(jsonMediaType))

        val cookies = if (useAuth) cookiesProvider()?.takeIf { it.isNotBlank() } else null
        if (cookies != null) {
            reqBuilder.header("Cookie", cookies)
            YtmAuthHelper.buildSapisidHashHeader(cookies)?.let { auth ->
                reqBuilder.header("Authorization", auth)
                reqBuilder.header("X-Origin", "https://music.youtube.com")
            }
        }

        http.newCall(reqBuilder.build()).execute().use { resp ->
            if (!resp.isSuccessful) {
                error("YTM InnerTube $endpoint failed: HTTP ${resp.code}")
            }
            return JSONObject(resp.body?.string().orEmpty())
        }
    }

    private fun postBrowseContinuation(cont: ContinuationToken): JSONObject {
        return if (cont.isCommandToken) {
            val body = JSONObject()
                .put("context", buildContext())
                .put("continuation", cont.token)
            postInnerTube("browse", body)
        } else {
            val body = JSONObject().put("context", buildContext())
            postInnerTube(
                endpoint = "browse",
                body = body,
                queryParams = mapOf(
                    "ctoken" to cont.token,
                    "continuation" to cont.token,
                    "type" to "next",
                ),
            )
        }
    }

    suspend fun getHomeSections(hl: String = "ru"): Result<List<HomeSection>> = withContext(Dispatchers.IO) {
        runCatching {
            val payload = JSONObject()
                .put("context", buildContext(hl = hl))
                .put("browseId", "FEmusic_home")
            val root = postInnerTube("browse", payload)
            parseHomeSections(root)
        }
    }

    suspend fun search(query: String, tab: SearchTab): Result<SearchResults> = withContext(Dispatchers.IO) {
        runCatching {
            val trimmed = query.trim()
            if (trimmed.isEmpty()) return@runCatching SearchResults()
            val params = when (tab) {
                SearchTab.SONGS -> "EgWKAQIIAWoMEAMQBBAJEAoQBRAV"
                SearchTab.ALBUMS -> "EgWKAQIYAWoMEAMQBBAJEAoQBRAV"
                SearchTab.ARTISTS -> "EgWKAQIgAWoMEAMQBBAJEAoQBRAV"
                SearchTab.PLAYLISTS -> "EgeKAQQoAEABagwQAxAEEAkQChAFEBU%3D"
            }
            val payload = JSONObject()
                .put("context", buildContext())
                .put("query", trimmed)
                .put("params", params)
            val root = postInnerTube("search", payload)
            val tracks = mutableListOf<Track>()
            val collections = mutableListOf<CollectionSummary>()
            collectResponsiveItems(root, tracks, collections)

            when (tab) {
                SearchTab.SONGS -> SearchResults(query = trimmed, songs = tracks.distinctBy { it.id })
                SearchTab.ALBUMS -> SearchResults(
                    query = trimmed,
                    albums = collections.map { it.copy(isAlbum = true) }.distinctBy { it.id },
                )
                SearchTab.ARTISTS -> SearchResults(
                    query = trimmed,
                    artists = collections.map { it.copy(isArtist = true) }.distinctBy { it.id },
                )
                SearchTab.PLAYLISTS -> SearchResults(
                    query = trimmed,
                    playlists = collections.distinctBy { it.id },
                )
            }
        }
    }

    /**
     * Fetches YouTube Music's Up-Next / Radio mix for a seed track (`RDAMVM<videoId>`),
     * powering infinite "Моя волна" recommendations.
     */
    suspend fun getTrackRadio(videoId: String, limit: Int = 25): Result<List<Track>> =
        withContext(Dispatchers.IO) {
            runCatching {
                val payload = JSONObject()
                    .put("context", buildContext())
                    .put("videoId", videoId)
                    .put("playlistId", "RDAMVM$videoId")
                    .put("isAudioOnly", true)
                val root = postInnerTube("next", payload)
                val out = mutableListOf<Track>()
                collectPlaylistPanelTracks(root, out)
                out.distinctBy { it.id }.take(limit)
            }
        }

    /**
     * Loads a playlist, album, artist, or liked-songs collection with full InnerTube continuation
     * pagination so playlists with 100..5000+ tracks load completely instead of stopping at 100.
     */
    suspend fun getCollectionDetail(
        browseOrPlaylistId: String,
        isAlbum: Boolean = false,
        isArtist: Boolean = false,
        maxPages: Int = 60,
        onBatchLoaded: ((List<Track>) -> Unit)? = null,
    ): Result<CollectionDetail> = withContext(Dispatchers.IO) {
        runCatching {
            val browseId = when {
                browseOrPlaylistId.startsWith("VL") ||
                    browseOrPlaylistId.startsWith("MPRE") ||
                    browseOrPlaylistId.startsWith("UC") ||
                    browseOrPlaylistId.startsWith("FE") -> browseOrPlaylistId
                else -> "VL$browseOrPlaylistId"
            }
            val payload = JSONObject()
                .put("context", buildContext())
                .put("browseId", browseId)
            val root = postInnerTube("browse", payload)

            val title = findHeaderText(root, "title") ?: browseOrPlaylistId
            val subtitle = findHeaderText(root, "subtitle")
                ?: findHeaderText(root, "straplineTextOne")
                ?: ""
            val description = findHeaderText(root, "description")
            val cover = findHeaderThumbnail(root)

            val allTracks = LinkedHashMap<String, Track>()
            fun ingestPage(pageRoot: JSONObject, isFirstPage: Boolean): Int {
                val pageTracks = mutableListOf<Track>()
                val ignoredCols = mutableListOf<CollectionSummary>()
                // Prefer the primary playlist shelf on page 1 so we don't accidentally pull
                // unrelated "Suggested songs" shelves below the playlist.
                val primaryShelf = if (isFirstPage) findPrimaryTrackShelf(pageRoot) else null
                collectResponsiveItems(primaryShelf ?: pageRoot, pageTracks, ignoredCols)

                var added = 0
                for (rawTr in pageTracks) {
                    if (allTracks.containsKey(rawTr.id)) continue
                    val normalized = when {
                        rawTr.thumbnailUrl.isNullOrBlank() && cover != null ->
                            rawTr.copy(thumbnailUrl = cover, album = rawTr.album ?: if (isAlbum) title else null)
                        isAlbum && rawTr.album == null ->
                            rawTr.copy(album = title)
                        else -> rawTr
                    }
                    allTracks[normalized.id] = normalized
                    added++
                }
                return added
            }

            ingestPage(root, isFirstPage = true)
            if (allTracks.isNotEmpty()) {
                onBatchLoaded?.invoke(allTracks.values.toList())
            }

            // Paginate remaining pages (YouTube Music returns 100 tracks per page)
            val shouldPaginate = !isAlbum && !isArtist
            if (shouldPaginate) {
                val seenTokens = HashSet<String>()
                var nextToken = extractShelfContinuationToken(root, isFirstPage = true)
                var page = 1
                while (nextToken != null && page < maxPages) {
                    if (!seenTokens.add(nextToken.token)) break
                    var contRoot = runCatching { postBrowseContinuation(nextToken) }.getOrNull()
                    var added = contRoot?.let { ingestPage(it, isFirstPage = false) } ?: 0

                    // If one request style returned 0 new tracks, retry once with the alternate wire format
                    if (added == 0) {
                        val alt = nextToken.copy(isCommandToken = !nextToken.isCommandToken)
                        val altRoot = runCatching { postBrowseContinuation(alt) }.getOrNull()
                        val altAdded = altRoot?.let { ingestPage(it, isFirstPage = false) } ?: 0
                        if (altAdded > 0) {
                            contRoot = altRoot
                            added = altAdded
                        }
                    }

                    if (added <= 0 || contRoot == null) break
                    onBatchLoaded?.invoke(allTracks.values.toList())
                    nextToken = extractShelfContinuationToken(contRoot, isFirstPage = false)
                    page++
                }
            }

            val finalTracks = allTracks.values.toList()
            CollectionDetail(
                id = browseOrPlaylistId,
                title = title,
                subtitle = subtitle,
                description = description,
                thumbnailUrl = cover ?: finalTracks.firstOrNull()?.thumbnailUrl,
                tracks = finalTracks,
                isAlbum = isAlbum,
                isArtist = isArtist,
            )
        }
    }

    suspend fun getLikedSongs(
        onBatchLoaded: ((List<Track>) -> Unit)? = null,
    ): Result<List<Track>> = withContext(Dispatchers.IO) {
        if (!YtmAuthHelper.hasValidSession(cookiesProvider())) {
            return@withContext Result.failure(IllegalStateException("Not signed in"))
        }
        val lm = getCollectionDetail("VLLM", maxPages = 80, onBatchLoaded = onBatchLoaded).map { it.tracks }
        val lmTracks = lm.getOrNull().orEmpty()
        if (lmTracks.isNotEmpty()) {
            Result.success(lmTracks)
        } else {
            getCollectionDetail("FEmusic_liked_videos", maxPages = 80, onBatchLoaded = onBatchLoaded)
                .map { it.tracks }
        }
    }

    suspend fun getSavedPlaylists(): Result<List<CollectionSummary>> = withContext(Dispatchers.IO) {
        runCatching {
            if (!YtmAuthHelper.hasValidSession(cookiesProvider())) {
                return@runCatching emptyList()
            }
            val payload = JSONObject()
                .put("context", buildContext())
                .put("browseId", "FEmusic_liked_playlists")
            val root = postInnerTube("browse", payload)
            val tracks = mutableListOf<Track>()
            val out = mutableListOf<CollectionSummary>()
            collectTwoRowItems(root, tracks, out)
            collectResponsiveItems(root, tracks, out)

            // Paginate saved playlists grid if user has many playlists
            val seenTokens = HashSet<String>()
            var nextToken = extractGridOrShelfContinuationToken(root)
            var page = 1
            while (nextToken != null && page < 15) {
                if (!seenTokens.add(nextToken.token)) break
                val contRoot = runCatching { postBrowseContinuation(nextToken) }.getOrNull() ?: break
                val before = out.size
                collectTwoRowItems(contRoot, tracks, out)
                collectResponsiveItems(contRoot, tracks, out)
                if (out.size <= before) break
                nextToken = extractGridOrShelfContinuationToken(contRoot)
                page++
            }

            out.filter { it.id != "VLLM" && it.id != "SE" }.distinctBy { it.id }
        }
    }

    suspend fun setTrackLike(videoId: String, liked: Boolean): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            if (!YtmAuthHelper.hasValidSession(cookiesProvider())) {
                error("Sign in to Google to sync likes")
            }
            val endpoint = if (liked) "like/like" else "like/removelike"
            val payload = JSONObject()
                .put("context", buildContext())
                .put("target", JSONObject().put("videoId", videoId))
            postInnerTube(endpoint, payload, useAuth = true)
            Unit
        }
    }

    // -------------------------------------------------------------------------
    // Recursive InnerTube JSON parsers (resilient to YTM layout schema shifts)
    // -------------------------------------------------------------------------

    private fun parseHomeSections(root: JSONObject): List<HomeSection> {
        val sections = mutableListOf<HomeSection>()
        val shelves = mutableListOf<JSONObject>()
        findObjectsByKey(root, "musicCarouselShelfRenderer", shelves)
        findObjectsByKey(root, "musicShelfRenderer", shelves)

        for (shelf in shelves) {
            val headerTitle = shelf.optJSONObject("header")
                ?.optJSONObject("musicCarouselShelfBasicHeaderRenderer")
                ?.optJSONObject("title")
                ?.let(::extractRunsText)
                ?: shelf.optJSONObject("title")?.let(::extractRunsText)
                ?: continue
            if (headerTitle.isBlank()) continue

            val tracks = mutableListOf<Track>()
            val cols = mutableListOf<CollectionSummary>()
            collectResponsiveItems(shelf, tracks, cols)
            collectTwoRowItems(shelf, tracks, cols)

            val uniqueTracks = tracks.distinctBy { it.id }
            val uniqueCols = cols.distinctBy { it.id }
            if (uniqueTracks.isNotEmpty() || uniqueCols.isNotEmpty()) {
                sections += HomeSection(
                    title = headerTitle,
                    tracks = uniqueTracks,
                    collections = uniqueCols,
                )
            }
        }
        return sections
    }

    private fun collectPlaylistPanelTracks(node: Any?, out: MutableList<Track>) {
        when (node) {
            is JSONObject -> {
                val r = node.optJSONObject("playlistPanelVideoRenderer")
                if (r != null) {
                    val vid = r.optString("videoId")
                    val title = extractRunsText(r.optJSONObject("title"))
                    val byline = extractRunsText(r.optJSONObject("shortBylineText"))
                        ?: extractRunsText(r.optJSONObject("longBylineText"))
                        ?: ""
                    val artist = byline.split(" • ").firstOrNull()?.trim().orEmpty().ifBlank { "Unknown" }
                    val dur = parseDurationText(extractRunsText(r.optJSONObject("lengthText")))
                    val thumb = extractBestThumbnail(r.optJSONObject("thumbnail"))
                    if (vid.isNotBlank() && !title.isNullOrBlank()) {
                        out += Track(
                            id = vid,
                            title = title,
                            artist = artist,
                            durationSecs = dur,
                            thumbnailUrl = thumb,
                        )
                    }
                }
                val keys = node.keys()
                while (keys.hasNext()) {
                    collectPlaylistPanelTracks(node.opt(keys.next()), out)
                }
            }
            is JSONArray -> {
                for (i in 0 until node.length()) {
                    collectPlaylistPanelTracks(node.opt(i), out)
                }
            }
        }
    }

    private fun collectResponsiveItems(
        node: Any?,
        tracks: MutableList<Track>,
        collections: MutableList<CollectionSummary>,
    ) {
        when (node) {
            is JSONObject -> {
                val r = node.optJSONObject("musicResponsiveListItemRenderer")
                if (r != null) {
                    parseResponsiveItem(r, tracks, collections)
                }
                val keys = node.keys()
                while (keys.hasNext()) {
                    collectResponsiveItems(node.opt(keys.next()), tracks, collections)
                }
            }
            is JSONArray -> {
                for (i in 0 until node.length()) {
                    collectResponsiveItems(node.opt(i), tracks, collections)
                }
            }
        }
    }

    private fun parseResponsiveItem(
        r: JSONObject,
        tracks: MutableList<Track>,
        collections: MutableList<CollectionSummary>,
    ) {
        val flex = r.optJSONArray("flexColumns") ?: return
        val col0Runs = flex.optJSONObject(0)
            ?.optJSONObject("musicResponsiveListItemFlexColumnRenderer")
            ?.optJSONObject("text")
            ?.optJSONArray("runs")
        val col1Runs = flex.optJSONObject(1)
            ?.optJSONObject("musicResponsiveListItemFlexColumnRenderer")
            ?.optJSONObject("text")
            ?.optJSONArray("runs")
        val title = extractRunsArrayText(col0Runs) ?: return
        val thumb = extractBestThumbnail(
            r.optJSONObject("thumbnail")?.optJSONObject("musicThumbnailRenderer")?.optJSONObject("thumbnail"),
        )

        val videoId = r.optJSONObject("playlistItemData")?.optString("videoId")?.takeIf { it.isNotBlank() }
            ?: findStringByKey(r.optJSONObject("overlay"), "videoId")
            ?: findStringByKey(col0Runs, "videoId")

        if (!videoId.isNullOrBlank()) {
            val parts = extractRunsSegments(col1Runs)
            val durationFromFixed = r.optJSONArray("fixedColumns")
                ?.optJSONObject(0)
                ?.optJSONObject("musicResponsiveListItemFixedColumnRenderer")
                ?.optJSONObject("text")
                ?.let(::extractRunsText)
                ?.let(::parseDurationText)
            val durationFromFlex = parts.lastOrNull()?.let(::parseDurationText)
            val artistParts = parts.filter { seg ->
                parseDurationText(seg) == null &&
                    !seg.contains("прослуш", ignoreCase = true) &&
                    !seg.contains("plays", ignoreCase = true) &&
                    !seg.equals("Song", ignoreCase = true) &&
                    !seg.equals("Трек", ignoreCase = true) &&
                    !seg.equals("Video", ignoreCase = true) &&
                    !seg.equals("Видео", ignoreCase = true)
            }
            val artist = artistParts.firstOrNull().orEmpty().ifBlank { "YouTube Music" }
            val album = artistParts.getOrNull(1)
            tracks += Track(
                id = videoId,
                title = title,
                artist = artist,
                album = album,
                durationSecs = durationFromFixed ?: durationFromFlex,
                thumbnailUrl = thumb,
            )
            return
        }

        val browseId = r.optJSONObject("navigationEndpoint")
            ?.optJSONObject("browseEndpoint")
            ?.optString("browseId")
            ?.takeIf { it.isNotBlank() }
            ?: return
        val subtitle = extractRunsArrayText(col1Runs).orEmpty()
        collections += CollectionSummary(
            id = browseId,
            title = title,
            subtitle = subtitle,
            thumbnailUrl = thumb,
            isAlbum = browseId.startsWith("MPRE"),
            isArtist = browseId.startsWith("UC"),
        )
    }

    private fun collectTwoRowItems(
        node: Any?,
        tracks: MutableList<Track>,
        collections: MutableList<CollectionSummary>,
    ) {
        when (node) {
            is JSONObject -> {
                val r = node.optJSONObject("musicTwoRowItemRenderer")
                if (r != null) {
                    val title = extractRunsText(r.optJSONObject("title"))
                    val subtitle = extractRunsText(r.optJSONObject("subtitle")).orEmpty()
                    val thumb = extractBestThumbnail(
                        r.optJSONObject("thumbnailRenderer")
                            ?.optJSONObject("musicThumbnailRenderer")
                            ?.optJSONObject("thumbnail"),
                    )
                    val nav = r.optJSONObject("navigationEndpoint")
                    val videoId = nav?.optJSONObject("watchEndpoint")?.optString("videoId")?.takeIf { it.isNotBlank() }
                    val browseId = nav?.optJSONObject("browseEndpoint")?.optString("browseId")?.takeIf { it.isNotBlank() }
                    if (!title.isNullOrBlank()) {
                        if (!videoId.isNullOrBlank()) {
                            tracks += Track(
                                id = videoId,
                                title = title,
                                artist = subtitle.split(" • ").firstOrNull()?.trim().orEmpty().ifBlank { "YouTube Music" },
                                thumbnailUrl = thumb,
                            )
                        } else if (!browseId.isNullOrBlank()) {
                            collections += CollectionSummary(
                                id = browseId,
                                title = title,
                                subtitle = subtitle,
                                thumbnailUrl = thumb,
                                isAlbum = browseId.startsWith("MPRE"),
                                isArtist = browseId.startsWith("UC"),
                            )
                        }
                    }
                }
                val keys = node.keys()
                while (keys.hasNext()) {
                    collectTwoRowItems(node.opt(keys.next()), tracks, collections)
                }
            }
            is JSONArray -> {
                for (i in 0 until node.length()) {
                    collectTwoRowItems(node.opt(i), tracks, collections)
                }
            }
        }
    }

    private fun findHeaderText(root: JSONObject, field: String): String? {
        val headers = mutableListOf<JSONObject>()
        findObjectsByKey(root, "musicResponsiveHeaderRenderer", headers)
        findObjectsByKey(root, "musicDetailHeaderRenderer", headers)
        findObjectsByKey(root, "musicImmersiveHeaderRenderer", headers)
        findObjectsByKey(root, "musicEditablePlaylistDetailHeaderRenderer", headers)
        for (h in headers) {
            val text = extractRunsText(h.optJSONObject(field))
            if (!text.isNullOrBlank()) return text
        }
        return null
    }

    private fun findHeaderThumbnail(root: JSONObject): String? {
        val headers = mutableListOf<JSONObject>()
        findObjectsByKey(root, "musicResponsiveHeaderRenderer", headers)
        findObjectsByKey(root, "musicDetailHeaderRenderer", headers)
        findObjectsByKey(root, "musicImmersiveHeaderRenderer", headers)
        for (h in headers) {
            val t = h.optJSONObject("thumbnail")
                ?.optJSONObject("musicThumbnailRenderer")
                ?.optJSONObject("thumbnail")
                ?.let(::extractBestThumbnail)
                ?: h.optJSONObject("thumbnail")
                    ?.optJSONObject("croppedSquareThumbnailRenderer")
                    ?.optJSONObject("thumbnail")
                    ?.let(::extractBestThumbnail)
            if (!t.isNullOrBlank()) return t
        }
        return null
    }

    private fun findStringByKey(node: Any?, key: String): String? {
        when (node) {
            is JSONObject -> {
                val direct = node.optString(key)
                if (direct.isNotBlank()) return direct
                val keys = node.keys()
                while (keys.hasNext()) {
                    findStringByKey(node.opt(keys.next()), key)?.let { return it }
                }
            }
            is JSONArray -> {
                for (i in 0 until node.length()) {
                    findStringByKey(node.opt(i), key)?.let { return it }
                }
            }
        }
        return null
    }

    private fun extractRunsText(obj: JSONObject?): String? {
        if (obj == null) return null
        val simple = obj.optString("simpleText")
        if (simple.isNotBlank()) return simple
        return extractRunsArrayText(obj.optJSONArray("runs"))
    }

    private fun extractRunsArrayText(runs: JSONArray?): String? {
        if (runs == null || runs.length() == 0) return null
        val sb = StringBuilder()
        for (i in 0 until runs.length()) {
            sb.append(runs.optJSONObject(i)?.optString("text").orEmpty())
        }
        return sb.toString().trim().takeIf { it.isNotEmpty() }
    }

    private fun extractRunsSegments(runs: JSONArray?): List<String> {
        if (runs == null) return emptyList()
        val full = extractRunsArrayText(runs) ?: return emptyList()
        return full.split("•").map { it.trim() }.filter { it.isNotEmpty() }
    }

    private fun extractBestThumbnail(thumbObj: JSONObject?): String? {
        val arr = thumbObj?.optJSONArray("thumbnails") ?: return null
        var bestUrl: String? = null
        var bestArea = -1L
        for (i in 0 until arr.length()) {
            val t = arr.optJSONObject(i) ?: continue
            val url = t.optString("url")
            if (url.isBlank()) continue
            val area = t.optLong("width", 1) * t.optLong("height", 1)
            if (area >= bestArea) {
                bestArea = area
                bestUrl = url
            }
        }
        return bestUrl
    }

    companion object {
        private const val DESKTOP_CHROME_UA =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36"

        fun parseDurationText(raw: String?): Long? {
            if (raw.isNullOrBlank()) return null
            val parts = raw.trim().split(':').mapNotNull { it.toLongOrNull() }
            return when (parts.size) {
                2 -> parts[0] * 60 + parts[1]
                3 -> parts[0] * 3600 + parts[1] * 60 + parts[2]
                else -> null
            }
        }

        internal fun findObjectsByKey(node: Any?, key: String, out: MutableList<JSONObject>) {
            when (node) {
                is JSONObject -> {
                    node.optJSONObject(key)?.let { out += it }
                    val keys = node.keys()
                    while (keys.hasNext()) {
                        findObjectsByKey(node.opt(keys.next()), key, out)
                    }
                }
                is JSONArray -> {
                    for (i in 0 until node.length()) {
                        findObjectsByKey(node.opt(i), key, out)
                    }
                }
            }
        }

        internal fun findPrimaryTrackShelf(root: JSONObject): JSONObject? {
            val playlistShelves = mutableListOf<JSONObject>()
            findObjectsByKey(root, "musicPlaylistShelfRenderer", playlistShelves)
            if (playlistShelves.isNotEmpty()) return playlistShelves.first()

            val musicShelves = mutableListOf<JSONObject>()
            findObjectsByKey(root, "musicShelfRenderer", musicShelves)
            if (musicShelves.isNotEmpty()) return musicShelves.first()

            return null
        }

        /**
         * Extracts the next continuation token scoped to the playlist/liked-songs shelf (page 1)
         * or continuation response payload (page 2+), supporting both modern `continuationItemRenderer`
         * (`continuationCommand.token`) and legacy `nextContinuationData.continuation`.
         */
        fun extractShelfContinuationToken(root: JSONObject, isFirstPage: Boolean): ContinuationToken? {
            if (isFirstPage) {
                val shelf = findPrimaryTrackShelf(root)
                if (shelf != null) {
                    return extractContinuationFromNode(shelf)
                }
                return null
            }

            // Continuation response pages: check appendContinuationItemsAction / continuationContents first
            val actions = mutableListOf<JSONObject>()
            findObjectsByKey(root, "appendContinuationItemsAction", actions)
            for (act in actions) {
                extractContinuationFromNode(act)?.let { return it }
            }

            val contContents = root.optJSONObject("continuationContents")
            if (contContents != null) {
                extractContinuationFromNode(contContents)?.let { return it }
            }

            return extractContinuationFromNode(root)
        }

        fun extractGridOrShelfContinuationToken(root: JSONObject): ContinuationToken? {
            val grids = mutableListOf<JSONObject>()
            findObjectsByKey(root, "gridRenderer", grids)
            findObjectsByKey(root, "gridContinuation", grids)
            findObjectsByKey(root, "appendContinuationItemsAction", grids)
            for (g in grids) {
                extractContinuationFromNode(g)?.let { return it }
            }
            return extractContinuationFromNode(root)
        }

        private fun extractContinuationFromNode(node: Any?): ContinuationToken? {
            // 1. Modern YouTube Music continuationItemRenderer -> continuationEndpoint -> continuationCommand -> token
            val contItems = mutableListOf<JSONObject>()
            findObjectsByKey(node, "continuationItemRenderer", contItems)
            for (item in contItems) {
                val token = item.optJSONObject("continuationEndpoint")
                    ?.optJSONObject("continuationCommand")
                    ?.optString("token")
                    ?.takeIf { it.isNotBlank() }
                    ?: item.optJSONObject("continuationEndpoint")
                        ?.optJSONObject("getContinuations")
                        ?.optString("continuation")
                        ?.takeIf { it.isNotBlank() }
                if (token != null) {
                    return ContinuationToken(token = token, isCommandToken = true)
                }
            }

            // 2. Classic InnerTube continuations -> nextContinuationData -> continuation
            val nextData = mutableListOf<JSONObject>()
            findObjectsByKey(node, "nextContinuationData", nextData)
            for (nd in nextData) {
                val token = nd.optString("continuation").takeIf { it.isNotBlank() }
                if (token != null) {
                    return ContinuationToken(token = token, isCommandToken = false)
                }
            }

            return null
        }
    }
}
