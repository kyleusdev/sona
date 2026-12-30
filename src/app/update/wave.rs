use std::time::Instant;

use iced::Task;

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, SourceFilter, WaveMood};
use crate::audio::commands::PlaybackState;
use crate::rooms;
use crate::ytm::client::{WaveSeedPool, ytm_video_id};
use crate::ytm::models::{HomeItem, Track, TrackSource};

use super::{navigation, playback, search_library, update, update_inner};

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        Message::PlayMyWave => {
            if state.playing_wave
                && state.player.playback_state.is_playing()
                && state.queue.current.is_some()
            {
                return update(state, Message::TogglePlayPause);
            }
            if state.playing_wave
                && state.queue.current.is_some()
                && state.player.playback_state == PlaybackState::Paused
            {
                return update(state, Message::TogglePlayPause);
            }
            let wave_tracks = collect_wave_tracks(state);
            if !wave_tracks.is_empty() {
                if let Some(first) = state.queue.play_list(wave_tracks, 0) {
                    return playback::dispatch_wave_track(state, first);
                }
            } else {
                state.show_toast(
                    t(state.lang(), "Волна загружается...", "Loading wave..."),
                    false,
                );
            }
            Task::none()
        }
        Message::PlayWaveTrack { start_index } => {
            let wave_tracks = collect_wave_tracks(state);
            if let Some(track) = state.queue.play_list(wave_tracks, start_index) {
                playback::dispatch_wave_track(state, track)
            } else {
                Task::none()
            }
        }
        Message::AddWaveToQueue => {
            let wave_tracks = collect_wave_tracks(state);
            if !wave_tracks.is_empty() {
                let count = wave_tracks.len();
                state.queue.extend_queue(wave_tracks);
                state.save_session_in_background();
                state.show_toast(
                    if state.lang().is_en() {
                        format!("Added {count} tracks to queue")
                    } else {
                        format!("Добавлено в очередь: {count}")
                    },
                    false,
                );
                return playback::prefetch_and_prepare_upcoming(state);
            }
            Task::none()
        }
        Message::ToggleWaveConfig => {
            let now = std::time::Instant::now();
            state.anim.now = now;
            state.wave_config_open = !state.wave_config_open;
            state.anim.wave_config.go_mut(state.wave_config_open, now);
            Task::none()
        }
        Message::WaveMoodSelected(mood) => {
            state.wave_mood = mood;
            state.wave_page = 0;
            let lang = state.lang();
            state.show_toast(
                if lang.is_en() {
                    format!("Wave tuned: {}", mood.label_localized(lang))
                } else {
                    format!("Волна настроена: {}", mood.label_localized(lang))
                },
                false,
            );
            fetch_wave_tracks_for_mood(state, mood)
        }
        Message::WaveLanguageSelected(lang_filter) => {
            state.wave_language = lang_filter;
            state.wave_page = 0;
            let lang = state.lang();
            state.show_toast(
                if lang.is_en() {
                    format!("Wave language: {}", lang_filter.label(lang))
                } else {
                    format!("Язык волны: {}", lang_filter.label(lang))
                },
                false,
            );
            fetch_wave_tracks_for_mood(state, state.wave_mood)
        }
        Message::WaveMoodSlideDrag(center_x) => {
            let (pill_x, pill_w, idx) = crate::ui::animated_controls::interpolate_variable_pill(
                &crate::ui::animated_controls::WAVE_MOOD_PILL_WIDTHS,
                crate::ui::animated_controls::WAVE_MOOD_PILL_SPACING,
                center_x,
            );
            state.anim.drag_wave_mood_pill(pill_x, pill_w);
            if let Some(&mood) = WaveMood::ALL.get(idx)
                && state.wave_mood != mood
            {
                state.wave_mood = mood;
                state.wave_page = 0;
            }
            Task::none()
        }
        Message::WaveMoodSlideRelease(mood) => {
            state.wave_mood = mood;
            if let Some(idx) = WaveMood::ALL.iter().position(|&m| m == mood) {
                state.anim.set_wave_mood_index(idx);
            }
            state.wave_page = 0;
            let lang = state.lang();
            state.show_toast(
                if lang.is_en() {
                    format!("Wave tuned: {}", mood.label_localized(lang))
                } else {
                    format!("Волна настроена: {}", mood.label_localized(lang))
                },
                false,
            );
            fetch_wave_tracks_for_mood(state, mood)
        }
        Message::WavePageStep(delta) => {
            let total = collect_wave_tracks(state).len();
            let page_size = 6usize;
            let max_page = total.saturating_sub(1) / page_size;
            let next = (state.wave_page as i32 + delta).clamp(0, max_page as i32) as usize;
            state.wave_page = next;
            Task::none()
        }
        Message::QuickPicksPageStep(delta) => {
            let total = collect_quick_pick_count(state);
            let page_size = 6usize;
            let max_page = total.saturating_sub(1) / page_size;
            let next = (state.quick_picks_page as i32 + delta).clamp(0, max_page as i32) as usize;
            state.quick_picks_page = next;
            Task::none()
        }
        Message::WaveTracksLoaded { seq, result } => {
            if seq != state.wave_request_seq {
                return Task::none();
            }
            state.wave_loading = false;
            match result {
                Ok(output) if !output.tracks.is_empty() => {
                    let now_secs = rooms::now_unix_ms() / 1000;
                    for upd in &output.graph_updates {
                        state.taste_profile.ingest_artist_relationships(
                            &upd.seed_artist,
                            &upd.related_artists,
                            &upd.inferred_genres,
                        );
                    }
                    state
                        .taste_profile
                        .record_exposures(&output.tracks, now_secs);
                    state.taste_profile.save_in_background();

                    let tracks = output.tracks;
                    let mut tasks = Vec::new();
                    if state.refill_seq.take() == Some(seq)
                        && state.playing_wave
                        && state.room.state.is_none()
                    {
                        let queued: std::collections::HashSet<_> = state
                            .queue
                            .up_next
                            .iter()
                            .chain(&state.queue.current)
                            .chain(state.queue.history.iter().rev().take(30))
                            .map(|t| t.id.clone())
                            .collect();
                        state.queue.extend_queue(
                            tracks
                                .iter()
                                .filter(|t| {
                                    matches_source_filter(t, state.source_filter)
                                        && !queued.contains(&t.id)
                                })
                                .cloned(),
                        );
                        state.save_session_in_background();
                        tasks.push(playback::prefetch_and_prepare_upcoming(state));
                    }
                    let urls: Vec<String> = tracks
                        .iter()
                        .take(36)
                        .filter_map(|t| t.best_thumbnail_url().map(str::to_owned))
                        .collect();
                    state.wave_tracks = tracks;
                    state.wave_page = 0;
                    // Silently pre-warm Track #1 of My Wave when playback is idle so the very
                    // first click on "Моя волна" starts instantaneously (<0.1s).
                    if !state.player.playback_state.is_playing()
                        && state.player.playback_state != PlaybackState::Loading
                        && state.room.state.is_none()
                        && let Some(first_wave) = collect_wave_tracks(state).into_iter().next()
                    {
                        state
                            .stream_resolver
                            .prewarm_idle_track(first_wave.resolved_source());
                    }
                    tasks.push(search_library::prefetch_images_task(state, urls));
                    Task::batch(tasks)
                }
                Ok(_) => Task::none(),
                Err(err) => {
                    tracing::warn!(error = %err, "Wave track fetch warning");
                    Task::none()
                }
            }
        }
        Message::DislikeTrack(track) => {
            let now = Instant::now();
            navigation::close_context_menu(state, now);
            let now_secs = rooms::now_unix_ms() / 1000;
            let inferred = state.taste_profile.genres_for_track(&track);
            state.taste_profile.record_dislike(&track, now_secs);
            state.wave_session.record_dislike(&track, &inferred);
            state.taste_profile.save_in_background();

            // Remove rejected track from current wave list & unplayed queue immediately.
            state.wave_tracks.retain(|t| t.id != track.id);
            state.queue.up_next.retain(|t| t.id != track.id);
            if state.playing_wave && state.room.state.is_none() && state.queue.up_next.len() > 1 {
                playback::rerank_remaining_wave_up_next(state);
            }
            state.show_toast(
                t(
                    state.lang(),
                    "Учтём — будем реже предлагать похожее",
                    "Noted — we'll suggest less like this",
                ),
                false,
            );

            let is_currently_playing = state
                .queue
                .current
                .as_ref()
                .is_some_and(|c| c.id == track.id);
            if is_currently_playing && state.room.state.is_none() {
                update_inner(state, Message::NextTrack)
            } else {
                playback::prefetch_and_prepare_upcoming(state)
            }
        }
        _ => Task::none(),
    }
}

