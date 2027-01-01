pub mod lan;

use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::{SinkExt, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;

pub use lan::{LanPeer, generate_local_pair_key};

use crate::playlists::store::new_playlist_id;
use crate::rooms::protocol::RoomTrack;

const EVENT_CHANNEL_CAP: usize = 64;
const OUTBOUND_CHANNEL_CAP: usize = 64;
const PING_INTERVAL: Duration = Duration::from_secs(15);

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectDeviceInfo {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub connected_at_ms: u64,
}

fn default_volume() -> f32 {
    0.8
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectPlayback {
    #[serde(default)]
    pub track: Option<RoomTrack>,
    #[serde(default)]
    pub queue: Vec<RoomTrack>,
    #[serde(default)]
    pub queue_index: usize,
    #[serde(default)]
    pub is_playing: bool,
    #[serde(default)]
    pub position_ms: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default = "default_repeat")]
    pub repeat: String,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub updated_at_ms: u64,
}

fn default_repeat() -> String {
    "off".to_owned()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectState {
    #[serde(default)]
    pub pair_key: String,
    #[serde(default)]
    pub active_device_id: Option<String>,
    #[serde(default)]
    pub devices: Vec<ConnectDeviceInfo>,
    #[serde(default)]
    pub playback: ConnectPlayback,
    #[serde(default)]
    pub server_time_ms: u64,
}

#[derive(Debug, Clone)]
pub enum ConnectOutbound {
    StateUpdate {
        playback: ConnectPlayback,
        force_claim: bool,
    },
    TransferHere {
        target_device_id: Option<String>,
        auto_play: Option<bool>,
        playback: Option<ConnectPlayback>,
    },
    Command {
        target_device_id: Option<String>,
        command: String,
        payload: serde_json::Value,
    },
}

#[derive(Debug, Clone)]
pub enum ConnectEvent {
    Connected,
    State(ConnectState),
    PauseHandoff {
        new_active_device_id: String,
        new_active_name: String,
    },
    ActivateHandoff(ConnectPlayback),
    RemoteCommand {
        from_device_id: String,
        from_name: String,
        command: String,
        payload: serde_json::Value,
    },
    Error(String),
    Disconnected(Option<String>),
    LanPeers(Vec<LanPeer>),
}

type ConnectEventReceiver = mpsc::Receiver<(u64, ConnectEvent)>;

#[derive(Clone)]
pub struct ConnectEventSlot(Arc<Mutex<Option<ConnectEventReceiver>>>);

impl ConnectEventSlot {
    pub fn new(rx: mpsc::Receiver<(u64, ConnectEvent)>) -> Self {
        Self(Arc::new(Mutex::new(Some(rx))))
    }

    pub async fn take(&self) -> Option<mpsc::Receiver<(u64, ConnectEvent)>> {
        self.0.lock().await.take()
    }
}

impl Hash for ConnectEventSlot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl std::fmt::Debug for ConnectEventSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectEventSlot").finish_non_exhaustive()
    }
}

pub struct ConnectClient {
    device_id: String,
    event_tx: mpsc::Sender<(u64, ConnectEvent)>,
    generation: Arc<AtomicU64>,
    lan_identity: Arc<RwLock<lan::LanIdentity>>,
    outbound_tx: Option<mpsc::Sender<ConnectOutbound>>,
    cancel: Option<Arc<AtomicBool>>,
    task: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for ConnectClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectClient")
            .field("device_id", &self.device_id)
            .field("active", &self.outbound_tx.is_some())
            .finish()
    }
}

