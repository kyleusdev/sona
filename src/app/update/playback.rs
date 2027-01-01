use std::time::{Duration, Instant};

use iced::Task;

use crate::app::i18n::{self, t};
use crate::app::message::{Message, Route};
use crate::app::state::{AppState, DetailContent, SourceFilter};
use crate::audio::commands::{
    AudioCommand, AudioEvent, AudioSource, PLAYBACK_SPEED_PRESETS, PlaybackState,
    sanitize_playback_speed,
};
use crate::audio::eq::{
    EQ_BAND_COUNT, EQ_MAX_DB, EQ_MIN_DB, EQ_PREAMP_MAX_DB, EQ_PREAMP_MIN_DB, EqPreset,
};
use crate::audio::queue::PreviousAction;
use crate::audio::visualizer::VisualizerMode;
use crate::integrations::discord_rpc::PresenceSnapshot;
use crate::integrations::smtc::SmtcAction;
use crate::integrations::tray::TrayAction;
use crate::rooms::{self, RoomCommand, RoomTrack};
use crate::ytm::local;
use crate::ytm::lyrics::{self, LyricsSyncSnapshot};
use crate::ytm::models::{HomeItem, LikeStatus, Track, TrackSource};

use super::{
    connect as connect_mod, lyrics as lyrics_mod, navigation, rooms as rooms_mod, search_library,
    update, wave,
};