/// Collects tracks for "Моя волна" (filtered by active topbar source pill).
///
/// Uses personalized `state.wave_tracks` exclusively when available; avoids polluting the wave
/// with unpersonalized regional charts from `state.home_sections`.
pub fn collect_wave_tracks(state: &AppState) -> Vec<Track> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for t in &state.wave_tracks {
        if matches_source_filter(t, state.source_filter) && seen.insert(t.id.clone()) {
            out.push(t.clone());
        }
    }
    if !out.is_empty() {
        return out;
    }

    // While a personalized wave fetch is in flight for YTM/All, show loading state instead of
    // flashing unpersonalized regional charts.
    if state.wave_loading
        && matches!(
            state.source_filter,
            SourceFilter::All | SourceFilter::YouTubeMusic
        )
    {
        return out;
    }

    // Fallback for SoundCloud / Local filters, offline mode, or cold start: personal taste first.
    {
        let mut push = |t: &Track| {
            if matches_source_filter(t, state.source_filter) && seen.insert(t.id.clone()) {
                out.push(t.clone());
            }
        };

        for t in &state.local_library.liked_tracks {
            push(t);
        }
        if let Some(ref liked) = state.liked_songs {
            for t in &liked.tracks {
                push(t);
            }
        }
        for pl in &state.playlists.playlists {
            for t in &pl.tracks {
                push(t);
            }
        }
        if matches!(state.source_filter, SourceFilter::Local | SourceFilter::All) {
            for t in &state.local_library.local_tracks {
                if matches!(t.resolved_source(), TrackSource::LocalFile { .. }) {
                    push(t);
                }
            }
        }
        for t in state.queue.history.iter().rev() {
            push(t);
        }
    }

    // Last-resort cold-start fallback when the user has no personal tracks yet.
    if out.is_empty() {
        for sec in &state.home_sections {
            for item in &sec.items {
                if let HomeItem::Track(t) = item
                    && matches_source_filter(t, state.source_filter)
                    && seen.insert(t.id.clone())
                {
                    out.push(t.clone());
                }
            }
        }
    }

    out
}

