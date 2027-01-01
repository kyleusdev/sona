use std::time::{Duration, Instant};

use iced::Task;

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, PendingRoomPlayback, RoomPillSummary, RoomTab};
use crate::audio::commands::{AudioCommand, PlaybackState};
use crate::rooms::{
    self, DriftDecision, MemberStatus, RoomCommand, RoomConnectOptions, RoomEvent,
    RoomPlaybackState, RoomState, RoomTrack,
};
use crate::ytm::models::TrackSource;

use super::{playback, search_library};

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        Message::RoomDisplayNameChanged(val) => {
            state.room.display_name_input = val;
            Task::none()
        }
        Message::RoomNameChanged(val) => {
            state.room.room_name_input = val;
            Task::none()
        }
        Message::RoomServerUrlChanged(val) => {
            state.room.server_url_input = val;
            Task::none()
        }
        Message::RoomJoinCodeChanged(val) => {
            state.room.join_code_input = val.to_uppercase();
            Task::none()
        }
        Message::RoomTabSelected(tab) => {
            state.room.active_tab = tab;
            let idx = match tab {
                RoomTab::Queue => 0.0,
                RoomTab::Chat => 1.0,
                RoomTab::Participants => 2.0,
            };
            state.anim.room_tab_pill.set_target(idx);
            Task::none()
        }
        Message::ToggleRoomSettings => {
            let now = Instant::now();
            state.anim.now = now;
            state.room.settings_open = !state.room.settings_open;
            state
                .anim
                .room_settings
                .go_mut(state.room.settings_open, now);
            Task::none()
        }
        Message::ToggleRoomServerConfig => {
            let now = Instant::now();
            state.anim.now = now;
            state.room.server_expanded = !state.room.server_expanded;
            state
                .anim
                .room_server_config
                .go_mut(state.room.server_expanded, now);
            Task::none()
        }
        Message::RoomAddTrackToQueue(track) => {
            state.context_menu = None;
            let lang = state.lang();
            if matches!(track.resolved_source(), TrackSource::LocalFile { .. })
                && state.room.state.is_some()
            {
                state.show_toast(
                    t(
                        lang,
                        "Локальный файл недоступен другим участникам",
                        "Local files cannot be shared with other room members",
                    ),
                    true,
                );
                return Task::none();
            }
            if state.room.state.is_some() {
                state.rooms_client.send(RoomCommand::QueueAdd {
                    track: RoomTrack::from_track(&track),
                });
            } else {
                state.queue.add_to_queue(track);
                state.show_toast(
                    t(lang, "Трек добавлен в очередь", "Added track to queue"),
                    false,
                );
            }
            Task::none()
        }
        Message::RoomPlayQueueItem(idx) => {
            if let Some(st) = &state.room.state
                && let Some(item) = st.queue.get(idx)
                && state.room.can_broadcast()
            {
                state.rooms_client.send(RoomCommand::QueuePlayNow {
                    item_id: item.item_id.clone(),
                    index: Some(idx),
                });
            }
            Task::none()
        }
        Message::RoomRemoveQueueIndex(idx) => {
            if let Some(st) = &state.room.state
                && let Some(item) = st.queue.get(idx)
            {
                state.rooms_client.send(RoomCommand::QueueRemove {
                    item_id: item.item_id.clone(),
                    index: Some(idx),
                });
            }
            Task::none()
        }
        Message::RoomMoveQueueItem { from, to } => {
            if let Some(st) = &state.room.state
                && let Some(item) = st.queue.get(from)
                && to < st.queue.len()
                && from != to
            {
                state.rooms_client.send(RoomCommand::QueueMove {
                    item_id: item.item_id.clone(),
                    from: Some(from),
                    to,
                });
            }
            Task::none()
        }
        Message::RoomClearQueue => {
            if state.room.state.is_some() && !state.room.connecting {
                state.rooms_client.send(RoomCommand::QueueClear);
            }
            Task::none()
        }
        Message::RoomTransferHost(target_member_id) => {
            if state.room.is_local_host() && !state.room.connecting {
                state
                    .rooms_client
                    .send(RoomCommand::TransferHost { target_member_id });
            }
            Task::none()
        }
        Message::RoomCreateClicked => {
            persist_room_inputs(state);
            state.rooms_client.disconnect(false);
            clear_room_session(state, None);
            state.room.connecting = true;
            state.room.error = None;
            let url = state.room.server_url_input.clone();
            Task::perform(rooms::create_room(url), Message::RoomCreated)
        }
        Message::RoomCreated(res) => match res {
            Ok(code) => {
                if !state.room.connecting {
                    return Task::none();
                }
                state.room.join_code_input = code.clone();
                let room_name = {
                    let trimmed = state.room.room_name_input.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                };
                state.rooms_client.connect_with_options(
                    state.room.server_url_input.clone(),
                    code,
                    state.room.display_name_input.clone(),
                    RoomConnectOptions {
                        room_name,
                        collaborative: Some(state.config.rooms.collaborative),
                        allow_guest_queue: Some(state.room.allow_guest_queue),
                        avatar_color: None,
                        client_id: None,
                    },
                );
                Task::none()
            }
            Err(err) => {
                state.room.connecting = false;
                state.room.error = Some(err);
                Task::none()
            }
        },
        Message::RoomJoinClicked => {
            let code = rooms::normalize_room_code(&state.room.join_code_input);
            if code.len() < 3 {
                state.room.error = Some(
                    t(
                        state.lang(),
                        "Введите корректный код комнаты (например, RYK-492).",
                        "Enter a valid room code (e.g. RYK-492).",
                    )
                    .to_owned(),
                );
                return Task::none();
            }
            persist_room_inputs(state);
            state.rooms_client.disconnect(false);
            clear_room_session(state, None);
            state.room.connecting = true;
            state.room.error = None;
            state.rooms_client.connect_with_options(
                state.room.server_url_input.clone(),
                code,
                state.room.display_name_input.clone(),
                RoomConnectOptions::default(),
            );
            Task::none()
        }
        Message::RoomCancelConnect => {
            state.rooms_client.disconnect(false);
            clear_room_session(state, None);
            Task::none()
        }
        Message::RoomLeaveClicked => {
            state.rooms_client.disconnect(true);
            clear_room_session(state, None);
            Task::none()
        }
        Message::RoomCloseClicked => {
            state.rooms_client.send(RoomCommand::CloseRoom);
            Task::none()
        }
        Message::RoomSyncRequest => {
            state.rooms_client.send(RoomCommand::SyncRequest);
            Task::none()
        }
        Message::RoomCopyCode => {
            if let Some(st) = &state.room.state {
                let code = st.room_code.clone();
                state.room.copied_feedback = true;
                state.show_toast(
                    if state.lang().is_en() {
                        format!("Copied room code {code}")
                    } else {
                        format!("Код комнаты {code} скопирован")
                    },
                    false,
                );
                return iced::clipboard::write(code);
            }
            Task::none()
        }
        Message::RoomToggleCollaborative(enabled) => {
            if state.room.state.is_some() && !state.room.is_local_host() {
                return Task::none();
            }
            state.config.rooms.collaborative = enabled;
            if let Some(st) = &mut state.room.state {
                st.settings.collaborative = enabled;
            }
            state.config.save_in_background();
            state.rooms_client.send(RoomCommand::UpdateSettings {
                collaborative: Some(enabled),
                allow_guest_queue: None,
                room_name: None,
            });
            Task::none()
        }
        Message::RoomToggleGuestQueue(enabled) => {
            if state.room.state.is_some() && !state.room.is_local_host() {
                return Task::none();
            }
            state.room.allow_guest_queue = enabled;
            if let Some(st) = &mut state.room.state {
                st.settings.allow_guest_queue = enabled;
            }
            state.rooms_client.send(RoomCommand::UpdateSettings {
                collaborative: None,
                allow_guest_queue: Some(enabled),
                room_name: None,
            });
            Task::none()
        }
        Message::RoomChatInputChanged(val) => {
            state.room.chat_input = val;
            Task::none()
        }
        Message::RoomChatSubmit => {
            if state.room.connecting {
                return Task::none();
            }
            let text = state.room.chat_input.trim().to_owned();
            if !text.is_empty() {
                state.room.chat_input.clear();
                state.rooms_client.send(RoomCommand::ChatSend { text });
            }
            Task::none()
        }
        Message::RoomReaction(label) => {
            if !state.room.connecting && state.room.state.is_some() {
                state.rooms_client.send(RoomCommand::Reaction {
                    emoji: label.to_owned(),
                });
            }
            Task::none()
        }
        Message::RoomEvent(generation, event) => {
            if state.rooms_client.generation() == generation {
                handle_room_event(state, event)
            } else {
                Task::none()
            }
        }
        _ => Task::none(),
    }
}