/// Playback fraction at which we automatically prefetch the next track's stream URL in the background.
const PREFETCH_PROGRESS_THRESHOLD: f32 = 0.70;

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        // Equalizer & Visualizer
        Message::ToggleEqEnabled(enabled) => {
            state.config.equalizer.enabled = enabled;
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectEqPreset(preset) => {
            state.config.equalizer.preset = preset;
            state.config.equalizer.active_custom_preset_id = None;
            state.anim.set_eq_preset(preset);
            if let Some(bands) = preset.bands() {
                state.config.equalizer.bands = bands;
                if preset != EqPreset::Flat {
                    state.config.equalizer.enabled = true;
                }
            }
            if let Some(preamp) = preset.preamp_db() {
                state.config.equalizer.preamp_db = preamp;
            }
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::EqBandChanged { band, gain_db } => {
            if band < EQ_BAND_COUNT {
                let clamped = gain_db.clamp(EQ_MIN_DB, EQ_MAX_DB);
                state.config.equalizer.bands[band] = clamped;
                state.anim.display_eq_bands[band] = clamped;
                state.config.equalizer.preset = EqPreset::Custom;
                state.config.equalizer.active_custom_preset_id = None;
                state.anim.set_eq_preset(EqPreset::Custom);
                if !state.config.equalizer.enabled {
                    state.config.equalizer.enabled = true;
                }
                push_eq_to_engine(state);
                state.config.save_in_background();
            }
            Task::none()
        }
        Message::EqPreampChanged(preamp_db) => {
            let clamped = preamp_db.clamp(EQ_PREAMP_MIN_DB, EQ_PREAMP_MAX_DB);
            state.config.equalizer.preamp_db = clamped;
            state.anim.display_preamp_db = clamped;
            if !state.config.equalizer.enabled && clamped.abs() > 0.05 {
                state.config.equalizer.enabled = true;
            }
            push_eq_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::ResetEq => {
            state.config.equalizer.preset = EqPreset::Flat;
            state.config.equalizer.active_custom_preset_id = None;
            state.anim.set_eq_preset(EqPreset::Flat);
            state.config.equalizer.bands = [0.0; EQ_BAND_COUNT];
            state.config.equalizer.preamp_db = 0.0;
            state.config.equalizer.sound_effects = Default::default();
            push_eq_to_engine(state);
            push_sound_effects_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleEqViewMode => {
            state.eq_graph_mode = !state.eq_graph_mode;
            Task::none()
        }
        Message::EqPresetNameChanged(name) => {
            state.eq_preset_name_input = name;
            Task::none()
        }
        Message::SaveCustomEqPreset => {
            let lang = state.lang();
            let raw_name = state.eq_preset_name_input.trim();
            let name = if raw_name.is_empty() {
                format!(
                    "{} {}",
                    t(lang, "Свой", "Custom"),
                    state.config.equalizer.custom_presets.len() + 1
                )
            } else {
                raw_name.chars().take(28).collect()
            };
            let id = format!(
                "eq_{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0)
            );
            let preset = crate::audio::eq::CustomEqPreset {
                id: id.clone(),
                name: name.clone(),
                bands: state.config.equalizer.bands,
                preamp_db: state.config.equalizer.preamp_db,
            };
            state.config.equalizer.custom_presets.push(preset);
            state.config.equalizer.active_custom_preset_id = Some(id);
            state.config.equalizer.preset = EqPreset::Custom;
            state.eq_preset_name_input.clear();
            state.config.save_in_background();
            state.show_toast(
                if lang.is_en() {
                    format!("EQ preset saved: {name}")
                } else {
                    format!("Пресет эквалайзера сохранён: {name}")
                },
                false,
            );
            Task::none()
        }
        Message::SelectCustomEqPreset(id) => {
            if let Some(found) = state
                .config
                .equalizer
                .custom_presets
                .iter()
                .find(|p| p.id == id)
                .cloned()
            {
                state.config.equalizer.enabled = true;
                state.config.equalizer.preset = EqPreset::Custom;
                state.config.equalizer.active_custom_preset_id = Some(found.id);
                state.config.equalizer.bands = found.bands;
                state.config.equalizer.preamp_db = found.preamp_db;
                state.anim.set_eq_preset(EqPreset::Custom);
                push_eq_to_engine(state);
                state.config.save_in_background();
            }
            Task::none()
        }
        Message::DeleteCustomEqPreset(id) => {
            state.config.equalizer.custom_presets.retain(|p| p.id != id);
            if state.config.equalizer.active_custom_preset_id.as_deref() == Some(id.as_str()) {
                state.config.equalizer.active_custom_preset_id = None;
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectSpatialMode(mode) => {
            state.config.equalizer.sound_effects.spatial = mode;
            push_sound_effects_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectReverbPreset(preset) => {
            state.config.equalizer.sound_effects.reverb = preset;
            push_sound_effects_to_engine(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleRememberTrackSound => {
            let lang = state.lang();
            let Some(curr_id) = state.queue.current.as_ref().map(|tr| tr.id.clone()) else {
                state.show_toast(
                    t(
                        lang,
                        "Включите трек, чтобы запомнить настройки звука для него.",
                        "Play a track to remember sound settings for it.",
                    ),
                    false,
                );
                return Task::none();
            };
            if state.track_sound_store.contains(&curr_id) {
                state.track_sound_store.remove(&curr_id);
                state.track_sound_store.save_in_background();
                state.show_toast(
                    t(
                        lang,
                        "Индивидуальные настройки звука для этого трека удалены.",
                        "Removed remembered sound settings for this track.",
                    ),
                    false,
                );
            } else {
                let profile = crate::storage::track_sound::TrackSoundProfile {
                    speed: state.player.playback_speed,
                    eq_enabled: state.config.equalizer.enabled,
                    eq_preset: state.config.equalizer.preset,
                    eq_bands: state.config.equalizer.bands,
                    preamp_db: state.config.equalizer.preamp_db,
                    spatial: state.config.equalizer.sound_effects.spatial,
                    reverb: state.config.equalizer.sound_effects.reverb,
                    updated_at: 0,
                };
                state.track_sound_store.upsert(curr_id, profile);
                state.track_sound_store.save_in_background();
                state.show_toast(
                    t(
                        lang,
                        "Настройки звука запомнены для этого трека.",
                        "Sound settings remembered for this track.",
                    ),
                    false,
                );
            }
            Task::none()
        }
        Message::SelectVisualizerMode(mode) => {
            state.visualizer.mode = mode;
            if let Some(idx) = VisualizerMode::ALL.iter().position(|&m| m == mode) {
                state.anim.vis_mode_pill.set_target(idx as f32);
            }
            match mode {
                VisualizerMode::Spectrum => {
                    state.anim.target_visualizer_mode = 0.0;
                    state.anim.target_visualizer_visibility = 1.0;
                }
                VisualizerMode::Waveform => {
                    state.anim.target_visualizer_mode = 1.0;
                    state.anim.target_visualizer_visibility = 1.0;
                }
                VisualizerMode::Off => {
                    state.anim.target_visualizer_visibility = 0.0;
                }
            }
            Task::none()
        }

        // Playback Controls
        Message::SetPlaybackSpeed(speed) => {
            if state.room.state.is_some() {
                state.show_toast(
                    t(
                        state.lang(),
                        "В комнате все слушают на скорости 1×",
                        "Listening rooms stay synced at 1× speed",
                    ),
                    false,
                );
                return Task::none();
            }
            let clean = sanitize_playback_speed(speed);
            state.player.playback_speed = clean;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(clean));
            }
            state.save_session_in_background();
            lyrics_mod::sync_active_lyric_and_scroll(state, false).unwrap_or_else(Task::none)
        }
        Message::CyclePlaybackSpeed => {
            let current = state.player.playback_speed;
            let next = PLAYBACK_SPEED_PRESETS
                .iter()
                .copied()
                .find(|&p| p > current + 0.01)
                .unwrap_or(PLAYBACK_SPEED_PRESETS[0]);
            update(state, Message::SetPlaybackSpeed(next))
        }
        Message::PlayTrack(track) => {
            let played = state.queue.play_now(track);
            dispatch_play_track(state, played)
        }
        Message::PlayTrackList {
            tracks,
            start_index,
            shuffle,
        } => {
            let effective_start = if shuffle && start_index == 0 && tracks.len() > 1 {
                rand::random_range(0..tracks.len())
            } else {
                start_index
            };
            if shuffle {
                state.queue.set_shuffle(true);
                state.config.playback.shuffle = true;
                state.config.save_in_background();
            }
            if let Some(track) = state.queue.play_list(tracks, effective_start) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::PlayActiveCollection {
            start_index,
            shuffle,
        } => {
            let Some(tracks) = active_collection_tracks(state) else {
                return Task::none();
            };
            let filtered = filter_collection_tracks(&tracks, &state.playlist_search_query);
            let list = if filtered.is_empty() {
                tracks
            } else {
                filtered
            };
            let effective_start = if shuffle && start_index == 0 && list.len() > 1 {
                rand::random_range(0..list.len())
            } else {
                start_index
            };
            if shuffle {
                state.queue.set_shuffle(true);
                state.config.playback.shuffle = true;
                state.config.save_in_background();
            }
            if let Some(track) = state.queue.play_list(list, effective_start) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::PlayFilteredCollectionTrack { track_id } => {
            let Some(tracks) = active_collection_tracks(state) else {
                return Task::none();
            };
            let filtered = filter_collection_tracks(&tracks, &state.playlist_search_query);
            let list = if filtered.is_empty() {
                tracks
            } else {
                filtered
            };
            let start_index = list.iter().position(|t| t.id == track_id).unwrap_or(0);
            if let Some(track) = state.queue.play_list(list, start_index) {
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::AddActiveCollectionToQueue => {
            let Some(tracks) = active_collection_tracks(state) else {
                return Task::none();
            };
            let count = tracks.len();
            state.queue.extend_queue(tracks);
            state.save_session_in_background();
            let lang = state.lang();
            state.show_toast(
                if lang.is_en() {
                    format!("Added {} to queue.", i18n::tracks_count(lang, count))
                } else {
                    format!("Добавлено в очередь: {}.", i18n::tracks_count(lang, count))
                },
                false,
            );
            let prep = prefetch_and_prepare_upcoming(state);
            if search_library::is_queue_visible(state) {
                Task::batch([prep, search_library::prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
        }
        Message::ShowMoreTracks => {
            state.visible_track_limit = state.visible_track_limit.saturating_add(200);
            if let Some(tracks) = active_collection_tracks(state) {
                let start = state.visible_track_limit.saturating_sub(200);
                let urls: Vec<String> = tracks
                    .iter()
                    .skip(start)
                    .take(60)
                    .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                    .collect();
                return search_library::prefetch_images_task(state, urls);
            }
            Task::none()
        }
        Message::StreamResolved {
            track_id,
            generation,
            result,
        } => {
            if generation != state.playback_generation {
                return Task::none();
            }
            match result {
                Ok(stream_url) => {
                    if let Some(track) = state.queue.current.clone()
                        && track.id == track_id
                    {
                        if let Some(engine) = &state.audio_engine {
                            let is_remote_http = stream_url.starts_with("http://")
                                || stream_url.starts_with("https://");
                            let local_wf_path =
                                (!is_remote_http).then(|| std::path::PathBuf::from(&stream_url));
                            let source = if is_remote_http {
                                AudioSource::HttpUrl(stream_url)
                            } else {
                                AudioSource::LocalFile(std::path::PathBuf::from(&stream_url))
                            };
                            let command = AudioCommand::Load {
                                generation,
                                track,
                                source,
                            };
                            if let Err(err) = engine.try_send(command) {
                                state.player.playback_state = PlaybackState::Stopped;
                                state.show_toast(format!("Audio engine error: {err}"), true);
                            } else {
                                let mut tasks = vec![prefetch_and_prepare_upcoming(state)];
                                if let Some(wf_path) = local_wf_path {
                                    tasks.push(ensure_waveform_task(state, track_id, wf_path));
                                }
                                return Task::batch(tasks);
                            }
                        } else {
                            state.player.playback_state = PlaybackState::Stopped;
                            state.show_toast("Audio engine is not initialized.", true);
                        }
                    }
                }
                Err(err) => {
                    if err.contains("Track resolution cancelled") {
                        return Task::none();
                    }
                    state.player.playback_state = PlaybackState::Stopped;
                    sync_integrations(state);
                    let display_err = i18n::format_playback_error(state.lang(), &err);
                    state.show_toast(display_err, true);
                }
            }
            Task::none()
        }
        Message::NextTrackAudioReady { track_id, path } => {
            maybe_send_prepare_next_for_ready_file(state, &track_id, path.clone());
            ensure_waveform_task_inner(state, track_id, path, false)
        }
        Message::WaveformLoaded { track_id, peaks } => {
            if let Some(peaks) = peaks {
                if state.waveform_cache.len() >= 64 && !state.waveform_cache.contains_key(&track_id)
                {
                    let current_id = state.queue.current.as_ref().map(|t| t.id.clone());
                    if let Some(evict_key) = state
                        .waveform_cache
                        .keys()
                        .find(|k| Some((*k).as_str()) != current_id.as_deref())
                        .cloned()
                    {
                        state.waveform_cache.remove(&evict_key);
                    }
                }
                state.waveform_cache.insert(track_id, peaks);
            }
            Task::none()
        }
        Message::TogglePlayPause => {
            if state.room.state.is_some() && !state.room.can_broadcast() {
                return Task::none();
            }
            if state.queue.current.is_none() && rooms_mod::advance_shared_queue(state) {
                return Task::none();
            }
            if let Some(curr) = state.queue.current.clone() {
                if state.player.playback_state == PlaybackState::Stopped {
                    return dispatch_play_track_inner(state, curr, true, true);
                }
                let will_play = !state.player.playback_state.is_playing();
                if let Some(engine) = &state.audio_engine {
                    let _ = engine.try_send(AudioCommand::TogglePlayPause);
                }
                if !will_play {
                    state.save_session_in_background();
                }
                if state.room.can_broadcast() {
                    let pos_ms = state.player.position.as_millis() as i64;
                    if will_play {
                        state.rooms_client.send(RoomCommand::Play {
                            position_ms: Some(pos_ms),
                        });
                    } else {
                        state.rooms_client.send(RoomCommand::Pause {
                            position_ms: Some(pos_ms),
                        });
                    }
                }
            } else if let Some(track) = state.queue.next_track(true) {
                return dispatch_play_track(state, track);
            }
            Task::none()
        }
        Message::NextTrack => {
            if state.room.state.is_some()
                && (!state.room.can_broadcast() || rooms_mod::advance_shared_queue(state))
            {
                return Task::none();
            }
            if let Some(next) = state.queue.next_track(true) {
                state.anim.trigger_carousel_slide(1.0);
                if state.playing_wave {
                    dispatch_wave_track(state, next)
                } else {
                    dispatch_play_track(state, next)
                }
            } else {
                stop_playback(state);
                Task::none()
            }
        }
        Message::PreviousTrack => match state.queue.previous_track(state.player.position) {
            PreviousAction::RestartCurrent => {
                if let Some(obs) = &mut state.wave_observation
                    && obs.heard_secs(Instant::now()) >= 15.0
                {
                    obs.mark_repeated();
                }
                state.lyrics_auto_scroll = true;
                seek_to_duration(state, Duration::ZERO)
            }
            PreviousAction::PlayTrack(prev) => {
                state.anim.trigger_carousel_slide(-1.0);
                dispatch_play_track(state, prev)
            }
            PreviousAction::None => Task::none(),
        },
        Message::ToggleShuffle => {
            let enabled = state.queue.toggle_shuffle();
            state.config.playback.shuffle = enabled;
            state.config.save_in_background();
            connect_mod::push_local_state_if_active(state, true);
            let prep = prefetch_and_prepare_upcoming(state);
            if search_library::is_queue_visible(state) {
                Task::batch([prep, search_library::prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
        }
        Message::CycleRepeat => {
            let mode = state.queue.cycle_repeat();
            state.config.playback.repeat_mode = mode;
            state.config.save_in_background();
            connect_mod::push_local_state_if_active(state, true);
            prefetch_and_prepare_upcoming(state)
        }
        Message::ToggleLikeCurrent => {
            if let Some(curr) = state.queue.current.clone() {
                return toggle_like_and_sync(state, curr);
            }
            Task::none()
        }
        Message::ToggleLikeTrack(track_id) => {
            if let Some(found) = find_track_by_id(state, &track_id) {
                return toggle_like_and_sync(state, found);
            }
            let now_liked = if state.liked_track_ids.contains(&track_id) {
                state.liked_track_ids.remove(&track_id);
                state.local_library.unlike_by_id(&track_id);
                state.local_library.save_in_background();
                false
            } else {
                state.liked_track_ids.insert(track_id.clone());
                true
            };
            if let Some(curr) = &mut state.queue.current
                && curr.id == track_id
            {
                curr.like_status = if now_liked {
                    LikeStatus::Like
                } else {
                    LikeStatus::Indifferent
                };
            }
            Task::none()
        }
        Message::YtmLikeSyncFinished {
            track,
            liked,
            result,
        } => {
            let lang = state.lang();
            match result {
                Ok(()) => {
                    state.show_toast(
                        if liked {
                            t(
                                lang,
                                "Добавлено в Избранное YouTube Music",
                                "Added to YouTube Music Likes",
                            )
                        } else {
                            t(
                                lang,
                                "Убрано из Избранного YouTube Music",
                                "Removed from YouTube Music Likes",
                            )
                        },
                        false,
                    );
                }
                Err(err) => {
                    // Revert optimistic YouTube Music like change so UI stays truthful.
                    let reverted = !liked;
                    apply_ytm_like_optimistic(state, &track, reverted);
                    state.show_toast(
                        if lang.is_en() {
                            format!("Could not sync like with YouTube Music: {err}")
                        } else {
                            format!("Не удалось синхронизировать лайк с YouTube Music: {err}")
                        },
                        true,
                    );
                }
            }
            Task::none()
        }
        Message::SeekPreview(fraction) => {
            state.player.seeking_fraction = Some(fraction.clamp(0.0, 1.0));
            lyrics_mod::sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none)
        }
        Message::SeekCommit => {
            if let (Some(frac), Some(total)) =
                (state.player.seeking_fraction.take(), state.player.duration)
            {
                let target = total.mul_f32(frac);
                return seek_to_duration(state, target);
            }
            Task::none()
        }
        Message::SeekTo(target) => {
            state.player.seeking_fraction = None;
            state.lyrics_auto_scroll = true;
            if state.player.playback_state == PlaybackState::Stopped
                && let Some(curr) = state.queue.current.clone()
            {
                let clamped = match state.player.duration {
                    Some(total) => target.min(total),
                    None => target,
                };
                state.player.position = clamped;
                state.pending_restore_seek_ms = Some(clamped.as_millis() as u64);
                return dispatch_play_track_inner(state, curr, true, true);
            }
            seek_to_duration(state, target)
        }
        Message::SeekRelative(delta_secs) => {
            if state.queue.current.is_some() {
                let current_secs = state.player.position.as_secs_f64();
                let mut target_secs = (current_secs + delta_secs as f64).max(0.0);
                if let Some(total) = state.player.duration {
                    target_secs = target_secs.min(total.as_secs_f64());
                }
                let target = Duration::from_secs_f64(target_secs);
                return seek_to_duration(state, target);
            }
            Task::none()
        }
        Message::VolumeChanged(volume) => {
            apply_volume(state, volume);
            Task::none()
        }
        Message::VolumeStep(delta) => {
            let base = if state.player.muted {
                0.0
            } else {
                state.player.volume
            };
            apply_volume(state, (base + delta).clamp(0.0, 1.0));
            Task::none()
        }
        Message::ToggleMute => {
            let now = Instant::now();
            state.anim.now = now;
            state.player.muted = !state.player.muted;
            state.config.playback.muted = state.player.muted;
            state.config.save_in_background();
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetMuted(state.player.muted));
            }
            Task::none()
        }

        // Queue Management
        Message::AddToQueue(track) => {
            let now = Instant::now();
            navigation::close_context_menu(state, now);
            let was_empty = state.queue.up_next.is_empty();
            state.queue.add_to_queue(track);
            state.save_session_in_background();
            state.show_toast(
                t(
                    state.lang(),
                    "Трек добавлен в очередь",
                    "Added track to queue",
                ),
                false,
            );
            if was_empty {
                prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            }
        }
        Message::AddTracksToQueue(tracks) => {
            let count = tracks.len();
            state.queue.extend_queue(tracks);
            state.save_session_in_background();
            let lang = state.lang();
            state.show_toast(
                if lang.is_en() {
                    format!("Added {} to queue", i18n::tracks_count(lang, count))
                } else {
                    format!("Добавлено в очередь: {count}")
                },
                false,
            );
            let prep = prefetch_and_prepare_upcoming(state);
            if search_library::is_queue_visible(state) {
                Task::batch([prep, search_library::prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
        }
        Message::PlayNext(track) => {
            let now = Instant::now();
            navigation::close_context_menu(state, now);
            let title = track.title.clone();
            state.queue.play_next(track);
            state.save_session_in_background();
            state.show_toast(
                if state.lang().is_en() {
                    format!("Playing next: {title}")
                } else {
                    format!("Следующим: {title}")
                },
                false,
            );
            let prep = prefetch_and_prepare_upcoming(state);
            if search_library::is_queue_visible(state) {
                Task::batch([prep, search_library::prefetch_queue_covers(state, 0, 50)])
            } else {
                prep
            }
        }
        Message::JumpToQueueIndex(idx) => {
            if let Some(track) = state.queue.jump_to(idx) {
                state.anim.trigger_carousel_slide(1.0);
                dispatch_play_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::MoveQueueItem { from, to } => {
            state.queue.move_item(from, to);
            let prep = if from.min(to) < 2 {
                prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            };
            state.save_session_in_background();
            if search_library::is_queue_visible(state) {
                Task::batch([
                    prep,
                    search_library::prefetch_queue_covers(state, to.saturating_sub(10), 30),
                ])
            } else {
                prep
            }
        }
        Message::RemoveFromQueue(idx) => {
            state.queue.remove_at(idx);
            let prep = if idx < 2 {
                prefetch_and_prepare_upcoming(state)
            } else {
                Task::none()
            };
            state.save_session_in_background();
            if search_library::is_queue_visible(state) {
                Task::batch([
                    prep,
                    search_library::prefetch_queue_covers(state, idx.saturating_sub(10), 30),
                ])
            } else {
                prep
            }
        }
        Message::ClearQueue => {
            state.playing_wave = false;
            state.refill_seq = None;
            state.queue_drag_from = None;
            state.queue_drag_hover = None;
            state.queue.clear_up_next();
            clear_prepared_next_audio(state);
            state.stream_resolver.prefetch_queue(Vec::new());
            state.save_session_in_background();
            Task::none()
        }
        Message::StartQueueDrag(idx) => {
            if idx < state.queue.up_next.len() {
                state.queue_drag_from = Some(idx);
                state.queue_drag_hover = Some(idx);
            }
            Task::none()
        }
        Message::HoverQueueDrag(idx) => {
            if state.queue_drag_from.is_some() && idx < state.queue.up_next.len() {
                state.queue_drag_hover = Some(idx);
            }
            Task::none()
        }
        Message::CommitQueueDrag => {
            let from = state.queue_drag_from.take();
            let to = state.queue_drag_hover.take();
            if let (Some(from), Some(to)) = (from, to)
                && from != to
                && from < state.queue.up_next.len()
                && to < state.queue.up_next.len()
            {
                return handle(state, Message::MoveQueueItem { from, to });
            }
            Task::none()
        }
        Message::QueueScrolled { relative_y } => {
            let total = state.queue.up_next.len();
            if total == 0 {
                return Task::none();
            }
            let center = (relative_y.clamp(0.0, 1.0) * total as f32) as usize;
            let start = center.saturating_sub(15);
            search_library::prefetch_queue_covers(state, start, 45)
        }

        // Backend & Desktop Events
        Message::AudioEvent(event) => handle_audio_event(state, event),
        Message::SmtcEvent(action) => handle_smtc_action(state, action),
        Message::TrayEvent(action) => handle_tray_action(state, action),
        _ => Task::none(),
    }
}

fn push_eq_to_engine(state: &AppState) {
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SetEq {
            enabled: state.config.equalizer.enabled,
            bands: state.config.equalizer.bands,
            preamp_db: state.config.equalizer.preamp_db,
        });
    }
}

fn push_sound_effects_to_engine(state: &AppState) {
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SetSoundEffects(
            state.config.equalizer.sound_effects,
        ));
    }
}

/// Applies a remembered per-track sound profile (speed + EQ + 8D + reverb) if stored for `track_id`,
/// or cleanly restores the user's global baseline when moving to a non-remembered track.
pub(super) fn apply_effective_sound_for_track(state: &mut AppState, track_id: &str) {
    if let Some(profile) = state.track_sound_store.get(track_id).cloned() {
        if state.global_sound_baseline.is_none() {
            state.global_sound_baseline = Some(crate::storage::track_sound::TrackSoundProfile {
                speed: state.player.playback_speed,
                eq_enabled: state.config.equalizer.enabled,
                eq_preset: state.config.equalizer.preset,
                eq_bands: state.config.equalizer.bands,
                preamp_db: state.config.equalizer.preamp_db,
                spatial: state.config.equalizer.sound_effects.spatial,
                reverb: state.config.equalizer.sound_effects.reverb,
                updated_at: 0,
            });
        }
        state.config.equalizer.enabled = profile.eq_enabled;
        state.config.equalizer.preset = profile.eq_preset;
        state.config.equalizer.bands = profile.eq_bands;
        state.config.equalizer.preamp_db = profile.preamp_db;
        state.config.equalizer.sound_effects.spatial = profile.spatial;
        state.config.equalizer.sound_effects.reverb = profile.reverb;
        state.anim.set_eq_preset(profile.eq_preset);
        push_eq_to_engine(state);
        push_sound_effects_to_engine(state);
        if state.room.state.is_none() {
            let clean = sanitize_playback_speed(profile.speed);
            state.player.playback_speed = clean;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(clean));
            }
        }
    } else if let Some(base) = state.global_sound_baseline.take() {
        state.config.equalizer.enabled = base.eq_enabled;
        state.config.equalizer.preset = base.eq_preset;
        state.config.equalizer.bands = base.eq_bands;
        state.config.equalizer.preamp_db = base.preamp_db;
        state.config.equalizer.sound_effects.spatial = base.spatial;
        state.config.equalizer.sound_effects.reverb = base.reverb;
        state.anim.set_eq_preset(base.eq_preset);
        push_eq_to_engine(state);
        push_sound_effects_to_engine(state);
        if state.room.state.is_none() {
            let clean = sanitize_playback_speed(base.speed);
            state.player.playback_speed = clean;
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::SetPlaybackSpeed(clean));
            }
        }
    }
}

fn apply_volume(state: &mut AppState, volume: f32) {
    let clamped = volume.clamp(0.0, 1.0);
    state.player.volume = clamped;
    if clamped > 0.0001 {
        state.player.muted = false;
    }
    state.config.playback.volume = clamped;
    state.config.playback.muted = state.player.muted;
    state.config.save_in_background();
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SetVolume(clamped));
    }
}

pub(super) fn dispatch_play_track(state: &mut AppState, track: Track) -> Task<Message> {
    dispatch_play_track_inner(state, track, true, false)
}

pub(super) fn dispatch_wave_track(state: &mut AppState, track: Track) -> Task<Message> {
    let refill = state.refill_seq;
    let play = dispatch_play_track(state, track);
    state.playing_wave = true;
    state.refill_seq = refill;
    if state.queue.up_next.len() <= 4
        && !state.wave_loading
        && state.room.state.is_none()
        && matches!(
            state.source_filter,
            SourceFilter::All | SourceFilter::YouTubeMusic
        )
    {
        let fetch = wave::fetch_wave_tracks_for_mood(state, state.wave_mood);
        state.refill_seq = Some(state.wave_request_seq);
        return Task::batch([play, fetch]);
    }
    play
}

fn finish_listen(state: &mut AppState, natural_end: bool) {
    if let Some(observation) = state.wave_observation.take()
        && let Some(listen) =
            observation.finish(Instant::now(), rooms::now_unix_ms() / 1000, natural_end)
    {
        let inferred = state.taste_profile.genres_for_track(&listen.track);
        let is_early_skip = listen.weight <= -3;
        state.wave_session.record_listen(&listen, &inferred);
        state.taste_profile.record_listen(listen.clone());
        state.taste_profile.save_in_background();

        if state.queue.listens.len() >= 200 {
            state.queue.listens.remove(0);
        }
        state.queue.listens.push(listen);

        if is_early_skip
            && state.playing_wave
            && state.room.state.is_none()
            && state.queue.up_next.len() > 1
        {
            rerank_remaining_wave_up_next(state);
        }
    }
}

pub(super) fn rerank_remaining_wave_up_next(state: &mut AppState) {
    let pool = wave::build_wave_seed_pool(state);
    let current = state.queue.current.clone();
    let up_next = std::mem::take(&mut state.queue.up_next);
    state.queue.up_next = crate::ytm::wave::rerank_active_wave_queue(
        &pool,
        state.wave_mood.to_mix_mode(),
        current.as_ref(),
        up_next,
        rooms::now_unix_ms() / 1000,
    );
    clear_prepared_next_audio(state);
}

pub(super) fn dispatch_play_track_inner(
    state: &mut AppState,
    track: Track,
    broadcast_to_room: bool,
    keep_restore_seek: bool,
) -> Task<Message> {
    if !keep_restore_seek {
        state.pending_restore_seek_ms = None;
    }
    let was_playing_wave = state.playing_wave;
    state.playing_wave = false;
    state.refill_seq = None;
    if broadcast_to_room && state.room.state.is_none() {
        state.playing_wave = was_playing_wave;
        finish_listen(state, false);
        state.playing_wave = false;
        let is_repeat_in_session = state
            .wave_session
            .recent_track_ids
            .iter()
            .any(|id| id == &track.id);
        let mut obs = crate::ytm::wave::Observation::new(track.clone());
        if is_repeat_in_session {
            obs.mark_repeated();
        }
        state.wave_observation = Some(obs);
        state.wave_session.record_play_started(&track);
    } else {
        state.wave_observation = None;
    }
    if broadcast_to_room && state.room.can_broadcast() {
        state.rooms_client.send(RoomCommand::TrackChanged {
            track: RoomTrack::from_track(&track),
            position_ms: Some(0),
            is_playing: Some(true),
        });
    }

    state.playback_generation = state.playback_generation.wrapping_add(1);
    let generation = state.playback_generation;

    let lossless_override = if state.config.audio.prefer_local_lossless {
        local::find_matching_local_lossless(&track, &state.local_library.local_tracks)
    } else {
        None
    };
    let source = track.resolved_source();
    let instant_local_path =
        lossless_override.or_else(|| state.stream_resolver.peek_cached_file(&source));
    let is_predecoded_hit = state
        .prepared_next_track_id
        .as_deref()
        .is_some_and(|id| id == track.id);

    if instant_local_path.is_none()
        && let Some(engine) = &state.audio_engine
    {
        let _ = engine.try_send(AudioCommand::Stop);
    }

    state.prefetched_for_track_id = None;
    if is_predecoded_hit {
        state.prepared_next_track_id = None;
    }
    state.active_lyric_index = None;
    state.lyrics_sync = LyricsSyncSnapshot::default();
    state.lyrics_error = None;
    state.lyrics_import_open = false;
    state.lyrics_auto_scroll = true;
    state.lyrics_needs_initial_scroll = state.lyrics_open;
    state.last_auto_scroll_y = None;
    state.player.playback_state = if instant_local_path.is_some() {
        PlaybackState::Playing
    } else {
        PlaybackState::Loading
    };
    state.player.position = if keep_restore_seek {
        state
            .pending_restore_seek_ms
            .map(Duration::from_millis)
            .unwrap_or(Duration::ZERO)
    } else {
        Duration::ZERO
    };
    state.player.duration = track.duration_secs.map(Duration::from_secs);
    state.player.seeking_fraction = None;
    if !is_predecoded_hit {
        state.player.format_info = None;
    }
    state.config.playback.last_track_id = Some(track.id.clone());
    apply_effective_sound_for_track(state, &track.id);
    state.config.save_in_background();
    state.save_session_in_background();
    let now = Instant::now();
    navigation::close_context_menu(state, now);
    state.sync_accent_from_current_track();

    let cover_url_owned = track.best_thumbnail_url().map(str::to_owned);
    let cover_handle = cover_url_owned
        .as_deref()
        .and_then(|u| state.image_cache.peek(u));
    let blurred_handle = cover_url_owned
        .as_deref()
        .and_then(|u| state.image_cache.peek_blurred(u));
    state
        .anim
        .on_track_changed(cover_url_owned, cover_handle, blurred_handle, now);

    sync_integrations(state);
    rooms_mod::report_listening_status(state);

    let mut tasks = Vec::with_capacity(6);
    if let Some(url) = track.best_thumbnail_url() {
        tasks.push(search_library::prefetch_images_task(
            state,
            vec![url.to_owned()],
        ));
        tasks.push(lyrics_mod::ensure_blurred_backdrop_task(
            state,
            url.to_owned(),
        ));
    }
    if search_library::is_queue_visible(state) {
        tasks.push(search_library::prefetch_queue_covers(state, 0, 35));
    }
    tasks.push(lyrics_mod::ensure_lyrics_task(state, &track, false));

    if let Some(ready_path) = instant_local_path {
        state.stream_resolver.cancel_foreground();
        let wf_track_id = track.id.clone();
        let wf_path = ready_path.clone();
        if let Some(engine) = &state.audio_engine {
            let cmd = AudioCommand::Load {
                generation,
                track,
                source: AudioSource::LocalFile(ready_path),
            };
            if let Err(err) = engine.try_send(cmd) {
                state.player.playback_state = PlaybackState::Stopped;
                state.show_toast(format!("Audio engine error: {err}"), true);
            } else {
                tasks.push(prefetch_and_prepare_upcoming(state));
                tasks.push(ensure_waveform_task(state, wf_track_id, wf_path));
            }
        } else {
            state.player.playback_state = PlaybackState::Stopped;
            state.show_toast("Audio engine is not initialized.", true);
        }
        return Task::batch(tasks);
    }

    let resolver = state.stream_resolver.clone();
    let resolve_epoch = resolver.begin_foreground_resolve_for(&source);
    let track_id = track.id;
    let track_id_for_msg = track_id.clone();

    tasks.push(Task::perform(
        async move {
            resolver
                .resolve_source_for_playback(&source, resolve_epoch)
                .await
                .map_err(|e| e.to_string())
        },
        move |result| Message::StreamResolved {
            track_id: track_id_for_msg,
            generation,
            result,
        },
    ));

    Task::batch(tasks)
}

fn handle_audio_event(state: &mut AppState, event: AudioEvent) -> Task<Message> {
    match event {
        AudioEvent::StateChanged(pb) => {
            if pb == PlaybackState::Stopped
                && state.player.playback_state == PlaybackState::Loading
                && let Some(engine) = &state.audio_engine
                && engine.telemetry().generation() != state.playback_generation
            {
                return Task::none();
            }
            state.player.playback_state = pb;
            if let Some(obs) = &mut state.wave_observation {
                obs.playing(pb == PlaybackState::Playing, Instant::now());
            }
            rooms_mod::report_listening_status(state);
            if pb == PlaybackState::Playing
                && let Some(restore_ms) = state.pending_restore_seek_ms.take()
                && restore_ms > 200
            {
                let target = Duration::from_millis(restore_ms);
                state.player.position = target;
                state.seek_seq = state.seek_seq.wrapping_add(1);
                let seq = state.seek_seq;
                if let Some(engine) = &state.audio_engine {
                    let _ = engine.try_send(AudioCommand::SeekTo {
                        position: target,
                        seq,
                    });
                }
            }
            if pb == PlaybackState::Playing
                && let Some(pending) = state.room.pending_playback.take()
            {
                let is_matching = state
                    .queue
                    .current
                    .as_ref()
                    .is_some_and(|t| t.id == pending.track_id);
                if is_matching {
                    let (target_ms, should_play) = state
                        .room
                        .state
                        .as_ref()
                        .filter(|st| {
                            st.playback
                                .current_track
                                .as_ref()
                                .is_some_and(|rt| rt.video_id == pending.track_id)
                        })
                        .map(|st| {
                            (
                                rooms::expected_room_position_ms(
                                    &st.playback,
                                    rooms::now_unix_ms(),
                                    state.room.clock_offset_ms,
                                ),
                                st.playback.is_playing,
                            )
                        })
                        .unwrap_or((pending.position_ms, pending.is_playing));

                    if target_ms > state.config.rooms.drift_threshold_ms as i64 {
                        let target = Duration::from_millis(target_ms as u64);
                        state.player.position = target;
                        state.seek_seq = state.seek_seq.wrapping_add(1);
                        let seq = state.seek_seq;
                        if let Some(engine) = &state.audio_engine {
                            let _ = engine.try_send(AudioCommand::SeekTo {
                                position: target,
                                seq,
                            });
                        }
                    }
                    if !should_play && let Some(engine) = &state.audio_engine {
                        let _ = engine.try_send(AudioCommand::Pause);
                    }
                }
            }
            if matches!(pb, PlaybackState::Paused | PlaybackState::Stopped) {
                state.save_session_in_background();
            }
            sync_integrations(state);
            if let Some(scroll_task) = lyrics_mod::sync_active_lyric_and_scroll(state, false) {
                return scroll_task;
            }
            Task::none()
        }
        AudioEvent::Progress {
            generation,
            position,
            duration,
        } => {
            if generation != state.playback_generation {
                return Task::none();
            }
            let seek_settled = state
                .audio_engine
                .as_ref()
                .is_none_or(|e| e.telemetry().applied_seek_seq() == state.seek_seq);
            if state.player.seeking_fraction.is_none() && seek_settled {
                state.player.position = position;
            }
            if duration.is_some() {
                state.player.duration = duration;
            }
            maybe_prefetch_next_track(state);
            let now = Instant::now();
            if state
                .last_smtc_progress_at
                .is_none_or(|prev| now.duration_since(prev) >= Duration::from_secs(1))
            {
                state.last_smtc_progress_at = Some(now);
                state
                    .smtc
                    .update_playback(state.player.playback_state, state.player.position);
            }
            if let Some(scroll_task) = lyrics_mod::sync_active_lyric_and_scroll(state, false) {
                return scroll_task;
            }
            Task::none()
        }
        AudioEvent::FormatChanged(info) => {
            if info.is_none()
                && state.player.playback_state == PlaybackState::Loading
                && let Some(engine) = &state.audio_engine
                && engine.telemetry().generation() != state.playback_generation
            {
                return Task::none();
            }
            state.player.format_info = info;
            Task::none()
        }
        AudioEvent::GaplessTransition {
            from_track_id,
            to_track_id,
            duration,
            format_info,
        } => {
            if state
                .queue
                .current
                .as_ref()
                .is_some_and(|t| t.id == from_track_id || from_track_id.is_empty())
            {
                finish_listen(state, true);
            }
            state.prepared_next_track_id = None;
            state.prefetched_for_track_id = None;

            let next_track = if state.queue.peek_next().is_some_and(|t| t.id == to_track_id) {
                state.queue.next_track(false)
            } else if let Some(idx) = state.queue.up_next.iter().position(|t| t.id == to_track_id) {
                state.queue.jump_to(idx)
            } else {
                state.queue.current.clone()
            };

            let Some(track) = next_track else {
                return Task::none();
            };

            let now = Instant::now();
            let mut obs = crate::ytm::wave::Observation::new(track.clone());
            obs.playing(true, now);
            state.wave_observation = Some(obs);
            state.wave_session.record_play_started(&track);

            state.player.playback_state = PlaybackState::Playing;
            state.player.position = Duration::ZERO;
            state.player.duration =
                duration.or_else(|| track.duration_secs.map(Duration::from_secs));
            state.player.format_info = format_info;
            state.active_lyric_index = None;
            state.lyrics_sync = LyricsSyncSnapshot::default();
            state.lyrics_error = None;
            state.lyrics_auto_scroll = true;
            state.lyrics_needs_initial_scroll = state.lyrics_open;
            state.last_auto_scroll_y = None;
            state.config.playback.last_track_id = Some(track.id.clone());
            apply_effective_sound_for_track(state, &track.id);
            state.config.save_in_background();
            state.save_session_in_background();
            state.sync_accent_from_current_track();

            let cover_url_owned = track.best_thumbnail_url().map(str::to_owned);
            let cover_handle = cover_url_owned
                .as_deref()
                .and_then(|u| state.image_cache.peek(u));
            let blurred_handle = cover_url_owned
                .as_deref()
                .and_then(|u| state.image_cache.peek_blurred(u));
            state
                .anim
                .on_track_changed(cover_url_owned, cover_handle, blurred_handle, now);
            sync_integrations(state);

            let mut tasks = Vec::new();
            if let Some(url) = track.best_thumbnail_url() {
                tasks.push(search_library::prefetch_images_task(
                    state,
                    vec![url.to_owned()],
                ));
                tasks.push(lyrics_mod::ensure_blurred_backdrop_task(
                    state,
                    url.to_owned(),
                ));
            }
            tasks.push(lyrics_mod::ensure_lyrics_task(state, &track, false));
            if let Some(scroll_task) = lyrics_mod::sync_active_lyric_and_scroll(state, true) {
                tasks.push(scroll_task);
            }
            tasks.push(prefetch_and_prepare_upcoming(state));

            if state.playing_wave
                && state.queue.up_next.len() <= 4
                && !state.wave_loading
                && state.room.state.is_none()
                && matches!(
                    state.source_filter,
                    SourceFilter::All | SourceFilter::YouTubeMusic
                )
            {
                let fetch = wave::fetch_wave_tracks_for_mood(state, state.wave_mood);
                state.refill_seq = Some(state.wave_request_seq);
                tasks.push(fetch);
            }

            Task::batch(tasks)
        }
        AudioEvent::VolumeChanged { volume, muted } => {
            state.player.volume = volume;
            state.player.muted = muted;
            Task::none()
        }
        AudioEvent::SpeedChanged(speed) => {
            state.player.playback_speed = sanitize_playback_speed(speed);
            lyrics_mod::sync_active_lyric_and_scroll(state, false).unwrap_or_else(Task::none)
        }
        AudioEvent::TrackEnded { track_id } => {
            if state.player.playback_state == PlaybackState::Loading {
                return Task::none();
            }
            if let Some(engine) = &state.audio_engine
                && engine.telemetry().generation() != state.playback_generation
            {
                return Task::none();
            }
            let is_current = state
                .queue
                .current
                .as_ref()
                .is_some_and(|t| t.id == track_id);
            if !is_current {
                return Task::none();
            }
            finish_listen(state, true);

            if state.room.state.is_some()
                && (!state.room.is_local_host() || rooms_mod::advance_shared_queue(state))
            {
                return Task::none();
            }
            if let Some(next) = state.queue.next_track(false) {
                if state.playing_wave {
                    dispatch_wave_track(state, next)
                } else {
                    dispatch_play_track(state, next)
                }
            } else {
                if state.room.can_broadcast() {
                    state.rooms_client.send(RoomCommand::Pause {
                        position_ms: Some(state.player.position.as_millis() as i64),
                    });
                }
                state.player.playback_state = PlaybackState::Stopped;
                state.player.position = Duration::ZERO;
                state.active_lyric_index = None;
                state.lyrics_sync = LyricsSyncSnapshot::default();
                sync_integrations(state);
                Task::none()
            }
        }
        AudioEvent::Error(err) => {
            let is_transient_seek_err = err.starts_with("Seek failed:");
            if !is_transient_seek_err && let Some(curr) = &state.queue.current {
                state.stream_resolver.invalidate(&curr.id);
                state.stream_resolver.remove_cached_audio_file(&curr.id);
            }
            state.show_toast(err, true);
            sync_integrations(state);
            Task::none()
        }
    }
}

fn handle_smtc_action(state: &mut AppState, action: SmtcAction) -> Task<Message> {
    match action {
        SmtcAction::Play => {
            if state.room.state.is_some() {
                return if state.player.playback_state.is_playing() {
                    Task::none()
                } else {
                    update(state, Message::TogglePlayPause)
                };
            }
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Resume);
            }
            Task::none()
        }
        SmtcAction::Pause => {
            if state.room.state.is_some() {
                return if state.player.playback_state.is_playing() {
                    update(state, Message::TogglePlayPause)
                } else {
                    Task::none()
                };
            }
            if let Some(engine) = &state.audio_engine {
                let _ = engine.try_send(AudioCommand::Pause);
            }
            Task::none()
        }
        SmtcAction::TogglePlayPause => update(state, Message::TogglePlayPause),
        SmtcAction::Next => update(state, Message::NextTrack),
        SmtcAction::Previous => update(state, Message::PreviousTrack),
        SmtcAction::Stop => {
            if state.room.state.is_some() {
                return handle_smtc_action(state, SmtcAction::Pause);
            }
            stop_playback(state);
            Task::none()
        }
        SmtcAction::SeekRelative(secs) => update(state, Message::SeekRelative(secs)),
        SmtcAction::SetPosition(pos) => seek_to_duration(state, pos),
    }
}

fn handle_tray_action(state: &mut AppState, action: TrayAction) -> Task<Message> {
    match action {
        TrayAction::ShowHide => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            if state.window_visible {
                navigation::hide_main_window(state, id)
            } else {
                navigation::show_main_window(state, id)
            }
        }
        TrayAction::Show => {
            let Some(id) = state.main_window_id else {
                return Task::none();
            };
            navigation::show_main_window(state, id)
        }
        TrayAction::PlayPause => update(state, Message::TogglePlayPause),
        TrayAction::Previous => update(state, Message::PreviousTrack),
        TrayAction::Next => update(state, Message::NextTrack),
        TrayAction::Quit => navigation::graceful_shutdown(state),
    }
}

pub(super) fn sync_integrations(state: &mut AppState) {
    let current = state.queue.current.as_ref();
    state.smtc.update_metadata(current, state.player.duration);
    state
        .smtc
        .update_playback(state.player.playback_state, state.player.position);

    let track_label = current.map(|t| format!("{} — {}", t.title, t.artist_display()));
    let tooltip = match &track_label {
        Some(label) => format!("{label} · Sona"),
        None => "Sona".to_owned(),
    };
    state.tray.set_tooltip(&tooltip);
    state.tray.set_playback_label(
        track_label.as_deref(),
        state.player.playback_state.is_playing(),
    );

    let presence = current.map(|track| PresenceSnapshot {
        track: track.clone(),
        state: state.player.playback_state,
        position: state.player.position,
        duration: state.player.duration,
    });
    state.discord_rpc.update(presence);
    connect_mod::push_local_state_if_active(state, true);
}

fn peek_upcoming_track(state: &AppState) -> Option<Track> {
    if let Some(st) = &state.room.state {
        return st.queue.first().map(RoomTrack::to_track);
    }
    state.queue.peek_next().cloned()
}

pub(super) fn clear_prepared_next_audio(state: &mut AppState) {
    if state.prepared_next_track_id.take().is_some()
        && let Some(engine) = &state.audio_engine
    {
        let _ = engine.try_send(AudioCommand::ClearPreparedNext);
    }
}

fn maybe_send_prepare_next_for_ready_file(
    state: &mut AppState,
    track_id: &str,
    path: std::path::PathBuf,
) {
    let Some(next) = peek_upcoming_track(state) else {
        clear_prepared_next_audio(state);
        return;
    };
    if next.id != track_id {
        return;
    }
    if state.prepared_next_track_id.as_deref() == Some(track_id) {
        return;
    }
    let auto_chain = state.room.state.is_none();
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::PrepareNext {
            track: next,
            source: AudioSource::LocalFile(path),
            auto_chain,
        });
        state.prepared_next_track_id = Some(track_id.to_owned());
    }
}

pub(super) fn prefetch_and_prepare_upcoming(state: &mut AppState) -> Task<Message> {
    let mut tasks = Vec::new();
    let upcoming: Vec<Track> = if let Some(st) = &state.room.state {
        st.queue.iter().take(3).map(RoomTrack::to_track).collect()
    } else {
        let curr_id = state.queue.current.as_ref().map(|t| t.id.as_str());
        let mut list: Vec<Track> = Vec::with_capacity(3);
        if let Some(first) = state.queue.peek_next() {
            list.push(first.clone());
        }
        for t in state.queue.up_next.iter().take(3) {
            if Some(t.id.as_str()) != curr_id && !list.iter().any(|x| x.id == t.id) {
                list.push(t.clone());
                if list.len() >= 3 {
                    break;
                }
            }
        }
        list
    };

    if upcoming.is_empty() {
        clear_prepared_next_audio(state);
        return Task::none();
    }

    let head = upcoming[0].clone();
    if state.prepared_next_track_id.as_deref() != Some(head.id.as_str()) {
        clear_prepared_next_audio(state);
    }

    let cover_urls: Vec<String> = upcoming
        .iter()
        .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
        .collect();
    if !cover_urls.is_empty() {
        tasks.push(search_library::prefetch_images_task(state, cover_urls));
    }
    if let Some(head_cover) = head.best_thumbnail_url() {
        tasks.push(lyrics_mod::ensure_blurred_backdrop_task(
            state,
            head_cover.to_owned(),
        ));
    }
    if !state.lyrics_cache.contains(&head.id) {
        let disk_dir = state.lyrics_cache.disk_dir();
        let tid = head.id.clone();
        let artist = head.artist_display();
        let title = head.title.clone();
        let album = head.album.as_ref().map(|a| a.name.clone());
        let duration_secs = head.duration_secs;
        let local_audio_path = match head.resolved_source() {
            TrackSource::LocalFile { path } => Some(std::path::PathBuf::from(path)),
            _ => None,
        };
        tasks.push(Task::perform(
            async move {
                let result = lyrics::fetch_or_load_lyrics_entry(
                    disk_dir,
                    tid.clone(),
                    artist,
                    title,
                    album,
                    duration_secs,
                    local_audio_path,
                    false,
                )
                .await;
                (tid, result)
            },
            |(track_id, result)| Message::LyricsLoaded { track_id, result },
        ));
    }

    let head_local = if state.config.audio.prefer_local_lossless {
        local::find_matching_local_lossless(&head, &state.local_library.local_tracks)
    } else {
        None
    }
    .or_else(|| {
        state
            .stream_resolver
            .peek_cached_file(&head.resolved_source())
    });

    let remote_sources: Vec<TrackSource> = upcoming.iter().map(Track::resolved_source).collect();

    if let Some(ready_path) = head_local {
        maybe_send_prepare_next_for_ready_file(state, &head.id, ready_path);
        if remote_sources.len() > 1 {
            state
                .stream_resolver
                .prefetch_queue(remote_sources[1..].to_vec());
        }
    } else {
        let rx = state
            .stream_resolver
            .prefetch_queue_and_notify_head(remote_sources);
        let head_id = head.id;
        tasks.push(Task::perform(
            async move { rx.await.ok().flatten().map(|path| (head_id, path)) },
            |ready| match ready {
                Some((track_id, path)) => Message::NextTrackAudioReady { track_id, path },
                None => Message::Noop,
            },
        ));
    }

    Task::batch(tasks)
}

fn maybe_prefetch_next_track(state: &mut AppState) {
    let (Some(curr), Some(total)) = (&state.queue.current, state.player.duration) else {
        return;
    };
    if total.is_zero() {
        return;
    }

    let fraction = state.player.position.as_secs_f32() / total.as_secs_f32();
    if fraction < PREFETCH_PROGRESS_THRESHOLD {
        return;
    }

    if state.prefetched_for_track_id.as_deref() == Some(curr.id.as_str()) {
        return;
    }

    state.prefetched_for_track_id = Some(curr.id.clone());

    if let Some(next) = peek_upcoming_track(state)
        && next.id != curr.id
    {
        if let Some(ready_path) = state
            .stream_resolver
            .peek_cached_file(&next.resolved_source())
        {
            maybe_send_prepare_next_for_ready_file(state, &next.id, ready_path);
        } else {
            state
                .stream_resolver
                .prefetch_source(next.resolved_source());
        }
    }
}

fn stop_playback(state: &mut AppState) {
    finish_listen(state, false);
    state.playing_wave = false;
    state.refill_seq = None;
    state.playback_generation = state.playback_generation.wrapping_add(1);
    state.stream_resolver.cancel_foreground();
    clear_prepared_next_audio(state);
    state.prefetched_for_track_id = None;
    state.player.playback_state = PlaybackState::Stopped;
    state.player.position = Duration::ZERO;
    state.player.seeking_fraction = None;
    state.player.format_info = None;
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::Stop);
    }
    sync_integrations(state);
    rooms_mod::report_listening_status(state);
}

