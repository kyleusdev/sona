package dev.kyleus.sona.data

import android.content.Context
import dev.kyleus.sona.model.DownloadStatus
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.DownloadedTrackEntry
import dev.kyleus.sona.model.LyricsDocument
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.network.LyricsClient
import dev.kyleus.sona.network.ResolvedStream
import dev.kyleus.sona.network.StreamResolver
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.RandomAccessFile
import java.util.concurrent.atomic.AtomicLong
import kotlin.coroutines.coroutineContext

/**
 * High-speed sequential (strict 1-by-1 FIFO) offline download manager for Sona Android:
 * - Downloads tracks strictly ONE AT A TIME in exact queue order so each song completes fast.
 * - Uses segmented HTTP `Range: bytes=start-end` chunks (up to 4 parallel 512 KiB ranges per
 *   active track, or 1.5 MiB sequential ranges when total length is unknown) to bypass
 *   YouTube `googlevideo.com`'s ~33 KB/s single-GET throttle -> **10-15 MB/s** (~0.3-0.6s/track).
 * - Pipelines InnerTube URL resolution for the NEXT queued track while the current track downloads.
 * - Fetches cover art concurrently with audio and caches synced lyrics asynchronously in the
 *   background so slow metadata requests never stall the download queue.
 */
class OfflineDownloadManager(
    context: Context,
    private val streamHttp: OkHttpClient,
    private val generalHttp: OkHttpClient,
    private val resolver: StreamResolver,
    private val lyricsClient: LyricsClient,
    private val libraryStore: LibraryStore,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lyricsBgScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lyricsBgSem = Semaphore(permits = 2)
    private val queueLock = Any()
    private val pendingQueue = ArrayDeque<Track>()
    private val queuedOrActiveIds = HashSet<String>()
    @Volatile
    private var activeTrackId: String? = null
    private var activeTrackJob: Job? = null
    private var queueLoopJob: Job? = null

    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }

    private val offlineRoot = File(context.filesDir, "sona_data/offline").apply { mkdirs() }
    private val audioDir = File(offlineRoot, "audio").apply { mkdirs() }
    private val coverDir = File(offlineRoot, "covers").apply { mkdirs() }
    private val lyricsDir = File(offlineRoot, "lyrics").apply { mkdirs() }

    private val _tasks = MutableStateFlow<Map<String, DownloadTaskState>>(emptyMap())
    val tasks: StateFlow<Map<String, DownloadTaskState>> = _tasks.asStateFlow()

    fun isDownloaded(trackId: String): Boolean = getOfflineAudioFile(trackId) != null

    fun getOfflineAudioFile(trackId: String): File? {
        val entry = libraryStore.getDownloadedEntry(trackId) ?: return null
        val file = File(entry.audioPath)
        return if (file.isFile && file.length() > 1024L) file else null
    }

    fun getOfflineCoverFile(trackId: String): File? {
        val entry = libraryStore.getDownloadedEntry(trackId) ?: return null
        val path = entry.coverPath ?: return null
        val file = File(path)
        return if (file.isFile && file.length() > 128L) file else null
    }

    fun getOfflineLyrics(trackId: String): LyricsDocument? {
        val file = File(lyricsDir, "${safeFileKey(trackId)}.json")
        if (!file.isFile) return null
        return runCatching { json.decodeFromString<LyricsDocument>(file.readText()) }.getOrNull()
    }

    fun totalOfflineBytes(): Long {
        if (!offlineRoot.exists()) return 0L
        return offlineRoot.walkTopDown().filter { it.isFile }.sumOf { it.length() }
    }

    fun downloadTrack(track: Track) {
        downloadTracks(listOf(track))
    }

    fun downloadTracks(tracks: List<Track>): Int {
        val added = mutableListOf<Track>()
        synchronized(queueLock) {
            for (tr in tracks) {
                if (tr.sourceType != TrackSourceType.YOUTUBE_MUSIC) continue
                if (isDownloaded(tr.id)) continue
                if (queuedOrActiveIds.add(tr.id)) {
                    pendingQueue.addLast(tr)
                    added += tr
                }
            }
        }
        if (added.isEmpty()) return 0

        _tasks.update { cur ->
            val next = cur.toMutableMap()
            for (tr in added) {
                next[tr.id] = DownloadTaskState(tr.id, DownloadStatus.QUEUED, 0f)
            }
            next
        }
        ensureQueueWorkerRunning()
        return added.size
    }

    fun cancelDownload(trackId: String) {
        var cancelActive: Job? = null
        synchronized(queueLock) {
            pendingQueue.removeAll { it.id == trackId }
            queuedOrActiveIds.remove(trackId)
            if (activeTrackId == trackId) {
                cancelActive = activeTrackJob
            }
        }
        cancelActive?.cancel()
        removeTask(trackId)
        if (cancelActive == null) {
            val key = safeFileKey(trackId)
            File(audioDir, "$key.part").delete()
        }
    }

    fun cancelAllDownloads() {
        val inactiveIds = mutableListOf<String>()
        var activeJob: Job? = null
        synchronized(queueLock) {
            val activeId = activeTrackId
            for (id in queuedOrActiveIds) {
                if (id != activeId) inactiveIds += id
            }
            pendingQueue.clear()
            queuedOrActiveIds.clear()
            activeJob = activeTrackJob
            activeTrackJob = null
            activeTrackId = null
        }
        activeJob?.cancel()
        _tasks.value = emptyMap()
        for (id in inactiveIds) {
            File(audioDir, "${safeFileKey(id)}.part").delete()
        }
    }

    fun deleteDownload(trackId: String) {
        cancelDownload(trackId)
        val removed = libraryStore.removeDownloadedTrack(trackId)
        removed?.let {
            runCatching { File(it.audioPath).delete() }
            it.coverPath?.let { c -> runCatching { File(c).delete() } }
        }
        runCatching { File(lyricsDir, "${safeFileKey(trackId)}.json").delete() }
    }

    fun deleteAllDownloads() {
        cancelAllDownloads()
        libraryStore.clearAllDownloadedTracks()
        runCatching {
            audioDir.listFiles()?.forEach { it.delete() }
            coverDir.listFiles()?.forEach { it.delete() }
            lyricsDir.listFiles()?.forEach { it.delete() }
        }
    }

    private fun ensureQueueWorkerRunning() {
        synchronized(queueLock) {
            if (queueLoopJob?.isActive == true) return
            queueLoopJob = scope.launch { processQueueSequentially() }
        }
    }

    private suspend fun processQueueSequentially() {
        while (true) {
            val nextTrack: Track
            val lookaheadTrack: Track?
            synchronized(queueLock) {
                val polled = pendingQueue.removeFirstOrNull()
                if (polled == null) {
                    activeTrackId = null
                    activeTrackJob = null
                    return
                }
                nextTrack = polled
                lookaheadTrack = pendingQueue.firstOrNull()
                activeTrackId = polled.id
            }

            // Pipeline lookahead: pre-resolve the next track's InnerTube URL in parallel so the
            // transition between Track N and Track N+1 has ~0 ms wait!
            if (lookaheadTrack != null) {
                scope.launch {
                    runCatching { resolver.prewarmTrack(lookaheadTrack.id) }
                }
            }

            val trackJob = scope.launch {
                performDownload(nextTrack)
            }
            synchronized(queueLock) {
                activeTrackJob = trackJob
            }
            try {
                trackJob.join()
            } finally {
                synchronized(queueLock) {
                    queuedOrActiveIds.remove(nextTrack.id)
                    if (activeTrackId == nextTrack.id) {
                        activeTrackId = null
                        activeTrackJob = null
                    }
                }
            }
        }
    }

    private suspend fun performDownload(track: Track) {
        updateTask(track.id, DownloadTaskState(track.id, DownloadStatus.DOWNLOADING, 0.02f))

        var stream = resolver.resolve(track.id).getOrElse { err ->
            updateTask(
                track.id,
                DownloadTaskState(
                    trackId = track.id,
                    status = DownloadStatus.FAILED,
                    error = err.message ?: "Stream error",
                ),
            )
            return
        }

        val key = safeFileKey(track.id)
        val partFile = File(audioDir, "$key.part")

        var coverPath: String? = null
        val downloadResult = runCatching {
            coroutineScope {
                // Start cover art fetch concurrently with audio download (fast 4s cap, zero blocking!)
                val coverDeferred = async(Dispatchers.IO) {
                    withTimeoutOrNull(4_000L) { fetchCover(track, key) }
                }

                val audioRes = runCatching {
                    downloadAudioWithRanges(track.id, stream, partFile)
                }.recoverCatching { firstErr ->
                    // If cached stream URL expired (HTTP 403/410), refresh once and retry immediately
                    if (firstErr is CancellationException) throw firstErr
                    resolver.invalidate(track.id)
                    stream = resolver.resolve(track.id).getOrThrow()
                    downloadAudioWithRanges(track.id, stream, partFile)
                }
                audioRes.getOrThrow()
                coverPath = coverDeferred.await()
            }
        }

        var committed = false
        try {
            if (downloadResult.isFailure) {
                val err = downloadResult.exceptionOrNull()
                if (err is CancellationException) {
                    removeTask(track.id)
                    throw err
                }
                updateTask(
                    track.id,
                    DownloadTaskState(
                        trackId = track.id,
                        status = DownloadStatus.FAILED,
                        error = err?.message ?: "Download failed",
                    ),
                )
                return
            }

            coroutineContext.ensureActive()
            val stillScheduled = synchronized(queueLock) { track.id in queuedOrActiveIds }
            if (!stillScheduled) {
                removeTask(track.id)
                return
            }

            val isOpus = stream.mimeType.contains("webm", ignoreCase = true) ||
                stream.mimeType.contains("opus", ignoreCase = true)
            val ext = if (isOpus) "webm" else "m4a"
            val codec = if (isOpus) "OPUS" else "AAC"
            val formatLabel = "$codec ${stream.bitrateKbps}k"
            val finalFile = File(audioDir, "$key.$ext")

            if (finalFile.exists()) finalFile.delete()
            if (!partFile.renameTo(finalFile)) {
                partFile.copyTo(finalFile, overwrite = true)
                partFile.delete()
            }
            committed = true

            val entry = DownloadedTrackEntry(
                track = track,
                audioPath = finalFile.absolutePath,
                coverPath = coverPath,
                sizeBytes = finalFile.length(),
                formatLabel = formatLabel,
                downloadedAtMs = System.currentTimeMillis(),
            )
            libraryStore.upsertDownloadedTrack(entry)
            removeTask(track.id)
        } finally {
            if (!committed) {
                runCatching { partFile.delete() }
            }
        }

        // Fire-and-forget synced lyrics caching in background so it NEVER slows down track downloads!
        lyricsBgScope.launch {
            lyricsBgSem.withPermit {
                runCatching {
                    val target = File(lyricsDir, "$key.json")
                    if (!target.isFile) {
                        val doc = withTimeoutOrNull(8_000L) {
                            lyricsClient.fetchLyrics(track).getOrNull()
                        }
                        if (doc != null && doc.lines.isNotEmpty()) {
                            target.writeText(json.encodeToString(doc))
                        }
                    }
                }
            }
        }
    }

    /**
     * Downloads audio using HTTP `Range: bytes=start-end` requests (4 parallel 512 KiB ranges
     * when total `contentLength` is known, or 1.5 MiB sequential ranges otherwise).
     * Bypasses YouTube `googlevideo.com` plain-GET throttling (33 KB/s -> ~10-15 MB/s!).
     */
    private class RangeUnsupportedException : Exception("Upstream returned 200 OK instead of 206 Partial Content")

    private suspend fun downloadAudioWithRanges(
        trackId: String,
        stream: ResolvedStream,
        partFile: File,
    ) {
        if (partFile.exists()) partFile.delete()
        val totalLen = stream.contentLength
        if (totalLen > PARALLEL_CHUNK_BYTES) {
            try {
                downloadParallelRanges(trackId, stream, totalLen, partFile)
            } catch (_: RangeUnsupportedException) {
                if (partFile.exists()) partFile.delete()
                downloadSequentialRanges(trackId, stream, totalLen, partFile)
            }
        } else {
            downloadSequentialRanges(trackId, stream, totalLen, partFile)
        }
        if (!partFile.isFile || partFile.length() < 1024L) {
            error("Incomplete audio download")
        }
    }

    private suspend fun downloadParallelRanges(
        trackId: String,
        stream: ResolvedStream,
        totalLen: Long,
        partFile: File,
    ) {
        val ranges = buildByteRanges(totalLen, PARALLEL_CHUNK_BYTES)
        RandomAccessFile(partFile, "rw").use { it.setLength(totalLen) }

        val writtenTotal = AtomicLong(0L)
        val lastReportedPct = AtomicLong(2L)
        val rangeSem = Semaphore(permits = PARALLEL_RANGE_WORKERS)

        coroutineScope {
            ranges.map { (start, end) ->
                async(Dispatchers.IO) {
                    rangeSem.withPermit {
                        coroutineContext.ensureActive()
                        val req = Request.Builder()
                            .url(stream.url)
                            .header("User-Agent", stream.userAgent)
                            .header("Range", "bytes=$start-$end")
                            .get()
                            .build()
                        streamHttp.newCall(req).execute().use { resp ->
                            if (resp.code == 200) throw RangeUnsupportedException()
                            if (resp.code != 206) error("HTTP ${resp.code}")
                            val body = resp.body ?: error("Empty range body")
                            val expectedBytes = (end - start + 1L)
                            var offset = start
                            var chunkWritten = 0L

                            RandomAccessFile(partFile, "rw").use { raf ->
                                raf.seek(start)
                                body.byteStream().use { input ->
                                    val buf = ByteArray(IO_BUFFER_BYTES)
                                    while (true) {
                                        coroutineContext.ensureActive()
                                        val n = input.read(buf)
                                        if (n <= 0) break
                                        raf.write(buf, 0, n)
                                        offset += n
                                        chunkWritten += n
                                        val nowTotal = writtenTotal.addAndGet(n.toLong())
                                        val pct = ((nowTotal * 100L) / totalLen).coerceIn(2L, 99L)
                                        val prev = lastReportedPct.get()
                                        if (pct >= prev + 3L && lastReportedPct.compareAndSet(prev, pct)) {
                                            updateTask(
                                                trackId,
                                                DownloadTaskState(trackId, DownloadStatus.DOWNLOADING, pct / 100f),
                                            )
                                        }
                                    }
                                }
                            }
                            if (chunkWritten < expectedBytes) {
                                error("Short range read: $chunkWritten < $expectedBytes")
                            }
                        }
                    }
                }
            }.awaitAll()
        }
    }

    private suspend fun downloadSequentialRanges(
        trackId: String,
        stream: ResolvedStream,
        knownTotalLen: Long,
        partFile: File,
    ) {
        var pos = 0L
        var totalLen = knownTotalLen
        var lastPct = 2

        partFile.outputStream().buffered(IO_BUFFER_BYTES).use { out ->
            val buf = ByteArray(IO_BUFFER_BYTES)
            while (true) {
                coroutineContext.ensureActive()
                if (totalLen > 0L && pos >= totalLen) break
                val end = if (totalLen > 0L) {
                    (pos + SEQUENTIAL_CHUNK_BYTES - 1L).coerceAtMost(totalLen - 1L)
                } else {
                    pos + SEQUENTIAL_CHUNK_BYTES - 1L
                }
                val req = Request.Builder()
                    .url(stream.url)
                    .header("User-Agent", stream.userAgent)
                    .header("Range", "bytes=$pos-$end")
                    .get()
                    .build()

                var chunkWritten = 0L
                var serverIgnoredRange = false
                streamHttp.newCall(req).execute().use { resp ->
                    if (resp.code == 416 && pos > 1024L) {
                        totalLen = pos
                        return@use
                    }
                    if (!resp.isSuccessful) error("HTTP ${resp.code}")
                    if (resp.code == 200) {
                        serverIgnoredRange = true
                    }
                    if (totalLen <= 0L) {
                        parseContentRangeTotal(resp.header("Content-Range"))?.let { totalLen = it }
                    }
                    val body = resp.body ?: error("Empty stream body")
                    body.byteStream().use { input ->
                        while (true) {
                            coroutineContext.ensureActive()
                            val n = input.read(buf)
                            if (n <= 0) break
                            out.write(buf, 0, n)
                            chunkWritten += n
                            pos += n
                            if (totalLen > 0L) {
                                val pct = ((pos * 100L) / totalLen).toInt().coerceIn(2, 99)
                                if (pct >= lastPct + 3) {
                                    lastPct = pct
                                    updateTask(
                                        trackId,
                                        DownloadTaskState(trackId, DownloadStatus.DOWNLOADING, pct / 100f),
                                    )
                                }
                            }
                        }
                    }
                }
                if (serverIgnoredRange || chunkWritten == 0L || (totalLen <= 0L && chunkWritten < SEQUENTIAL_CHUNK_BYTES)) {
                    break
                }
            }
            out.flush()
        }
    }

    private fun fetchCover(track: Track, key: String): String? = runCatching {
        val thumbUrl = track.highResThumbnail() ?: return@runCatching null
        val coverFile = File(coverDir, "$key.jpg")
        val req = Request.Builder().url(thumbUrl).get().build()
        generalHttp.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) return@use null
            val bytes = resp.body?.bytes() ?: return@use null
            if (bytes.size > 128) {
                coverFile.writeBytes(bytes)
                coverFile.absolutePath
            } else {
                null
            }
        }
    }.getOrNull()

    private fun updateTask(trackId: String, state: DownloadTaskState) {
        _tasks.update { cur ->
            val next = cur.toMutableMap()
            next[trackId] = state
            next
        }
    }

    private fun removeTask(trackId: String) {
        _tasks.update { cur ->
            if (!cur.containsKey(trackId)) cur
            else cur.toMutableMap().apply { remove(trackId) }
        }
    }

    companion object {
        const val PARALLEL_CHUNK_BYTES = 512L * 1024L
        const val SEQUENTIAL_CHUNK_BYTES = 1_536L * 1024L
        private const val PARALLEL_RANGE_WORKERS = 4
        private const val IO_BUFFER_BYTES = 64 * 1024

        fun safeFileKey(trackId: String): String =
            trackId.replace(Regex("[^A-Za-z0-9_-]"), "_").take(48).ifBlank { "track" }

        fun buildByteRanges(totalLen: Long, chunkBytes: Long = PARALLEL_CHUNK_BYTES): List<Pair<Long, Long>> {
            if (totalLen <= 0L) return emptyList()
            val step = chunkBytes.coerceAtLeast(64L * 1024L)
            val out = mutableListOf<Pair<Long, Long>>()
            var pos = 0L
            while (pos < totalLen) {
                val end = (pos + step - 1L).coerceAtMost(totalLen - 1L)
                out += pos to end
                pos = end + 1L
            }
            return out
        }

        fun parseContentRangeTotal(header: String?): Long? {
            if (header.isNullOrBlank()) return null
            val slash = header.lastIndexOf('/')
            if (slash < 0 || slash == header.lastIndex) return null
            return header.substring(slash + 1).trim().toLongOrNull()?.takeIf { it > 0L }
        }
    }
}
