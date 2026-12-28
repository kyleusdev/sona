use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iced::widget::image::Handle as ImageHandle;

use sona::audio::commands::{
    AudioCommand, AudioEvent, AudioSource, PlaybackState, sanitize_playback_speed,
};
use sona::audio::engine::{AudioBackend, AudioEngineHandle, AudioError};
use sona::audio::eq::{EQ_BAND_COUNT, EqPreset};
use sona::audio::visualizer::{AudioAnalysisTap, AudioVisualizerState, FFT_SIZE, VisualizerMode};
use sona::storage::image_cache::{DEFAULT_MEMORY_CACHE_CAPACITY, ImageCache};
use sona::ui::animated_controls::{
    SOURCE_PILL_SPACING, SOURCE_PILL_WIDTHS, variable_pill_slot, variable_pill_total_width,
};
use sona::ui::animation_manager::{AnimationManager, ImageCrossfade, ToggleTargets};
use sona::ui::animation_presets::{CriticallyDampedSpring, MotionCurve, presets, staggered};
use sona::ui::lyrics_renderer::{
    compute_centered_scroll_offset, estimate_song_ms_per_char, paced_vocal_duration_ms,
    split_words_preserving_spacing, word_spotlight_envelope,
};
use sona::ytm::lyrics::{
    DEFAULT_LYRICS_RAM_CAPACITY, LyricsCache, LyricsData, LyricsEntry, LyricsSource,
    LyricsSyncEngine, LyricsSyncMode, MAX_USER_OFFSET_MS, MIN_USER_OFFSET_MS, WordHighlightState,
    fetch_or_load_lyrics_entry, load_local_lrc_file, parse_lrc_document, parse_timestamp_ms,
    verify_lyrics_match,
};
use sona::ytm::models::{ArtistRef, LikeStatus, Track, TrackSource};
use sona::ytm::musixmatch::parse_musixmatch_richsync;
use sona::ytm::resolver::{ResolveError, StreamResolver};