fn seek_to_duration(state: &mut AppState, target: Duration) -> Task<Message> {
    if state.room.state.is_some() && !state.room.can_broadcast() {
        return Task::none();
    }
    let clamped = match state.player.duration {
        Some(total) => target.min(total),
        None => target,
    };
    state.player.position = clamped;

    if state.player.playback_state == PlaybackState::Stopped {
        if state.queue.current.is_some() {
            state.pending_restore_seek_ms = Some(clamped.as_millis() as u64);
            state.save_session_in_background();
        }
        if let Some(scroll_task) = lyrics_mod::sync_active_lyric_and_scroll(state, true) {
            return scroll_task;
        }
        return Task::none();
    }

    state.seek_seq = state.seek_seq.wrapping_add(1);
    let seq = state.seek_seq;
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SeekTo {
            position: clamped,
            seq,
        });
    }
    state.save_session_in_background();
    if state.room.can_broadcast() {
        state.rooms_client.send(RoomCommand::Seek {
            position_ms: clamped.as_millis() as i64,
        });
    }
    sync_integrations(state);
    if let Some(scroll_task) = lyrics_mod::sync_active_lyric_and_scroll(state, true) {
        return scroll_task;
    }
    Task::none()
}

fn toggle_like_and_sync(state: &mut AppState, track: Track) -> Task<Message> {
    let was_liked = state.is_track_liked(&track);
    let now_liked = !was_liked;

    if now_liked
        && state
            .queue
            .current
            .as_ref()
            .is_some_and(|c| c.id == track.id)
    {
        let now = Instant::now();
        state.anim.now = now;
        state.anim.like_pop.trigger(now);
    }

    // Record taste signal regardless of online/local target.
    let inferred = state.taste_profile.genres_for_track(&track);
    state
        .taste_profile
        .record_like(&track, now_liked, rooms::now_unix_ms() / 1000);
    state.wave_session.record_like(&track, now_liked, &inferred);
    state.taste_profile.save_in_background();

    // When signed into YouTube Music and the track is a YouTube Music video, sync directly to
    // YouTube Music's real "Liked Music" library instead of saving locally!
    if state.auth_status.is_authenticated()
        && let Some(video_id) = crate::ytm::client::ytm_video_id(&track)
        && let Some(client) = state.ytm_client.clone()
    {
        // Clean up any stale local copy of this YTM track so Liked Songs stays 100% synced.
        if state.local_library.unlike_by_id(&track.id) {
            state.local_library.save_in_background();
        }
        apply_ytm_like_optimistic(state, &track, now_liked);

        let track_clone = track.clone();
        return Task::perform(
            async move {
                client
                    .set_track_like(&video_id, now_liked)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |result| Message::YtmLikeSyncFinished {
                track: track_clone,
                liked: now_liked,
                result,
            },
        );
    }

    // Offline / non-YTM (SoundCloud / Local) fallback: persist in local library.
    let stored = state.local_library.toggle_like(&track);
    if stored {
        state.liked_track_ids.insert(track.id.clone());
    } else {
        state.liked_track_ids.remove(&track.id);
    }
    state.local_library.save_in_background();
    if let Some(curr) = &mut state.queue.current
        && curr.id == track.id
    {
        curr.like_status = if stored {
            LikeStatus::Like
        } else {
            LikeStatus::Indifferent
        };
    }

    if stored
        && !state.auth_status.is_authenticated()
        && crate::ytm::client::ytm_video_id(&track).is_some()
    {
        state.show_toast(
            t(
                state.lang(),
                "Сохранено локально · войдите в Google для синхронизации с YouTube Music",
                "Saved locally · sign in with Google to sync with YouTube Music",
            ),
            false,
        );
    }
    Task::none()
}

fn apply_ytm_like_optimistic(state: &mut AppState, track: &Track, liked: bool) {
    if liked {
        state.liked_track_ids.insert(track.id.clone());
        let mut liked_copy = track.clone();
        liked_copy.like_status = LikeStatus::Like;
        if let Some(ref mut pl) = state.liked_songs {
            pl.tracks.retain(|t| t.id != track.id);
            pl.tracks.insert(0, liked_copy);
            pl.track_count = Some(pl.tracks.len() as u64);
        }
    } else {
        state.liked_track_ids.remove(&track.id);
        if let Some(ref mut pl) = state.liked_songs {
            pl.tracks.retain(|t| t.id != track.id);
            pl.track_count = Some(pl.tracks.len() as u64);
        }
    }

    if let Some(curr) = &mut state.queue.current
        && curr.id == track.id
    {
        curr.like_status = if liked {
            LikeStatus::Like
        } else {
            LikeStatus::Indifferent
        };
    }
}

/// Case-insensitive live filter for tracks inside a playlist, album, or Liked Songs view.
pub fn filter_collection_tracks(tracks: &[Track], query: &str) -> Vec<Track> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return tracks.to_vec();
    }
    let terms: Vec<&str> = q.split_whitespace().collect();
    tracks
        .iter()
        .filter(|t| {
            let title = t.title.to_lowercase();
            let artist = t.artist_display().to_lowercase();
            let album = t
                .album
                .as_ref()
                .map(|a| a.name.to_lowercase())
                .unwrap_or_default();
            terms
                .iter()
                .all(|term| title.contains(term) || artist.contains(term) || album.contains(term))
        })
        .cloned()
        .collect()
}

