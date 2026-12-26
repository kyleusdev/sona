# Sona Listen Together — Protocol Specification (v1)

**Transport:** JSON over WebSocket (`GET /ws/:roomCode?name={username}`)  
**Room Allocation:** `POST /api/rooms` -> `{ protocol_version: 1, room_code, ws_path }`  
**Backend:** Cloudflare Workers + SQLite-backed Durable Objects (Hibernation WebSocket API)

---

## 1. Versioned Envelope

Every client command and server event is wrapped in this envelope:

```json
{
  "version": 1,
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "type": "PLAY",
  "timestamp": 1798300000000,
  "payload": {}
}
```

| Field | Type | Description |
|---|---|---|
| `version` | `1` | Protocol version (server rejects mismatched versions with `UNSUPPORTED_VERSION`). |
| `id` | `string` | Unique message identifier (UUID v4). |
| `type` | `string` | Command or event name. |
| `timestamp` | `number` | Sender Unix timestamp in milliseconds. |
| `payload` | `object` | Command/event-specific payload. |

---

## 2. Shared Data Models

```json
// RoomTrack
{
  "video_id": "string",
  "title": "string",
  "artist": "string",
  "cover_url": "string | null",
  "duration": 240
}

// RoomMember
{ "id": "uuid", "name": "string", "is_host": true }

// RoomSettings
{ "collaborative": true, "allow_guest_queue": true }

// RoomPlaybackState
{
  "current_track": "RoomTrack | null",
  "is_playing": true,
  "position_ms": 12500,
  "server_timestamp_ms": 1798300000000,
  "revision": 7
}

// RoomState
{
  "room_code": "RYK-492",
  "host_id": "uuid | null",
  "settings": "RoomSettings",
  "playback": "RoomPlaybackState",
  "queue": ["RoomTrack"],
  "members": ["RoomMember"]
}
```

---

## 3. Client -> Server Commands

| Type | Payload | Permission |
|---|---|---|
| `CREATE_ROOM` | `{}` | Any |
| `JOIN_ROOM` | `{ name?: string }` | Any |
| `LEAVE_ROOM` | `{}` | Any |
| `CLOSE_ROOM` | `{}` | Host only |
| `PING` | `{ client_ts: number }` | Any |
| `SYNC_REQUEST` | `{}` | Any |
| `PLAY` | `{ position_ms?: number }` | Host or collaborative |
| `PAUSE` | `{ position_ms?: number }` | Host or collaborative |
| `SEEK` | `{ position_ms: number }` | Host or collaborative |
| `TRACK_CHANGED` | `{ track: RoomTrack, position_ms?: number, is_playing?: boolean }` | Host or collaborative |
| `QUEUE_ADD` | `{ track: RoomTrack }` | Host, collaborative, or `allow_guest_queue` |
| `QUEUE_CHANGED` | `{ queue: RoomTrack[] }` | Host, collaborative, or `allow_guest_queue` |
| `CHAT_SEND` | `{ text: string }` | Any |
| `REQUEST_HOST` | `{}` | Any (granted only if room has no active host) |
| `UPDATE_SETTINGS` | `{ collaborative?: boolean, allow_guest_queue?: boolean }` | Host only |

---

## 4. Server -> Client Events

| Type | Payload |
|---|---|
| `ROOM_CREATED` | `{ room_code: string }` |
| `ROOM_JOINED` | `{ room_code, member_id, is_host, state: RoomState }` |
| `ROOM_STATE` | `{ state: RoomState }` |
| `ROOM_CLOSED` | `{ reason: string }` |
| `PARTICIPANT_JOINED` | `{ member: RoomMember }` |
| `PARTICIPANT_LEFT` | `{ member_id: string, name: string }` |
| `PARTICIPANT_LIST` | `{ members: RoomMember[] }` |
| `PONG` | `{ client_ts: number, server_ts: number }` |
| `PLAYBACK_STATE` | `{ playback: RoomPlaybackState }` |
| `PLAYBACK_SYNC` | `{ playback: RoomPlaybackState }` |
| `QUEUE_UPDATE` | `{ queue: RoomTrack[] }` |
| `CHAT_MESSAGE` | `{ sender: string, sender_id: string, text: string, ts: number }` |
| `HOST_CHANGED` | `{ host_id: string \| null, host_name: string \| null }` |
| `ERROR` | `{ code: string, message: string }` |

---

## 5. Error Codes

`INVALID_JSON`, `INVALID_ENVELOPE`, `UNSUPPORTED_VERSION`, `UNKNOWN_COMMAND`, `UNIDENTIFIED_SESSION`, `FORBIDDEN`, `HOST_EXISTS`, `INVALID_PAYLOAD`, `QUEUE_FULL`.

---

## 6. Lifecycle & Synchronization Notes

- One Durable Object instance per normalized `roomCode` (`env.LISTENING_ROOM.idFromName(roomCode)`).
- Authoritative room state is persisted to Durable Object storage before broadcasting.
- Empty rooms pause playback automatically and schedule a Durable Object `alarm()` to delete storage after 30 minutes of inactivity.
- Audio bytes are never transmitted over WebSockets; each client resolves and streams audio independently.
- Clock synchronization uses multi-sample `PING`/`PONG` RTT-compensated offset estimation. Drift correction only seeks when `|local_pos_ms - expected_pos_ms| > drift_threshold_ms` (default `1500 ms`) with cooldowns to prevent correction loops.