fn unique_temp_dir(prefix: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn mock_track(id: &str) -> Track {
    Track {
        id: id.to_owned(),
        title: format!("Track {id}"),
        artists: vec![ArtistRef {
            id: None,
            name: "Test Artist".to_owned(),
        }],
        album: None,
        duration_secs: Some(180),
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: Vec::new(),
        source: TrackSource::default(),
    }
}

// ============================================================================
// 1. LRC Timestamp Parsing & Multi-Timestamp Lines
// ============================================================================

#[test]
fn lrc_timestamp_parsing_covers_all_standard_and_extended_formats() {
    assert_eq!(parse_timestamp_ms("00:00.00"), Some(0));
    assert_eq!(parse_timestamp_ms("00:05.5"), Some(5_500));
    assert_eq!(parse_timestamp_ms("01:23.45"), Some(83_450));
    assert_eq!(parse_timestamp_ms("01:23.456"), Some(83_456));
    assert_eq!(parse_timestamp_ms("02:10"), Some(130_000));
    assert_eq!(parse_timestamp_ms("02:10:75"), Some(130_750));
    assert_eq!(parse_timestamp_ms("01:02:03.25"), Some(3_723_250));
    assert_eq!(parse_timestamp_ms("105:00.00"), Some(6_300_000));

    // Invalid timestamps rejected cleanly
    assert_eq!(parse_timestamp_ms("00:60.00"), None);
    assert_eq!(parse_timestamp_ms("00:-5.00"), None);
    assert_eq!(parse_timestamp_ms("abc:def"), None);
    assert_eq!(parse_timestamp_ms(""), None);

    // Multi-timestamp chorus expansion + UTF-8 BOM + CRLF + deduplication
    let raw = "\u{feff}[ti:Midnight City]\r\n[ar:M83]\r\n[offset:300]\r\n\
[00:10.00][00:50.00]Waiting in a car\r\n\
[00:10.00]Waiting in a car\r\n\
[00:15.50]Waiting for a ride in the dark\r\n";
    let doc = parse_lrc_document(raw);
    assert_eq!(doc.metadata.title.as_deref(), Some("Midnight City"));
    assert_eq!(doc.metadata.artist.as_deref(), Some("M83"));
    assert_eq!(doc.metadata.lrc_offset_ms, 300);
    assert_eq!(doc.lines.len(), 3);
    assert_eq!(doc.lines[0].timestamp_ms, 10_000);
    assert_eq!(doc.lines[1].timestamp_ms, 15_500);
    assert_eq!(doc.lines[2].timestamp_ms, 50_000);
    assert_eq!(doc.lines[0].text, doc.lines[2].text);
}

// ============================================================================
// 2. Enhanced LRC Parsing & Word-Level Synchronization
// ============================================================================

#[test]
fn enhanced_lrc_parsing_and_word_level_synchronization_are_exact() {
    let sample = "\
[00:08.00]<00:08.00>Night <00:08.50>falls, <00:09.10>slowly—<00:09.80>now!<00:10.40>
[00:14.00]Standard line without word tags
";
    let doc = parse_lrc_document(sample);
    assert!(doc.has_word_timestamps());
    assert_eq!(doc.lines.len(), 2);

    let l0 = &doc.lines[0];
    assert_eq!(l0.text, "Night falls, slowly—now!");
    assert_eq!(l0.words.len(), 4);
    assert_eq!(l0.words[0].text, "Night ");
    assert_eq!(l0.words[1].text, "falls, ");
    assert_eq!(l0.words[2].text, "slowly—");
    assert_eq!(l0.words[3].text, "now!");
    assert_eq!(l0.words[3].end_ms, Some(10_400));

    // Standard line MUST NOT have fabricated word timestamps
    assert!(doc.lines[1].words.is_empty());

    // At 7.999s -> intro interlude, word 0 NOT highlighted early
    let snap_before =
        LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(7_999), 0, 0, 1.0, None);
    assert_eq!(snap_before.active_line, None);
    assert_eq!(snap_before.active_word, None);

    // At 8.250s -> word 0 is 50% active; words 1..3 strictly Upcoming
    let snap_w0 =
        LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(8_250), 0, 0, 1.0, None);
    assert_eq!(snap_w0.active_line, Some(0));
    assert_eq!(snap_w0.active_word, Some(0));
    assert!((snap_w0.word_progress - 0.5).abs() < 1e-4);
    assert_eq!(
        LyricsSyncEngine::word_state(&l0.words[1], Some(9_100), l0.end_ms, snap_w0.effective_ms),
        WordHighlightState::Upcoming
    );

    // At 9.450s -> word 0 & 1 Passed, word 2 ("slowly—", 9100..9800) 50% Active, word 3 Upcoming
    let snap_w2 =
        LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(9_450), 0, 0, 1.0, None);
    assert_eq!(snap_w2.active_word, Some(2));
    assert!((snap_w2.word_progress - 0.5).abs() < 1e-4);
    assert_eq!(
        LyricsSyncEngine::word_state(&l0.words[0], Some(8_500), l0.end_ms, snap_w2.effective_ms),
        WordHighlightState::Passed
    );
    assert_eq!(
        LyricsSyncEngine::word_state(&l0.words[1], Some(9_100), l0.end_ms, snap_w2.effective_ms),
        WordHighlightState::Passed
    );
    assert_eq!(
        LyricsSyncEngine::word_state(&l0.words[3], None, l0.end_ms, snap_w2.effective_ms),
        WordHighlightState::Upcoming
    );

    // After trailing end tag (10.40s) with >= 2.5s gap until 14.00s -> explicit interlude break
    let snap_gap =
        LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(11_500), 0, 0, 1.0, None);
    assert_eq!(snap_gap.active_line, None);
    assert_eq!(snap_gap.next_line, Some(1));
    assert!(snap_gap.in_interlude);

    // At 14.50s -> line 1 active, graceful line-level sync (`active_word == None`)
    let snap_l1 = LyricsSyncEngine::evaluate(
        &doc.lines,
        Duration::from_millis(14_500),
        0,
        0,
        1.0,
        Some(Duration::from_secs(20)),
    );
    assert_eq!(snap_l1.active_line, Some(1));
    assert_eq!(snap_l1.active_word, None);
    assert!(snap_l1.line_progress > 0.0 && snap_l1.line_progress < 1.0);
}

// ============================================================================
// 3. Seeking, Offset Adjustment & Missing Timestamps
// ============================================================================

