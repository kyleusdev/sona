package dev.kyleus.sona.network

import dev.kyleus.sona.model.RoomChatUi
import dev.kyleus.sona.model.RoomMemberUi
import dev.kyleus.sona.model.RoomSessionState
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.model.defaultDeviceName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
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
 * Live WebSocket client speaking Sona's Listen Together v1 envelope protocol
 * (`rooms-server/src/protocol.ts`) with 7s PING/PONG heartbeat, NTP clock offset estimation,
 * monotonic revision filtering, and `resume_token` reconnection.
 */
class RoomsClient(
    private val http: OkHttpClient,
    private val onRemotePlayback: (track: Track?, isPlaying: Boolean, positionMs: Long) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val clientId: String = "android_${UUID.randomUUID().toString().take(12)}"
    @Volatile
    private var webSocket: WebSocket? = null
    private var pingJob: Job? = null
    private var reconnectJob: Job? = null
    @Volatile
    private var manuallyDisconnected = false
    @Volatile
    private var resumeToken: String? = null
    @Volatile
    private var reconnectAttempt = 0
    @Volatile
    private var clockOffsetMs: Long = 0L
    @Volatile
    private var hasClockOffset = false
    @Volatile
    private var lastPlaybackRevision: Long = -1L

    private var lastBaseUrl: String = ""
    private var lastRoomCode: String = ""
    private var lastDisplayName: String = ""
    private var lastRoomName: String = ""

    private val _state = MutableStateFlow(RoomSessionState())
    val state: StateFlow<RoomSessionState> = _state.asStateFlow()

    suspend fun createRoom(
        serverUrl: String,
        displayName: String,
        roomName: String,
    ): Result<String> = withContext(Dispatchers.IO) {
        runCatching {
            val base = ConnectClient.normalizeHttpBase(serverUrl)
            val effectiveName = displayName.trim().ifBlank { defaultDeviceName() }
            val body = JSONObject()
                .put("room_name", roomName.ifBlank { "$effectiveName's Room" })
                .put("collaborative", true)
                .put("allow_guest_queue", true)
            val req = Request.Builder()
                .url("$base/api/rooms")
                .post(body.toString().toRequestBody("application/json".toMediaType()))
                .build()
            val code = http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) error("Room server HTTP ${resp.code}")
                val json = JSONObject(resp.body?.string().orEmpty())
                json.optString("room_code").ifBlank { error("Empty room code") }
            }
            connect(base, code, effectiveName, roomName)
            code
        }
    }

    fun joinRoom(serverUrl: String, roomCode: String, displayName: String) {
        val code = roomCode.trim().uppercase()
        if (code.length < 3) {
            _state.value = _state.value.copy(error = "Введите корректный код комнаты")
            return
        }
        connect(
            ConnectClient.normalizeHttpBase(serverUrl),
            code,
            displayName.trim().ifBlank { defaultDeviceName() },
            "",
        )
    }

    private fun connect(baseUrl: String, roomCode: String, displayName: String, roomName: String) {
        disconnect()
        manuallyDisconnected = false
        reconnectAttempt = 0
        resumeToken = null
        clockOffsetMs = 0L
        hasClockOffset = false
        lastPlaybackRevision = -1L
        lastBaseUrl = baseUrl
        lastRoomCode = roomCode
        lastDisplayName = displayName
        lastRoomName = roomName
        openSocket()
    }

    private fun openSocket() {
        reconnectJob?.cancel()
        pingJob?.cancel()
        val prev = webSocket
        webSocket = null
        prev?.close(1000, "Reconnect")

        val httpForUrl = ConnectClient.normalizeHttpBase(lastBaseUrl)
        val parsed = "$httpForUrl/ws/$lastRoomCode".toHttpUrlOrNull()
        if (parsed == null) {
            _state.value = _state.value.copy(
                connected = false,
                connecting = false,
                error = "Invalid Room server URL",
            )
            return
        }

        _state.value = _state.value.copy(
            connecting = true,
            roomCode = lastRoomCode,
            roomName = lastRoomName.ifBlank { _state.value.roomName },
            error = null,
        )

        val wsBase = when {
            httpForUrl.startsWith("https://") -> "wss://" + httpForUrl.removePrefix("https://")
            httpForUrl.startsWith("http://") -> "ws://" + httpForUrl.removePrefix("http://")
            else -> "wss://$httpForUrl"
        }
        val built = parsed.newBuilder()
            .addQueryParameter("name", lastDisplayName.ifBlank { defaultDeviceName() })
            .addQueryParameter("client_id", clientId)
            .apply {
                if (lastRoomName.isNotBlank()) addQueryParameter("room_name", lastRoomName)
                resumeToken?.takeIf { it.isNotBlank() }?.let { addQueryParameter("resume_token", it) }
            }
            .build()
        val wsUrl = wsBase + built.encodedPath + (built.encodedQuery?.let { "?$it" } ?: "")

        val req = Request.Builder().url(wsUrl).build()
        val newSocket = http.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                if (this@RoomsClient.webSocket !== webSocket) return
                reconnectAttempt = 0
                _state.value = _state.value.copy(connected = true, connecting = false, error = null)
                startHeartbeat(webSocket)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                if (this@RoomsClient.webSocket !== webSocket) return
                handleServerMessage(text)
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                if (this@RoomsClient.webSocket !== webSocket) return
                this@RoomsClient.webSocket = null
                pingJob?.cancel()
                _state.value = _state.value.copy(
                    connected = false,
                    connecting = false,
                    error = if (manuallyDisconnected) null else (t.message ?: "Connection lost"),
                )
                scheduleReconnect()
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                if (this@RoomsClient.webSocket !== webSocket) return
                this@RoomsClient.webSocket = null
                pingJob?.cancel()
                if (manuallyDisconnected) {
                    _state.value = RoomSessionState()
                } else {
                    _state.value = _state.value.copy(connected = false, connecting = false)
                    scheduleReconnect()
                }
            }
        })
        webSocket = newSocket
    }

    private fun startHeartbeat(expectedSocket: WebSocket) {
        pingJob?.cancel()
        pingJob = scope.launch {
            // Immediate clock-sync PING so initial playback drift is calibrated right away.
            if (webSocket === expectedSocket) {
                expectedSocket.send(
                    buildClientEnvelope(
                        "PING",
                        JSONObject().put("client_ts", System.currentTimeMillis()),
                    ).toString(),
                )
            }
            while (isActive && webSocket === expectedSocket) {
                delay(HEARTBEAT_INTERVAL_MS)
                if (webSocket === expectedSocket) {
                    expectedSocket.send(
                        buildClientEnvelope(
                            "PING",
                            JSONObject().put("client_ts", System.currentTimeMillis()),
                        ).toString(),
                    )
                }
            }
        }
    }

    private fun scheduleReconnect() {
        if (manuallyDisconnected || lastRoomCode.isBlank()) return
        val attempt = reconnectAttempt++
        val delayMs = (2_000L shl attempt.coerceAtMost(4)).coerceAtMost(30_000L)
        reconnectJob?.cancel()
        reconnectJob = scope.launch {
            delay(delayMs)
            if (!manuallyDisconnected && webSocket == null) {
                openSocket()
            }
        }
    }

    fun disconnect() {
        manuallyDisconnected = true
        resumeToken = null
        reconnectAttempt = 0
        lastPlaybackRevision = -1L
        reconnectJob?.cancel()
        pingJob?.cancel()
        val prev = webSocket
        webSocket = null
        prev?.close(1000, "Leave")
        _state.value = RoomSessionState()
    }

    fun broadcastTrackChange(track: Track, isPlaying: Boolean = true, positionMs: Long = 0L) {
        if (track.sourceType == TrackSourceType.LOCAL_FILE) return
        val trackJson = JSONObject()
            .put("video_id", track.id)
            .put("title", track.title)
            .put("artist", track.artist)
            .put("cover_url", track.thumbnailUrl ?: JSONObject.NULL)
            .put("duration", track.durationSecs ?: JSONObject.NULL)
        sendCommand(
            type = "TRACK_CHANGED",
            payload = JSONObject()
                .put("track", trackJson)
                .put("is_playing", isPlaying)
                .put("position_ms", positionMs),
        )
    }

    fun broadcastPlayPause(isPlaying: Boolean, positionMs: Long) {
        sendCommand(
            type = if (isPlaying) "PLAY" else "PAUSE",
            payload = JSONObject().put("position_ms", positionMs),
        )
    }

    fun broadcastSeek(positionMs: Long) {
        sendCommand(
            type = "SEEK",
            payload = JSONObject().put("position_ms", positionMs),
        )
    }

    fun sendChat(text: String) {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return
        sendCommand(
            type = "CHAT_SEND",
            payload = JSONObject().put("text", trimmed),
        )
    }

    private fun sendCommand(type: String, payload: JSONObject) {
        val ws = webSocket ?: return
        ws.send(buildClientEnvelope(type, payload).toString())
    }

    internal fun handleServerMessage(raw: String) {
        val envelope = runCatching { JSONObject(raw) }.getOrNull() ?: return
        val version = envelope.optInt("version", PROTOCOL_VERSION)
        if (version != PROTOCOL_VERSION) return
        val type = envelope.optString("type")
        val payload = envelope.optJSONObject("payload") ?: envelope

        when (type) {
            "PONG" -> {
                val clientTs = payload.optLong("client_ts", 0L)
                val serverTs = payload.optLong("server_ts", 0L)
                if (clientTs > 0L && serverTs > 0L) {
                    val now = System.currentTimeMillis()
                    val rtt = (now - clientTs).coerceIn(0L, 10_000L)
                    val sampleOffset = serverTs - (clientTs + rtt / 2L)
                    clockOffsetMs = if (hasClockOffset) {
                        ((clockOffsetMs * 3L) + sampleOffset) / 4L
                    } else {
                        hasClockOffset = true
                        sampleOffset
                    }
                }
            }
            "ROOM_JOINED", "ROOM_STATE" -> {
                if (type == "ROOM_JOINED") {
                    lastPlaybackRevision = -1L
                    payload.optString("resume_token")
                        .takeIf { it.isNotBlank() && it != "null" }
                        ?.let { resumeToken = it }
                }
                val room = payload.optJSONObject("state") ?: payload
                val myId = payload.optString("member_id", _state.value.myMemberId)
                val hostId = room.optString("host_id")
                val isHost = if (payload.has("is_host")) {
                    payload.optBoolean("is_host", false)
                } else {
                    myId.isNotEmpty() && myId == hostId
                }
                val members = parseMembers(room.optJSONArray("members"))
                val chat = parseChat(room.optJSONArray("chat_history") ?: room.optJSONArray("chat"))
                _state.value = _state.value.copy(
                    connected = true,
                    connecting = false,
                    roomCode = room.optString("room_code", payload.optString("room_code", _state.value.roomCode)),
                    roomName = room.optString("room_name", _state.value.roomName).takeIf { it != "null" }.orEmpty(),
                    myMemberId = myId,
                    isHost = isHost,
                    members = members,
                    chat = if (chat.isNotEmpty() || _state.value.chat.isEmpty()) chat else _state.value.chat,
                    error = null,
                )
                room.optJSONObject("playback")?.let(::applyPlaybackJson)
            }
            "PLAYBACK_STATE", "PLAYBACK_SYNC" -> {
                val pb = payload.optJSONObject("playback") ?: payload
                applyPlaybackJson(pb)
            }
            "PARTICIPANT_LIST", "MEMBERS_UPDATE" -> {
                val members = parseMembers(payload.optJSONArray("members"))
                val hostId = payload.optString("host_id")
                val myId = _state.value.myMemberId
                val inferredHost = when {
                    hostId.isNotBlank() -> myId == hostId
                    myId.isNotBlank() -> members.find { it.id == myId }?.isHost ?: _state.value.isHost
                    else -> _state.value.isHost
                }
                _state.value = _state.value.copy(
                    members = members,
                    isHost = inferredHost,
                )
            }
            "PARTICIPANT_JOINED" -> {
                val m = payload.optJSONObject("member") ?: payload
                val id = m.optString("id")
                if (id.isNotBlank()) {
                    val member = RoomMemberUi(
                        id = id,
                        name = m.optString("name", "Guest"),
                        isHost = m.optBoolean("is_host", false),
                        status = m.optString("status", "idle"),
                    )
                    val updated = _state.value.members.filterNot { it.id == id } + member
                    _state.value = _state.value.copy(members = updated)
                }
            }
            "PARTICIPANT_LEFT" -> {
                val leftId = payload.optString("member_id", payload.optString("id"))
                if (leftId.isNotBlank()) {
                    _state.value = _state.value.copy(
                        members = _state.value.members.filterNot { it.id == leftId },
                    )
                }
            }
            "HOST_CHANGED" -> {
                val hostId = payload.optString("host_id")
                _state.value = _state.value.copy(
                    isHost = _state.value.myMemberId.isNotBlank() && _state.value.myMemberId == hostId,
                )
            }
            "CHAT_MESSAGE" -> {
                val msg = payload.optJSONObject("message") ?: payload
                val entry = RoomChatUi(
                    sender = msg.optString("sender", "Guest"),
                    text = msg.optString("text"),
                    timestampMs = msg.optLong("ts", System.currentTimeMillis()),
                )
                if (entry.text.isNotBlank()) {
                    _state.value = _state.value.copy(chat = (_state.value.chat + entry).takeLast(60))
                }
            }
            "QUEUE_UPDATE", "REACTION" -> Unit
            "ROOM_CLOSED" -> {
                val reason = payload.optString("reason", "Комната закрыта")
                manuallyDisconnected = true
                resumeToken = null
                pingJob?.cancel()
                reconnectJob?.cancel()
                val prev = webSocket
                webSocket = null
                prev?.close(1000, "Closed")
                _state.value = RoomSessionState(error = reason)
            }
            "ERROR" -> {
                _state.value = _state.value.copy(error = payload.optString("message", "Room error"))
            }
        }
    }

    private fun applyPlaybackJson(pb: JSONObject) {
        val revision = pb.optLong("revision", -1L)
        if (revision >= 0L && lastPlaybackRevision >= 0L && revision < lastPlaybackRevision) {
            return
        }
        if (revision >= 0L) {
            lastPlaybackRevision = revision
        }

        val tObj = pb.optJSONObject("current_track")
        val track = if (tObj != null && tObj.optString("video_id").isNotBlank()) {
            Track(
                id = tObj.optString("video_id"),
                title = tObj.optString("title", "Unknown"),
                artist = tObj.optString("artist", "Unknown"),
                thumbnailUrl = tObj.optString("cover_url").takeIf { it.isNotBlank() && it != "null" },
                durationSecs = tObj.optLong("duration", -1L).takeIf { it > 0 },
            )
        } else {
            null
        }
        val playing = pb.optBoolean("is_playing", false)
        val basePos = pb.optLong("position_ms", 0L)
        val serverTs = pb.optLong("server_timestamp_ms", 0L)
        val estServerNow = System.currentTimeMillis() + clockOffsetMs
        val elapsed = if (playing && serverTs > 0L) {
            (estServerNow - serverTs).coerceIn(0L, 10_000L)
        } else {
            0L
        }
        onRemotePlayback(track, playing, (basePos + elapsed).coerceAtLeast(0L))
    }

    private fun parseMembers(arr: JSONArray?): List<RoomMemberUi> {
        if (arr == null) return emptyList()
        return buildList {
            for (i in 0 until arr.length()) {
                val m = arr.optJSONObject(i) ?: continue
                add(
                    RoomMemberUi(
                        id = m.optString("id"),
                        name = m.optString("name", "Guest"),
                        isHost = m.optBoolean("is_host", false),
                        status = m.optString("status", "idle"),
                    ),
                )
            }
        }
    }

    private fun parseChat(arr: JSONArray?): List<RoomChatUi> {
        if (arr == null) return emptyList()
        return buildList {
            for (i in 0 until arr.length()) {
                val c = arr.optJSONObject(i) ?: continue
                add(
                    RoomChatUi(
                        sender = c.optString("sender", "Guest"),
                        text = c.optString("text"),
                        timestampMs = c.optLong("ts", 0L),
                    ),
                )
            }
        }
    }

    companion object {
        const val PROTOCOL_VERSION = 1
        private const val HEARTBEAT_INTERVAL_MS = 7_000L

        fun buildClientEnvelope(
            type: String,
            payload: JSONObject,
            id: String = UUID.randomUUID().toString(),
            timestampMs: Long = System.currentTimeMillis(),
        ): JSONObject = JSONObject()
            .put("version", PROTOCOL_VERSION)
            .put("id", id)
            .put("type", type)
            .put("timestamp", timestampMs)
            .put("payload", payload)
    }
}
