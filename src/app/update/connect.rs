use std::time::{Duration, Instant};

use iced::Task;

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::audio::commands::{AudioCommand, PlaybackState, RepeatMode};
use crate::connect::{
    self, ConnectEvent, ConnectOutbound, ConnectPlayback, normalize_pair_key, now_unix_ms,
};
use crate::rooms::RoomTrack;

use super::{playback, update};

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        Message::ToggleConnectModal => {
            let now = Instant::now();
            state.anim.now = now;
            state.connect_open = !state.connect_open;
            state.anim.connect_modal.go_mut(state.connect_open, now);
            if state.connect_open {
                state.eq_open = false;
                state.rooms_open = false;
                state.anim.eq_modal.go_mut(false, now);
                state.anim.rooms_modal.go_mut(false, now);
            }
            Task::none()
        }
        Message::ConnectPairKeyInputChanged(val) => {
            state.connect.pair_key_input = normalize_pair_key(&val);
            Task::none()
        }
        Message::ConnectDeviceNameChanged(val) => {
            state.connect.device_name_input = val.chars().take(32).collect();
            state.config.connect.device_name = state.connect.device_name_input.clone();
            state.config.save_in_background();
            Task::none()
        }
        Message::ConnectGeneratePairKey => {
            state.connect.connecting = true;
            state.connect.error = None;
            let url = state.config.rooms.server_url.clone();
            Task::perform(
                connect::create_pair_key(url),
                Message::ConnectPairKeyGenerated,
            )
        }
        Message::ConnectPairKeyGenerated(res) => match res {
            Ok(key) => {
                state.connect.pair_key_input = key.clone();
                start_connect(state, key);
                let lang = state.lang();
                state.show_toast(
                    t(
                        lang,
                        "Ключ Sona Connect создан — введи его на телефоне",
                        "Sona Connect key ready — enter it on your phone",
                    ),
                    false,
                );
                Task::none()
            }
            Err(err) => {
                state.connect.connecting = false;
                state.connect.error = Some(err);
                Task::none()
            }
        },
        Message::ConnectJoinClicked => {
            let key = normalize_pair_key(&state.connect.pair_key_input);
            if key.replace('-', "").len() < 4 {
                state.connect.error = Some(
                    t(
                        state.lang(),
                        "Введите ключ привязки (минимум 4 символа)",
                        "Enter a pair key (at least 4 chars)",
                    )
                    .to_owned(),
                );
                return Task::none();
            }
            start_connect(state, key);
            Task::none()
        }
        Message::ConnectJoinLanPeer(pair_key) => {
            start_connect(state, pair_key);
            Task::none()
        }
        Message::ToggleConnectManualKey => {
            let now = Instant::now();
            state.anim.now = now;
            state.connect.show_manual_key = !state.connect.show_manual_key;
            state
                .anim
                .connect_manual_key
                .go_mut(state.connect.show_manual_key, now);
            Task::none()
        }
        Message::ConnectDisconnectClicked => {
            state.connect_client.disconnect();
            state.connect.connected = false;
            state.connect.connecting = false;
            state.connect.state = None;
            state.connect.error = None;
            state.config.connect.auto_connect = false;
            state.config.save_in_background();
            Task::none()
        }
        Message::ConnectCopyKey => {
            if let Some(st) = &state.connect.state {
                let code = st.pair_key.clone();
                state.show_toast(
                    t(
                        state.lang(),
                        "Ключ Sona Connect скопирован",
                        "Sona Connect key copied",
                    ),
                    false,
                );
                return iced::clipboard::write(code);
            }
            Task::none()
        }
        Message::ConnectTransferToDevice(target_device_id) => {
            if state.connect.connected {
                let transferring_away = target_device_id != state.connect_client.device_id();
                let fallback_pb = if transferring_away && state.queue.current.is_some() {
                    push_local_state_if_active(state, true);
                    build_local_connect_snapshot(state)
                } else {
                    None
                };
                state.connect_client.send(ConnectOutbound::TransferHere {
                    target_device_id: Some(target_device_id),
                    auto_play: Some(true),
                    playback: fallback_pb,
                });
            }
            Task::none()
        }
        Message::ConnectRemoteCommand(command) => {
            if state.connect.connected {
                state.connect_client.send(ConnectOutbound::Command {
                    target_device_id: None,
                    command,
                    payload: serde_json::json!({}),
                });
            }
            Task::none()
        }
        Message::ConnectRemoteVolume(vol) => {
            let clamped = vol.clamp(0.0, 1.0);
            if let Some(st) = &mut state.connect.state {
                st.playback.volume = clamped;
            }
            if state.connect.connected {
                state.connect_client.send(ConnectOutbound::Command {
                    target_device_id: None,
                    command: "SET_VOLUME".to_owned(),
                    payload: serde_json::json!({ "volume": clamped }),
                });
            }
            Task::none()
        }
        Message::ConnectEvent(session_gen, ev) => {
            if let ConnectEvent::LanPeers(peers) = ev {
                state.connect.lan_peers = peers;
                return Task::none();
            }
            if session_gen != state.connect_client.generation() {
                return Task::none();
            }
            handle_event(state, ev)
        }
        _ => Task::none(),
    }
}