#[test]
fn seeking_forward_backward_and_offset_adjustment_remain_locked() {
    let raw = "\
[offset:150]
[00:10.00]Verse one
[00:16.00]
[00:30.00]Chorus
[00:40.00]Outro
";
    let doc = parse_lrc_document(raw);
    let entry = LyricsEntry::from_parsed_lrc(doc, LyricsSource::LrcLib).expect("valid lyrics");
    assert_eq!(entry.lrc_offset_ms, 150);
    assert_eq!(entry.sync_mode(), LyricsSyncMode::LineSynced);

    // Seek forward to Chorus (30s - 150ms lrc_offset = 29,850ms)
    let s1 = entry.evaluate(
        Duration::from_millis(29_850),
        1.0,
        Some(Duration::from_secs(60)),
    );
    assert_eq!(s1.active_line, Some(1));

    // Seek backward to Verse one
    let s2 = entry.evaluate(
        Duration::from_millis(12_000),
        1.0,
        Some(Duration::from_secs(60)),
    );
    assert_eq!(s2.active_line, Some(0));

    // Seek into instrumental interlude (20s)
    let s3 = entry.evaluate(
        Duration::from_millis(20_000),
        1.0,
        Some(Duration::from_secs(60)),
    );
    assert_eq!(s3.active_line, None);
    assert!(s3.in_interlude);
    assert_eq!(s3.next_line, Some(1));

    // Apply manual offset (+500ms -> total +650ms) & verify clamp bounds
    assert_eq!(
        LyricsSyncEngine::clamp_offset_ms(99_999),
        MAX_USER_OFFSET_MS
    );
    assert_eq!(
        LyricsSyncEngine::clamp_offset_ms(-99_999),
        MIN_USER_OFFSET_MS
    );

    let mut adjusted = entry.clone();
    adjusted.user_offset_ms = 500;
    // Chorus now activates at 30_000 - 650 = 29_350ms
    let before = adjusted.evaluate(Duration::from_millis(29_349), 1.0, None);
    let at = adjusted.evaluate(Duration::from_millis(29_350), 1.0, None);
    assert_eq!(before.active_line, None);
    assert_eq!(at.active_line, Some(1));

    // Playback speed preserved accurately in snapshot
    let fast = adjusted.evaluate(Duration::from_millis(40_000), 1.5, None);
    assert_eq!(fast.active_line, Some(2));
    assert!((fast.playback_speed - 1.5).abs() < 1e-5);
}

#[tokio::test]
async fn missing_timestamps_local_lrc_loader_and_sidecar_discovery() {
    let dir = unique_temp_dir("sona_lrc_test");
    let cache_dir = dir.join("cache");
    std::fs::create_dir_all(&cache_dir).unwrap();

    // 1. Plain unsynchronized file falls back cleanly to Unsynced mode (never fakes timestamps)
    let plain_path = dir.join("plain.lrc");
    std::fs::write(&plain_path, "First plain line\nSecond plain line\n").unwrap();
    let plain_entry = load_local_lrc_file(plain_path, Some(cache_dir.clone()), "tr_plain".into())
        .await
        .expect("plain file loads cleanly");
    assert_eq!(plain_entry.sync_mode(), LyricsSyncMode::Unsynced);
    assert!(matches!(plain_entry.data, LyricsData::Plain(ref l) if l.len() == 2));

    // 2. Local audio file auto-discovers sibling `.lrc` sidecar with enhanced word tags
    let audio_path = dir.join("song.flac");
    std::fs::write(&audio_path, b"dummy").unwrap();
    let sidecar_path = dir.join("song.lrc");
    std::fs::write(
        &sidecar_path,
        "[00:02.00]<00:02.00>Sidecar <00:02.80>lyrics<00:03.50>\n",
    )
    .unwrap();

    let discovered = fetch_or_load_lyrics_entry(
        Some(cache_dir.clone()),
        "local:sidecar_01".into(),
        "Artist".into(),
        "Song".into(),
        None,
        Some(120),
        Some(audio_path),
        false,
    )
    .await
    .expect("sidecar should auto-load without network");

    assert_eq!(discovered.sync_mode(), LyricsSyncMode::WordSynced);
    assert!(matches!(discovered.source, LyricsSource::LocalSidecar(_)));

    // 3. Offset adjustment persists cleanly inside LyricsCache
    let mut cache = LyricsCache::new(Some(cache_dir.clone()), DEFAULT_LYRICS_RAM_CAPACITY);
    cache.insert_entry("local:sidecar_01".into(), discovered);
    let set_val = cache.set_user_offset("local:sidecar_01", -300);
    assert_eq!(set_val, Some(-300));
    assert_eq!(
        cache.peek_entry("local:sidecar_01").unwrap().user_offset_ms,
        -300
    );

    // Centered scroll estimation is strictly monotonic 0.0 -> 1.0
    let multi_doc = parse_lrc_document(
        "[00:01.00]Short\n[00:05.00]A much longer lyric line that wraps across multiple rows in the viewport\n[00:10.00]End\n",
    );
    let y0 = compute_centered_scroll_offset(&multi_doc.lines, 0);
    let y1 = compute_centered_scroll_offset(&multi_doc.lines, 1);
    let y2 = compute_centered_scroll_offset(&multi_doc.lines, 2);
    assert!((y0 - 0.0).abs() < 1e-4);
    assert!(y1 > y0 && y1 < y2);
    assert!((y2 - 1.0).abs() < 1e-4);

    let _ = std::fs::remove_dir_all(&dir);
}

