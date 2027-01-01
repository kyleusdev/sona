use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

use crate::connect::{ConnectEvent, normalize_pair_key, now_unix_ms};

/// UDP port used for zero-config Sona Connect Wi-Fi LAN discovery (Windows PC ⇄ Android).
pub const LAN_DISCOVERY_PORT: u16 = 41877;

/// IPv4 site-local multicast group used alongside subnet broadcast so discovery works
/// reliably across Wi-Fi routers and Windows Firewall configurations.
pub const LAN_MULTICAST_IP: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 77);

pub const LAN_PROTO: &str = "sona-lan-v2";
const BEACON_INTERVAL: Duration = Duration::from_millis(2_500);
const PEER_EXPIRE_SECS: u64 = 12;
const MAX_LAN_PEERS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanPeer {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    /// Non-reversible 12-hex SHA-256 fingerprint of the peer's pair key so devices on the same
    /// Wi-Fi can verify they already share a key without ever broadcasting raw `pair_key`s.
    pub pair_hint: String,
    pub ip: String,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct LanIdentity {
    pub device_id: String,
    pub name: String,
    pub pair_key: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanPacket {
    pub proto: String,
    pub kind: String, // "beacon" | "probe"
    pub device_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub platform: String,
    /// Non-reversible SHA-256 fingerprint (`pair_key_hint`) — raw pair_key is never broadcast.
    #[serde(default)]
    pub pair_hint: String,
}

/// Computes a non-reversible 12-char hex fingerprint of a normalized pair key for safe LAN
/// matching without exposing the secret `pair_key` on shared Wi-Fi networks.
pub fn pair_key_hint(pair_key: &str) -> String {
    let clean = normalize_pair_key(pair_key);
    if clean.replace('-', "").len() < 8 {
        return String::new();
    }
    let digest = crate::updater::sha256_hex(format!("sona-lan-v2:{clean}").as_bytes());
    digest.chars().take(12).collect()
}

/// Generates a CSPRNG random 8-character local pair key (`XXXX-XXXX`) without requiring a
/// network call.
pub fn generate_local_pair_key() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let bytes: [u8; 8] = rand::random();
    let mut out = String::with_capacity(9);
    for (i, &b) in bytes.iter().enumerate() {
        if i == 4 {
            out.push('-');
        }
        let idx = (b as usize) % ALPHABET.len();
        out.push(ALPHABET[idx] as char);
    }
    out
}

pub fn serialize_beacon(id: &LanIdentity, kind: &str) -> Option<Vec<u8>> {
    if !id.enabled || id.device_id.is_empty() || id.pair_key.replace('-', "").len() < 8 {
        return None;
    }
    let pkt = LanPacket {
        proto: LAN_PROTO.to_owned(),
        kind: kind.to_owned(),
        device_id: id.device_id.clone(),
        name: id.name.clone(),
        platform: "windows".to_owned(),
        pair_hint: pair_key_hint(&id.pair_key),
    };
    serde_json::to_vec(&pkt).ok()
}

pub fn parse_lan_packet(bytes: &[u8]) -> Option<LanPacket> {
    let pkt: LanPacket = serde_json::from_slice(bytes).ok()?;
    if pkt.proto != LAN_PROTO || pkt.device_id.trim().is_empty() {
        return None;
    }
    Some(pkt)
}

/// Spawns a lightweight background UDP broadcast + multicast discovery worker so Windows Sona
/// and Android Sona can discover nearby peers on the same Wi-Fi without broadcasting secret keys.
pub fn spawn_lan_worker(
    identity: Arc<RwLock<LanIdentity>>,
    event_tx: mpsc::Sender<(u64, ConnectEvent)>,
    generation_fn: Arc<dyn Fn() -> u64 + Send + Sync>,
) {
    tokio::spawn(async move {
        let socket = match bind_discovery_socket().await {
            Some(s) => s,
            None => return,
        };

        let broadcast_target =
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_DISCOVERY_PORT));
        let multicast_target =
            SocketAddr::V4(SocketAddrV4::new(LAN_MULTICAST_IP, LAN_DISCOVERY_PORT));

        // Send immediate startup beacon burst so already-open phones discover PC in <50ms
        send_identity_burst(&socket, &identity, broadcast_target, multicast_target).await;

        let mut interval = tokio::time::interval(BEACON_INTERVAL);
        interval.tick().await;
        let mut buf = [0u8; 1024];
        let mut peers: HashMap<String, (LanPeer, Instant)> = HashMap::new();
        let mut last_emitted: Vec<LanPeer> = Vec::new();

        loop {
            tokio::select! {
                _ = interval.tick() => {
                    send_identity_burst(&socket, &identity, broadcast_target, multicast_target).await;

                    // Expire silent LAN peers
                    let now = Instant::now();
                    let before = peers.len();
                    peers.retain(|_, (_, seen)| now.duration_since(*seen).as_secs() < PEER_EXPIRE_SECS);
                    if peers.len() != before {
                        emit_peers_if_changed(&peers, &mut last_emitted, &event_tx, &generation_fn).await;
                    }
                }
                recv = socket.recv_from(&mut buf) => {
                    let Ok((n, src)) = recv else { continue };
                    let Some(pkt) = parse_lan_packet(&buf[..n]) else { continue };

                    let my_id = identity.read().ok().map(|g| g.device_id.clone()).unwrap_or_default();
                    if pkt.device_id == my_id {
                        continue;
                    }

                    // Reply immediately (unicast) with non-secret presence beacon when probed.
                    if pkt.kind == "probe" {
                        let reply = identity
                            .read()
                            .ok()
                            .and_then(|g| serialize_beacon(&g, "beacon"));
                        if let Some(bytes) = reply {
                            let _ = socket.send_to(&bytes, src).await;
                        }
                    }

                    let device_id: String = pkt.device_id.trim().chars().take(64).collect();
                    if device_id.is_empty() {
                        continue;
                    }
                    // Bound LAN peer map to prevent memory exhaustion from UDP floods.
                    if !peers.contains_key(&device_id) && peers.len() >= MAX_LAN_PEERS {
                        continue;
                    }
                    let clean_hint: String = pkt
                        .pair_hint
                        .trim()
                        .chars()
                        .filter(|c| c.is_ascii_hexdigit())
                        .take(16)
                        .collect();
                    let peer = LanPeer {
                        device_id: device_id.clone(),
                        name: if pkt.name.trim().is_empty() {
                            "Sona Device".to_owned()
                        } else {
                            pkt.name.trim().chars().take(40).collect()
                        },
                        platform: if pkt.platform.trim().is_empty() {
                            "other".to_owned()
                        } else {
                            pkt.platform.trim().to_lowercase().chars().take(16).collect()
                        },
                        pair_hint: clean_hint,
                        ip: src.ip().to_string(),
                        last_seen_ms: now_unix_ms(),
                    };
                    peers.insert(device_id, (peer, Instant::now()));
                    emit_peers_if_changed(&peers, &mut last_emitted, &event_tx, &generation_fn).await;
                }
            }
        }
    });
}

