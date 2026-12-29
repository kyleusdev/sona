use std::time::{Duration, Instant};

use iced::widget::scrollable;
use iced::{Task, widget};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, lyrics_scrollable_id};
use crate::ytm::lyrics::{
    self, LyricsData, LyricsEntry, LyricsSource, LyricsSyncEngine, LyricsSyncSnapshot,
};
use crate::ytm::models::{Track, TrackSource};

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        Message::RetryLyrics => {
            if let Some(track) = state.queue.current.clone() {
                state.lyrics_cache.remove(&track.id);
                state.lyrics_error = None;
                state.lyrics_auto_scroll = true;
                return ensure_lyrics_task(state, &track, true);
            }
            Task::none()
        }
        Message::LyricsScrolled {
            relative_y,
            scrollable_height,
        } => {
            state.lyrics_current_scroll_y = relative_y.clamp(0.0, 1.0);
            // Short songs that fit inside the viewport cannot be manually scrolled; never disable auto-scroll.
            if scrollable_height <= 8.0 {
                return Task::none();
            }
            // Distinguish user manual scrolling from our own programmatic spring auto-scroll.
            let recently_scrolled = state
                .last_programmatic_scroll_at
                .is_some_and(|at| at.elapsed() < Duration::from_millis(320));
            let near_target = state
                .last_auto_scroll_y
                .is_some_and(|target| (relative_y - target).abs() < 0.11);
            let spring_min = state
                .anim
                .lyrics_scroll_spring
                .value
                .min(state.anim.lyrics_scroll_spring.target)
                - 0.08;
            let spring_max = state
                .anim
                .lyrics_scroll_spring
                .value
                .max(state.anim.lyrics_scroll_spring.target)
                + 0.08;
            let along_spring = relative_y >= spring_min && relative_y <= spring_max;
            if !(recently_scrolled && (near_target || along_spring)) {
                state.lyrics_auto_scroll = false;
                state.anim.lyrics_scroll_driving = false;
                state.anim.lyrics_scroll_spring.snap(relative_y);
            }
            Task::none()
        }
        Message::ResumeLyricsAutoScroll => {
            state.lyrics_auto_scroll = true;
            sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none)
        }
        Message::CopyCurrentLyrics => {
            if let Some(curr) = &state.queue.current
                && let Some(entry) = state.lyrics_cache.peek_entry(&curr.id)
            {
                let copied = match &entry.data {
                    LyricsData::Synced(lines) => Some(
                        lines
                            .iter()
                            .map(|l| l.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                    LyricsData::Plain(lines) => Some(lines.join("\n")),
                    LyricsData::Instrumental | LyricsData::NotFound => None,
                };
                if let Some(body) = copied
                    && !body.trim().is_empty()
                {
                    state.show_toast(
                        t(state.lang(), "Текст песни скопирован.", "Lyrics copied."),
                        false,
                    );
                    return iced::clipboard::write(body);
                }
            }
            Task::none()
        }
        Message::LyricsOffsetAdjust(delta_ms) => {
            if let Some(track_id) = state.queue.current.as_ref().map(|t| t.id.clone())
                && let Some(current_offset) = state
                    .lyrics_cache
                    .peek_entry(&track_id)
                    .map(|e| e.user_offset_ms)
            {
                let next =
                    LyricsSyncEngine::clamp_offset_ms(current_offset.saturating_add(delta_ms));
                state.lyrics_cache.set_user_offset(&track_id, next);
                return sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none);
            }
            Task::none()
        }
        Message::LyricsOffsetReset => {
            if let Some(track_id) = state.queue.current.as_ref().map(|t| t.id.clone()) {
                state.lyrics_cache.set_user_offset(&track_id, 0);
                return sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none);
            }
            Task::none()
        }
        Message::ToggleLyricsWordHighlight => {
            state.lyrics_word_highlight_enabled = !state.lyrics_word_highlight_enabled;
            Task::none()
        }
        Message::ToggleLyricsImportPanel => {
            let now = Instant::now();
            state.anim.now = now;
            state.lyrics_import_open = !state.lyrics_import_open;
            state
                .anim
                .lyrics_import
                .go_mut(state.lyrics_import_open, now);
            Task::none()
        }
        Message::LyricsImportInputChanged(val) => {
            state.lyrics_import_input = val;
            Task::none()
        }
        Message::LyricsImportSubmit => {
            let lang = state.lang();
            let Some(curr) = state.queue.current.clone() else {
                state.show_toast(
                    t(
                        lang,
                        "Нет активного трека для загрузки текста.",
                        "No active track to load lyrics for.",
                    ),
                    true,
                );
                return Task::none();
            };
            let raw = state.lyrics_import_input.trim().to_owned();
            if raw.is_empty() {
                state.show_toast(
                    t(
                        lang,
                        "Укажите путь к .lrc файлу или вставьте текст LRC.",
                        "Enter a path to an .lrc file or paste LRC text.",
                    ),
                    true,
                );
                return Task::none();
            }

            // Accept either direct pasted LRC text (`[00:12.00]...`) or a local `.lrc` file path!
            if raw.contains('\n') || (raw.starts_with('[') && raw.contains(']')) {
                let parsed = lyrics::parse_lrc_document(&raw);
                if let Some(entry) = LyricsEntry::from_parsed_lrc(
                    parsed,
                    LyricsSource::UserFile(t(lang, "вставленный .lrc", "pasted .lrc").to_owned()),
                ) {
                    let disk_dir = state.lyrics_cache.disk_dir();
                    let track_id = curr.id.clone();
                    let entry_for_disk = entry.clone();
                    if let Some(dir) = disk_dir {
                        tokio::spawn(async move {
                            let path = lyrics::disk_path_in_dir(&dir, &track_id);
                            if let Ok(json) = serde_json::to_vec(&entry_for_disk) {
                                let tmp = path.with_extension("json.tmp");
                                if tokio::fs::write(&tmp, &json).await.is_ok() {
                                    let _ = tokio::fs::rename(&tmp, &path).await;
                                }
                            }
                        });
                    }
                    state.lyrics_cache.insert_entry(curr.id.clone(), entry);
                    state.lyrics_error = None;
                    state.lyrics_import_input.clear();
                    state.lyrics_import_open = false;
                    state.lyrics_auto_scroll = true;
                    state.show_toast(t(lang, "Текст LRC загружен.", "LRC lyrics loaded."), false);
                    return sync_active_lyric_and_scroll(state, true).unwrap_or_else(Task::none);
                }
                state.show_toast(
                    t(
                        lang,
                        "Не удалось распознать текст LRC.",
                        "Could not parse LRC text.",
                    ),
                    true,
                );
                return Task::none();
            }

            let disk_dir = state.lyrics_cache.disk_dir();
            let track_id = curr.id.clone();
            state.lyrics_loading_for = Some(track_id.clone());
            state.lyrics_import_open = false;
            state.lyrics_import_input.clear();
            Task::perform(
                async move {
                    let result = lyrics::load_local_lrc_file(
                        std::path::PathBuf::from(raw),
                        disk_dir,
                        track_id.clone(),
                    )
                    .await;
                    (track_id, result)
                },
                |(track_id, result)| Message::LyricsLoaded { track_id, result },
            )
        }
        Message::LyricsLoaded { track_id, result } => {
            if state.lyrics_loading_for.as_deref() == Some(track_id.as_str()) {
                state.lyrics_loading_for = None;
            }
            let is_current = state
                .queue
                .current
                .as_ref()
                .is_some_and(|t| t.id == track_id);
            match result {
                Ok(entry) => {
                    if is_current {
                        state.lyrics_error = None;
                    }
                    state.lyrics_cache.insert_entry(track_id, entry);
                    if is_current
                        && let Some(scroll_task) = sync_active_lyric_and_scroll(state, true)
                    {
                        return scroll_task;
                    }
                }
                Err(err) => {
                    tracing::warn!(track_id, error = %err, "Lyrics load failed");
                    if is_current {
                        state.lyrics_error = Some(err);
                    }
                }
            }
            Task::none()
        }
        _ => Task::none(),
    }
}