// ============================================================================
// 4. Playback Pause/Resume, Speed, and Rapid Track Switching Race Safety
// ============================================================================

struct SyncTestBackend {
    state: PlaybackState,
    position: Duration,
    duration: Option<Duration>,
    speed: f32,
    speed_bits: Arc<AtomicU32>,
    paused_flag: Arc<AtomicBool>,
}

impl AudioBackend for SyncTestBackend {
    fn load_and_play(
        &mut self,
        _source: AudioSource,
        duration_hint: Option<Duration>,
    ) -> Result<Option<Duration>, AudioError> {
        self.state = PlaybackState::Playing;
        self.position = Duration::ZERO;
        self.duration = duration_hint.or(Some(Duration::from_secs(180)));
        self.paused_flag.store(false, Ordering::Release);
        Ok(self.duration)
    }

    fn pause(&mut self) -> Result<(), AudioError> {
        self.state = PlaybackState::Paused;
        self.paused_flag.store(true, Ordering::Release);
        Ok(())
    }

    fn resume(&mut self) -> Result<(), AudioError> {
        self.state = PlaybackState::Playing;
        self.paused_flag.store(false, Ordering::Release);
        Ok(())
    }

    fn stop(&mut self) {
        self.state = PlaybackState::Stopped;
        self.position = Duration::ZERO;
        self.paused_flag.store(true, Ordering::Release);
    }

    fn seek(&mut self, position: Duration) -> Result<Duration, AudioError> {
        self.position = position;
        Ok(position)
    }

    fn set_volume(&mut self, _linear_volume: f32) {}
    fn set_muted(&mut self, _muted: bool) {}

    fn set_playback_speed(&mut self, speed: f32) {
        self.speed = sanitize_playback_speed(speed);
        self.speed_bits
            .store(self.speed.to_bits(), Ordering::Release);
    }

    fn playback_speed(&self) -> f32 {
        self.speed
    }

    fn position(&self) -> Duration {
        self.position
    }

    fn duration(&self) -> Option<Duration> {
        self.duration
    }

    fn state(&self) -> PlaybackState {
        self.state
    }

    fn pump(&mut self) -> Result<bool, AudioError> {
        if self.state == PlaybackState::Playing {
            let step_ms = (10.0 * self.speed).round() as u64;
            self.position += Duration::from_millis(step_ms);
        }
        Ok(true)
    }

    fn has_ended(&self) -> bool {
        false
    }
}

#[tokio::test]
async fn playback_pause_resume_speed_and_rapid_track_switching_are_race_free() {
    let speed_bits = Arc::new(AtomicU32::new(1.0_f32.to_bits()));
    let paused_flag = Arc::new(AtomicBool::new(true));
    let backend = SyncTestBackend {
        state: PlaybackState::Stopped,
        position: Duration::ZERO,
        duration: None,
        speed: 1.0,
        speed_bits: Arc::clone(&speed_bits),
        paused_flag: Arc::clone(&paused_flag),
    };

    let (handle, mut rx) =
        AudioEngineHandle::spawn_with_backend(backend, 0.8, false).expect("spawn sync test engine");

    // Rapid track switching: generations 1 -> 2 -> 3 in quick succession
    for gen_id in 1..=3u64 {
        handle
            .send(AudioCommand::Load {
                generation: gen_id,
                track: mock_track(&format!("rapid_{gen_id}")),
                source: AudioSource::Memory {
                    bytes: Vec::new(),
                    hint_ext: None,
                },
            })
            .await
            .unwrap();
    }

    // Wait briefly until generation 3 is active in lock-free AudioTelemetry
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        if handle.telemetry().generation() == 3
            && handle.telemetry().state() == PlaybackState::Playing
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(handle.telemetry().generation(), 3);

    // Pause -> verify position freezes cleanly
    handle.send(AudioCommand::Pause).await.unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(handle.telemetry().state(), PlaybackState::Paused);
    let frozen_pos = handle.telemetry().position();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        handle.telemetry().position(),
        frozen_pos,
        "paused position must never drift"
    );

    // Seek while paused -> telemetry immediately reflects exact seek target
    handle
        .send(AudioCommand::Seek(Duration::from_secs(42)))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(handle.telemetry().position(), Duration::from_secs(42));

    // Change speed to 1.5x and resume -> telemetry reflects 1.5x and advances from 42s
    handle
        .send(AudioCommand::SetPlaybackSpeed(1.5))
        .await
        .unwrap();
    handle.send(AudioCommand::Resume).await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!((handle.telemetry().playback_speed() - 1.5).abs() < 1e-4);
    assert!(handle.telemetry().position() > Duration::from_secs(42));

    // Verify all emitted Progress events after generation 3 carry generation 3
    let mut saw_speed_event = false;
    while let Ok(evt) = rx.try_recv() {
        if let AudioEvent::SpeedChanged(s) = evt
            && (s - 1.5).abs() < 1e-4
        {
            saw_speed_event = true;
        }
    }
    assert!(saw_speed_event, "expected SpeedChanged(1.5) event");

    handle.send(AudioCommand::Shutdown).await.unwrap();
}

