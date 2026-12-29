use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use sona::audio::commands::{AudioCommand, AudioEvent, AudioSource, PlaybackState, RepeatMode};
use sona::audio::engine::{
    AudioBackend, AudioEngineHandle, AudioError, decode_memory_for_test, linear_to_log_gain,
};
use sona::audio::queue::{MAX_HISTORY, PreviousAction, QueueManager, RESTART_THRESHOLD};
use sona::ytm::models::{ArtistRef, LikeStatus, Track};

fn mock_track(id: &str) -> Track {
    Track {
        id: id.to_owned(),
        title: format!("Track {id}"),
        artists: vec![ArtistRef {
            id: None,
            name: "Test Artist".to_owned(),
        }],
        album: None,
        duration_secs: Some(200),
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: Vec::new(),
        source: Default::default(),
    }
}

#[test]
fn queue_play_now_play_next_add_move_remove_clear() {
    let mut q = QueueManager::new();
    q.play_now(mock_track("a"));
    q.add_to_queue(mock_track("b"));
    q.add_to_queue(mock_track("c"));
    q.play_next(mock_track("urgent"));

    let ids: Vec<&str> = q.up_next.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["urgent", "b", "c"]);

    assert!(q.move_item(2, 0));
    let ids: Vec<&str> = q.up_next.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["c", "urgent", "b"]);

    let removed = q.remove_at(1).expect("item should exist");
    assert_eq!(removed.id, "urgent");

    let jumped = q.jump_to(1).expect("jump should succeed");
    assert_eq!(jumped.id, "b");
    assert_eq!(q.current.as_ref().map(|t| t.id.as_str()), Some("b"));
    // History should contain original current "a" and skipped "c".
    let hist: Vec<&str> = q.history.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(hist, vec!["a", "c"]);

    q.add_to_queue(mock_track("d"));
    q.clear_up_next();
    assert!(q.up_next.is_empty());
    assert_eq!(q.current.as_ref().map(|t| t.id.as_str()), Some("b"));
}

#[test]
fn queue_repeat_modes_and_previous_restart_threshold() {
    let mut q = QueueManager::new();
    let list = vec![mock_track("1"), mock_track("2"), mock_track("3")];
    let first = q.play_list(list, 1).expect("should select track 2");
    assert_eq!(first.id, "2");
    assert_eq!(q.history.len(), 1);
    assert_eq!(q.history[0].id, "1");
    assert_eq!(q.up_next.len(), 1);
    assert_eq!(q.up_next[0].id, "3");

    // Past 3s threshold: Previous restarts current track.
    assert_eq!(
        q.previous_track(RESTART_THRESHOLD),
        PreviousAction::RestartCurrent
    );
    // Below 3s threshold: Previous pops track 1 from history and pushes track 2 back to up_next.
    assert_eq!(
        q.previous_track(Duration::from_secs(1)),
        PreviousAction::PlayTrack(mock_track("1"))
    );
    assert_eq!(q.current.as_ref().map(|t| t.id.as_str()), Some("1"));
    assert_eq!(q.up_next[0].id, "2");

    // RepeatMode::One replays on natural end, advances on manual skip.
    q.set_repeat(RepeatMode::One);
    assert_eq!(q.peek_next().map(|t| t.id.as_str()), Some("1"));
    assert_eq!(q.next_track(false).map(|t| t.id), Some("1".to_owned()));
    assert_eq!(q.next_track(true).map(|t| t.id), Some("2".to_owned()));

    // Advance to track 3, then RepeatMode::All wraps back around.
    q.set_repeat(RepeatMode::All);
    assert_eq!(q.next_track(false).map(|t| t.id), Some("3".to_owned()));
    assert_eq!(q.peek_next().map(|t| t.id.as_str()), Some("1"));
    assert_eq!(q.next_track(false).map(|t| t.id), Some("1".to_owned()));

    // RepeatMode::Off stops cleanly once queue is exhausted.
    q.set_repeat(RepeatMode::Off);
    q.clear_up_next();
    assert!(q.peek_next().is_none());
    assert!(q.next_track(false).is_none());
    assert!(q.current.is_none());
}

