package dev.kyleus.sona.network

import dev.kyleus.sona.model.RoomChatUi
import dev.kyleus.sona.model.RoomMemberUi
import dev.kyleus.sona.model.RoomSessionState
import dev.kyleus.sona.model.Track
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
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
 * Live WebSocket client speaking Sona's exact Listen Together v1 envelope protocol
 * (`rooms-server/src/protocol.ts`) so Samsung S25 Ultra and Windows Sona v1.0.0
 * stay in exact real-time playback, member, and chat sync.
 */
class RoomsClient(
    private val http: OkHttpClient,
    private val onRemotePlayback: (track: Track?, isPlaying: Boolean, positionMs: Long) -> Unit,
) {
    private val clientId: String = "android_${UUID.randomUUID().toString().take(12)}"
    private var webSocket: WebSocket? = null

    private val _state = MutableStateFlow(RoomSessionState())
    val state: StateFlow<RoomSessionState> = _state.asStateFlow()

    suspend fun createRoom(
        serverUrl: String,
        displayName: String,
        roomName: String,
    ): Result<String> = withContext(Dispatchers.IO) {
        runCatching {
            val base = serverUrl.trim().trimEnd('/')
            val body = JSONObject()
                .put("room_name", roomName.ifBlank { "$displayName's Room" })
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
            connect(base, code, displayName, roomName)
            code
        }
    }

    fun joinRoom(serverUrl: String, roomCode: String, displayName: String) {
        val code = roomCode.trim().uppercase()
        if (code.length < 4) {
            _state.value = _state.value.copy(error = "Введите корректный код комнаты")
            return
        }
        connect(serverUrl.trim().trimEnd('/'), code, displayName, "")
    }

    private fun connect(baseUrl: String, roomCode: String, displayName: String, roomName: String) {
        disconnect()
        _state.value = RoomSessionState(
            connecting = true,
            roomCode = roomCode,
            roomName = roomName,
        )

        val wsBase = when {
            baseUrl.startsWith("https://") -> "wss://" + baseUrl.removePrefix("https://")
            baseUrl.startsWith("http://") -> "ws://" + baseUrl.removePrefix("http://")
            else -> "wss://$baseUrl"
        }
        val httpForUrl = baseUrl.replaceFirst("wss://", "https://").replaceFirst("ws://", "http://")
        val built = "$httpForUrl/ws/$roomCode".toHttpUrl().newBuilder()
            .addQueryParameter("name", displayName.ifBlank { "Sona S25 Ultra" })
            .addQueryParameter("client_id", clientId)
            .apply { if (roomName.isNotBlank()) addQueryParameter("room_name", roomName) }
            .build()
        val wsUrl = wsBase + built.encodedPath + (built.encodedQuery?.let { "?$it" } ?: "")

        val req = Request.Builder().url(wsUrl).build()
        webSocket = http.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                _state.value = _state.value.copy(connected = true, connecting = false, error = null)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                handleServerMessage(text)
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                _state.value = _state.value.copy(
                    connected = false,
                    connecting = false,
                    error = t.message ?: "Connection lost",
                )
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                _state.value = RoomSessionState()
            }
        })
    }

    fun disconnect() {
        webSocket?.close(1000, "Leave")
        webSocket = null
        _state.value = RoomSessionState()
    }

    fun broadcastTrackChange(track: Track, isPlaying: Boolean = true, positionMs: Long = 0L) {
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
        val type = envelope.optString("type")
        val payload = envelope.optJSONObject("payload") ?: envelope

        when (type) {
            "ROOM_JOINED", "ROOM_STATE" -> {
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
            "ROOM_CLOSED" -> {
                val reason = payload.optString("reason", "Комната закрыта")
                webSocket?.close(1000, "Closed")
                webSocket = null
                _state.value = RoomSessionState(error = reason)
            }
            "ERROR" -> {
                _state.value = _state.value.copy(error = payload.optString("message", "Room error"))
            }
        }
    }

    private fun applyPlaybackJson(pb: JSONObject) {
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
        val elapsed = if (playing && serverTs > 0L) {
            (System.currentTimeMillis() - serverTs).coerceIn(0L, 10_000L)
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