pub(super) fn start_connect(state: &mut AppState, pair_key: String) {
    let clean = normalize_pair_key(&pair_key);
    let device_name = state
        .connect
        .device_name_input
        .trim()
        .to_owned()
        .if_empty_else(connect::default_pc_name);
    state.connect.pair_key_input = clean.clone();
    state.connect.device_name_input = device_name.clone();
    state.connect.connecting = true;
    state.connect.error = None;

    state.config.connect.pair_key = clean.clone();
    state.config.connect.device_name = device_name.clone();
    state.config.connect.auto_connect = true;
    state.config.save_in_background();

    state
        .connect_client
        .connect(state.config.rooms.server_url.clone(), clean, device_name);
}

fn handle_event(state: &mut AppState, event: ConnectEvent) -> Task<Message> {
    let lang = state.lang();
    match event {
        ConnectEvent::Connected => {
            state.connect.connected = true;
            state.connect.connecting = false;
            state.connect.error = None;
            // Push current track state on connect (even if paused) so transferring PC -> Phone works immediately
            if state.queue.current.is_some() {
                push_local_state_if_active(state, true);
            }
            Task::none()
        }
        ConnectEvent::State(st) => {
            state.connect.connected = true;
            state.connect.connecting = false;
            state.connect.error = None;

            // Instant Spotify-speed Phone -> PC handoff: whenever the phone is actively playing
            // a track, silently pre-cache that track (+ next track) onto PC disk right away so
            // switching playback to PC starts in ~50-100 ms with zero download wait!
            let my_id = state.connect_client.device_id();
            let remote_active = st.active_device_id.as_deref().is_some_and(|id| id != my_id);
            if remote_active
                && let Some(ref remote_tr) = st.playback.track
                && state.connect.last_prewarmed_track_id.as_deref()
                    != Some(remote_tr.video_id.as_str())
            {
                state.connect.last_prewarmed_track_id = Some(remote_tr.video_id.clone());
                let mut sources = Vec::new();
                sources.push(remote_tr.to_track().source);
                for q_tr in st
                    .playback
                    .queue
                    .iter()
                    .filter(|t| t.video_id != remote_tr.video_id)
                    .take(1)
                {
                    sources.push(q_tr.to_track().source);
                }
                state.stream_resolver.prefetch_queue(sources);
            }

            state.connect.state = Some(st);
            Task::none()
        }
        ConnectEvent::PauseHandoff {
            new_active_name, ..
        } => {
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Pause);
            }
            state.player.playback_state = PlaybackState::Paused;
            let msg = if lang.is_en() {
                format!("Playback moved to {new_active_name}")
            } else {
                format!("Звук переключён на {new_active_name}")
            };
            state.show_toast(msg, false);
            Task::none()
        }
        ConnectEvent::ActivateHandoff(pb) => {
            let Some(ref rt) = pb.track else {
                return Task::none();
            };
            let track = rt.to_track();
            let queue_tracks: Vec<_> = if !pb.queue.is_empty() {
                pb.queue.iter().map(RoomTrack::to_track).collect()
            } else {
                vec![track.clone()]
            };
            let start_idx = queue_tracks
                .iter()
                .position(|t| t.id == track.id)
                .unwrap_or(0);
            state.queue.set_shuffle(pb.shuffle);
            state.queue.repeat = match pb.repeat.as_str() {
                "all" => RepeatMode::All,
                "one" => RepeatMode::One,
                _ => RepeatMode::Off,
            };
            state.queue.play_list(queue_tracks, start_idx);
            state.pending_restore_seek_ms = Some(pb.position_ms);
            let task = playback::dispatch_play_track_inner(state, track, false, true);
            if !pb.is_playing {
                if let Some(engine) = &state.audio_engine {
                    let _ = engine.try_send(AudioCommand::Pause);
                }
                state.player.playback_state = PlaybackState::Paused;
            }
            state.show_toast(
                t(
                    lang,
                    "Воспроизведение перенесено на этот ПК",
                    "Playback transferred to this PC",
                ),
                false,
            );
            task
        }
        ConnectEvent::RemoteCommand {
            command, payload, ..
        } => apply_remote_command(state, &command, &payload),
        ConnectEvent::Error(err) => {
            state.connect.connecting = false;
            state.connect.error = Some(err);
            Task::none()
        }
        ConnectEvent::Disconnected(reason) => {
            state.connect.connected = false;
            state.connect.connecting = false;
            if let Some(r) = reason {
                state.connect.error = Some(r);
            }
            Task::none()
        }
        ConnectEvent::LanPeers(peers) => {
            state.connect.lan_peers = peers;
            Task::none()
        }
    }
}