pub(super) fn matches_source_filter(track: &Track, filter: SourceFilter) -> bool {
    match filter {
        SourceFilter::All => true,
        SourceFilter::YouTubeMusic => {
            matches!(track.resolved_source(), TrackSource::YouTubeMusic { .. })
        }
        SourceFilter::SoundCloud => {
            matches!(track.resolved_source(), TrackSource::SoundCloud { .. })
        }
        SourceFilter::Local => matches!(track.resolved_source(), TrackSource::LocalFile { .. }),
    }
}

/// Returns `true` if local likes, playback history, or playlists already contain at least one
/// YouTube Music track that can seed a personalized wave immediately at startup.
pub fn has_personal_wave_seeds(state: &AppState) -> bool {
    state
        .taste_profile
        .listens
        .iter()
        .any(|l| l.weight > 0 && ytm_video_id(&l.track).is_some())
        || state
            .queue
            .listens
            .iter()
            .any(|l| l.weight > 0 && ytm_video_id(&l.track).is_some())
        || state
            .queue
            .current
            .as_ref()
            .and_then(ytm_video_id)
            .is_some()
        || state
            .local_library
            .liked_tracks
            .iter()
            .any(|t| ytm_video_id(t).is_some())
        || state
            .liked_songs
            .as_ref()
            .is_some_and(|pl| pl.tracks.iter().any(|t| ytm_video_id(t).is_some()))
        || state
            .queue
            .history
            .iter()
            .any(|t| ytm_video_id(t).is_some())
        || state
            .playlists
            .playlists
            .iter()
            .any(|pl| pl.tracks.iter().any(|t| ytm_video_id(t).is_some()))
}

