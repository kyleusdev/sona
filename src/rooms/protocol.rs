use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::playlists::store::new_playlist_id;
use crate::ytm::models::{ArtistRef, LikeStatus, Thumbnail, Track, TrackSource};

/// Current wire protocol version matching `rooms-server/src/protocol.ts`.
pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomTrack {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub duration: Option<u64>,
}

impl RoomTrack {
    pub fn from_track(track: &Track) -> Self {
        Self {
            video_id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist_display(),
            cover_url: track.best_thumbnail_url().map(str::to_owned),
            duration: track.duration_secs,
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

        let source =
            if self.video_id.starts_with("http://") || self.video_id.starts_with("https://") {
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
            source,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomMember {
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
pub struct RoomState {
    pub room_code: String,
    pub host_id: Option<String>,
    #[serde(default)]
    pub settings: RoomSettings,
    #[serde(default)]
    pub playback: RoomPlaybackState,
    #[serde(default)]
    pub queue: Vec<RoomTrack>,
    #[serde(default)]
    pub members: Vec<RoomMember>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomChatMessage {
    pub sender: String,
    pub sender_id: String,
    pub text: String,
    pub ts: i64,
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
    Ping {
        client_ts: i64,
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
    QueueChanged {
        queue: Vec<RoomTrack>,
    },
    UpdateSettings {
        collaborative: Option<bool>,
        allow_guest_queue: Option<bool>,
    },
    ChatSend {
        text: String,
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
            Self::Ping { client_ts } => ("PING", serde_json::json!({ "client_ts": client_ts })),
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
            Self::QueueChanged { queue } => {
                ("QUEUE_CHANGED", serde_json::json!({ "queue": queue }))
            }
            Self::UpdateSettings {
                collaborative,
                allow_guest_queue,
            } => (
                "UPDATE_SETTINGS",
                serde_json::json!({
                    "collaborative": collaborative,
                    "allow_guest_queue": allow_guest_queue,
                }),
            ),
            Self::ChatSend { text } => ("CHAT_SEND", serde_json::json!({ "text": text })),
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
    },
    Reconnecting {
        attempt: u32,
        delay_secs: u64,
    },
    StateSync(RoomState),
    PlaybackSync(RoomPlaybackState),
    QueueUpdated(Vec<RoomTrack>),
    ParticipantList(Vec<RoomMember>),
    HostChanged {
        host_id: Option<String>,
        host_name: Option<String>,
    },
    ChatMessage(RoomChatMessage),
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