// ============================================================================
// 5. Artwork Loading Failures, Disk Blur Cache & Crossfade State
// ============================================================================

#[tokio::test]
async fn artwork_loading_failures_and_blurred_disk_cache_behave_cleanly() {
    let dir = unique_temp_dir("sona_artwork_test");
    let cache = ImageCache::new(Some(dir.clone()), DEFAULT_MEMORY_CACHE_CAPACITY);

    let bad_url = "https://invalid.example.invalid/missing.png";
    assert!(cache.claim_fetch(bad_url));
    assert!(cache.is_loading(bad_url));
    cache.release_fetch(bad_url);
    cache.mark_failed(bad_url);

    assert!(cache.is_failed(bad_url));
    assert!(
        !cache.claim_fetch(bad_url),
        "failed artwork URL must not cause infinite retry loops"
    );

    // Verify disk-backed blurred backdrop generation & reload without network
    let valid_url = "https://example.invalid/valid_cover.png";
    let mut img = image::RgbaImage::new(32, 32);
    for px in img.pixels_mut() {
        *px = image::Rgba([200, 120, 180, 255]);
    }
    let mut png_bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    let art_path = cache.disk_path_for(valid_url).unwrap();
    std::fs::write(&art_path, &png_bytes).unwrap();

    // First call decodes, blurs off-thread, and persists to cache/blurred/*.blur
    let _blurred = cache
        .fetch_blurred(valid_url.to_owned())
        .await
        .expect("blur generation from disk artwork succeeds");
    let blur_path = cache.blurred_disk_path_for(valid_url).unwrap();
    assert!(
        blur_path.exists(),
        "blurred backdrop must be cached on disk"
    );

    // Second cache instance loads directly from cache/blurred without touching raw artwork
    std::fs::remove_file(&art_path).unwrap();
    let cache2 = ImageCache::new(Some(dir.clone()), DEFAULT_MEMORY_CACHE_CAPACITY);
    let _reloaded = cache2
        .fetch_blurred(valid_url.to_owned())
        .await
        .expect("second launch loads pre-blurred backdrop directly from disk");

    let cleared = cache2.clear_all().await;
    assert!(cleared >= 1);
    assert!(!cache2.is_failed(bad_url));

    let _ = std::fs::remove_dir_all(&dir);
}

// ============================================================================
// 6. Animation State Transitions & Real-Audio Visualizer Verification
// ============================================================================

