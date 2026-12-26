use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::{SinkExt, StreamExt};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::rooms::clock::ClockEstimator;
use crate::rooms::protocol::{
    RoomChatMessage, RoomCommand, RoomEvent, RoomMember, RoomPlaybackState, RoomServerEnvelope,
    RoomState, RoomTrack,
};

/// Bounded channel capacities (Master Specification Restriction #16).
const EVENT_CHANNEL_CAP: usize = 128;
const OUTBOUND_CHANNEL_CAP: usize = 64;

/// Periodic Ping interval for multi-sample clock-offset and RTT measurement.
const PING_INTERVAL: Duration = Duration::from_secs(12);
const MAX_RECONNECT_ATTEMPTS: u32 = 5;

/// Hashable handoff slot feeding room events into Iced's `Subscription::run_with`.
#[derive(Clone)]
pub struct RoomsEventSlot(Arc<Mutex<Option<mpsc::Receiver<RoomEvent>>>>);

impl RoomsEventSlot {
    pub fn new(rx: mpsc::Receiver<RoomEvent>) -> Self {
        Self(Arc::new(Mutex::new(Some(rx))))
    }

    pub async fn take(&self) -> Option<mpsc::Receiver<RoomEvent>> {
        self.0.lock().await.take()
    }
}

impl Hash for RoomsEventSlot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl std::fmt::Debug for RoomsEventSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomsEventSlot").finish_non_exhaustive()
    }
}

/// Non-blocking WebSocket handle controlling the active Listening Room session.
pub struct RoomsClient {
    event_tx: mpsc::Sender<RoomEvent>,
    outbound_tx: Option<mpsc::Sender<RoomCommand>>,
    cancel: Option<Arc<AtomicBool>>,
    task: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for RoomsClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomsClient")
            .field("active", &self.outbound_tx.is_some())
            .finish()
    }
}

impl RoomsClient {
    pub fn new() -> (Self, RoomsEventSlot) {
        let (event_tx, event_rx) = mpsc::channel(EVENT_CHANNEL_CAP);
        (
            Self {
                event_tx,
                outbound_tx: None,
                cancel: None,
                task: None,
            },
            RoomsEventSlot::new(event_rx),
        )
    }

    /// Connects asynchronously to `GET /ws/:roomCode?name={username}` with exponential reconnect.
    pub fn connect(&mut self, server_url: String, room_code: String, display_name: String) {
        self.disconnect(false);

        let ws_url = match build_ws_url(&server_url, &room_code, &display_name) {
            Ok(url) => url,
            Err(err) => {
                let _ = self
                    .event_tx
                    .try_send(RoomEvent::Disconnected { reason: Some(err) });
                return;
            }
        };

        let (out_tx, out_rx) = mpsc::channel::<RoomCommand>(OUTBOUND_CHANNEL_CAP);
        let cancel = Arc::new(AtomicBool::new(false));
        let event_tx = self.event_tx.clone();
        let code_clone = normalize_room_code(&room_code);
        let cancel_clone = Arc::clone(&cancel);

        let handle = tokio::spawn(async move {
            run_ws_with_reconnect(ws_url, code_clone, out_rx, event_tx, cancel_clone).await;
        });

        self.outbound_tx = Some(out_tx);
        self.cancel = Some(cancel);
        self.task = Some(handle);
    }

    /// Closes the active WebSocket task cleanly.
    pub fn disconnect(&mut self, notify: bool) {
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Release);
        }
        if let Some(tx) = self.outbound_tx.take() {
            let _ = tx.try_send(RoomCommand::LeaveRoom);
        }
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
        if notify {
            let _ = self
                .event_tx
                .try_send(RoomEvent::Disconnected { reason: None });
        }
    }

    /// Sends a versioned v1 command to the room without blocking the UI.
    pub fn send(&self, cmd: RoomCommand) {
        if let Some(tx) = &self.outbound_tx {
            let _ = tx.try_send(cmd);
        }
    }
}

#[derive(Debug, Deserialize)]
struct CreateRoomResponse {
    room_code: String,
}