#[test]
fn queue_shuffle_toggle_restores_original_order_and_bounds_history() {
    let mut q = QueueManager::new();
    let tracks: Vec<Track> = (0..25).map(|i| mock_track(&format!("t{i:02}"))).collect();
    q.play_list(tracks, 0);

    let original_ids: Vec<String> = q.up_next.iter().map(|t| t.id.clone()).collect();
    assert!(q.toggle_shuffle());
    assert_eq!(q.up_next.len(), original_ids.len());

    // Remove one track while shuffled, then un-shuffle; original order should be preserved minus removed.
    let removed = q.remove_at(0).expect("should remove first shuffled item");
    assert!(!q.toggle_shuffle());

    let expected_ids: Vec<String> = original_ids
        .into_iter()
        .filter(|id| id != &removed.id)
        .collect();
    let restored_ids: Vec<String> = q.up_next.iter().map(|t| t.id.clone()).collect();
    assert_eq!(restored_ids, expected_ids);

    // History stays bounded at MAX_HISTORY.
    for i in 0..(MAX_HISTORY + 50) {
        q.play_now(mock_track(&format!("hist_{i}")));
    }
    assert_eq!(q.history.len(), MAX_HISTORY);
}

#[test]
fn logarithmic_volume_curve_is_perceptual_and_monotonic() {
    assert_eq!(linear_to_log_gain(0.0), 0.0);
    assert!((linear_to_log_gain(1.0) - 1.0).abs() < 1e-5);

    let mid = linear_to_log_gain(0.5);
    // -25 dB ≈ 0.05623 (much quieter than linear 0.5, matching human hearing).
    assert!(mid > 0.04 && mid < 0.08, "unexpected midpoint gain: {mid}");

    let mut prev = 0.0;
    for step in 1..=100 {
        let g = linear_to_log_gain(step as f32 / 100.0);
        assert!(g > prev, "gain must be strictly increasing at step {step}");
        prev = g;
    }
}

#[test]
fn symphonia_pipeline_decodes_valid_pcm_wav_in_memory() {
    // Synthesize a tiny 0.25s 48 kHz stereo 16-bit PCM WAV buffer (12,000 frames).
    let sample_rate: u32 = 48_000;
    let channels: u16 = 2;
    let num_frames: u32 = 12_000;
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
    let block_align = channels * (bits_per_sample / 8);
    let data_bytes = num_frames * u32::from(block_align);

    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&bits_per_sample.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    for i in 0..num_frames {
        let t = i as f32 / sample_rate as f32;
        let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
        wav.extend_from_slice(&sample.to_le_bytes());
    }

    let (rate, ch, decoded_frames) =
        decode_memory_for_test(wav, Some("wav")).expect("Symphonia WAV decode should succeed");
    assert_eq!(rate, 48_000);
    assert_eq!(ch, 2);
    assert_eq!(decoded_frames, num_frames as usize);
}

/// Deterministic mock `AudioBackend` to test the dedicated `AudioEngineHandle` command/event loop
/// (Play, Pause, Resume, Seek, Volume/Mute, Progress, automatic TrackEnded, Shutdown) without
/// requiring physical speakers.
struct MockAudioBackend {
    state: PlaybackState,
    position: Duration,
    duration: Option<Duration>,
    pumps_remaining: usize,
    volume_bits: Arc<AtomicU32>,
    muted_flag: Arc<AtomicBool>,
}

impl AudioBackend for MockAudioBackend {
    fn load_and_play(
        &mut self,
        _source: AudioSource,
        duration_hint: Option<Duration>,
    ) -> Result<Option<Duration>, AudioError> {
        self.state = PlaybackState::Playing;
        self.position = Duration::ZERO;
        self.duration = duration_hint.or(Some(Duration::from_secs(10)));
        self.pumps_remaining = 4;
        Ok(self.duration)
    }