fn persist_room_inputs(state: &mut AppState) {
    let name = state.room.display_name_input.trim();
    state.config.rooms.display_name = if name.is_empty() {
        "Listener".to_owned()
    } else {
        name.to_owned()
    };
    state.config.rooms.server_url = state.room.server_url_input.trim().to_owned();
    state.config.save_in_background();
}

pub(super) fn advance_shared_queue(state: &AppState) -> bool {
    let Some(st) = &state.room.state else {
        return false;
    };
    let Some(queue_revision) = st.queue_revision else {
        return false;
    };
    if let Some(head) = st.queue.first()
        && state.room.can_broadcast()
    {
        state.rooms_client.send(RoomCommand::QueueAdvance {
            revision: st.playback.revision,
            queue_revision,
            expected_item_id: head.item_id.clone().or_else(|| Some(head.video_id.clone())),
        });
        return true;
    }
    false
}

pub(super) fn report_listening_status(state: &mut AppState) {
    if state.room.connecting
        || !state
            .room
            .state
            .as_ref()
            .is_some_and(|st| st.queue_revision.is_some())
    {
        return;
    }
    let status = match state.player.playback_state {
        PlaybackState::Playing => MemberStatus::Playing,
        PlaybackState::Loading | PlaybackState::Buffering => MemberStatus::Buffering,
        PlaybackState::Paused => MemberStatus::Paused,
        PlaybackState::Stopped => MemberStatus::Idle,
    };
    let video_id = state
        .queue
        .current
        .as_ref()
        .filter(|_| status == MemberStatus::Playing)
        .map(|t| t.id.clone());
    let next_sig = (video_id.clone(), status);
    if state.room.last_reported_status.as_ref() == Some(&next_sig) {
        return;
    }
    state.room.last_reported_status = Some(next_sig);
    state.rooms_client.send(RoomCommand::ListeningStatus {
        video_id,
        status: Some(status),
    });
}