fn find_track_by_id(state: &AppState, track_id: &str) -> Option<Track> {
    if let Some(curr) = &state.queue.current
        && curr.id == track_id
    {
        return Some(curr.clone());
    }
    if let Some(t) = state.queue.up_next.iter().find(|t| t.id == track_id) {
        return Some(t.clone());
    }
    if let Some(t) = state.queue.history.iter().rev().find(|t| t.id == track_id) {
        return Some(t.clone());
    }
    if let Some(t) = state
        .local_library
        .local_tracks
        .iter()
        .find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    if let Some(t) = state
        .local_library
        .liked_tracks
        .iter()
        .find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    if let Some(t) = state.wave_tracks.iter().find(|t| t.id == track_id) {
        return Some(t.clone());
    }
    for sec in &state.home_sections {
        for item in &sec.items {
            if let HomeItem::Track(t) = item
                && t.id == track_id
            {
                return Some(t.clone());
            }
        }
    }
    if let Some(res) = &state.search_results
        && let Some(t) = res.songs.iter().find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    if let Some(detail) = &state.detail_content {
        let slice = match detail {
            DetailContent::Playlist(p) => &p.tracks,
            DetailContent::Album(a) => &a.tracks,
            DetailContent::Artist(a) => &a.top_tracks,
        };
        if let Some(t) = slice.iter().find(|t| t.id == track_id) {
            return Some(t.clone());
        }
    }
    if let Some(pl) = &state.liked_songs
        && let Some(t) = pl.tracks.iter().find(|t| t.id == track_id)
    {
        return Some(t.clone());
    }
    for pl in &state.playlists.playlists {
        if let Some(t) = pl.tracks.iter().find(|t| t.id == track_id) {
            return Some(t.clone());
        }
    }
    None
}