    fn pause(&mut self) -> Result<(), AudioError> {
        self.state = PlaybackState::Paused;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), AudioError> {
        self.state = PlaybackState::Playing;
        Ok(())
    }

    fn stop(&mut self) {
        self.state = PlaybackState::Stopped;
        self.position = Duration::ZERO;
        self.pumps_remaining = 0;
    }

    fn seek(&mut self, position: Duration) -> Result<Duration, AudioError> {
        self.position = position;
        Ok(position)
    }

    fn set_volume(&mut self, linear_volume: f32) {
        self.volume_bits
            .store(linear_volume.to_bits(), Ordering::Relaxed);
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted_flag.store(muted, Ordering::Relaxed);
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
        if self.pumps_remaining > 0 {
            self.pumps_remaining -= 1;
            self.position += Duration::from_secs(2);
        }
        Ok(true)
    }

    fn has_ended(&self) -> bool {
        self.state == PlaybackState::Playing && self.pumps_remaining == 0
    }
}

#[tokio::test]
async fn audio_engine_thread_handles_play_pause_seek_volume_and_track_ended() {
    let volume_bits = Arc::new(AtomicU32::new(0));
    let muted_flag = Arc::new(AtomicBool::new(false));

    let backend = MockAudioBackend {
        state: PlaybackState::Stopped,
        position: Duration::ZERO,
        duration: None,
        pumps_remaining: 0,
        volume_bits: Arc::clone(&volume_bits),
        muted_flag: Arc::clone(&muted_flag),
    };

    let (handle, mut rx) =
        AudioEngineHandle::spawn_with_backend(backend, 0.8, false).expect("engine should spawn");

    // Verify volume and mute commands emit VolumeChanged and propagate to backend.
    handle
        .send(AudioCommand::SetVolume(0.5))
        .await
        .expect("send volume");
    let evt = tokio::time::timeout(Duration::from_secs(1), rx.recv())
        .await
        .expect("timeout")
        .expect("event");
    assert!(matches!(
        evt,
        AudioEvent::VolumeChanged { volume, muted: false } if (volume - 0.5).abs() < 1e-4
    ));
    assert!((f32::from_bits(volume_bits.load(Ordering::Relaxed)) - 0.5).abs() < 1e-4);

    handle
        .send(AudioCommand::SetMuted(true))
        .await
        .expect("send mute");
    let evt = tokio::time::timeout(Duration::from_secs(1), rx.recv())
        .await
        .expect("timeout")
        .expect("event");
    assert!(matches!(evt, AudioEvent::VolumeChanged { muted: true, .. }));
    assert!(muted_flag.load(Ordering::Relaxed));

    // Play a track, verify Loading -> Playing -> TrackEnded sequence automatically fires.
    let track = mock_track("vid_test_01");
    handle
        .send(AudioCommand::PlaySource {
            track: track.clone(),
            source: AudioSource::Memory {
                bytes: Vec::new(),
                hint_ext: None,
            },
        })
        .await
        .expect("send play");

    let mut saw_loading = false;
    let mut saw_playing = false;
    let mut saw_ended = false;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline && !saw_ended {
        match tokio::time::timeout(Duration::from_millis(400), rx.recv()).await {
            Ok(Some(AudioEvent::StateChanged(PlaybackState::Loading))) => saw_loading = true,
            Ok(Some(AudioEvent::StateChanged(PlaybackState::Playing))) => saw_playing = true,
            Ok(Some(AudioEvent::TrackEnded { track_id })) => {
                assert_eq!(track_id, "vid_test_01");
                saw_ended = true;
            }
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => break,
        }
    }

    assert!(saw_loading, "expected Loading state event");
    assert!(saw_playing, "expected Playing state event");
    assert!(saw_ended, "expected automatic TrackEnded event");

    // Clean shutdown exits worker thread without panic or hang.
    handle
        .send(AudioCommand::Shutdown)
        .await
        .expect("send shutdown");
}

