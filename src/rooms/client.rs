use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::{SinkExt, StreamExt};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::playlists::store::new_playlist_id;
use crate::rooms::clock::ClockEstimator;
use crate::rooms::protocol::{
    RoomChatMessage, RoomCommand, RoomEvent, RoomMember, RoomPlaybackState, RoomReaction,
    RoomServerEnvelope, RoomState, RoomTrack,
};

/// Bounded channel capacities (Master Specification Restriction #16).
const EVENT_CHANNEL_CAP: usize = 128;
const OUTBOUND_CHANNEL_CAP: usize = 64;

/// Periodic Ping interval for multi-sample clock-offset, RTT reporting, and fast presence detection.
const PING_INTERVAL: Duration = Duration::from_secs(7);
const MAX_RECONNECT_ATTEMPTS: u32 = 10;

/// Persistent pooled HTTP client so room creation & pre-warming reuse warm TLS/HTTP2 connections.
fn shared_http_client() -> &'static Client {
    static HTTP: OnceLock<Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(6))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

/// Optional handshake parameters attached directly to `/ws/:roomCode?...` for single-RTT room creation
/// and seamless zero-ghost reconnects.
#[derive(Debug, Clone, Default)]
pub struct RoomConnectOptions {
    pub room_name: Option<String>,
    pub collaborative: Option<bool>,
    pub allow_guest_queue: Option<bool>,
    pub avatar_color: Option<String>,
    pub client_id: Option<String>,
}

type RoomEventReceiver = mpsc::Receiver<(u64, RoomEvent)>;

/// Hashable handoff slot feeding room events into Iced's `Subscription::run_with`.
#[derive(Clone)]
pub struct RoomsEventSlot(Arc<Mutex<Option<RoomEventReceiver>>>);

impl RoomsEventSlot {
    pub fn new(rx: mpsc::Receiver<(u64, RoomEvent)>) -> Self {
        Self(Arc::new(Mutex::new(Some(rx))))
    }

    pub async fn take(&self) -> Option<mpsc::Receiver<(u64, RoomEvent)>> {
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
    client_id: String,
    event_tx: SessionEvents,
    outbound_tx: Option<mpsc::Sender<RoomCommand>>,
    cancel: Option<Arc<AtomicBool>>,
    task: Option<JoinHandle<()>>,
}

#[derive(Clone)]
struct SessionEvents {
    tx: mpsc::Sender<(u64, RoomEvent)>,
    generation: u64,
}

impl SessionEvents {
    async fn emit(&self, event: RoomEvent) {
        let _ = self.tx.send((self.generation, event)).await;
    }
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
        // Stable client identifier per application run enables seamless zero-ghost reconnects.
        let client_id = format!("sona_{}", new_playlist_id().replace('-', ""));
        (
            Self {
                client_id,
                event_tx: SessionEvents {
                    tx: event_tx,
                    generation: 0,
                },
                outbound_tx: None,
                cancel: None,
                task: None,
            },
            RoomsEventSlot::new(event_rx),
        )
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Connects asynchronously to `GET /ws/:roomCode?name={username}` with rapid NTP calibration
    /// and seamless zero-ghost reconnect.
    pub fn connect(&mut self, server_url: String, room_code: String, display_name: String) {
        self.connect_with_options(
            server_url,
            room_code,
            display_name,
            RoomConnectOptions::default(),
        );
    }