fn apply_remote_command(
    state: &mut AppState,
    command: &str,
    payload: &serde_json::Value,
) -> Task<Message> {
    match command {
        "PLAY" => {
            if !state.player.playback_state.is_playing() {
                update(state, Message::TogglePlayPause)
            } else {
                Task::none()
            }
        }
        "PAUSE" => {
            if state.player.playback_state.is_playing() {
                update(state, Message::TogglePlayPause)
            } else {
                Task::none()
            }
        }
        "TOGGLE" => update(state, Message::TogglePlayPause),
        "NEXT" => update(state, Message::NextTrack),
        "PREV" => update(state, Message::PreviousTrack),
        "SEEK" => {
            let pos = payload
                .get("position_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            update(state, Message::SeekTo(Duration::from_millis(pos)))
        }
        "SET_VOLUME" => {
            if let Some(v) = payload.get("volume").and_then(|v| v.as_f64()) {
                update(state, Message::VolumeChanged((v as f32).clamp(0.0, 1.0)))
            } else {
                Task::none()
            }
        }
        "SET_SHUFFLE" => {
            let desired = payload
                .get("enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(!state.queue.shuffle);
            if desired != state.queue.shuffle {
                update(state, Message::ToggleShuffle)
            } else {
                Task::none()
            }
        }
        "CYCLE_REPEAT" => update(state, Message::CycleRepeat),
        "PLAY_TRACK" => {
            let Some(track_val) = payload.get("track") else {
                return Task::none();
            };
            let Ok(rt) = serde_json::from_value::<RoomTrack>(track_val.clone()) else {
                return Task::none();
            };
            let track = rt.to_track();
            let queue_tracks: Vec<_> = payload
                .get("queue")
                .and_then(|q| serde_json::from_value::<Vec<RoomTrack>>(q.clone()).ok())
                .map(|list| list.iter().map(RoomTrack::to_track).collect())
                .filter(|v: &Vec<_>| !v.is_empty())
                .unwrap_or_else(|| vec![track.clone()]);
            let idx = queue_tracks
                .iter()
                .position(|t| t.id == track.id)
                .unwrap_or(0);
            state.queue.play_list(queue_tracks, idx);
            let t = playback::dispatch_play_track(state, track);
            push_local_state_if_active(state, true);
            t
        }
        _ => Task::none(),
    }
}

fn build_local_connect_snapshot(state: &AppState) -> Option<ConnectPlayback> {
    let track = state
        .queue
        .current
        .as_ref()
        .filter(|t| {
            !matches!(
                t.resolved_source(),
                crate::ytm::models::TrackSource::LocalFile { .. }
            )
        })
        .map(RoomTrack::from_track);
    let mut queue = Vec::new();
    if let Some(ref cur) = track {
        queue.push(cur.clone());
    }
    for tr in state
        .queue
        .up_next
        .iter()
        .filter(|t| {
            !matches!(
                t.resolved_source(),
                crate::ytm::models::TrackSource::LocalFile { .. }
            )
        })
        .take(59)
    {
        queue.push(RoomTrack::from_track(tr));
    }

    let repeat = match state.queue.repeat {
        RepeatMode::Off => "off",
        RepeatMode::All => "all",
        RepeatMode::One => "one",
    }
    .to_owned();

    Some(ConnectPlayback {
        track,
        queue,
        queue_index: 0,
        is_playing: state.player.playback_state.is_playing(),
        position_ms: state.player.position.as_millis() as u64,
        duration_ms: state
            .player
            .duration
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
        shuffle: state.queue.shuffle,
        repeat,
        volume: if state.player.muted {
            0.0
        } else {
            state.player.volume
        },
        updated_at_ms: now_unix_ms(),
    })
}

/// Publishes the desktop player's live snapshot to `ConnectHub` when connected and either
/// active or starting playback (rate-limited to 3s on periodic ticks, instant when `force = true`).
pub(super) fn push_local_state_if_active(state: &mut AppState, force: bool) {
    if !state.connect.connected || !state.connect_client.is_active() {
        return;
    }

    let my_id = state.connect_client.device_id();
    let is_playing = state.player.playback_state.is_playing();
    let is_active = state
        .connect
        .state
        .as_ref()
        .and_then(|st| st.active_device_id.as_deref())
        .is_none_or(|id| id == my_id);

    // Don't steal active device unless we are already active OR locally started playing
    if !is_active && !is_playing {
        return;
    }

    let now = Instant::now();
    if !force
        && state
            .connect
            .last_push_at
            .is_some_and(|prev| now.duration_since(prev) < Duration::from_secs(3))
    {
        return;
    }
    state.connect.last_push_at = Some(now);

    if let Some(snapshot) = build_local_connect_snapshot(state) {
        state.connect_client.send(ConnectOutbound::StateUpdate {
            playback: snapshot,
            force_claim: force && is_playing,
        });
    }
}

trait StringExt {
    fn if_empty_else(self, f: impl FnOnce() -> String) -> String;
}

impl StringExt for String {
    fn if_empty_else(self, f: impl FnOnce() -> String) -> String {
        if self.is_empty() { f() } else { self }
    }
}