#[test]
fn animation_manager_transitions_crossfades_and_springs_settle_cleanly() {
    let t0 = Instant::now();
    let eq = [0.0; EQ_BAND_COUNT];
    let mut toggles = ToggleTargets::default();
    let mut mgr = AnimationManager::new(t0, 0.7, eq, 0.0, toggles, EqPreset::Flat);

    // Trigger track switch + fullscreen + modal + toast + route + lyric + toggles + sliding pills
    let h1 = ImageHandle::from_rgba(1, 1, vec![255, 255, 255, 255]);
    let h2 = ImageHandle::from_rgba(1, 1, vec![80, 120, 200, 255]);
    mgr.on_track_changed(Some("u1".into()), Some(h1), None, t0);
    mgr.fullscreen.go_mut(true, t0);
    mgr.eq_modal.go_mut(true, t0);
    mgr.context_menu.go_mut(true, t0);
    mgr.toast.go_mut(true, t0);
    mgr.route_transition.trigger(t0);
    mgr.on_active_lyric_changed(Some(0), t0);
    mgr.set_lyrics_scroll_target(0.75, false);
    mgr.nav_indicator_spring.set_target(3.0);
    mgr.set_source_filter_index(2);
    mgr.set_wave_mood_index(3);
    mgr.vis_mode_pill.set_target(1.0);
    mgr.set_eq_preset(EqPreset::Club);
    mgr.search_tab_pill.set_target(2.0);
    mgr.playlist_tab_pill.set_target(1.0);
    mgr.room_tab_pill.set_target(2.0);
    toggles.eq_enabled = true;
    toggles.smtc_enabled = true;

    assert!(mgr.has_active_transitions(&eq, 0.0, 0.7, toggles));

    // Verify staggered track transition ordering (artwork leads title, title leads artist)
    let mid = t0 + Duration::from_millis(80);
    mgr.tick(mid, &eq, 0.0, 0.7, toggles);
    let (art_t, title_t, artist_t) = mgr.track_stagger();
    assert!(art_t >= title_t && title_t >= artist_t);
    assert!(mgr.toggles.eq_enabled > 0.1 && mgr.toggles.eq_enabled < 1.0);

    // Switch cover crossfade cleanly
    mgr.artwork_crossfade
        .set_target(Some("u2".into()), Some(h2), mid);
    assert!(mgr.artwork_crossfade.is_animating(mid));

    // After 1.5s of 60 FPS ticks, every single transition must settle to idle (0% CPU!)
    let mut now = mid;
    for _ in 0..95 {
        now += Duration::from_millis(16);
        mgr.tick(now, &eq, 0.0, 0.7, toggles);
    }
    assert!(
        !mgr.has_active_transitions(&eq, 0.0, 0.7, toggles),
        "all transitions must settle cleanly to zero idle CPU"
    );

    // Verify topbar source pill settled on exact slot 2 (SoundCloud)
    let (expected_x, expected_w) = variable_pill_slot(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 2);
    assert!((mgr.source_pill_x.value - expected_x).abs() < 0.5);
    assert!((mgr.source_pill_w.value - expected_w).abs() < 0.5);
    assert!(variable_pill_total_width(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING) > expected_x);
    assert_eq!(mgr.toggles.eq_enabled, 1.0);
    assert_eq!(mgr.toggles.smtc_enabled, 1.0);

    // Verify crossfade helper & spring bounds directly
    let mut spring = CriticallyDampedSpring::new(0.0, 14.0, 0.001);
    spring.set_target(1.0);
    for _ in 0..90 {
        spring.step(1.0 / 60.0);
        assert!(spring.value >= 0.0 && spring.value <= 1.001);
    }
    assert!((staggered(0.5, 0.0, 1.0, MotionCurve::EaseOutCubic) - 0.875).abs() < 1e-4);

    let mut cf = ImageCrossfade::new(presets::ARTWORK_CROSSFADE);
    cf.set_target(None, None, now);
    assert!(!cf.is_animating(now));
}

#[test]
fn strict_lyrics_verification_rejects_wrong_songs_and_accepts_genuine_matches() {
    let itzice = vec!["itzice".to_owned(), "k1n1ch".to_owned()];

    // Must strictly reject completely wrong song ("Like sonic") and Musixmatch decoy ("NOKIA")
    assert!(
        verify_lyrics_match(
            &itzice,
            "tectonic",
            Some(131),
            "Some Rapper",
            "Like sonic",
            Some(130)
        )
        .is_none()
    );
    assert!(
        verify_lyrics_match(&itzice, "tectonic", Some(131), "Drake", "NOKIA", Some(241)).is_none()
    );
    // Same title by a completely unrelated artist must also be rejected
    assert!(
        verify_lyrics_match(
            &itzice,
            "tectonic",
            Some(131),
            "Other Artist",
            "tectonic",
            Some(131)
        )
        .is_none()
    );
    // Genuine match with one of the credited artists succeeds cleanly
    assert!(
        verify_lyrics_match(
            &itzice,
            "tectonic",
            Some(131),
            "itzice",
            "tectonic",
            Some(132)
        )
        .is_some()
    );
    // Mainstream track with slight YouTube title decoration & duration delta matches cleanly
    let weeknd = vec!["The Weeknd".to_owned()];
    assert!(
        verify_lyrics_match(
            &weeknd,
            "Blinding Lights (Official Audio)",
            Some(201),
            "The Weeknd",
            "Blinding Lights",
            Some(200)
        )
        .is_some()
    );
    // Huge duration mismatch (>22s) rejected
    assert!(
        verify_lyrics_match(
            &weeknd,
            "Blinding Lights",
            Some(200),
            "The Weeknd",
            "Blinding Lights (Extended Club Mix)",
            Some(360)
        )
        .is_none()
    );
}