fn clear_room_session(state: &mut AppState, error: Option<String>) {
    let restore_speed = state.room.solo_speed.take().unwrap_or(1.0);
    if let Some(engine) = &state.audio_engine
        && (state.player.playback_speed - restore_speed).abs() > 0.005
    {
        let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(restore_speed));
    }
    state.room.connecting = false;
    state.room.error = error;
    state.room.member_id = None;
    state.room.state = None;
    state.room.chat_messages.clear();
    state.room.reactions.clear();
    state.room.clock_offset_ms = 0;
    state.room.rtt_ms = None;
    state.room.copied_feedback = false;
    state.room.pending_playback = None;
    state.room.drift_controller.reset();
    state.room.last_drift_check_at = None;
    state.room.last_reported_status = None;
    state.room_pill_status = None;
    playback::clear_prepared_next_audio(state);
}

fn handle_room_event(state: &mut AppState, event: RoomEvent) -> Task<Message> {
    match event {
        RoomEvent::Connected {
            room_code,
            member_id,
            server_time_ms,
        } => {
            state.room.connecting = false;
            state.room.error = None;
            state.room.last_reported_status = None;
            if let Some(srv_ms) = server_time_ms
                && state.room.rtt_ms.is_none()
            {
                state.room.clock_offset_ms = srv_ms.saturating_sub(rooms::now_unix_ms());
            }
            if !member_id.is_empty() {
                state.room.member_id = Some(member_id);
            }
            state.room_pill_status = Some(RoomPillSummary {
                code: room_code.clone(),
                member_count: 1,
            });
            state.show_toast(
                if state.lang().is_en() {
                    format!("Connected to room {room_code}")
                } else {
                    format!("Подключено к комнате {room_code}")
                },
                false,
            );
            Task::none()
        }
        RoomEvent::Reconnecting {
            attempt,
            delay_secs,
        } => {
            state.room.connecting = true;
            state.room.rtt_ms = None;
            state.room.pending_playback = None;
            state.room.last_reported_status = None;
            state.room.drift_controller.reset();
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
            }
            state.show_toast(
                if state.lang().is_en() {
                    format!("Reconnecting to room (attempt {attempt}, {delay_secs}s)...")
                } else {
                    format!("Переподключение к комнате (попытка {attempt}, {delay_secs}с)...")
                },
                false,
            );
            Task::none()
        }
        RoomEvent::StateSync(room_state) => apply_room_state_sync(state, room_state),
        RoomEvent::PlaybackSync(playback) => apply_room_playback_sync(state, &playback),
        RoomEvent::QueueUpdated(queue, revision) => {
            let mut changed_head = false;
            let covers = queue
                .iter()
                .take(16)
                .filter_map(|rt| rt.cover_url.clone())
                .collect();
            if let Some(st) = &mut state.room.state {
                changed_head = !st.queue.iter().take(3).eq(queue.iter().take(3));
                st.queue = queue;
                st.queue_revision = revision;
            }
            let prep = if changed_head {
                playback::prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            };
            Task::batch([prep, search_library::prefetch_images_task(state, covers)])
        }
        RoomEvent::ParticipantList(members) => {
            let count = members.len().max(1);
            if let Some(st) = &mut state.room.state {
                st.members = members;
            }
            if let Some(pill) = &mut state.room_pill_status {
                pill.member_count = count;
            }
            Task::none()
        }
        RoomEvent::HostChanged { host_id, host_name } => {
            if let Some(st) = &mut state.room.state {
                st.host_id = host_id.clone();
                for m in &mut st.members {
                    m.is_host = host_id.as_deref() == Some(m.id.as_str());
                }
            }
            if let Some(name) = host_name {
                state.show_toast(
                    if state.lang().is_en() {
                        format!("{name} is now the room host")
                    } else {
                        format!("{name} теперь ведущий комнаты")
                    },
                    false,
                );
            }
            Task::none()
        }
        RoomEvent::ChatMessage(msg) => {
            state.room.chat_messages.push(msg);
            if state.room.chat_messages.len() > 150 {
                let excess = state.room.chat_messages.len() - 150;
                state.room.chat_messages.drain(0..excess);
            }
            Task::none()
        }
        RoomEvent::Reaction(reaction) => {
            state.room.reactions.push((reaction, Instant::now()));
            if state.room.reactions.len() > 12 {
                let excess = state.room.reactions.len() - 12;
                state.room.reactions.drain(0..excess);
            }
            Task::none()
        }
        RoomEvent::ClockSync { offset_ms, rtt_ms } => {
            state.room.clock_offset_ms = offset_ms;
            state.room.rtt_ms = Some(rtt_ms);
            if !state.room.connecting
                && let Some(pb) = state.room.state.as_ref().map(|st| st.playback.clone())
            {
                return apply_room_playback_sync(state, &pb);
            }
            Task::none()
        }
        RoomEvent::MemberJoined(member) => {
            state.show_toast(
                if state.lang().is_en() {
                    format!("{} joined the room", member.name)
                } else {
                    format!("{} вошёл в комнату", member.name)
                },
                false,
            );
            Task::none()
        }
        RoomEvent::MemberLeft { name } => {
            state.show_toast(
                if state.lang().is_en() {
                    format!("{name} left the room")
                } else {
                    format!("{name} покинул комнату")
                },
                false,
            );
            Task::none()
        }
        RoomEvent::RoomClosed { reason } => {
            clear_room_session(state, Some(reason.clone()));
            state.show_toast(reason, false);
            Task::none()
        }
        RoomEvent::ServerError { message, .. } => {
            state.show_toast(message, true);
            Task::none()
        }
        RoomEvent::Disconnected { reason } => {
            let was_connected = state.room.state.is_some();
            clear_room_session(state, reason.clone());
            if was_connected && let Some(msg) = reason {
                state.show_toast(msg, false);
            }
            Task::none()
        }
    }
}