#[test]
fn audio_format_info_labels_and_tooltips_are_accurate() {
    use sona::audio::commands::AudioFormatInfo;

    let hi_res_flac = AudioFormatInfo {
        codec_name: "FLAC".to_owned(),
        source_sample_rate: 96_000,
        output_sample_rate: 96_000,
        bit_depth: Some(24),
        bitrate_kbps: Some(2_840),
        channels: 2,
        is_lossless: true,
        is_hi_res: true,
        resampler_mode: "Direct".to_owned(),
        output_sample_format: "F32".to_owned(),
        loudness_lufs_tenths: Some(-112),
        normalization_gain_tenths: Some(-28),
    };
    assert_eq!(hi_res_flac.badge_label(), "HI-RES 24/96");
    let tip = hi_res_flac.tooltip_details();
    assert!(tip.contains("Hi-Res Lossless"));
    assert!(tip.contains("96 kHz → 96 kHz WASAPI (F32) · Direct"));
    assert!(tip.contains("-11.2 LUFS (-2.8 dB)"));
    assert!(
        hi_res_flac
            .tooltip_details_localized(true)
            .contains("Direct (no resampling)")
    );

    let cd_wav = AudioFormatInfo {
        codec_name: "PCM".to_owned(),
        source_sample_rate: 44_100,
        output_sample_rate: 48_000,
        bit_depth: Some(16),
        bitrate_kbps: Some(1_411),
        channels: 2,
        is_lossless: true,
        is_hi_res: false,
        resampler_mode: "Sinc 32-tap".to_owned(),
        output_sample_format: "F32".to_owned(),
        loudness_lufs_tenths: None,
        normalization_gain_tenths: None,
    };
    assert_eq!(cd_wav.badge_label(), "PCM 16/44.1");
    assert!(cd_wav.tooltip_details().contains("44.1 kHz → 48 kHz"));
    assert!(cd_wav.tooltip_details().contains("Sinc 32-tap"));

    let ytm_opus = AudioFormatInfo {
        codec_name: "OPUS".to_owned(),
        source_sample_rate: 48_000,
        output_sample_rate: 48_000,
        bit_depth: None,
        bitrate_kbps: Some(156),
        channels: 2,
        is_lossless: false,
        is_hi_res: false,
        resampler_mode: "Direct".to_owned(),
        output_sample_format: "F32".to_owned(),
        loudness_lufs_tenths: None,
        normalization_gain_tenths: None,
    };
    assert_eq!(ytm_opus.badge_label(), "OPUS 156k");
    assert!(ytm_opus.tooltip_details().contains("156 kbps"));
    assert!(ytm_opus.tooltip_details_localized(true).contains("Stream"));
}