    /// Connects with full creator/profile options sent atomically during the WebSocket handshake.
    pub fn connect_with_options(
        &mut self,
        server_url: String,
        room_code: String,
        display_name: String,
        mut options: RoomConnectOptions,
    ) {
        self.disconnect(false);
        if options.client_id.is_none() {
            options.client_id = Some(self.client_id.clone());
        }

        let ws_url =
            match build_ws_url_with_options(&server_url, &room_code, &display_name, &options) {
                Ok(url) => url,
                Err(err) => {
                    let events = self.event_tx.clone();
                    tokio::spawn(async move {
                        events
                            .emit(RoomEvent::Disconnected { reason: Some(err) })
                            .await;
                    });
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
        self.event_tx.generation = self.event_tx.generation.wrapping_add(1);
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
            let events = self.event_tx.clone();
            tokio::spawn(async move {
                events.emit(RoomEvent::Disconnected { reason: None }).await;
            });
        }
    }

    /// Generation counter identifying the currently active room session (drops stale cross-room events).
    pub fn generation(&self) -> u64 {
        self.event_tx.generation
    }

    /// Sends a versioned v1 command to the room without blocking the UI.
    pub fn send(&self, cmd: RoomCommand) {
        if let Some(tx) = &self.outbound_tx
            && tx.try_send(cmd).is_err()
        {
            let events = self.event_tx.clone();
            tokio::spawn(async move {
                events
                    .emit(RoomEvent::ServerError {
                        code: "BUSY".into(),
                        message: "Команда не отправлена. Повторите действие.".into(),
                    })
                    .await;
            });
        }
    }
}

#[derive(Debug, Deserialize)]
struct CreateRoomResponse {
    room_code: String,
}

/// Fire-and-forget DNS + TCP + TLS pre-warm when the user opens the Rooms panel so creating or
/// joining a room avoids cold connection handshake latency.
pub fn prewarm_server(server_url: String) {
    let Ok(base) = normalize_http_base(&server_url) else {
        return;
    };
    let endpoint = format!("{base}/health");
    tokio::spawn(async move {
        let _ = shared_http_client()
            .get(&endpoint)
            .timeout(Duration::from_secs(4))
            .send()
            .await;
    });
}

/// Calls `POST {server_url}/api/rooms` on the shared pooled HTTP client to allocate a new room code.
pub async fn create_room(server_url: String) -> Result<String, String> {
    let base = normalize_http_base(&server_url)?;
    let endpoint = format!("{base}/api/rooms");

    let resp = shared_http_client()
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
    event_tx: SessionEvents,
    cancel: Arc<AtomicBool>,
) {
    let mut attempt: u32 = 0;
    let mut resume_token: Option<String> = None;

    loop {
        if cancel.load(Ordering::Acquire) {
            return;
        }

        let session_url = match &resume_token {
            Some(tok) => {
                if let Ok(mut parsed) = reqwest::Url::parse(&ws_url) {
                    parsed.query_pairs_mut().append_pair("resume_token", tok);
                    parsed.to_string()
                } else {
                    ws_url.clone()
                }
            }
            None => ws_url.clone(),
        };

        let outcome = run_single_session(
            &session_url,
            &fallback_room_code,
            &mut out_rx,
            &event_tx,
            &mut attempt,
            &mut resume_token,
        )
        .await;
        if cancel.load(Ordering::Acquire) {
            return;
        }

        match outcome {
            SessionEnd::ClosedByServer(reason) => {
                event_tx
                    .emit(RoomEvent::Disconnected {
                        reason: Some(reason),
                    })
                    .await;
                return;
            }
            SessionEnd::ClientClosed => return,
            SessionEnd::Dropped(reason) => {
                if attempt >= MAX_RECONNECT_ATTEMPTS {
                    event_tx
                        .emit(RoomEvent::Disconnected {
                            reason: Some(reason),
                        })
                        .await;
                    return;
                }
                attempt += 1;
                // Fast initial reconnect (500ms, 1s, 2s, 4s, 8s, 15s) + tiny deterministic jitter.
                let delay_ms: u64 = match attempt {
                    1 => 500,
                    2 => 1_000,
                    3 => 2_000,
                    4 => 4_000,
                    5 => 8_000,
                    _ => 12_000,
                };
                let jitter_ms = (now_unix_ms().unsigned_abs() % 350) + 50;
                let total_ms = delay_ms + jitter_ms;
                event_tx
                    .emit(RoomEvent::Reconnecting {
                        attempt,
                        delay_secs: total_ms.div_ceil(1000),
                    })
                    .await;
                tokio::time::sleep(Duration::from_millis(total_ms)).await;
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
    event_tx: &SessionEvents,
    attempt: &mut u32,
    resume_token: &mut Option<String>,
) -> SessionEnd {
    let ws_stream = match tokio::time::timeout(Duration::from_secs(12), connect_async(ws_url)).await
    {
        Ok(Ok((stream, _))) => stream,
        Ok(Err(err)) => return SessionEnd::Dropped(format!("WebSocket connection failed: {err}")),
        Err(_) => return SessionEnd::Dropped("Connection to room server timed out.".to_owned()),
    };

    let (mut writer, mut reader) = ws_stream.split();
    let mut clock = ClockEstimator::new();

    // Send immediate initial Ping (#1 of rapid 3-burst NTP calibration) to lock clock offset fast!
    let now = now_unix_ms();
    let init_ping = RoomCommand::Ping {
        client_ts: now,
        last_rtt_ms: None,
    }
    .to_envelope(now);
    if let Ok(json) = serde_json::to_string(&init_ping) {
        let _ = writer.send(WsMessage::Text(json.into())).await;
    }

    // Rapid follow-up NTP calibration pings at +250ms and +650ms for sub-10ms clock lock.
    let mut burst_remaining: u8 = 2;
    let burst_timer = tokio::time::sleep(Duration::from_millis(250));
    tokio::pin!(burst_timer);

    let mut ping_ticker = tokio::time::interval(PING_INTERVAL);
    ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping_ticker.tick().await;

    let mut welcomed = false;
    let mut last_pong = tokio::time::Instant::now();

    loop {
        tokio::select! {
            _ = &mut burst_timer, if burst_remaining > 0 => {
                burst_remaining -= 1;
                let now = now_unix_ms();
                let ping = RoomCommand::Ping {
                    client_ts: now,
                    last_rtt_ms: clock.last_rtt_ms(),
                }
                .to_envelope(now);
                if let Ok(json) = serde_json::to_string(&ping)
                    && writer.send(WsMessage::Text(json.into())).await.is_err()
                {
                    return SessionEnd::Dropped("Connection lost during clock calibration.".to_owned());
                }
                if burst_remaining > 0 {
                    burst_timer.as_mut().reset(tokio::time::Instant::now() + Duration::from_millis(400));
                }
            }
            _ = ping_ticker.tick() => {
                if last_pong.elapsed() >= PING_INTERVAL * 3 {
                    return SessionEnd::Dropped("Room heartbeat timed out.".into());
                }
                let now = now_unix_ms();
                let ping = RoomCommand::Ping {
                    client_ts: now,
                    last_rtt_ms: clock.last_rtt_ms(),
                }
                .to_envelope(now);
                if let Ok(json) = serde_json::to_string(&ping)
                    && writer.send(WsMessage::Text(json.into())).await.is_err()
                {
                    return SessionEnd::Dropped("Connection lost while sending ping.".to_owned());
                }
            }
            maybe_out = out_rx.recv(), if welcomed => {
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
                        if env.version != crate::rooms::PROTOCOL_VERSION {
                            continue;
                        }
                        if env.msg_type == "PONG" {
                            last_pong = tokio::time::Instant::now();
                        }
                        if !welcomed && env.msg_type == "ROOM_JOINED" {
                            // Never replay stale offline edits against a freshly synced snapshot.
                            while out_rx.try_recv().is_ok() {}
                            *attempt = 0;
                            if let Some(tok) = env.payload.get("resume_token").and_then(|v| v.as_str())
                                && !tok.is_empty()
                            {
                                *resume_token = Some(tok.to_owned());
                            }
                        }
                        if dispatch_server_envelope(
                            env,
                            fallback_room_code,
                            &mut welcomed,
                            &mut clock,
                            event_tx,
                        )
                        .await
                        {
                            return SessionEnd::ClosedByServer(
                                "Room was closed by the host.".to_owned(),
                            );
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
async fn dispatch_server_envelope(
    env: RoomServerEnvelope,
    fallback_room_code: &str,
    welcomed: &mut bool,
    clock: &mut ClockEstimator,
    event_tx: &SessionEvents,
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
            let server_time_ms = env
                .payload
                .get("server_time_ms")
                .and_then(|v| v.as_i64())
                .or(Some(env.timestamp));
            *welcomed = true;
            event_tx
                .emit(RoomEvent::Connected {
                    room_code,
                    member_id,
                    server_time_ms,
                })
                .await;
            if let Some(st_val) = env.payload.get("state")
                && let Ok(state) = serde_json::from_value::<RoomState>(st_val.clone())
            {
                event_tx.emit(RoomEvent::StateSync(state)).await;
            }
        }
        "ROOM_STATE" => {
            if let Some(st_val) = env.payload.get("state")
                && let Ok(state) = serde_json::from_value::<RoomState>(st_val.clone())
            {
                if !*welcomed {
                    *welcomed = true;
                    event_tx
                        .emit(RoomEvent::Connected {
                            room_code: if state.room_code.is_empty() {
                                fallback_room_code.to_owned()
                            } else {
                                state.room_code.clone()
                            },
                            member_id: String::new(),
                            server_time_ms: Some(env.timestamp),
                        })
                        .await;
                }
                event_tx.emit(RoomEvent::StateSync(state)).await;
            }
        }
        "PLAYBACK_STATE" | "PLAYBACK_SYNC" => {
            if let Some(pb_val) = env.payload.get("playback")
                && let Ok(playback) = serde_json::from_value::<RoomPlaybackState>(pb_val.clone())
            {
                event_tx.emit(RoomEvent::PlaybackSync(playback)).await;
            }
        }
        "QUEUE_UPDATE" => {
            if let Some(q_val) = env.payload.get("queue")
                && let Ok(queue) = serde_json::from_value::<Vec<RoomTrack>>(q_val.clone())
            {
                event_tx
                    .emit(RoomEvent::QueueUpdated(
                        queue,
                        env.payload.get("queue_revision").and_then(|v| v.as_u64()),
                    ))
                    .await;
            }
        }
        "PARTICIPANT_LIST" => {
            if let Some(m_val) = env.payload.get("members")
                && let Ok(members) = serde_json::from_value::<Vec<RoomMember>>(m_val.clone())
            {
                event_tx.emit(RoomEvent::ParticipantList(members)).await;
            }
        }
        "PARTICIPANT_JOINED" => {
            if let Some(m_val) = env.payload.get("member")
                && let Ok(member) = serde_json::from_value::<RoomMember>(m_val.clone())
            {
                event_tx.emit(RoomEvent::MemberJoined(member)).await;
            }
        }
        "PARTICIPANT_LEFT" => {
            if let Some(name) = env.payload.get("name").and_then(|v| v.as_str()) {
                event_tx
                    .emit(RoomEvent::MemberLeft {
                        name: name.to_owned(),
                    })
                    .await;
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
            event_tx
                .emit(RoomEvent::HostChanged { host_id, host_name })
                .await;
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
                event_tx
                    .emit(RoomEvent::ChatMessage(RoomChatMessage {
                        sender,
                        sender_id,
                        text,
                        ts,
                    }))
                    .await;
            }
        }
        "REACTION" => {
            if let Ok(reaction) = serde_json::from_value::<RoomReaction>(env.payload.clone()) {
                event_tx.emit(RoomEvent::Reaction(reaction)).await;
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
            event_tx
                .emit(RoomEvent::ClockSync { offset_ms, rtt_ms })
                .await;
        }
        "ROOM_CLOSED" => {
            let reason = env
                .payload
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or("Room closed.")
                .to_owned();
            event_tx.emit(RoomEvent::RoomClosed { reason }).await;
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
            event_tx
                .emit(RoomEvent::ServerError { code, message })
                .await;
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
    build_ws_url_with_options(
        server_url,
        room_code,
        display_name,
        &RoomConnectOptions::default(),
    )
}

pub fn build_ws_url_with_options(
    server_url: &str,
    room_code: &str,
    display_name: &str,
    options: &RoomConnectOptions,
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
    let mut params: Vec<(&str, String)> = vec![("name", safe_name.to_owned())];
    if let Some(cid) = &options.client_id
        && !cid.trim().is_empty()
    {
        params.push(("client_id", cid.trim().to_owned()));
    }
    if let Some(rn) = &options.room_name
        && !rn.trim().is_empty()
    {
        params.push(("room_name", rn.trim().to_owned()));
    }
    if let Some(collab) = options.collaborative {
        params.push((
            "collaborative",
            if collab { "true" } else { "false" }.to_owned(),
        ));
    }
    if let Some(guest_q) = options.allow_guest_queue {
        params.push((
            "allow_guest_queue",
            if guest_q { "true" } else { "false" }.to_owned(),
        ));
    }
    if let Some(color) = &options.avatar_color
        && !color.trim().is_empty()
    {
        params.push(("avatar_color", color.trim().to_owned()));
    }

    let url = reqwest::Url::parse_with_params(&format!("{ws_base}/ws/{code}"), &params)
        .map_err(|e| format!("Invalid room server URL: {e}"))?;
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn buffered_events_stay_bound_to_the_room_that_sent_them() {
        let (mut client, slot) = RoomsClient::new();
        let mut rx = slot.take().await.unwrap();
        let old = client.event_tx.clone();
        client.disconnect(false);
        old.emit(RoomEvent::Disconnected { reason: None }).await;
        assert_ne!(rx.recv().await.unwrap().0, client.generation());
        client
            .event_tx
            .emit(RoomEvent::Disconnected { reason: None })
            .await;
        assert_eq!(rx.recv().await.unwrap().0, client.generation());
    }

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

    #[test]
    fn includes_room_connect_options_in_ws_handshake() {
        let url = build_ws_url_with_options(
            "https://rooms.example.workers.dev",
            "abc-234",
            "Host",
            &RoomConnectOptions {
                room_name: Some("Late Night".to_owned()),
                collaborative: Some(false),
                allow_guest_queue: Some(true),
                avatar_color: Some("#a855f7".to_owned()),
                client_id: Some("sona_abc123".to_owned()),
            },
        )
        .expect("valid ws url");
        assert!(url.contains("client_id=sona_abc123"));
        assert!(url.contains("room_name=Late+Night"));
        assert!(url.contains("collaborative=false"));
        assert!(url.contains("allow_guest_queue=true"));
        assert!(url.contains("avatar_color=%23a855f7"));
    }
}
