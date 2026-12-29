use std::time::{SystemTime, UNIX_EPOCH};

use sona::audio::commands::RepeatMode;
use sona::integrations::discord_rpc::{
    AUTHOR_BUTTON_LABEL, AUTHOR_PROFILE_URL, WATERMARK_BADGE_IMAGE, WATERMARK_BADGE_TEXT,
    build_activity_buttons, clamp_discord_text,
};
use sona::integrations::tray::generate_app_icon_rgba;
use sona::storage::config::{AppConfig, CONFIG_SCHEMA_VERSION, DEFAULT_ROOMS_SERVER_URL};
use sona::storage::image_cache::{ImageCache, fnv1a_64};
use sona::ytm::models::TrackSource;

fn unique_temp_dir(prefix: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()))
}

#[test]
fn config_toml_atomic_roundtrip_and_sanitization() {
    let dir = unique_temp_dir("ytmd_cfg_test");
    let cfg_path = dir.join("config.toml");

    let mut cfg = AppConfig::default();
    cfg.playback.volume = 0.42;
    cfg.playback.muted = true;
    cfg.playback.shuffle = true;
    cfg.playback.repeat_mode = RepeatMode::All;
    cfg.playback.last_track_id = Some("khnokW3Mw24".to_owned());
    cfg.general.hide_to_tray_on_close = false;
    cfg.general.yt_dlp_path = Some("C:\\Tools\\yt-dlp.exe".to_owned());
    cfg.integrations.discord_rpc_enabled = false;
    cfg.window.width = 1440.0;
    cfg.window.height = 900.0;

    cfg.save_to(&cfg_path).expect("atomic save should succeed");
    let loaded = AppConfig::load_from(&cfg_path).expect("load should succeed");
    assert_eq!(loaded, cfg);

    // Out-of-bounds values get sanitized safely on load.
    let raw_oob = r#"
[general]
yt_dlp_path = "   "
[playback]
volume = 9.5
[window]
width = 100.0
height = 200.0
"#;
    std::fs::write(&cfg_path, raw_oob).expect("write raw config");
    let sanitized = AppConfig::load_from(&cfg_path).expect("sanitized load should succeed");
    assert_eq!(sanitized.playback.volume, 1.0);
    assert_eq!(sanitized.window.width, 900.0);
    assert_eq!(sanitized.window.height, 600.0);
    assert_eq!(sanitized.general.yt_dlp_path, None);

    // Schema v1 configs carrying the old localhost default automatically upgrade to the production worker URL.
    let v1_localhost = r#"
schema_version = 1

[rooms]
server_url = "http://127.0.0.1:8787"
"#;
    std::fs::write(&cfg_path, v1_localhost).expect("write v1 config");
    let upgraded = AppConfig::load_from(&cfg_path).expect("v1 config load should succeed");
    assert_eq!(upgraded.schema_version, CONFIG_SCHEMA_VERSION);
    assert_eq!(upgraded.rooms.server_url, DEFAULT_ROOMS_SERVER_URL);

    // Explicit localhost on schema v2+ is preserved for local development.
    let v2_localhost = format!(
        "schema_version = {CONFIG_SCHEMA_VERSION}\n\n[rooms]\nserver_url = \"http://127.0.0.1:8787\"\n"
    );
    std::fs::write(&cfg_path, v2_localhost).expect("write v2 config");
    let preserved = AppConfig::load_from(&cfg_path).expect("v2 config load should succeed");
    assert_eq!(preserved.rooms.server_url, "http://127.0.0.1:8787");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn image_cache_decodes_from_disk_tier_into_memory_lru_and_clears() {
    let dir = unique_temp_dir("ytmd_img_test");
    let cache = ImageCache::new(Some(dir.clone()), 8);
    let url = "https://lh3.googleusercontent.com/test-cover-art-01";

    // Generate a tiny valid 4x4 PNG and place it into the L2 disk cache path directly.
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 75, 88, 255]));
    let mut png_bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .expect("PNG encode should succeed");

    let disk_path = cache.disk_path_for(url).expect("disk path should exist");
    tokio::fs::write(&disk_path, &png_bytes)
        .await
        .expect("write L2 cache file");

    assert!(cache.peek(url).is_none());
    let _handle = cache
        .fetch(url.to_owned())
        .await
        .expect("fetch should decode from L2 disk cache without network");

    assert!(cache.peek(url).is_some());
    assert_eq!(cache.memory_len(), 1);

    let removed = cache.clear_all().await;
    assert_eq!(removed, 1);
    assert_eq!(cache.memory_len(), 0);
    assert!(cache.peek(url).is_none());

    // Hash stability sanity check.
    assert_eq!(fnv1a_64(url.as_bytes()), fnv1a_64(url.as_bytes()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn discord_text_clamping_matches_ytmdesktop_rules() {
    let short = clamp_discord_text("A", 128, 2);
    assert_eq!(short.chars().count(), 2);
    assert!(short.starts_with('A'));

    let long_input = "x".repeat(150);
    let clamped = clamp_discord_text(&long_input, 128, 2);
    assert_eq!(clamped.chars().count(), 128);
    assert!(clamped.ends_with("..."));
}

#[test]
fn discord_rpc_buttons_and_watermark_meet_discord_limits() {
    assert!((1..=32).contains(&AUTHOR_BUTTON_LABEL.chars().count()));
    assert!((2..=128).contains(&WATERMARK_BADGE_TEXT.chars().count()));
    assert!(WATERMARK_BADGE_IMAGE.starts_with("https://"));
    assert!(WATERMARK_BADGE_IMAGE.len() <= 256);
    assert_eq!(AUTHOR_PROFILE_URL, "https://github.com/kyleusdev");

    let ytm = build_activity_buttons(&TrackSource::YouTubeMusic {
        video_id: "dQw4w9WgXcQ".to_owned(),
    });
    assert_eq!(ytm.len(), 2);
    assert_eq!(ytm[0].0, "Listen on YouTube Music");
    assert_eq!(ytm[0].1, "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
    assert_eq!(ytm[1], (AUTHOR_BUTTON_LABEL, AUTHOR_PROFILE_URL.to_owned()));

    let sc = build_activity_buttons(&TrackSource::SoundCloud {
        url: "https://soundcloud.com/artist/track".to_owned(),
    });
    assert_eq!(sc.len(), 2);
    assert_eq!(sc[0].0, "Listen on SoundCloud");
    assert_eq!(sc[1], (AUTHOR_BUTTON_LABEL, AUTHOR_PROFILE_URL.to_owned()));

    let local = build_activity_buttons(&TrackSource::LocalFile {
        path: "C:\\Music\\song.flac".to_owned(),
    });
    assert_eq!(local.len(), 1);
    assert_eq!(
        local[0],
        (AUTHOR_BUTTON_LABEL, AUTHOR_PROFILE_URL.to_owned())
    );
}

#[test]
fn procedural_app_icon_renders_sona_logo_on_transparent_corners() {
    let (rgba, size) = generate_app_icon_rgba();
    assert_eq!(size, 32);
    assert_eq!(rgba.len(), (32 * 32 * 4) as usize);
    // Corner (0,0) is outside the rounded squircle and must be fully transparent.
    assert_eq!(rgba[3], 0);
    // Squircle body is opaque obsidian near the left edge midpoint.
    let body_idx = ((16 * 32 + 4) * 4) as usize;
    assert_eq!(rgba[body_idx + 3], 255);
    // The Sona "S" wave glyph contributes near-white pixels (#FAFAFA).
    let has_white_glyph = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px[3] == 255 && px[0] > 235 && px[1] > 235 && px[2] > 235);
    assert!(has_white_glyph, "expected white Sona S glyph pixels");
}

#[test]
fn appearance_config_roundtrips_and_defaults_cleanly_on_legacy_configs() {
    use sona::storage::config::{
        AccentPreset, AppearanceConfig, CornerStyle, HeroWaveStyle, PlayerDockStyle, SeekBarStyle,
        ThemePreset,
    };

    // Legacy config without `[appearance]` keeps Quiet Precision Obsidian/Monochrome/Rounded defaults.
    let legacy = "schema_version = 2\n[playback]\nvolume = 0.7\n";
    let parsed: AppConfig = toml::from_str(legacy).expect("parse legacy config");
    assert_eq!(parsed.appearance, AppearanceConfig::default());
    assert_eq!(parsed.appearance.theme, ThemePreset::Obsidian);
    assert_eq!(parsed.appearance.accent, AccentPreset::Monochrome);
    assert_eq!(parsed.appearance.seek_bar_style, SeekBarStyle::Classic);
    assert_eq!(parsed.appearance.wave_style, HeroWaveStyle::DotBlob);
    assert_eq!(parsed.appearance.corner_style, CornerStyle::Rounded);
    assert_eq!(
        parsed.appearance.player_dock_style,
        PlayerDockStyle::EdgeToEdge
    );

    // Every customization option roundtrips accurately through TOML.
    let cfg = AppConfig {
        appearance: AppearanceConfig {
            theme: ThemePreset::Midnight,
            accent: AccentPreset::DynamicCover,
            seek_bar_style: SeekBarStyle::Wavy,
            wave_style: HeroWaveStyle::Spectrum,
            corner_style: CornerStyle::Pill,
            nav_mode: sona::storage::config::NavMode::IconRail,
            nav_position: sona::storage::config::NavPosition::Top,
            player_dock_style: PlayerDockStyle::EdgeToEdge,
            cover_adaptive_theme: true,
            reduce_animations: true,
            effect_quality: sona::storage::config::EffectQuality::Eco,
            glass_enabled: true,
            glass_opacity: 0.72,
            glass_blur: 18.0,
            ..AppearanceConfig::default()
        },
        ..AppConfig::default()
    };
    let encoded = toml::to_string_pretty(&cfg).expect("serialize appearance");
    let decoded: AppConfig = toml::from_str(&encoded).expect("deserialize appearance");
    assert_eq!(decoded.appearance, cfg.appearance);

    // Pre-redesign config containing only legacy `[appearance]` keys parses cleanly with defaults.
    let v03_appearance = r#"
schema_version = 2
[appearance]
theme = "Crimson"
accent = "Monochrome"
seek_bar_style = "Classic"
wave_style = "Mesh3d"
corner_style = "Rounded"
player_dock_style = "Floating"
"#;
    let from_v03: AppConfig = toml::from_str(v03_appearance).expect("parse v0.3 appearance");
    assert_eq!(from_v03.appearance.theme, ThemePreset::Crimson);
    assert_eq!(
        from_v03.appearance.theme_version,
        sona::app::theme::THEME_FORMAT_VERSION
    );
    assert!(!from_v03.appearance.reduce_animations);
    assert_eq!(
        from_v03.appearance.effect_quality,
        sona::storage::config::EffectQuality::High
    );

    // All 24 built-in themes serialize/deserialize via TOML cleanly.
    assert_eq!(ThemePreset::ALL.len(), 24);
    for preset in ThemePreset::ALL {
        let mut c = AppConfig::default();
        c.appearance.theme = preset;
        let s = toml::to_string(&c).expect("serialize preset");
        let back: AppConfig = toml::from_str(&s).expect("deserialize preset");
        assert_eq!(back.appearance.theme, preset);
    }

    // Corner radii scale monotonically Sharp < Rounded < Pill.
    assert!(CornerStyle::Sharp.card_radius() < CornerStyle::Rounded.card_radius());
    assert!(CornerStyle::Rounded.card_radius() < CornerStyle::Pill.card_radius());
    assert!(CornerStyle::Sharp.window_radius() < CornerStyle::Rounded.window_radius());
    assert!(CornerStyle::Rounded.window_radius() < CornerStyle::Pill.window_radius());
}