pub(super) fn ensure_blurred_backdrop_task(state: &AppState, url: String) -> Task<Message> {
    if !state.image_cache.claim_blurred(&url) {
        return Task::none();
    }
    let cache = state.image_cache.clone();
    Task::perform(
        async move {
            let ok = cache.fetch_blurred(url.clone()).await.is_ok();
            (url, ok)
        },
        |(url, ok)| Message::BackdropBlurred { url, ok },
    )
}

pub(super) fn ensure_lyrics_task(
    state: &mut AppState,
    track: &Track,
    force: bool,
) -> Task<Message> {
    if !force && state.lyrics_cache.contains(&track.id) {
        return Task::none();
    }
    if !force && state.lyrics_loading_for.as_deref() == Some(track.id.as_str()) {
        return Task::none();
    }

    state.lyrics_loading_for = Some(track.id.clone());
    state.lyrics_error = None;

    let disk_dir = state.lyrics_cache.disk_dir();
    let track_id = track.id.clone();
    let artist = track.artist_display();
    let title = track.title.clone();
    let album = track.album.as_ref().map(|a| a.name.clone());
    let duration_secs = track.duration_secs;
    let local_audio_path = match track.resolved_source() {
        TrackSource::LocalFile { path } => Some(std::path::PathBuf::from(path)),
        _ => None,
    };

    Task::perform(
        async move {
            let result = lyrics::fetch_or_load_lyrics_entry(
                disk_dir,
                track_id.clone(),
                artist,
                title,
                album,
                duration_secs,
                local_audio_path,
                force,
            )
            .await;
            (track_id, result)
        },
        |(track_id, result)| Message::LyricsLoaded { track_id, result },
    )
}

