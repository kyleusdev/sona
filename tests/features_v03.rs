use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use sona::app::i18n;
use sona::app::state::SettingsTab;
use sona::app::update::filter_collection_tracks;
use sona::audio::commands::LoudnessTarget;
use sona::audio::loudness::{EbuR128Meter, LoudnessCache, TrackLoudness, analyze_audio_file};
use sona::storage::config::{
    AppConfig, AudioCachePreset, DEFAULT_AUDIO_CACHE_MAX_FILES, DEFAULT_AUDIO_CACHE_MAX_MB,
    Language, MAX_AUDIO_CACHE_FILES, MAX_AUDIO_CACHE_MB, MIN_AUDIO_CACHE_FILES, MIN_AUDIO_CACHE_MB,
};
use sona::updater::{
    format_bytes_mb_localized, parse_sha256_for_asset, sha256_file, sha256_hex,
    validate_windows_pe_file,
};
use sona::ytm::auth::{
    AuthStatus, netscape_to_cookie_header, parse_rustypipe_cache_cookie, sapisidhash_header,
    sha1_hex,
};
use sona::ytm::models::{AlbumRef, ArtistRef, LikeStatus, Track, TrackSource};
use sona::ytm::resolver::{
    StreamResolver, clear_audio_cache_dir, is_newer_yt_dlp_version, is_yt_dlp_extractor_breakage,
    measure_audio_cache_dir, prune_audio_cache_dir_with_limits,
};

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("sona_test_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Generates a valid stereo 16-bit PCM WAV file containing a 1 kHz sine wave.
fn write_sine_wav(path: &std::path::Path, sample_rate: u32, duration_secs: f32, amplitude: f32) {
    let channels: u16 = 2;
    let total_frames = (sample_rate as f32 * duration_secs) as u32;
    let data_bytes = total_frames * u32::from(channels) * 2;
    let riff_size = 36 + data_bytes;

    let mut buf = Vec::with_capacity((44 + data_bytes) as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * u32::from(channels) * 2).to_le_bytes());
    buf.extend_from_slice(&(channels * 2).to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());

    for n in 0..total_frames {
        let phase = 2.0 * std::f32::consts::PI * 1000.0 * (n as f32 / sample_rate as f32);
        let sample = (phase.sin() * amplitude).clamp(-1.0, 1.0);
        let pcm = (sample * i16::MAX as f32).round() as i16;
        let bytes = pcm.to_le_bytes();
        buf.extend_from_slice(&bytes);
        buf.extend_from_slice(&bytes);
    }

    std::fs::write(path, buf).expect("write wav");
}

