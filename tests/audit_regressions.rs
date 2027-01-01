use sona::audio::commands::ReverbPreset;
use sona::audio::dsp::{StereoFreeverb, TruePeakLimiter};
use sona::audio::eq::TenBandEq;
use sona::audio::visualizer::{AudioVisualizerState, FFT_SIZE};
use sona::connect::lan::{
    LAN_PROTO, LanIdentity, pair_key_hint, parse_lan_packet, serialize_beacon,
};
use sona::playlists::importer::{LinkKind, detect_link_kind};
use sona::rooms::protocol::{RoomCommand, RoomTrack};
use sona::storage::config::AppConfig;
use sona::updater::{parse_sha256_for_asset, sha256_hex};
use sona::ytm::lyrics::clean_track_title;
use sona::ytm::models::TrackSource;
use sona::ytm::musixmatch::clean_musixmatch_plain_lyrics;
use sona::ytm::resolver::{is_allowed_remote_media_url, is_allowed_soundcloud_url};

#[test]
fn clean_track_title_handles_non_ascii_uppercase_without_utf8_panic() {
    // Turkish 'İ' (U+0130) expands byte length under Unicode to_lowercase(); must never slice panic.
    let cleaned = clean_track_title("İstanbul (Official Video)");
    assert_eq!(cleaned, "İstanbul");

    let cleaned_bracket = clean_track_title("İstanbul [Official Music Video]");
    assert_eq!(cleaned_bracket, "İstanbul");

    let cleaned_ru = clean_track_title("Чёрный лёд [Official Audio]");
    assert_eq!(cleaned_ru, "Чёрный лёд");
}

#[test]
fn musixmatch_plain_cleaner_keeps_adlibs_and_ellipsis_while_stripping_footer() {
    let raw = "Line one\n(Ooh, yeah)\nWait for it...\n(Chorus)\nFinal lyric\n******* This Lyrics is NOT for Commercial use *******\n(1409623)";
    let lines = clean_musixmatch_plain_lyrics(raw);
    assert_eq!(
        lines,
        vec![
            "Line one",
            "(Ooh, yeah)",
            "Wait for it...",
            "(Chorus)",
            "Final lyric",
        ]
    );
}

#[test]
fn url_and_playlist_guards_block_ssrf_and_fake_substrings() {
    assert!(!is_allowed_soundcloud_url(
        "http://127.0.0.1/?soundcloud.com/a/b"
    ));
    assert!(!is_allowed_soundcloud_url(
        "https://evil.example/soundcloud.com/track"
    ));
    assert!(!is_allowed_soundcloud_url(
        "file:///etc/passwd?soundcloud.com"
    ));
    assert!(is_allowed_soundcloud_url(
        "https://soundcloud.com/artist/track"
    ));
    assert!(is_allowed_soundcloud_url(
        "https://m.soundcloud.com/artist/track"
    ));

    assert!(!is_allowed_remote_media_url(
        "http://169.254.169.254/latest/meta-data/"
    ));
    assert!(!is_allowed_remote_media_url(
        "https://user:pass@youtube.com/watch?v=dQw4w9WgXcQ"
    ));
    assert!(is_allowed_remote_media_url(
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
    ));

    assert_eq!(
        detect_link_kind("http://127.0.0.1:8080/?open.spotify.com/playlist/123"),
        None
    );
    assert_eq!(
        detect_link_kind("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"),
        Some(LinkKind::Spotify)
    );
    assert_eq!(
        detect_link_kind("https://music.youtube.com/playlist?list=PL12345"),
        Some(LinkKind::YouTubeMusic)
    );

    let hostile = RoomTrack {
        item_id: None,
        video_id: "http://127.0.0.1/?soundcloud.com/pwn".to_owned(),
        title: "Bad".to_owned(),
        artist: "Bad".to_owned(),
        cover_url: None,
        duration: None,
        added_by_id: None,
        added_by_name: None,
    };
    assert!(matches!(
        hostile.to_track().source,
        TrackSource::YouTubeMusic { .. }
    ));
}

