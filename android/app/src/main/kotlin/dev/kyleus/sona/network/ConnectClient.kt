package dev.kyleus.sona.network

import android.os.Build
import dev.kyleus.sona.model.ConnectDeviceUi
import dev.kyleus.sona.model.ConnectPlaybackUi
import dev.kyleus.sona.model.ConnectSessionState
import dev.kyleus.sona.model.RepeatMode
import dev.kyleus.sona.model.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/**
 * Sona Connect WebSocket client (Spotify Connect-style multi-device remote control & handoff)
 * communicating with `ConnectHub` Durable Object on `sona-rooms-server`.
 */
class ConnectClient(
    private val http: OkHttpClient,
    private val onPauseHandoff: (newActiveName: String) -> Unit,
    private val onActivateHandoff: (playback: ConnectPlaybackUi) -> Unit,
    private val onRemoteCommand: (command: String, payload: JSONObject) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    val deviceId: String = "android_${(Build.MODEL ?: "phone").replace(Regex("[^A-Za-z0-9]"), "").take(10).lowercase()}_${UUID.randomUUID().toString().take(6)}"

    private var webSocket: WebSocket? = null
    private var pingJob: Job? = null
    private var reconnectJob: Job? = null
    @Volatile
    private var manuallyDisconnected = false
    private var lastServerUrl: String = ""
    private var lastPairKey: String = ""
    private var lastDeviceName: String = ""

    private val _state = MutableStateFlow(ConnectSessionState(myDeviceId = deviceId))
    val state: StateFlow<ConnectSessionState> = _state.asStateFlow()

    suspend fun createPairKey(serverUrl: String): Result<String> = withContext(Dispatchers.IO) {
        runCatching {
            val base = serverUrl.trim().trimEnd('/')
            val req = Request.Builder()
                .url("$base/api/connect/pair")
                .post("{}".toRequestBody("application/json".toMediaType()))
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) error("Connect server HTTP ${resp.code}")
                val json = JSONObject(resp.body?.string().orEmpty())
                normalizePairKey(json.optString("pair_key")).ifBlank { error("Empty pair key") }
            }
        }
    }

    fun connect(serverUrl: String, pairKey: String, deviceName: String) {
        val key = normalizePairKey(pairKey)
        if (key.replace("-", "").length < 4) {
            _state.value = _state.value.copy(error = "Введите корректный ключ (от 4 символов)")
            return
        }
        manuallyDisconnected = false
        lastServerUrl = serverUrl.trim().trimEnd('/')
        lastPairKey = key
        lastDeviceName = deviceName.trim().ifBlank { "Galaxy S25 Ultra" }
        openSocket()
    }

    private fun openSocket() {
        reconnectJob?.cancel()
        pingJob?.cancel()
        webSocket?.close(1000, "Reconnect")
        webSocket = null

        _state.value = _state.value.copy(
            connecting = true,
            pairKey = lastPairKey,
            myDeviceId = deviceId,
            error = null,
        )

        val wsBase = when {
            lastServerUrl.startsWith("https://") -> "wss://" + lastServerUrl.removePrefix("https://")
            lastServerUrl.startsWith("http://") -> "ws://" + lastServerUrl.removePrefix("http://")
            else -> "wss://$lastServerUrl"
        }
        val httpBase = lastServerUrl.replaceFirst("wss://", "https://").replaceFirst("ws://", "http://")
        val built = "$httpBase/ws/connect/$lastPairKey".toHttpUrl().newBuilder()
            .addQueryParameter("device_id", deviceId)
            .addQueryParameter("name", lastDeviceName)
            .addQueryParameter("platform", "android")
            .build()
        val wsUrl = wsBase + built.encodedPath + (built.encodedQuery?.let { "?$it" } ?: "")

        val req = Request.Builder().url(wsUrl).build()
        webSocket = http.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                _state.value = _state.value.copy(connected = true, connecting = false, error = null)
                startPings()
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                handleServerMessage(text)
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                pingJob?.cancel()
                _state.value = _state.value.copy(
                    connected = false,
                    connecting = false,
                    error = if (manuallyDisconnected) null else (t.message ?: "Connection lost"),
                )
                scheduleReconnect()
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                pingJob?.cancel()
                if (!manuallyDisconnected) {
                    _state.value = _state.value.copy(connected = false, connecting = false)
                    scheduleReconnect()
                }
            }
        })
    }

    private fun startPings() {
        pingJob?.cancel()
        pingJob = scope.launch {
            while (true) {
                delay(15_000)
                webSocket?.send("""{"type":"PING"}""")
            }
        }
    }

    private fun scheduleReconnect() {
        if (manuallyDisconnected || lastPairKey.isBlank()) return
        reconnectJob?.cancel()
        reconnectJob = scope.launch {
            delay(4_000)
            if (!manuallyDisconnected) openSocket()
        }
    }

    fun disconnect() {
        manuallyDisconnected = true
        reconnectJob?.cancel()
        pingJob?.cancel()
        webSocket?.close(1000, "Disconnect")
        webSocket = null
        _state.value = ConnectSessionState(myDeviceId = deviceId)
    }

    fun pushStateUpdate(
        track: Track?,
        queue: List<Track>,
        queueIndex: Int,
        isPlaying: Boolean,
        positionMs: Long,
        durationMs: Long,
        shuffle: Boolean,
        repeatMode: RepeatMode,
        volume: Float,
        forceClaim: Boolean = false,
    ) {
        val ws = webSocket ?: return
        if (!_state.value.connected) return

        val qArr = JSONArray()
        for (tr in queue.take(40)) {
            qArr.put(trackToJson(tr))
        }
        val pb = JSONObject()
            .put("track", track?.let(::trackToJson) ?: JSONObject.NULL)
            .put("queue", qArr)
            .put("queue_index", queueIndex.coerceAtLeast(0))
            .put("is_playing", isPlaying)
            .put("position_ms", positionMs.coerceAtLeast(0L))
            .put("duration_ms", durationMs.coerceAtLeast(0L))
            .put("shuffle", shuffle)
            .put("repeat", when (repeatMode) {
                RepeatMode.OFF -> "off"
                RepeatMode.ALL -> "all"
                RepeatMode.ONE -> "one"
            })
            .put("volume", volume.coerceIn(0f, 1f).toDouble())
            .put("updated_at_ms", System.currentTimeMillis())

        val envelope = JSONObject()
            .put("type", "STATE_UPDATE")
            .put("playback", pb)
        if (forceClaim) envelope.put("force_claim", true)
        ws.send(envelope.toString())
    }

    fun transferToDevice(
        targetDeviceId: String = deviceId,
        fallbackTrack: Track? = null,
        fallbackQueue: List<Track> = emptyList(),
        fallbackPositionMs: Long = 0L,
        fallbackDurationMs: Long = 0L,
    ) {
        val ws = webSocket ?: return
        val obj = JSONObject()
            .put("type", "TRANSFER_HERE")
            .put("target_device_id", targetDeviceId)
            .put("auto_play", true)
        if (fallbackTrack != null) {
            val qArr = JSONArray()
            for (tr in fallbackQueue.ifEmpty { listOf(fallbackTrack) }.take(40)) {
                qArr.put(trackToJson(tr))
            }
            obj.put(
                "playback",
                JSONObject()
                    .put("track", trackToJson(fallbackTrack))
                    .put("queue", qArr)
                    .put("position_ms", fallbackPositionMs.coerceAtLeast(0L))
                    .put("duration_ms", fallbackDurationMs.coerceAtLeast(0L)),
            )
        }
        ws.send(obj.toString())
    }

    fun sendCommand(command: String, payload: JSONObject = JSONObject(), targetDeviceId: String? = null) {
        val ws = webSocket ?: return
        val obj = JSONObject()
            .put("type", "COMMAND")
            .put("command", command)
            .put("payload", payload)
        if (!targetDeviceId.isNullOrBlank()) {
            obj.put("target_device_id", targetDeviceId)
        }
        ws.send(obj.toString())
    }

    fun sendPlayTrackRemote(track: Track, queue: List<Track> = listOf(track)) {
        val qArr = JSONArray()
        for (tr in queue.take(40)) {
            qArr.put(trackToJson(tr))
        }
        sendCommand(
            command = "PLAY_TRACK",
            payload = JSONObject()
                .put("track", trackToJson(track))
                .put("queue", qArr),
        )
    }

    internal fun handleServerMessage(raw: String) {
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return
        when (obj.optString("type")) {
            "CONNECT_STATE" -> {
                val devices = parseDevices(obj.optJSONArray("devices"))
                val activeId = obj.optString("active_device_id").takeIf { it.isNotBlank() && it != "null" }
                val pb = obj.optJSONObject("playback")?.let(::parsePlayback) ?: ConnectPlaybackUi()
                _state.value = _state.value.copy(
                    connected = true,
                    connecting = false,
                    pairKey = obj.optString("pair_key", _state.value.pairKey),
                    activeDeviceId = activeId,
                    devices = devices,
                    playback = pb,
                    error = null,
                )
            }
            "PAUSE_HANDOFF" -> {
                val name = obj.optString("new_active_name", "PC")
                onPauseHandoff(name)
            }
            "ACTIVATE_HANDOFF" -> {
                val pb = obj.optJSONObject("playback")?.let(::parsePlayback) ?: return
                onActivateHandoff(pb)
            }
            "REMOTE_COMMAND" -> {
                val cmd = obj.optString("command")
                val payload = obj.optJSONObject("payload") ?: JSONObject()
                if (cmd.isNotBlank()) onRemoteCommand(cmd, payload)
            }
            "ERROR" -> {
                _state.value = _state.value.copy(error = obj.optString("message", "Connect error"))
            }
        }
    }

    private fun parseDevices(arr: JSONArray?): List<ConnectDeviceUi> {
        if (arr == null) return emptyList()
        return buildList {
            for (i in 0 until arr.length()) {
                val d = arr.optJSONObject(i) ?: continue
                add(
                    ConnectDeviceUi(
                        deviceId = d.optString("device_id"),
                        name = d.optString("name", "Device"),
                        platform = d.optString("platform", "other"),
                        volume = d.optDouble("volume", 0.8).toFloat().coerceIn(0f, 1f),
                    ),
                )
            }
        }
    }

    private fun parsePlayback(pb: JSONObject): ConnectPlaybackUi {
        val track = pb.optJSONObject("track")?.let(::jsonToTrack)
        val qArr = pb.optJSONArray("queue")
        val queue = buildList {
            if (qArr != null) {
                for (i in 0 until qArr.length()) {
                    qArr.optJSONObject(i)?.let(::jsonToTrack)?.let(::add)
                }
            }
        }
        val rep = when (pb.optString("repeat")) {
            "all" -> RepeatMode.ALL
            "one" -> RepeatMode.ONE
            else -> RepeatMode.OFF
        }
        return ConnectPlaybackUi(
            track = track,
            queue = queue,
            queueIndex = pb.optInt("queue_index", 0),
            isPlaying = pb.optBoolean("is_playing", false),
            positionMs = pb.optLong("position_ms", 0L),
            durationMs = pb.optLong("duration_ms", 0L),
            shuffle = pb.optBoolean("shuffle", false),
            repeat = rep,
            volume = pb.optDouble("volume", 0.8).toFloat().coerceIn(0f, 1f),
            updatedAtMs = pb.optLong("updated_at_ms", System.currentTimeMillis()),
        )
    }

    companion object {
        fun normalizePairKey(raw: String): String =
            raw.trim().uppercase().filter { it.isLetterOrDigit() || it == '-' }.take(32)

        fun trackToJson(tr: Track): JSONObject = JSONObject()
            .put("video_id", tr.id)
            .put("title", tr.title)
            .put("artist", tr.artist)
            .put("cover_url", tr.thumbnailUrl ?: JSONObject.NULL)
            .put("duration", tr.durationSecs ?: JSONObject.NULL)

        fun jsonToTrack(obj: JSONObject): Track? {
            val vid = obj.optString("video_id")
            if (vid.isBlank()) return null
            return Track(
                id = vid,
                title = obj.optString("title", "Unknown"),
                artist = obj.optString("artist", "Unknown"),
                thumbnailUrl = obj.optString("cover_url").takeIf { it.isNotBlank() && it != "null" },
                durationSecs = obj.optLong("duration", -1L).takeIf { it > 0L },
            )
        }
    }
}