#[test]
fn config_deserializes_legacy_toml_without_new_v03_fields() {
    let dir = unique_temp_dir("config_legacy");
    let path = dir.join("config.toml");
    let legacy = r#"
schema_version = 2

[general]
hide_to_tray_on_close = true
continue_where_left_off = true

[audio]
sinc_resampler = true
true_peak_limiter = true
"#;
    std::fs::write(&path, legacy).expect("write legacy config");

    let cfg = AppConfig::load_from(&path).expect("parse legacy config");

    assert_eq!(cfg.general.language, Language::Ru);
    assert!(cfg.general.auto_update_yt_dlp);
    assert_eq!(cfg.general.audio_cache_max_mb, DEFAULT_AUDIO_CACHE_MAX_MB);
    assert_eq!(
        cfg.general.audio_cache_max_files,
        DEFAULT_AUDIO_CACHE_MAX_FILES
    );
    assert!(cfg.audio.loudness_normalization);
    assert_eq!(cfg.audio.loudness_target, LoudnessTarget::Normal);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn config_load_from_clamps_audio_cache_limits_and_preserves_language() {
    let dir = unique_temp_dir("config_clamp");
    let low_path = dir.join("low.toml");
    std::fs::write(
        &low_path,
        r#"
[general]
language = "en"
audio_cache_max_mb = 5
audio_cache_max_files = 3
"#,
    )
    .expect("write low config");

    let low_cfg = AppConfig::load_from(&low_path).expect("load low config");
    assert_eq!(low_cfg.general.language, Language::En);
    assert_eq!(low_cfg.general.audio_cache_max_mb, MIN_AUDIO_CACHE_MB);
    assert_eq!(low_cfg.general.audio_cache_max_files, MIN_AUDIO_CACHE_FILES);

    let high_path = dir.join("high.toml");
    std::fs::write(
        &high_path,
        r#"
[general]
audio_cache_max_mb = 999999
audio_cache_max_files = 999999
"#,
    )
    .expect("write high config");

    let high_cfg = AppConfig::load_from(&high_path).expect("load high config");
    assert_eq!(high_cfg.general.audio_cache_max_mb, MAX_AUDIO_CACHE_MB);
    assert_eq!(
        high_cfg.general.audio_cache_max_files,
        MAX_AUDIO_CACHE_FILES
    );

    assert_eq!(AudioCachePreset::from_mb(512), AudioCachePreset::Mb512);
    assert_eq!(AudioCachePreset::from_mb(1024), AudioCachePreset::Gb1);
    assert_eq!(AudioCachePreset::from_mb(2048), AudioCachePreset::Gb2);
    assert_eq!(AudioCachePreset::from_mb(5120), AudioCachePreset::Gb5);
    assert_eq!(AudioCachePreset::Gb2.label(Language::Ru), "2 ГБ");
    assert_eq!(AudioCachePreset::Gb2.label(Language::En), "2 GB");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn yt_dlp_version_comparison_and_extractor_breakage_detection() {
    assert!(is_newer_yt_dlp_version("2025.12.08", "2026.01.15"));
    assert!(is_newer_yt_dlp_version("2026.01.15", "2026.01.15.1"));
    assert!(!is_newer_yt_dlp_version("2026.01.15", "2026.01.15"));
    assert!(!is_newer_yt_dlp_version("2026.03.01", "2026.02.28"));
    assert!(!is_newer_yt_dlp_version("", "2026.01.15"));

    assert!(is_yt_dlp_extractor_breakage(
        "ERROR: [youtube] abc: Unable to extract uploader id"
    ));
    assert!(is_yt_dlp_extractor_breakage(
        "WARNING: nsig extraction failed: some formats may be missing"
    ));
    assert!(is_yt_dlp_extractor_breakage(
        "ERROR: HTTP Error 403: Forbidden"
    ));
    assert!(is_yt_dlp_extractor_breakage(
        "ERROR: Requested format is not available. Only images are available"
    ));
    assert!(!is_yt_dlp_extractor_breakage(
        "ERROR: Private video. Sign in if you've been granted access"
    ));
}

#[test]
fn audio_disk_cache_measure_prune_and_clear_enforce_custom_limits() {
    let dir = unique_temp_dir("audio_cache");

    // Create 5 cached opus files (1 KiB each) plus 1 active temp file that must be ignored.
    let mut protected = PathBuf::new();
    for i in 0..5 {
        let p = dir.join(format!("track_{i}.opus"));
        std::fs::write(&p, vec![0xAAu8; 1024]).expect("write cache file");
        if i == 0 {
            protected = p;
        }
    }
    let tmp = dir.join("track_active.dl_1.opus");
    std::fs::write(&tmp, vec![0xBBu8; 4096]).expect("write temp file");

    let initial = measure_audio_cache_dir(&dir);
    assert_eq!(initial.file_count, 5);
    assert_eq!(initial.total_bytes, 5 * 1024);

    // Prune down to max 3 files while protecting `protected`.
    prune_audio_cache_dir_with_limits(&dir, Some(&protected), 3, 100 * 1024);
    let after_files = measure_audio_cache_dir(&dir);
    assert_eq!(after_files.file_count, 3);
    assert_eq!(after_files.total_bytes, 3 * 1024);
    assert!(protected.exists(), "kept file must never be evicted");
    assert!(
        tmp.exists(),
        "in-progress .dl_ temp file must not be pruned"
    );

    // Prune down to max 2048 bytes (should keep at most 2 files).
    prune_audio_cache_dir_with_limits(&dir, Some(&protected), 10, 2048);
    let after_bytes = measure_audio_cache_dir(&dir);
    assert_eq!(after_bytes.file_count, 2);
    assert!(after_bytes.total_bytes <= 2048);
    assert!(protected.exists());

    // Clear removes remaining completed files while preserving active temp downloads.
    let cleared = clear_audio_cache_dir(&dir);
    assert_eq!(cleared, 2);
    let after_clear = measure_audio_cache_dir(&dir);
    assert_eq!(after_clear.file_count, 0);
    assert_eq!(after_clear.total_bytes, 0);
    assert!(tmp.exists());

    // Resolver runtime limits clamp & reflect updates.
    let resolver = StreamResolver::new(None);
    resolver.set_audio_cache_limits(1000, 2048);
    assert_eq!(resolver.audio_cache_limits(), (1000, 2048 * 1024 * 1024));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn loudness_meter_and_file_analyzer_normalize_quiet_vs_loud_tracks() {
    // 1. Cross-sample-rate EBU R128 measurement accuracy (44.1 kHz vs 48 kHz vs 96 kHz).
    for sr in [44_100u32, 48_000u32, 96_000u32] {
        let mut meter = EbuR128Meter::new(sr);
        let frames = sr as usize * 2;
        let mut interleaved = Vec::with_capacity(frames * 2);
        for n in 0..frames {
            let phase = 2.0 * std::f64::consts::PI * 1000.0 * (n as f64 / f64::from(sr));
            let s = (phase.sin() * 0.25) as f32;
            interleaved.push(s);
            interleaved.push(s);
        }
        meter.feed_interleaved(&interleaved, 2);
        let measured = meter.finish().expect("loudness result");
        assert!(
            (measured.integrated_lufs - (-12.0)).abs() < 1.5,
            "sr={sr}: expected ~-12 LUFS, got {}",
            measured.integrated_lufs
        );
    }

    // 2. End-to-end file analysis comparing loud vs quiet WAV tracks.
    let dir = unique_temp_dir("loudness_wav");
    let loud_path = dir.join("loud.wav");
    let quiet_path = dir.join("quiet.wav");
    write_sine_wav(&loud_path, 48_000, 1.5, 0.85);
    write_sine_wav(&quiet_path, 48_000, 1.5, 0.10);

    let loud = analyze_audio_file(&loud_path, None).expect("analyze loud wav");
    let quiet = analyze_audio_file(&quiet_path, None).expect("analyze quiet wav");

    assert!(
        loud.integrated_lufs > quiet.integrated_lufs + 14.0,
        "loud ({}) should be far louder than quiet ({})",
        loud.integrated_lufs,
        quiet.integrated_lufs
    );

    // Target -14 LUFS turns loud track DOWN and quiet track UP, without ever clipping.
    let (loud_gain, loud_db) = loud.normalization_gain(LoudnessTarget::Normal);
    let (quiet_gain, quiet_db) = quiet.normalization_gain(LoudnessTarget::Normal);
    assert!(
        loud_gain < 0.7 && loud_db < -3.0,
        "expected attenuation, got {loud_gain} ({loud_db} dB)"
    );
    assert!(
        quiet_gain > 1.5 && quiet_db > 3.0,
        "expected boost, got {quiet_gain} ({quiet_db} dB)"
    );
    assert!(loud.sample_peak * loud_gain <= 0.98);
    assert!(quiet.sample_peak * quiet_gain <= 0.98);

    // 3. Peak-safe headroom guard prevents quiet high-peak tracks from clipping.
    let high_peak_quiet = TrackLoudness {
        integrated_lufs: -24.0,
        sample_peak: 0.95,
    };
    let (safe_gain, _) = high_peak_quiet.normalization_gain(LoudnessTarget::Loud);
    assert!(
        high_peak_quiet.sample_peak * safe_gain <= 0.98,
        "gain {safe_gain} exceeded peak ceiling"
    );

    // 4. Persistent LoudnessCache roundtrip.
    let cache_file = dir.join("loudness.json");
    let mut cache = LoudnessCache::new(Some(cache_file.clone()));
    cache.insert_for_path(&loud_path, loud);
    cache.insert_for_path(&quiet_path, quiet);
    cache.save_if_dirty();

    let mut reloaded = LoudnessCache::new(Some(cache_file));
    let loaded_loud = reloaded.get_for_path(&loud_path).expect("cached loud");
    assert!((loaded_loud.integrated_lufs - loud.integrated_lufs).abs() < 0.01);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn updater_pe_and_sha256_file_verification() {
    let dir = unique_temp_dir("updater_verify");

    // Non-PE file is rejected.
    let bad_magic = dir.join("not_pe.exe");
    std::fs::write(&bad_magic, vec![0x00u8; 4096]).expect("write bad magic");
    assert!(validate_windows_pe_file(&bad_magic, 1024).is_err());

    // Valid MZ magic but truncated below min_bytes is rejected.
    let too_small = dir.join("small.exe");
    let mut small_bytes = vec![0u8; 512];
    small_bytes[0] = b'M';
    small_bytes[1] = b'Z';
    std::fs::write(&too_small, &small_bytes).expect("write small pe");
    assert!(validate_windows_pe_file(&too_small, 1024).is_err());

    // Valid MZ magic >= min_bytes passes, and sha256_file matches sha256_hex + manifest parser.
    let good_pe = dir.join("sona.exe");
    let mut pe_bytes = vec![0x5Au8; 2048];
    pe_bytes[0] = b'M';
    pe_bytes[1] = b'Z';
    std::fs::write(&good_pe, &pe_bytes).expect("write good pe");
    validate_windows_pe_file(&good_pe, 1024).expect("valid PE should pass");

    let expected_hash = sha256_hex(&pe_bytes);
    let file_hash = sha256_file(&good_pe).expect("hash file");
    assert_eq!(file_hash, expected_hash);

    let manifest = format!("{expected_hash}  sona.exe\n");
    assert_eq!(
        parse_sha256_for_asset(&manifest, "sona.exe").as_deref(),
        Some(expected_hash.as_str())
    );
    assert_eq!(format_bytes_mb_localized(0, true), "—");
    assert!(format_bytes_mb_localized(10 * 1024 * 1024, false).contains("МБ"));
    assert!(format_bytes_mb_localized(10 * 1024 * 1024, true).contains("MB"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bilingual_i18n_helpers_cover_russian_and_english() {
    assert_eq!(i18n::t(Language::Ru, "Настройки", "Settings"), "Настройки");
    assert_eq!(i18n::t(Language::En, "Настройки", "Settings"), "Settings");

    assert_eq!(i18n::files_count(Language::Ru, 1), "1 файл");
    assert_eq!(i18n::files_count(Language::Ru, 3), "3 файла");
    assert_eq!(i18n::files_count(Language::Ru, 12), "12 файлов");
    assert_eq!(i18n::files_count(Language::En, 1), "1 file");
    assert_eq!(i18n::files_count(Language::En, 4), "4 files");

    assert_eq!(i18n::lines_count(Language::Ru, 21), "21 строка");
    assert_eq!(i18n::lines_count(Language::En, 1), "1 line");
    assert_eq!(i18n::lines_count(Language::En, 15), "15 lines");

    assert_eq!(
        i18n::auth_summary(Language::Ru, &AuthStatus::SignedOut),
        "Не авторизован"
    );
    assert_eq!(
        i18n::auth_summary(Language::En, &AuthStatus::SignedOut),
        "Not signed in"
    );

    assert!(i18n::format_playback_error(Language::En, "yt-dlp was not found").contains("Settings"));
    assert!(
        i18n::format_playback_error(Language::Ru, "yt-dlp was not found").contains("Настройках")
    );
}

#[test]
fn ytm_sapisidhash_and_cookie_session_parsing() {
    // Standard FIPS 180-4 SHA-1 test vectors
    assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        sha1_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
    );

    // SAPISIDHASH uses `SAPISID` first, falling back to `__Secure-3PAPISID`
    let origin = "https://music.youtube.com";
    let h1 = sapisidhash_header("FOO=1; SAPISID=secret123/xyz; BAR=2", origin, 1_700_000_000)
        .expect("sapisidhash from SAPISID");
    let expected = format!(
        "SAPISIDHASH 1700000000_{}",
        sha1_hex(b"1700000000 secret123/xyz https://music.youtube.com")
    );
    assert_eq!(h1, expected);

    let h2 = sapisidhash_header("__Secure-3PAPISID=secret123/xyz", origin, 1_700_000_000)
        .expect("sapisidhash from __Secure-3PAPISID");
    assert_eq!(h2, expected);
    assert!(sapisidhash_header("SID=only_sid", origin, 1_700_000_000).is_none());

    // RustyPipe cache JSON extraction
    let rp_json = r#"{
        "auth_cookie": {
            "cookie": "SAPISID=abc; SID=def",
            "session_index": "1",
            "channel_syncid": "10987654321"
        },
        "clients": {
            "desktop_music": {
                "data": { "version": "1.20260401.01.00" }
            }
        }
    }"#;
    let session = parse_rustypipe_cache_cookie(rp_json).expect("parsed session");
    assert_eq!(session.cookie, "SAPISID=abc; SID=def");
    assert_eq!(session.session_index.as_deref(), Some("1"));
    assert_eq!(session.channel_syncid.as_deref(), Some("10987654321"));
    assert_eq!(
        session.desktop_music_version.as_deref(),
        Some("1.20260401.01.00")
    );

    // Netscape cookies.txt -> Cookie header extraction (youtube.com only)
    let netscape = "\
# Netscape HTTP Cookie File
.youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tabc123
#HttpOnly_.music.youtube.com\tTRUE\t/\tTRUE\t0\tSID\txyz789
.example.com\tTRUE\t/\tTRUE\t0\tIGNORED\tnope
";
    let header = netscape_to_cookie_header(netscape);
    assert_eq!(header, "SAPISID=abc123; SID=xyz789");
}

#[test]
fn playlist_live_filter_matches_title_artist_album_and_multi_terms() {
    let mk = |id: &str, title: &str, artist: &str, album: &str| Track {
        id: id.to_owned(),
        title: title.to_owned(),
        artists: vec![ArtistRef {
            id: None,
            name: artist.to_owned(),
        }],
        album: Some(AlbumRef {
            id: format!("alb_{id}"),
            name: album.to_owned(),
        }),
        duration_secs: Some(210),
        thumbnails: vec![],
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: vec![],
        source: TrackSource::YouTubeMusic {
            video_id: id.to_owned(),
        },
    };

    let tracks = vec![
        mk("t1", "Instant Crush", "Daft Punk", "Random Access Memories"),
        mk(
            "t2",
            "Звезда по имени Солнце",
            "Кино",
            "Звезда по имени Солнце",
        ),
        mk("t3", "Midnight City", "M83", "Hurry Up, We're Dreaming"),
    ];

    // Empty / whitespace query preserves all tracks in order.
    assert_eq!(filter_collection_tracks(&tracks, "   ").len(), 3);

    // Multi-term case-insensitive match across title + album.
    let res = filter_collection_tracks(&tracks, "crush memories");
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].id, "t1");

    // Cyrillic case-insensitive artist/title match.
    let ru = filter_collection_tracks(&tracks, "кино солнце");
    assert_eq!(ru.len(), 1);
    assert_eq!(ru[0].id, "t2");

    // Non-matching term returns empty.
    assert!(filter_collection_tracks(&tracks, "m83 daft").is_empty());
}

#[test]
fn settings_tabs_have_localized_labels() {
    assert_eq!(SettingsTab::ALL.len(), 10);
    for tab in SettingsTab::ALL {
        assert!(!tab.label(Language::Ru).is_empty());
        assert!(!tab.label(Language::En).is_empty());
    }
    assert_eq!(SettingsTab::Audio.label(Language::Ru), "Аудио");
    assert_eq!(SettingsTab::Audio.label(Language::En), "Audio");
}