/// Evaluates real-time synced lyric line + word-level karaoke state strictly from actual audio
/// playback position, and drives smooth critically-damped scrolling when the active line changes.
pub(super) fn sync_active_lyric_and_scroll(
    state: &mut AppState,
    force_scroll: bool,
) -> Option<Task<Message>> {
    let curr = state.queue.current.as_ref()?;
    let entry = state.lyrics_cache.peek_entry(&curr.id)?;
    let LyricsData::Synced(lines) = &entry.data else {
        state.active_lyric_index = None;
        state.lyrics_sync = LyricsSyncSnapshot::default();
        return None;
    };

    let snapshot = entry.evaluate(
        state.player.display_position(),
        state.player.playback_speed,
        state.player.duration,
    );
    let prev_idx = state.active_lyric_index;
    let new_idx = snapshot.active_line;
    let changed = new_idx != prev_idx;
    let now = Instant::now();
    state.active_lyric_index = new_idx;
    state.lyrics_sync = snapshot;

    if changed {
        state.anim.on_active_lyric_changed(prev_idx, now);
    }

    let target_idx = new_idx.or(state.lyrics_sync.next_line)?;
    let target_y = crate::ui::lyrics_renderer::compute_centered_scroll_offset(lines, target_idx);

    if !state.lyrics_open || !state.lyrics_auto_scroll || (!changed && !force_scroll) {
        // Keep the scroll spring tracking the active line while fullscreen is closed so
        // opening mid-song or changing lines never starts a spring from stale `0.0`.
        if !state.lyrics_open {
            state.anim.set_lyrics_scroll_target(target_y, true);
        }
        return None;
    }

    if force_scroll || state.last_auto_scroll_y.is_none() {
        state.anim.set_lyrics_scroll_target(target_y, true);
        state.last_auto_scroll_y = Some(target_y);
        state.lyrics_current_scroll_y = target_y;
        state.last_programmatic_scroll_at = Some(now);
        Some(widget::operation::snap_to(
            lyrics_scrollable_id(),
            scrollable::RelativeOffset {
                x: 0.0,
                y: target_y,
            },
        ))
    } else {
        // Drive smooth critically-damped spring scrolling across animation frames!
        state.anim.set_lyrics_scroll_target(target_y, false);
        None
    }
}