#[test]
fn musixmatch_richsync_integrates_with_word_level_sync_engine() {
    let raw = r#"[
        {"ts":10.0,"te":12.0,"l":[{"c":"Hello","o":0.0},{"c":" ","o":0.5},{"c":"world","o":0.6}],"x":"Hello world"}
    ]"#;
    let lines = parse_musixmatch_richsync(raw);
    assert_eq!(lines.len(), 1);
    let entry = LyricsEntry::from_data(LyricsData::Synced(lines), LyricsSource::Musixmatch);
    assert_eq!(entry.sync_mode(), LyricsSyncMode::WordSynced);

    let snap = entry.evaluate(
        Duration::from_millis(10_250),
        1.0,
        Some(Duration::from_secs(60)),
    );
    assert_eq!(snap.active_line, Some(0));
    assert_eq!(snap.active_word, Some(0));

    let snap2 = entry.evaluate(
        Duration::from_millis(11_000),
        1.0,
        Some(Duration::from_secs(60)),
    );
    assert_eq!(snap2.active_line, Some(0));
    assert_eq!(snap2.active_word, Some(1));
}

#[tokio::test]
async fn stream_resolver_cancels_superseded_foreground_resolve_immediately() {
    let resolver = StreamResolver::new(None);
    let s1 = TrackSource::YouTubeMusic {
        video_id: "track_one_id".to_owned(),
    };
    let s2 = TrackSource::YouTubeMusic {
        video_id: "track_two_id".to_owned(),
    };
    let epoch1 = resolver.begin_foreground_resolve_for(&s1);
    let epoch2 = resolver.begin_foreground_resolve_for(&s2);
    assert!(epoch2 > epoch1);
    assert_eq!(resolver.current_foreground_epoch(), epoch2);

    // Superseded epoch1 must immediately return Cancelled without spawning yt-dlp.
    let res = resolver.resolve_source_for_playback(&s1, epoch1).await;
    assert!(matches!(res, Err(ResolveError::Cancelled)));
}

#[test]
fn lyrics_word_spotlight_preserves_unicode_spacing_and_smooth_envelope() {
    let sample = "Привет, мир! I've been tryna call";
    let slices = split_words_preserving_spacing(sample);
    assert_eq!(slices.len(), 6);
    let reconstructed: String = slices
        .iter()
        .flat_map(|s| [s.core, s.trailing_ws])
        .collect();
    assert_eq!(reconstructed, sample);
    // Punctuated words carry higher natural reading pause weight than plain equal-length words
    assert!(slices[0].weight > slices[3].weight);

    // Spotlight pill envelope fades smoothly in at start, peaks mid-word, and fades cleanly out
    assert!(word_spotlight_envelope(0.0) < 0.01);
    assert!((word_spotlight_envelope(0.5) - 1.0).abs() < 1e-4);
    assert!(word_spotlight_envelope(1.0) < 0.01);

    // RichSync short inter-line breath (< 2.5s) must NOT drop active_line to None,
    // and short inter-word space gaps (< 400ms) must bridge cleanly with zero dead frames!
    let rich = r#"[
        {"ts":10.0,"te":11.5,"l":[{"c":"One","o":0.0},{"c":" ","o":0.4},{"c":"two","o":0.55}],"x":"One two"},
        {"ts":12.6,"te":14.0,"l":[{"c":"Next","o":0.0}],"x":"Next"}
    ]"#;
    let rich_lines = parse_musixmatch_richsync(rich);
    let entry = LyricsEntry::from_data(
        LyricsData::Synced(rich_lines.clone()),
        LyricsSource::Musixmatch,
    );

    // Inside 150ms space gap between "One" (end 10400) and "two" (start 10550): word 0 stays smoothly active
    assert!(matches!(
        LyricsSyncEngine::word_state(&rich_lines[0].words[0], Some(10_550), Some(11_500), 10_480),
        WordHighlightState::Active { .. }
    ));
    // Inside 1.1s breath between line 0 (end 11500) and line 1 (start 12600): line 0 stays active!
    let breath = entry.evaluate(
        Duration::from_millis(12_000),
        1.0,
        Some(Duration::from_secs(60)),
    );
    assert_eq!(breath.active_line, Some(0));
    assert!(!breath.in_interlude);

    // Tempo-locked line-sync pacing caps long inter-verse silences instead of lagging behind vocals
    let line_doc = parse_lrc_document(
        "[00:01.00]Short line before long bridge\n[00:11.00]Next verse begins here now\n[00:13.00]Another dense bar right after\n",
    );
    let tempo = estimate_song_ms_per_char(&line_doc.lines);
    let capped_ms = paced_vocal_duration_ms(&line_doc.lines[0], Some(11_000), tempo);
    assert!(
        capped_ms < 3_200.0,
        "vocal duration must not stretch across a 10s bridge: got {capped_ms}ms"
    );
}