fn active_collection_tracks(state: &AppState) -> Option<Vec<Track>> {
    match &state.route {
        Route::LikedSongs => {
            let tracks = search_library::merged_liked_tracks(state);
            (!tracks.is_empty()).then_some(tracks)
        }
        Route::SyncedPlaylist { id } => state.playlists.get(id).map(|p| p.tracks.clone()),
        Route::Playlist { .. } | Route::Album { .. } | Route::Artist { .. } => {
            match state.detail_content.as_ref()? {
                DetailContent::Playlist(p) => Some(p.tracks.clone()),
                DetailContent::Album(a) => Some(a.tracks.clone()),
                DetailContent::Artist(a) => Some(a.top_tracks.clone()),
            }
        }
        _ => None,
    }
}

/// Spawns a non-blocking background waveform extraction task for `track_id` from a local or cached audio file.
fn ensure_waveform_task(
    state: &AppState,
    track_id: String,
    audio_path: std::path::PathBuf,
) -> Task<Message> {
    ensure_waveform_task_inner(state, track_id, audio_path, true)
}

fn ensure_waveform_task_inner(
    state: &AppState,
    track_id: String,
    audio_path: std::path::PathBuf,
    cancel_previous: bool,
) -> Task<Message> {
    if state.waveform_cache.contains_key(&track_id) {
        return Task::none();
    }
    let cancel_pair = if cancel_previous {
        let seq = state
            .waveform_seq
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
            .wrapping_add(1);
        Some((state.waveform_seq.clone(), seq))
    } else {
        None
    };
    let cache_dir =
        crate::storage::config::SonaPaths::default_root().map(|p| p.waveforms_cache_dir());

    Task::perform(
        async move {
            let tid = track_id.clone();
            let peaks = tokio::task::spawn_blocking(move || {
                let cancel_ref = cancel_pair.as_ref().map(|(a, s)| (a.as_ref(), *s));
                crate::audio::waveform::load_or_extract_waveform(
                    &tid,
                    &audio_path,
                    cache_dir.as_deref(),
                    cancel_ref,
                )
            })
            .await
            .ok()
            .flatten();
            (track_id, peaks)
        },
        |(track_id, peaks)| Message::WaveformLoaded { track_id, peaks },
    )
}