pub(super) fn build_wave_seed_pool(state: &AppState) -> WaveSeedPool {
    let mut recent = Vec::new();
    if let Some(ref curr) = state.queue.current
        && ytm_video_id(curr).is_some()
    {
        recent.push(curr.clone());
    }
    let listen_src = if !state.taste_profile.listens.is_empty() {
        &state.taste_profile.listens
    } else {
        &state.queue.listens
    };
    for t in listen_src
        .iter()
        .rev()
        .filter(|l| l.weight > 0)
        .map(|l| &l.track)
        .chain(
            state
                .queue
                .history
                .iter()
                .rev()
                .take(if listen_src.is_empty() { 30 } else { 0 }),
        )
        .take(40)
    {
        if ytm_video_id(t).is_some() {
            recent.push(t.clone());
        }
    }

    let mut liked = Vec::new();
    for t in state.local_library.liked_tracks.iter().take(80) {
        if ytm_video_id(t).is_some() {
            liked.push(t.clone());
        }
    }
    let has_ytm_liked = state.liked_songs.is_some();
    if let Some(ref ytm_liked) = state.liked_songs {
        for t in ytm_liked.tracks.iter().take(120) {
            if ytm_video_id(t).is_some() {
                liked.push(t.clone());
            }
        }
    }

    let mut playlist_tracks = Vec::new();
    'outer: for pl in &state.playlists.playlists {
        for t in &pl.tracks {
            if ytm_video_id(t).is_some() {
                playlist_tracks.push(t.clone());
                if playlist_tracks.len() >= 120 {
                    break 'outer;
                }
            }
        }
    }

    WaveSeedPool {
        profile: Some(state.taste_profile.clone()),
        session: Some(state.wave_session.clone()),
        listens: state.queue.listens.clone(),
        saved_album_ids: state.saved_albums.iter().map(|a| a.id.clone()).collect(),
        saved_artist_names: state.saved_artists.iter().map(|a| a.name.clone()).collect(),
        exposed: state.wave_tracks.iter().map(|t| t.id.clone()).collect(),
        queued_ids: state
            .queue
            .up_next
            .iter()
            .take(200)
            .chain(&state.queue.current)
            .map(|t| t.id.clone())
            .collect(),
        recent,
        liked,
        playlist_tracks,
        has_ytm_liked,
        authenticated: state.auth_status.has_library_cookies(),
        language_filter: state.wave_language,
    }
}

pub fn fetch_wave_tracks_for_mood(state: &mut AppState, mood: WaveMood) -> Task<Message> {
    let filter = state.source_filter;
    let client = state.ytm_client.clone();
    let mode = mood.to_mix_mode();
    if matches!(filter, SourceFilter::Local | SourceFilter::SoundCloud) || client.is_none() {
        let mut pool = build_wave_seed_pool(state);
        pool.liked = state
            .local_library
            .liked_tracks
            .iter()
            .take(200)
            .cloned()
            .collect();
        let candidates = state
            .local_library
            .local_tracks
            .iter()
            .chain(&pool.liked)
            .chain(state.playlists.playlists.iter().flat_map(|p| &p.tracks))
            .chain(state.queue.history.iter().rev())
            .filter(|t| matches_source_filter(t, filter))
            .take(2500)
            .cloned()
            .collect();
        state.wave_request_seq = state.wave_request_seq.wrapping_add(1);
        let seq = state.wave_request_seq;
        state.wave_loading = true;
        return Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::ytm::client::WaveGenerationOutput {
                    tracks: crate::ytm::wave::rank_library(&pool, candidates, mode),
                    graph_updates: Vec::new(),
                })
                .await
                .map_err(|e| e.to_string())
            },
            move |result| Message::WaveTracksLoaded { seq, result },
        );
    }
    let Some(client) = client else {
        state.wave_loading = false;
        return Task::none();
    };
    state.wave_request_seq = state.wave_request_seq.wrapping_add(1);
    let seq = state.wave_request_seq;
    state.wave_loading = true;
    let pool = build_wave_seed_pool(state);

    Task::perform(
        async move {
            let result = client
                .generate_wave_enriched(pool, mode, 36)
                .await
                .map_err(|e| e.to_string());
            (seq, result)
        },
        |(seq, result)| Message::WaveTracksLoaded { seq, result },
    )
}

fn collect_quick_pick_count(state: &AppState) -> usize {
    let mut count = 0usize;
    for sec in &state.home_sections {
        for item in &sec.items {
            match item {
                HomeItem::Album(_) | HomeItem::Playlist(_) => count += 1,
                HomeItem::Track(_) => {}
            }
        }
    }
    if count == 0 {
        count = collect_wave_tracks(state).len();
    }
    count
}