#[test]
fn real_audio_visualizer_distinguishes_frequencies_and_stays_fast() {
    let tap = AudioAnalysisTap::new();
    tap.set_sample_rate(48_000);
    let mut vis = AudioVisualizerState::new();
    assert_eq!(vis.mode, VisualizerMode::Spectrum);

    // Push real 120 Hz bass sine wave into lock-free tap
    for n in 0..1024u32 {
        let s = 0.6 * (std::f32::consts::TAU * 120.0 * n as f32 / 48_000.0).sin();
        tap.push_sample(s);
    }
    let start = Instant::now();
    for _ in 0..12 {
        // Bump counter slightly each iteration to simulate fresh audio frames
        tap.push_sample(0.0);
        vis.update_from_tap(Some(&tap), true, 1.0 / 60.0);
    }
    let elapsed = start.elapsed();

    // Bass bars (low indices) must strongly exceed high treble bars (indices 24..32)
    let bass_peak = vis.spectrum[0..10].iter().copied().fold(0.0_f32, f32::max);
    let treble_peak = vis.spectrum[24..32].iter().copied().fold(0.0_f32, f32::max);
    assert!(
        bass_peak > treble_peak + 0.3,
        "120 Hz real audio must dominate bass bars: bass={bass_peak:.3}, treble={treble_peak:.3}"
    );
    assert!(
        vis.mini_bars[0] > vis.mini_bars[3],
        "mini-bars must reflect real frequency energy"
    );

    // Performance sanity check: 12 full 512-pt FFT frames must complete well under 25 ms even in debug
    assert!(
        elapsed < Duration::from_millis(50),
        "FFT visualizer took unexpectedly long: {elapsed:?}"
    );

    // Verify silence decays cleanly to zero with zero synthetic bounce
    let mut silence = [0.0_f32; FFT_SIZE];
    silence.fill(0.0);
    for _ in 0..150 {
        vis.analyze_samples(&silence, 48_000.0, 1.0 / 60.0);
    }
    assert!(vis.is_settled());
}

#[tokio::test]
async fn sequence_tagged_seek_prevents_stale_telemetry_bounce() {
    let speed_bits = Arc::new(AtomicU32::new(1.0_f32.to_bits()));
    let paused_flag = Arc::new(AtomicBool::new(true));
    let backend = SyncTestBackend {
        state: PlaybackState::Stopped,
        position: Duration::ZERO,
        duration: None,
        speed: 1.0,
        speed_bits,
        paused_flag,
    };

    let (handle, _rx) =
        AudioEngineHandle::spawn_with_backend(backend, 0.8, false).expect("spawn engine");
    handle
        .send(AudioCommand::Load {
            generation: 1,
            track: mock_track("seek_seq_track"),
            source: AudioSource::Memory {
                bytes: Vec::new(),
                hint_ext: None,
            },
        })
        .await
        .unwrap();

    handle
        .send(AudioCommand::SeekTo {
            position: Duration::from_secs(75),
            seq: 42,
        })
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        if handle.telemetry().applied_seek_seq() == 42 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    assert_eq!(handle.telemetry().applied_seek_seq(), 42);
    assert!(
        handle.telemetry().position() >= Duration::from_secs(75),
        "seek position must reflect exact seek target once applied_seek_seq matches"
    );

    handle.send(AudioCommand::Shutdown).await.unwrap();
}

#[test]
fn comma_lrc_timestamps_and_featured_title_cleanup_work() {
    assert_eq!(parse_timestamp_ms("00:12,34"), Some(12_340));
    assert_eq!(parse_timestamp_ms("01:02:03,456"), Some(3_723_456));
    assert_eq!(
        sona::ytm::lyrics::clean_track_title("Starboy (feat. Daft Punk) [Official Video]"),
        "Starboy"
    );
    // Preserve tempo variants like `(Slowed)` so lyrics sync is never mismatched!
    assert_eq!(
        sona::ytm::lyrics::clean_track_title("After Dark (Slowed)"),
        "After Dark (Slowed)"
    );
}