#[test]
fn dsp_and_visualizer_recover_cleanly_from_nan_and_infinity() {
    let mut eq = TenBandEq::new(48_000);
    let mut bands = [0.0_f32; 10];
    bands[0] = f32::NAN;
    bands[1] = f32::INFINITY;
    eq.configure_with_preamp(true, &bands, f32::NAN);
    let out_nan = eq.process_sample_f64(0, f64::NAN);
    assert!(out_nan.is_finite());
    let out_ok = eq.process_sample_f64(0, 0.25);
    assert!(out_ok.is_finite());

    let mut limiter = TruePeakLimiter::new(48_000, true);
    let (l1, r1) = limiter.process_stereo(f64::NAN, f64::INFINITY);
    assert!(l1.is_finite() && r1.is_finite());
    let (l2, r2) = limiter.process_stereo(0.5, -0.5);
    assert!(l2.is_finite() && r2.is_finite());

    let mut reverb = StereoFreeverb::new(48_000);
    reverb.set_preset(ReverbPreset::Hall);
    let (rl1, rr1) = reverb.process_stereo(f64::NAN, f64::NEG_INFINITY);
    assert!(rl1.is_finite() && rr1.is_finite());
    let (rl2, rr2) = reverb.process_stereo(0.4, 0.4);
    assert!(rl2.is_finite() && rr2.is_finite());

    let mut vis = AudioVisualizerState::new();
    let mut poison = [0.1_f32; FFT_SIZE];
    poison[10] = f32::NAN;
    poison[20] = f32::INFINITY;
    vis.analyze_samples(&poison, 48_000.0, 0.016);
    assert!(vis.rms_energy.is_finite());
    assert!(vis.spectrum.iter().all(|v| v.is_finite()));
    assert!(vis.waveform.iter().all(|v| v.is_finite()));
}

#[test]
fn app_config_sanitizes_nan_and_infinite_floats_from_toml() {
    let raw = r#"
[window]
width = nan
height = inf

[playback]
volume = nan

[appearance]
background_blur = nan
glass_opacity = inf
"#;
    let mut cfg: AppConfig = toml::from_str(raw).expect("TOML with nan/inf should deserialize");
    cfg.sanitize();
    assert!(cfg.window.width.is_finite() && cfg.window.width >= 820.0);
    assert!(cfg.window.height.is_finite() && cfg.window.height >= 540.0);
    assert!(cfg.playback.volume.is_finite() && (0.0..=1.0).contains(&cfg.playback.volume));
    assert!(cfg.appearance.background_blur.is_finite());
    assert!(cfg.appearance.glass_opacity.is_finite());
}

#[test]
fn sha256_manifest_rejects_mismatched_single_line_asset_name() {
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let wrong_file_manifest = format!("{hash}  sona-setup.exe\n");
    assert_eq!(
        parse_sha256_for_asset(&wrong_file_manifest, "sona.exe"),
        None
    );
    assert_eq!(
        parse_sha256_for_asset(&wrong_file_manifest, "sona-setup.exe").as_deref(),
        Some(hash)
    );
    // Standalone unnamed hash file is still accepted
    assert_eq!(
        parse_sha256_for_asset(hash, "sona.exe").as_deref(),
        Some(hash)
    );
}

#[test]
fn lan_v2_beacon_uses_hashed_hint_and_never_broadcasts_pair_key() {
    let id = LanIdentity {
        device_id: "pc_test_1".to_owned(),
        name: "My PC".to_owned(),
        pair_key: "K7M2-9Q4P".to_owned(),
        enabled: true,
    };
    let bytes = serialize_beacon(&id, "beacon").expect("beacon should serialize");
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("K7M2-9Q4P"));
    assert!(!text.contains("pair_key"));

    let parsed = parse_lan_packet(&bytes).expect("beacon should parse");
    assert_eq!(parsed.proto, LAN_PROTO);
    let expected_hint: String = sha256_hex(b"sona-lan-v2:K7M2-9Q4P")
        .chars()
        .take(12)
        .collect();
    assert_eq!(parsed.pair_hint, expected_hint);
    assert_eq!(pair_key_hint("k7m2-9q4p"), expected_hint);
    assert!(pair_key_hint("AB12").is_empty());
}

#[test]
fn room_update_settings_omits_none_fields() {
    let msg = RoomCommand::UpdateSettings {
        room_name: None,
        collaborative: Some(true),
        allow_guest_queue: None,
    };
    let serialized = serde_json::to_string(&msg.to_envelope(1_700_000_000_000)).unwrap();
    assert!(!serialized.contains("room_name"));
    assert!(!serialized.contains("allow_guest_queue"));
    assert!(serialized.contains("\"collaborative\":true"));
}