async fn bind_discovery_socket() -> Option<UdpSocket> {
    let sock = match UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::UNSPECIFIED,
        LAN_DISCOVERY_PORT,
    )))
    .await
    {
        Ok(s) => s,
        Err(_) => UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))
            .await
            .ok()?,
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.join_multicast_v4(LAN_MULTICAST_IP, Ipv4Addr::UNSPECIFIED);
    Some(sock)
}

async fn send_identity_burst(
    socket: &UdpSocket,
    identity: &Arc<RwLock<LanIdentity>>,
    broadcast_target: SocketAddr,
    multicast_target: SocketAddr,
) {
    let payload = identity
        .read()
        .ok()
        .and_then(|g| serialize_beacon(&g, "beacon"));
    if let Some(bytes) = payload {
        let _ = socket.send_to(&bytes, broadcast_target).await;
        let _ = socket.send_to(&bytes, multicast_target).await;
    }
}

async fn emit_peers_if_changed(
    peers: &HashMap<String, (LanPeer, Instant)>,
    last_emitted: &mut Vec<LanPeer>,
    event_tx: &mpsc::Sender<(u64, ConnectEvent)>,
    generation_fn: &Arc<dyn Fn() -> u64 + Send + Sync>,
) {
    let mut list: Vec<LanPeer> = peers.values().map(|(p, _)| p.clone()).collect();
    list.sort_by(|a, b| a.device_id.cmp(&b.device_id));
    let same = list.len() == last_emitted.len()
        && list.iter().zip(last_emitted.iter()).all(|(a, b)| {
            a.device_id == b.device_id && a.pair_hint == b.pair_hint && a.name == b.name
        });
    if !same {
        *last_emitted = list.clone();
        let _ = event_tx.try_send((generation_fn(), ConnectEvent::LanPeers(list)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_local_pair_key_and_roundtrips_beacon_without_leaking_key() {
        let key = generate_local_pair_key();
        assert_eq!(key.len(), 9);
        assert_eq!(key.as_bytes()[4], b'-');

        let id = LanIdentity {
            device_id: "pc_test".to_owned(),
            name: "My PC".to_owned(),
            pair_key: key.clone(),
            enabled: true,
        };
        let bytes = serialize_beacon(&id, "beacon").expect("beacon bytes");
        let raw_json = std::str::from_utf8(&bytes).unwrap();
        assert!(
            !raw_json.contains(&key),
            "beacon must never broadcast raw pair_key"
        );
        let parsed = parse_lan_packet(&bytes).expect("parsed packet");
        assert_eq!(parsed.proto, LAN_PROTO);
        assert_eq!(parsed.device_id, "pc_test");
        assert_eq!(parsed.pair_hint, pair_key_hint(&key));
        assert_eq!(parsed.platform, "windows");
    }
}