/// Calls `POST {server_url}/api/rooms` to allocate a new 6-char room code (e.g. `RYK-492`).
pub async fn create_room(server_url: String) -> Result<String, String> {
    let base = normalize_http_base(&server_url)?;
    let endpoint = format!("{base}/api/rooms");

    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .post(&endpoint)
        .send()
        .await
        .map_err(|e| format!("Could not reach room server ({endpoint}): {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Room server returned HTTP {}", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading room response: {e}"))?;
    let parsed: CreateRoomResponse = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Invalid room creation payload: {e}"))?;

    Ok(normalize_room_code(&parsed.room_code))
}

async fn run_ws_with_reconnect(
    ws_url: String,
    fallback_room_code: String,
    mut out_rx: mpsc::Receiver<RoomCommand>,
    event_tx: mpsc::Sender<RoomEvent>,
    cancel: Arc<AtomicBool>,
) {
    let mut attempt: u32 = 0;

    loop {
        if cancel.load(Ordering::Acquire) {
            return;
        }

        let outcome =
            run_single_session(&ws_url, &fallback_room_code, &mut out_rx, &event_tx).await;
        if cancel.load(Ordering::Acquire) {
            return;
        }

        match outcome {
            SessionEnd::ClosedByServer(reason) => {
                let _ = event_tx.try_send(RoomEvent::Disconnected {
                    reason: Some(reason),
                });
                return;
            }
            SessionEnd::ClientClosed => return,
            SessionEnd::Dropped(reason) => {
                if attempt >= MAX_RECONNECT_ATTEMPTS {
                    let _ = event_tx.try_send(RoomEvent::Disconnected {
                        reason: Some(reason),
                    });
                    return;
                }
                attempt += 1;
                let delay_secs = (1u64 << attempt.min(4)).min(15);
                let _ = event_tx.try_send(RoomEvent::Reconnecting {
                    attempt,
                    delay_secs,
                });
                tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            }
        }
    }
}

enum SessionEnd {
    ClientClosed,
    ClosedByServer(String),
    Dropped(String),
}

async fn run_single_session(
    ws_url: &str,
    fallback_room_code: &str,
    out_rx: &mut mpsc::Receiver<RoomCommand>,
    event_tx: &mpsc::Sender<RoomEvent>,
) -> SessionEnd {
    let ws_stream = match tokio::time::timeout(Duration::from_secs(12), connect_async(ws_url)).await
    {
        Ok(Ok((stream, _))) => stream,
        Ok(Err(err)) => return SessionEnd::Dropped(format!("WebSocket connection failed: {err}")),
        Err(_) => return SessionEnd::Dropped("Connection to room server timed out.".to_owned()),
    };

    let (mut writer, mut reader) = ws_stream.split();
    let mut clock = ClockEstimator::new();

    // Send immediate initial Ping to prime the multi-sample clock estimator.
    let init_ping = RoomCommand::Ping {
        client_ts: now_unix_ms(),
    }
    .to_envelope(now_unix_ms());
    if let Ok(json) = serde_json::to_string(&init_ping) {
        let _ = writer.send(WsMessage::Text(json.into())).await;
    }

    let mut ping_ticker = tokio::time::interval(PING_INTERVAL);
    ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping_ticker.tick().await;

    let mut welcomed = false;

    loop {
        tokio::select! {
            _ = ping_ticker.tick() => {
                let now = now_unix_ms();
                let ping = RoomCommand::Ping { client_ts: now }.to_envelope(now);
                if let Ok(json) = serde_json::to_string(&ping)
                    && writer.send(WsMessage::Text(json.into())).await.is_err()
                {
                    return SessionEnd::Dropped("Connection lost while sending ping.".to_owned());
                }
            }
            maybe_out = out_rx.recv() => {
                let Some(cmd) = maybe_out else {
                    let _ = writer.send(WsMessage::Close(None)).await;
                    return SessionEnd::ClientClosed;
                };
                let is_leave = matches!(cmd, RoomCommand::LeaveRoom);
                let env = cmd.to_envelope(now_unix_ms());
                if let Ok(json) = serde_json::to_string(&env)
                    && writer.send(WsMessage::Text(json.into())).await.is_err()
                {
                    return SessionEnd::Dropped("Connection lost while sending message.".to_owned());
                }
                if is_leave {
                    let _ = writer.send(WsMessage::Close(None)).await;
                    return SessionEnd::ClientClosed;
                }
            }
            maybe_in = reader.next() => {
                let Some(frame) = maybe_in else {
                    return SessionEnd::Dropped("Room connection closed unexpectedly.".to_owned());
                };
                match frame {
                    Ok(WsMessage::Text(text)) => {
                        let Ok(env) = serde_json::from_str::<RoomServerEnvelope>(text.as_str()) else {
                            continue;
                        };
                        if dispatch_server_envelope(env, fallback_room_code, &mut welcomed, &mut clock, event_tx) {
                            return SessionEnd::ClosedByServer("Room was closed by the host.".to_owned());
                        }
                    }
                    Ok(WsMessage::Ping(payload)) => {
                        let _ = writer.send(WsMessage::Pong(payload)).await;
                    }
                    Ok(WsMessage::Close(_)) => {
                        return SessionEnd::Dropped("Disconnected from listening room.".to_owned());
                    }
                    Ok(_) => {}
                    Err(err) => {
                        return SessionEnd::Dropped(format!("Room connection dropped: {err}"));
                    }
                }
            }
        }
    }
}

/// Dispatches a parsed v1 server envelope. Returns `true` when the room was explicitly closed.
fn dispatch_server_envelope(
    env: RoomServerEnvelope,
    fallback_room_code: &str,
    welcomed: &mut bool,
    clock: &mut ClockEstimator,
    event_tx: &mpsc::Sender<RoomEvent>,
) -> bool {
    match env.msg_type.as_str() {
        "ROOM_JOINED" => {
            let room_code = env
                .payload
                .get("room_code")
                .and_then(|v| v.as_str())
                .unwrap_or(fallback_room_code)
                .to_owned();
            let member_id = env
                .payload
                .get("member_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
            *welcomed = true;
            let _ = event_tx.try_send(RoomEvent::Connected {
                room_code,
                member_id,
            });
            if let Some(st_val) = env.payload.get("state")
                && let Ok(state) = serde_json::from_value::<RoomState>(st_val.clone())
            {
                let _ = event_tx.try_send(RoomEvent::StateSync(state));
            }
        }
        "ROOM_STATE" => {
            if let Some(st_val) = env.payload.get("state")
                && let Ok(state) = serde_json::from_value::<RoomState>(st_val.clone())
            {
                if !*welcomed {
                    *welcomed = true;
                    let _ = event_tx.try_send(RoomEvent::Connected {
                        room_code: if state.room_code.is_empty() {
                            fallback_room_code.to_owned()
                        } else {
                            state.room_code.clone()
                        },
                        member_id: String::new(),
                    });
                }
                let _ = event_tx.try_send(RoomEvent::StateSync(state));
            }
        }
        "PLAYBACK_STATE" | "PLAYBACK_SYNC" => {
            if let Some(pb_val) = env.payload.get("playback")
                && let Ok(playback) = serde_json::from_value::<RoomPlaybackState>(pb_val.clone())
            {
                let _ = event_tx.try_send(RoomEvent::PlaybackSync(playback));
            }
        }
        "QUEUE_UPDATE" => {
            if let Some(q_val) = env.payload.get("queue")
                && let Ok(queue) = serde_json::from_value::<Vec<RoomTrack>>(q_val.clone())
            {
                let _ = event_tx.try_send(RoomEvent::QueueUpdated(queue));
            }
        }
        "PARTICIPANT_LIST" => {
            if let Some(m_val) = env.payload.get("members")
                && let Ok(members) = serde_json::from_value::<Vec<RoomMember>>(m_val.clone())
            {
                let _ = event_tx.try_send(RoomEvent::ParticipantList(members));
            }
        }
        "PARTICIPANT_JOINED" => {
            if let Some(m_val) = env.payload.get("member")
                && let Ok(member) = serde_json::from_value::<RoomMember>(m_val.clone())
            {
                let _ = event_tx.try_send(RoomEvent::MemberJoined(member));
            }
        }
        "PARTICIPANT_LEFT" => {
            if let Some(name) = env.payload.get("name").and_then(|v| v.as_str()) {
                let _ = event_tx.try_send(RoomEvent::MemberLeft {
                    name: name.to_owned(),
                });
            }
        }
        "HOST_CHANGED" => {
            let host_id = env
                .payload
                .get("host_id")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            let host_name = env
                .payload
                .get("host_name")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            let _ = event_tx.try_send(RoomEvent::HostChanged { host_id, host_name });
        }
        "CHAT_MESSAGE" => {
            let sender = env
                .payload
                .get("sender")
                .and_then(|v| v.as_str())
                .unwrap_or("Listener")
                .to_owned();
            let sender_id = env
                .payload
                .get("sender_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
            let text = env
                .payload
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
            let ts = env
                .payload
                .get("ts")
                .and_then(|v| v.as_i64())
                .unwrap_or_else(now_unix_ms);
            if !text.is_empty() {
                let _ = event_tx.try_send(RoomEvent::ChatMessage(RoomChatMessage {
                    sender,
                    sender_id,
                    text,
                    ts,
                }));
            }
        }
        "PONG" => {
            let now = now_unix_ms();
            let client_ts = env
                .payload
                .get("client_ts")
                .and_then(|v| v.as_i64())
                .unwrap_or(now);
            let server_ts = env
                .payload
                .get("server_ts")
                .and_then(|v| v.as_i64())
                .unwrap_or(now);
            let (offset_ms, rtt_ms) = clock.record_sample(client_ts, server_ts, now);
            let _ = event_tx.try_send(RoomEvent::ClockSync { offset_ms, rtt_ms });
        }
        "ROOM_CLOSED" => {
            let reason = env
                .payload
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or("Room closed.")
                .to_owned();
            let _ = event_tx.try_send(RoomEvent::RoomClosed { reason });
            return true;
        }
        "ERROR" => {
            let code = env
                .payload
                .get("code")
                .and_then(|v| v.as_str())
                .unwrap_or("ERROR")
                .to_owned();
            let message = env
                .payload
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown room error.")
                .to_owned();
            let _ = event_tx.try_send(RoomEvent::ServerError { code, message });
        }
        _ => {}
    }
    false
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn normalize_room_code(raw: &str) -> String {
    raw.trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

pub fn normalize_http_base(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Enter a Room Server URL first.".to_owned());
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Ok(trimmed.to_owned())
    } else if let Some(rest) = trimmed.strip_prefix("wss://") {
        Ok(format!("https://{rest}"))
    } else if let Some(rest) = trimmed.strip_prefix("ws://") {
        Ok(format!("http://{rest}"))
    } else {
        Ok(format!("https://{trimmed}"))
    }
}

pub fn build_ws_url(
    server_url: &str,
    room_code: &str,
    display_name: &str,
) -> Result<String, String> {
    let code = normalize_room_code(room_code);
    if code.len() < 3 {
        return Err("Enter a valid room code (e.g. RYK-492).".to_owned());
    }
    let http_base = normalize_http_base(server_url)?;
    let ws_base = if let Some(rest) = http_base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = http_base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("wss://{http_base}")
    };

    let name = display_name.trim();
    let safe_name = if name.is_empty() { "Listener" } else { name };
    let url =
        reqwest::Url::parse_with_params(&format!("{ws_base}/ws/{code}"), &[("name", safe_name)])
            .map_err(|e| format!("Invalid room server URL: {e}"))?;
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_http_and_https_to_ws_urls() {
        let ws =
            build_ws_url("http://127.0.0.1:8787/", "ryk-492", "Alex").expect("valid local ws url");
        assert_eq!(ws, "ws://127.0.0.1:8787/ws/RYK-492?name=Alex");

        let wss = build_ws_url("https://rooms.example.workers.dev", "abc-234", "Jane Doe")
            .expect("valid tls ws url");
        assert_eq!(
            wss,
            "wss://rooms.example.workers.dev/ws/ABC-234?name=Jane+Doe"
        );
    }
}
