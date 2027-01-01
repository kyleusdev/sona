use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::playlists::store::new_playlist_id;
use crate::ytm::models::{ArtistRef, LikeStatus, Thumbnail, Track, TrackSource};

/// Current wire protocol version matching `rooms-server/src/protocol.ts`.
pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomTrack {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub duration: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by_name: Option<String>,
}

impl RoomTrack {
    pub fn from_track(track: &Track) -> Self {
        Self {
            item_id: None,
            video_id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist_display(),
            cover_url: track.best_thumbnail_url().map(str::to_owned),
            duration: track.duration_secs,
            added_by_id: None,
            added_by_name: None,
        }
    }

    pub fn to_track(&self) -> Track {
        let thumbnails = self
            .cover_url
            .clone()
            .map(|url| {
                vec![Thumbnail {
                    url,
                    width: 544,
                    height: 544,
                }]
            })
            .unwrap_or_default();

        let source = if crate::ytm::resolver::is_allowed_soundcloud_url(&self.video_id) {
            TrackSource::SoundCloud {
                url: self.video_id.clone(),
            }
        } else {
            TrackSource::YouTubeMusic {
                video_id: self.video_id.clone(),
            }
        };

        Track {
            id: self.video_id.clone(),
            title: self.title.clone(),
            artists: vec![ArtistRef {
                id: None,
                name: self.artist.clone(),
            }],
            album: None,
            duration_secs: self.duration,
            thumbnails,
            like_status: LikeStatus::Unknown,
            is_explicit: false,
            genres: Vec::new(),
            source,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberStatus {
    Playing,
    Buffering,
    Paused,
    #[default]
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomMember {
    #[serde(default)]
    pub listening_to: Option<String>,
    #[serde(default)]
    pub status: MemberStatus,
    #[serde(default)]
    pub rtt_ms: Option<i64>,
    #[serde(default)]
    pub avatar_color: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub joined_at_ms: Option<i64>,
    pub id: String,
    pub name: String,
    pub is_host: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomSettings {
    pub collaborative: bool,
    pub allow_guest_queue: bool,
}

impl Default for RoomSettings {
    fn default() -> Self {
        Self {
            collaborative: true,
            allow_guest_queue: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomPlaybackState {
    pub current_track: Option<RoomTrack>,
    pub is_playing: bool,
    pub position_ms: i64,
    pub server_timestamp_ms: i64,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomChatMessage {
    pub sender: String,
    #[serde(default)]
    pub sender_id: String,
    pub text: String,
    pub ts: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomReaction {
    pub id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub emoji: String,
    pub ts: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomState {
    pub room_code: String,
    #[serde(default)]
    pub room_name: Option<String>,
    pub host_id: Option<String>,
    #[serde(default)]
    pub settings: RoomSettings,
    #[serde(default)]
    pub playback: RoomPlaybackState,
    #[serde(default)]
    pub queue: Vec<RoomTrack>,
    /// Absent on legacy servers that do not support atomic queue advance.
    #[serde(default)]
    pub queue_revision: Option<u64>,
    #[serde(default)]
    pub members: Vec<RoomMember>,
    #[serde(default)]
    pub chat_history: Vec<RoomChatMessage>,
}

/// Versioned v1 envelope sent from client to server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomClientEnvelope {
    pub version: u32,
    pub id: String,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub timestamp: i64,
    pub payload: Value,
}

/// Versioned v1 envelope received from server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomServerEnvelope {
    pub version: u32,
    pub id: String,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub timestamp: i64,
    #[serde(default)]
    pub payload: Value,
}

/// Typed client commands encoded into [`RoomClientEnvelope`].
#[derive(Debug, Clone)]
pub enum RoomCommand {
    JoinRoom {
        name: Option<String>,
    },
    LeaveRoom,
    CloseRoom,
    SyncRequest,
    RequestHost,
    TransferHost {
        target_member_id: String,
    },
    Ping {
        client_ts: i64,
        last_rtt_ms: Option<i64>,
    },
    Play {
        position_ms: Option<i64>,
    },
    Pause {
        position_ms: Option<i64>,
    },
    Seek {
        position_ms: i64,
    },
    TrackChanged {
        track: RoomTrack,
        position_ms: Option<i64>,
        is_playing: Option<bool>,
    },
    QueueAdd {
        track: RoomTrack,
    },
    QueuePlayNext {
        track: RoomTrack,
    },
    QueueRemove {
        item_id: Option<String>,
        index: Option<usize>,
    },
    QueueMove {
        item_id: Option<String>,
        from: Option<usize>,
        to: usize,
    },
    QueueClear,
    QueuePlayNow {
        item_id: Option<String>,
        index: Option<usize>,
    },
    QueueChanged {
        queue: Vec<RoomTrack>,
        base_revision: Option<u64>,
    },
    QueueAdvance {
        revision: u64,
        queue_revision: u64,
        expected_item_id: Option<String>,
    },
    ListeningStatus {
        video_id: Option<String>,
        status: Option<MemberStatus>,
    },
    UpdateSettings {
        collaborative: Option<bool>,
        allow_guest_queue: Option<bool>,
        room_name: Option<String>,
    },
    ChatSend {
        text: String,
    },
    Reaction {
        emoji: String,
    },
}

impl RoomCommand {
    pub fn to_envelope(&self, now_ms: i64) -> RoomClientEnvelope {
        let (msg_type, payload) = match self {
            Self::JoinRoom { name } => ("JOIN_ROOM", serde_json::json!({ "name": name })),
            Self::LeaveRoom => ("LEAVE_ROOM", serde_json::json!({})),
            Self::CloseRoom => ("CLOSE_ROOM", serde_json::json!({})),
            Self::SyncRequest => ("SYNC_REQUEST", serde_json::json!({})),
            Self::RequestHost => ("REQUEST_HOST", serde_json::json!({})),
            Self::TransferHost { target_member_id } => (
                "TRANSFER_HOST",
                serde_json::json!({ "target_member_id": target_member_id }),
            ),
            Self::Ping {
                client_ts,
                last_rtt_ms,
            } => match last_rtt_ms {
                Some(rtt) => (
                    "PING",
                    serde_json::json!({ "client_ts": client_ts, "last_rtt_ms": rtt }),
                ),
                None => ("PING", serde_json::json!({ "client_ts": client_ts })),
            },
            Self::Play { position_ms } => (
                "PLAY",
                match position_ms {
                    Some(ms) => serde_json::json!({ "position_ms": ms }),
                    None => serde_json::json!({}),
                },
            ),
            Self::Pause { position_ms } => (
                "PAUSE",
                match position_ms {
                    Some(ms) => serde_json::json!({ "position_ms": ms }),
                    None => serde_json::json!({}),
                },
            ),
            Self::Seek { position_ms } => {
                ("SEEK", serde_json::json!({ "position_ms": position_ms }))
            }
            Self::TrackChanged {
                track,
                position_ms,
                is_playing,
            } => (
                "TRACK_CHANGED",
                serde_json::json!({
                    "track": track,
                    "position_ms": position_ms,
                    "is_playing": is_playing,
                }),
            ),
            Self::QueueAdd { track } => ("QUEUE_ADD", serde_json::json!({ "track": track })),
            Self::QueuePlayNext { track } => {
                ("QUEUE_PLAY_NEXT", serde_json::json!({ "track": track }))
            }
            Self::QueueRemove { item_id, index } => (
                "QUEUE_REMOVE",
                serde_json::json!({ "item_id": item_id, "index": index }),
            ),
            Self::QueueMove { item_id, from, to } => (
                "QUEUE_MOVE",
                serde_json::json!({ "item_id": item_id, "from": from, "to": to }),
            ),
            Self::QueueClear => ("QUEUE_CLEAR", serde_json::json!({})),
            Self::QueuePlayNow { item_id, index } => (
                "QUEUE_PLAY_NOW",
                serde_json::json!({ "item_id": item_id, "index": index }),
            ),
            Self::QueueChanged {
                queue,
                base_revision,
            } => (
                "QUEUE_CHANGED",
                serde_json::json!({ "queue": queue, "base_revision": base_revision }),
            ),
            Self::QueueAdvance {
                revision,
                queue_revision,
                expected_item_id,
            } => (
                "QUEUE_ADVANCE",
                serde_json::json!({
                    "revision": revision,
                    "queue_revision": queue_revision,
                    "expected_item_id": expected_item_id,
                }),
            ),
            Self::ListeningStatus { video_id, status } => (
                "LISTENING_STATUS",
                serde_json::json!({ "video_id": video_id, "status": status }),
            ),
            Self::UpdateSettings {
                collaborative,
                allow_guest_queue,
                room_name,
            } => {
                let mut obj = serde_json::Map::new();
                if let Some(c) = collaborative {
                    obj.insert("collaborative".to_owned(), serde_json::json!(c));
                }
                if let Some(g) = allow_guest_queue {
                    obj.insert("allow_guest_queue".to_owned(), serde_json::json!(g));
                }
                if let Some(n) = room_name {
                    obj.insert("room_name".to_owned(), serde_json::json!(n));
                }
                ("UPDATE_SETTINGS", serde_json::Value::Object(obj))
            }
            Self::ChatSend { text } => ("CHAT_SEND", serde_json::json!({ "text": text })),
            Self::Reaction { emoji } => ("REACTION", serde_json::json!({ "emoji": emoji })),
        };

        RoomClientEnvelope {
            version: PROTOCOL_VERSION,
            id: new_playlist_id(),
            msg_type: msg_type.to_owned(),
            timestamp: now_ms,
            payload,
        }
    }
}

/// Asynchronous events emitted from the background WebSocket client to the UI.
#[derive(Debug, Clone)]
pub enum RoomEvent {
    Connected {
        room_code: String,
        member_id: String,
        server_time_ms: Option<i64>,
    },
    Reconnecting {
        attempt: u32,
        delay_secs: u64,
    },
    StateSync(RoomState),
    PlaybackSync(RoomPlaybackState),
    QueueUpdated(Vec<RoomTrack>, Option<u64>),
    ParticipantList(Vec<RoomMember>),
    HostChanged {
        host_id: Option<String>,
        host_name: Option<String>,
    },
    ChatMessage(RoomChatMessage),
    Reaction(RoomReaction),
    ClockSync {
        offset_ms: i64,
        rtt_ms: i64,
    },
    MemberJoined(RoomMember),
    MemberLeft {
        name: String,
    },
    RoomClosed {
        reason: String,
    },
    ServerError {
        code: String,
        message: String,
    },
    Disconnected {
        reason: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_envelope_roundtrips_with_v1_schema() {
        let cmd = RoomCommand::Seek {
            position_ms: 42_500,
        };
        let env = cmd.to_envelope(1_798_300_000_000);
        let json = serde_json::to_string(&env).expect("serialize");
        let parsed: RoomServerEnvelope = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.version, PROTOCOL_VERSION);
        assert_eq!(parsed.msg_type, "SEEK");
        assert_eq!(parsed.timestamp, 1_798_300_000_000);
        assert_eq!(
            parsed.payload.get("position_ms").and_then(Value::as_i64),
            Some(42_500)
        );
    }
}