impl ConnectClient {
    pub fn new() -> (Self, ConnectEventSlot) {
        let (event_tx, event_rx) = mpsc::channel(EVENT_CHANNEL_CAP);
        let host_part = std::env::var("COMPUTERNAME")
            .unwrap_or_else(|_| "win".to_owned())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(12)
            .collect::<String>()
            .to_lowercase();
        let rand_part: String = new_playlist_id()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect();
        let device_id = format!("pc_{}_{}", host_part, rand_part);
        let generation = Arc::new(AtomicU64::new(0));
        let lan_identity = Arc::new(RwLock::new(lan::LanIdentity {
            device_id: device_id.clone(),
            name: default_pc_name(),
            pair_key: String::new(),
            enabled: false,
        }));

        if tokio::runtime::Handle::try_current().is_ok() {
            let gen_clone = generation.clone();
            lan::spawn_lan_worker(
                lan_identity.clone(),
                event_tx.clone(),
                Arc::new(move || gen_clone.load(Ordering::Relaxed)),
            );
        }

        (
            Self {
                device_id,
                event_tx,
                generation,
                lan_identity,
                outbound_tx: None,
                cancel: None,
                task: None,
            },
            ConnectEventSlot::new(event_rx),
        )
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn is_active(&self) -> bool {
        self.outbound_tx.is_some()
    }

    pub fn connect(&mut self, server_url: String, pair_key: String, device_name: String) {
        self.disconnect();
        let clean_key = normalize_pair_key(&pair_key);
        if clean_key.replace('-', "").len() < 8 {
            let tx = self.event_tx.clone();
            let session_gen = self.generation();
            tokio::spawn(async move {
                let _ = tx
                    .send((
                        session_gen,
                        ConnectEvent::Error(
                            "Invalid pair key (need at least 8 characters)".to_owned(),
                        ),
                    ))
                    .await;
            });
            return;
        }

        if let Ok(mut guard) = self.lan_identity.write() {
            guard.name = device_name.clone();
            guard.pair_key = clean_key.clone();
            guard.enabled = true;
        }

        let base_ws_url = match build_connect_ws_url(
            &server_url,
            &clean_key,
            &self.device_id,
            &device_name,
            "windows",
        ) {
            Ok(u) => u,
            Err(e) => {
                let tx = self.event_tx.clone();
                let session_gen = self.generation();
                tokio::spawn(async move {
                    let _ = tx.send((session_gen, ConnectEvent::Error(e))).await;
                });
                return;
            }
        };

        let session_gen = self
            .generation
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let (out_tx, mut out_rx) = mpsc::channel::<ConnectOutbound>(OUTBOUND_CHANNEL_CAP);

        let ev_tx = self.event_tx.clone();
        let cancel_clone = cancel.clone();

        let task = tokio::spawn(async move {
            let mut attempt: u32 = 0;
            let mut resume_token: Option<String> = None;
            while !cancel_clone.load(Ordering::Relaxed) {
                let ws_url = match &resume_token {
                    Some(tok) => format!("{base_ws_url}&resume_token={}", percent_encode(tok)),
                    None => base_ws_url.clone(),
                };
                let mut was_connected = false;
                match connect_async(&ws_url).await {
                    Ok((ws_stream, _)) => {
                        attempt = 0;
                        was_connected = true;
                        let _ = ev_tx.send((session_gen, ConnectEvent::Connected)).await;
                        let (mut write, mut read) = ws_stream.split();
                        let mut ping_interval = tokio::time::interval(PING_INTERVAL);
                        ping_interval.tick().await;

                        loop {
                            tokio::select! {
                                _ = ping_interval.tick() => {
                                    if cancel_clone.load(Ordering::Relaxed) {
                                        let _ = write.close().await;
                                        return;
                                    }
                                    let ping = serde_json::json!({ "type": "PING" }).to_string();
                                    if write.send(WsMessage::Text(ping.into())).await.is_err() {
                                        break;
                                    }
                                }
                                Some(cmd) = out_rx.recv() => {
                                    if cancel_clone.load(Ordering::Relaxed) {
                                        let _ = write.close().await;
                                        return;
                                    }
                                    let txt = serialize_outbound(&cmd);
                                    if write.send(WsMessage::Text(txt.into())).await.is_err() {
                                        break;
                                    }
                                }
                                incoming = read.next() => {
                                    match incoming {
                                        Some(Ok(WsMessage::Text(text))) => {
                                            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
                                                && let Some(tok) = val.get("resume_token").and_then(|v| v.as_str())
                                                && !tok.is_empty()
                                            {
                                                resume_token = Some(tok.to_owned());
                                            }
                                            if let Some(ev) = parse_server_event(&text) {
                                                let _ = ev_tx.send((session_gen, ev)).await;
                                            }
                                        }
                                        Some(Ok(WsMessage::Close(_))) | None => break,
                                        Some(Err(_)) => break,
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    Err(err) => {
                        if attempt == 0 {
                            let _ = ev_tx
                                .send((
                                    session_gen,
                                    ConnectEvent::Error(format!("Connect error: {err}")),
                                ))
                                .await;
                        }
                    }
                }

                if cancel_clone.load(Ordering::Relaxed) {
                    break;
                }
                if was_connected {
                    let _ = ev_tx
                        .send((session_gen, ConnectEvent::Disconnected(None)))
                        .await;
                }
                attempt = attempt.saturating_add(1);
                let backoff_secs = (2u64.saturating_pow(attempt.min(4))).min(15);
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
            }
            let _ = ev_tx
                .send((session_gen, ConnectEvent::Disconnected(None)))
                .await;
        });

        self.outbound_tx = Some(out_tx);
        self.cancel = Some(cancel);
        self.task = Some(task);
    }

    pub fn disconnect(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut guard) = self.lan_identity.write() {
            guard.enabled = false;
        }
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.outbound_tx = None;
        if let Some(t) = self.task.take() {
            t.abort();
        }
    }

    pub fn send(&self, msg: ConnectOutbound) {
        if let Some(tx) = &self.outbound_tx {
            let _ = tx.try_send(msg);
        }
    }
}

pub fn normalize_pair_key(raw: &str) -> String {
    raw.trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(32)
        .collect()
}

pub fn default_pc_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Windows PC".to_owned())
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Deserialize)]
struct PairResponse {
    pair_key: String,
}

pub async fn create_pair_key(server_url: String) -> Result<String, String> {
    let http_base = crate::rooms::client::normalize_http_base(&server_url)?;
    let url = format!("{http_base}/api/connect/pair");
    let resp = shared_http_client()
        .post(&url)
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server HTTP {}", resp.status().as_u16()));
    }
    let raw_text = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading server response: {e}"))?;
    let body: PairResponse =
        serde_json::from_str(&raw_text).map_err(|e| format!("Invalid server JSON: {e}"))?;
    Ok(normalize_pair_key(&body.pair_key))
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn build_connect_ws_url(
    server_url: &str,
    pair_key: &str,
    device_id: &str,
    device_name: &str,
    platform: &str,
) -> Result<String, String> {
    let trimmed = server_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Server URL is empty".to_owned());
    }
    let ws_base = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if trimmed.starts_with("wss://") || trimmed.starts_with("ws://") {
        trimmed.to_owned()
    } else {
        format!("wss://{trimmed}")
    };

    Ok(format!(
        "{ws_base}/ws/connect/{}?device_id={}&name={}&platform={}",
        percent_encode(pair_key),
        percent_encode(device_id),
        percent_encode(device_name),
        percent_encode(platform)
    ))
}

pub fn serialize_outbound(cmd: &ConnectOutbound) -> String {
    match cmd {
        ConnectOutbound::StateUpdate {
            playback,
            force_claim,
        } => serde_json::json!({
            "type": "STATE_UPDATE",
            "force_claim": force_claim,
            "playback": playback,
        })
        .to_string(),
        ConnectOutbound::TransferHere {
            target_device_id,
            auto_play,
            playback,
        } => {
            let mut obj = serde_json::Map::new();
            obj.insert("type".to_owned(), serde_json::json!("TRANSFER_HERE"));
            if let Some(id) = target_device_id {
                obj.insert("target_device_id".to_owned(), serde_json::json!(id));
            }
            if let Some(ap) = auto_play {
                obj.insert("auto_play".to_owned(), serde_json::json!(ap));
            }
            if let Some(pb) = playback {
                obj.insert("playback".to_owned(), serde_json::json!(pb));
            }
            serde_json::Value::Object(obj).to_string()
        }
        ConnectOutbound::Command {
            target_device_id,
            command,
            payload,
        } => serde_json::json!({
            "type": "COMMAND",
            "target_device_id": target_device_id,
            "command": command,
            "payload": payload,
        })
        .to_string(),
    }
}

pub fn parse_server_event(raw: &str) -> Option<ConnectEvent> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let ty = val.get("type")?.as_str()?;
    match ty {
        "CONNECT_STATE" => {
            let st: ConnectState = serde_json::from_value(val).ok()?;
            Some(ConnectEvent::State(st))
        }
        "PAUSE_HANDOFF" => Some(ConnectEvent::PauseHandoff {
            new_active_device_id: val
                .get("new_active_device_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned(),
            new_active_name: val
                .get("new_active_name")
                .and_then(|v| v.as_str())
                .unwrap_or("Remote Device")
                .to_owned(),
        }),
        "ACTIVATE_HANDOFF" => {
            let pb_val = val.get("playback")?.clone();
            let pb: ConnectPlayback = serde_json::from_value(pb_val).ok()?;
            Some(ConnectEvent::ActivateHandoff(pb))
        }
        "REMOTE_COMMAND" => Some(ConnectEvent::RemoteCommand {
            from_device_id: val
                .get("from_device_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned(),
            from_name: val
                .get("from_name")
                .and_then(|v| v.as_str())
                .unwrap_or("Remote")
                .to_owned(),
            command: val
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned(),
            payload: val
                .get("payload")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({})),
        }),
        "ERROR" => Some(ConnectEvent::Error(
            val.get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Connect error")
                .to_owned(),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_pair_keys_and_builds_ws_url() {
        assert_eq!(normalize_pair_key(" k7m2-9q4p "), "K7M2-9Q4P");
        let url = build_connect_ws_url(
            "https://sona-rooms-server.pupsik-153287919.workers.dev/",
            "K7M2-9Q4P",
            "pc_test",
            "My PC",
            "windows",
        )
        .expect("ws url");
        assert!(url.starts_with(
            "wss://sona-rooms-server.pupsik-153287919.workers.dev/ws/connect/K7M2-9Q4P?"
        ));
        assert!(url.contains("device_id=pc_test"));
        assert!(url.contains("platform=windows"));
    }

    #[test]
    fn parses_connect_state_and_remote_commands() {
        let state_json = serde_json::json!({
            "type": "CONNECT_STATE",
            "pair_key": "ABCD-1234",
            "active_device_id": "phone_1",
            "devices": [{
                "device_id": "phone_1",
                "name": "Galaxy S25 Ultra",
                "platform": "android",
                "volume": 0.75,
                "connected_at_ms": 100
            }],
            "playback": {
                "is_playing": true,
                "position_ms": 42000,
                "duration_ms": 180000,
                "volume": 0.75
            },
            "server_time_ms": 500
        })
        .to_string();
        match parse_server_event(&state_json) {
            Some(ConnectEvent::State(st)) => {
                assert_eq!(st.pair_key, "ABCD-1234");
                assert_eq!(st.active_device_id.as_deref(), Some("phone_1"));
                assert_eq!(st.devices.len(), 1);
                assert_eq!(st.playback.position_ms, 42000);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let cmd_json = serde_json::json!({
            "type": "REMOTE_COMMAND",
            "from_device_id": "phone_1",
            "from_name": "Galaxy S25 Ultra",
            "command": "SET_VOLUME",
            "payload": { "volume": 0.5 }
        })
        .to_string();
        match parse_server_event(&cmd_json) {
            Some(ConnectEvent::RemoteCommand {
                command, payload, ..
            }) => {
                assert_eq!(command, "SET_VOLUME");
                assert_eq!(payload["volume"], 0.5);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