fn apply_room_state_sync(state: &mut AppState, room_state: RoomState) -> Task<Message> {
    let was_first_sync = state.room.state.is_none();
    if was_first_sync {
        state.wave_observation = None;
        state.playing_wave = false;
        state.refill_seq = None;
        playback::clear_prepared_next_audio(state);
        if state.player.playback_speed != 1.0
            && let Some(engine) = &state.audio_engine
        {
            state.room.solo_speed = Some(state.player.playback_speed);
            let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
        }
    }
    if let Some(ref synced_name) = room_state.room_name
        && !synced_name.trim().is_empty()
    {
        state.room.room_name_input = synced_name.clone();
    }
    if !room_state.chat_history.is_empty() && state.room.chat_messages.is_empty() {
        state.room.chat_messages = room_state.chat_history.clone();
    }
    state.room_pill_status = Some(RoomPillSummary {
        code: room_state.room_code.clone(),
        member_count: room_state.members.len().max(1),
    });
    let playback_state = room_state.playback.clone();
    let mut covers: Vec<String> = room_state
        .queue
        .iter()
        .take(16)
        .filter_map(|rt| rt.cover_url.clone())
        .collect();
    if let Some(curr_cover) = playback_state
        .current_track
        .as_ref()
        .and_then(|t| t.cover_url.clone())
    {
        covers.push(curr_cover);
    }
    state.room.state = Some(room_state);

    let task =
        if was_first_sync && playback_state.current_track.is_none() && state.room.is_local_host() {
            if let Some(curr) = &state.queue.current
                && !matches!(curr.resolved_source(), TrackSource::LocalFile { .. })
            {
                let pos_ms = state.player.position.as_millis() as i64;
                state.rooms_client.send(RoomCommand::TrackChanged {
                    track: RoomTrack::from_track(curr),
                    position_ms: Some(pos_ms),
                    is_playing: Some(state.player.playback_state.is_playing()),
                });
            }
            Task::none()
        } else {
            apply_room_playback_sync(state, &playback_state)
        };

    let prep_task = playback::prefetch_and_prepare_upcoming(state);
    report_listening_status(state);
    Task::batch([
        task,
        prep_task,
        search_library::prefetch_images_task(state, covers),
    ])
}