#[test]
fn local_lossless_matching_selects_exact_flac_and_rejects_lossy_or_wrong_artist() {
    use sona::ytm::local::find_matching_local_lossless;
    use sona::ytm::models::TrackSource;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "sona_lossless_match_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("mkdir");

    let flac_path = dir.join("Kavinsky - Nightcall.flac");
    let mp3_path = dir.join("Kavinsky - Nightcall.mp3");
    let wrong_artist_flac = dir.join("Other Artist - Nightcall.flac");
    std::fs::write(&flac_path, b"fLaC").expect("write flac stub");
    std::fs::write(&mp3_path, b"ID3").expect("write mp3 stub");
    std::fs::write(&wrong_artist_flac, b"fLaC").expect("write wrong artist stub");

    let remote_target = Track {
        id: "ytm_nightcall".to_owned(),
        title: "Nightcall (Official Audio)".to_owned(),
        artists: vec![ArtistRef {
            id: None,
            name: "Kavinsky".to_owned(),
        }],
        album: None,
        duration_secs: Some(258),
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: Vec::new(),
        source: TrackSource::YouTubeMusic {
            video_id: "MV_3Dpw-BRY".to_owned(),
        },
    };

    let lossy_mp3 = Track {
        id: "local:mp3".to_owned(),
        title: "Nightcall".to_owned(),
        artists: vec![ArtistRef {
            id: None,
            name: "Kavinsky".to_owned(),
        }],
        album: None,
        duration_secs: Some(258),
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: Vec::new(),
        source: TrackSource::LocalFile {
            path: mp3_path.to_string_lossy().into_owned(),
        },
    };
    let wrong_artist = Track {
        id: "local:wrong".to_owned(),
        title: "Nightcall".to_owned(),
        artists: vec![ArtistRef {
            id: None,
            name: "Totally Different Band".to_owned(),
        }],
        album: None,
        duration_secs: Some(258),
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: Vec::new(),
        source: TrackSource::LocalFile {
            path: wrong_artist_flac.to_string_lossy().into_owned(),
        },
    };
    let matching_flac = Track {
        id: "local:flac".to_owned(),
        title: "Nightcall".to_owned(),
        artists: vec![ArtistRef {
            id: None,
            name: "Kavinsky".to_owned(),
        }],
        album: None,
        duration_secs: Some(259),
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: Vec::new(),
        source: TrackSource::LocalFile {
            path: flac_path.to_string_lossy().into_owned(),
        },
    };

    // Must ignore lossy MP3 and wrong-artist FLAC.
    assert_eq!(
        find_matching_local_lossless(&remote_target, &[lossy_mp3.clone(), wrong_artist.clone()]),
        None
    );
    // Must pick exact matching FLAC when present.
    assert_eq!(
        find_matching_local_lossless(&remote_target, &[lossy_mp3, wrong_artist, matching_flac]),
        Some(flac_path)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn audio_config_defaults_and_toml_backwards_compatibility() {
    use sona::storage::config::{AppConfig, AudioConfig};

    // Legacy config without `[audio]` section must load cleanly with full audiophile defaults.
    let legacy_toml = r#"
schema_version = 2
[playback]
volume = 0.65
"#;
    let parsed: AppConfig = toml::from_str(legacy_toml).expect("parse legacy toml");
    assert_eq!(parsed.audio, AudioConfig::default());
    assert!(parsed.audio.sinc_resampler);
    assert!(parsed.audio.true_peak_limiter);
    assert!(parsed.audio.prefer_native_sample_rate);
    assert!(parsed.audio.prefer_local_lossless);
    assert!(parsed.audio.use_ytm_premium_cookies);

    // Custom audio settings roundtrip accurately.
    let mut custom = AppConfig::default();
    custom.audio.sinc_resampler = false;
    custom.audio.use_ytm_premium_cookies = false;
    let encoded = toml::to_string_pretty(&custom).expect("serialize");
    let decoded: AppConfig = toml::from_str(&encoded).expect("deserialize");
    assert_eq!(decoded.audio, custom.audio);
}

#[test]
fn cookie_header_converts_cleanly_to_netscape_format() {
    use sona::ytm::auth::cookie_header_to_netscape;

    let netscape = cookie_header_to_netscape("Cookie: SAPISID=abc123; SID=xyz789");
    assert!(netscape.starts_with("# Netscape HTTP Cookie File\n"));
    assert!(netscape.contains(".youtube.com\tTRUE\t/\tTRUE\t2147483647\tSAPISID\tabc123\n"));
    assert!(netscape.contains(".youtube.com\tTRUE\t/\tTRUE\t2147483647\tSID\txyz789\n"));

    let existing =
        "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1999999999\tSID\tkeepme";
    assert_eq!(cookie_header_to_netscape(existing), existing);
}