pub(super) fn apply_two_stage_room_drift_sync(
    state: &mut AppState,
    playback: &RoomPlaybackState,
    now: Instant,
) {
    let Some(engine) = &state.audio_engine else {
        return;
    };
    let expected_ms = rooms::expected_room_position_ms(
        playback,
        rooms::now_unix_ms(),
        state.room.clock_offset_ms,
    );
    let local_ms = engine.telemetry().position().as_millis() as i64;
    let decision = state.room.drift_controller.evaluate_sync(
        local_ms,
        expected_ms,
        playback.is_playing,
        state.config.rooms.drift_threshold_ms,
        now,
    );
    match decision {
        DriftDecision::InSync => {
            if (state.player.playback_speed - 1.0).abs() > 0.005 {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
            }
        }
        DriftDecision::SpeedNudge(target_speed) => {
            if (state.player.playback_speed - target_speed).abs() > 0.005 {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(target_speed));
            }
        }
        DriftDecision::HardSeek { target_ms } => {
            if (state.player.playback_speed - 1.0).abs() > 0.005 {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
            }
            let target = Duration::from_millis(target_ms.max(0) as u64);
            state.player.position = target;
            state.seek_seq = state.seek_seq.wrapping_add(1);
            let seq = state.seek_seq;
            let _ = engine.try_send(AudioCommand::SeekTo {
                position: target,
                seq,
            });
        }
        DriftDecision::CooldownHold => {}
    }
}

fn apply_room_playback_sync(state: &mut AppState, pb: &RoomPlaybackState) -> Task<Message> {
    if let Some(st) = &mut state.room.state {
        if pb.revision < st.playback.revision {
            return Task::none();
        }
        if pb.revision > st.playback.revision {
            state.room.drift_controller.reset();
        }
        st.playback = pb.clone();
    }

    let Some(ref room_track) = pb.current_track else {
        return Task::none();
    };

    let expected_ms =
        rooms::expected_room_position_ms(pb, rooms::now_unix_ms(), state.room.clock_offset_ms);

    let same_track = state
        .queue
        .current
        .as_ref()
        .is_some_and(|t| t.id == room_track.video_id);

    if !same_track {
        let track = room_track.to_track();
        let track_id = track.id.clone();
        state.queue.play_now(track.clone());
        state.room.pending_playback = Some(PendingRoomPlayback {
            track_id,
            position_ms: expected_ms,
            is_playing: pb.is_playing,
        });
        state.room.drift_controller.reset();
        if let Some(engine) = &state.audio_engine
            && (state.player.playback_speed - 1.0).abs() > 0.005
        {
            let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(1.0));
        }
        return playback::dispatch_play_track_inner(state, track, false, false);
    }

    if matches!(
        state.player.playback_state,
        PlaybackState::Loading | PlaybackState::Buffering
    ) {
        state.room.pending_playback = Some(PendingRoomPlayback {
            track_id: room_track.video_id.clone(),
            position_ms: expected_ms,
            is_playing: pb.is_playing,
        });
        return Task::none();
    }

    if state.player.playback_state == PlaybackState::Stopped {
        if pb.is_playing
            && let Some(curr) = state.queue.current.clone()
        {
            state.room.pending_playback = Some(PendingRoomPlayback {
                track_id: curr.id.clone(),
                position_ms: expected_ms,
                is_playing: true,
            });
            state.room.drift_controller.reset();
            return playback::dispatch_play_track_inner(state, curr, false, false);
        }
        return Task::none();
    }

    if let Some(engine) = &state.audio_engine {
        if pb.is_playing && state.player.playback_state == PlaybackState::Paused {
            let _ = engine.try_send(AudioCommand::Resume);
        } else if !pb.is_playing && state.player.playback_state == PlaybackState::Playing {
            let _ = engine.try_send(AudioCommand::Pause);
        }
    }
    if state.player.seeking_fraction.is_none() {
        apply_two_stage_room_drift_sync(state, pb, Instant::now());
    }

    Task::none()
}
