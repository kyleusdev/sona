use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::audio::commands::RepeatMode;
use crate::audio::eq::{EQ_BAND_COUNT, EQ_MAX_DB, EQ_MIN_DB, EqPreset};
use crate::storage::config::{
    AppConfig, CONFIG_SCHEMA_VERSION, GeneralConfig, IntegrationsConfig, PlaybackConfig,
    RoomsConfig, SonaPaths, WindowConfig,
};

const LEGACY_QUALIFIER: &str = "com";
const LEGACY_ORG: &str = "ytmd";
const LEGACY_APP: &str = "ytmd";

/// Structured audit report generated whenever a legacy YTMD configuration is migrated to Sona.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationReport {
    pub migrated_at_unix: u64,
    pub legacy_config_path: String,
    pub target_config_path: String,
    pub legacy_preserved: bool,
    pub verified: bool,
    pub migrated_sections: Vec<String>,
    pub rustypipe_files_copied: usize,
    /// Any legacy keys that did not match the Sona schema — recorded explicitly, never silently dropped.
    pub unrecognized_keys: Vec<String>,
    /// Adjustments made during validation (e.g., out-of-range values clamped safely).
    pub warnings: Vec<String>,
}

/// Outcome of checking and executing legacy YTMD -> Sona migration on startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationOutcome {
    /// Sona config already exists or no legacy YTMD config was found.
    NotNeeded,
    /// Legacy YTMD config was validated, converted, written atomically, and verified on disk.
    Migrated(MigrationReport),
    /// Migration encountered an error; legacy files were left completely untouched.
    Failed { source: PathBuf, error: String },
}

/// Captures known and unknown keys from a legacy `ytmd` `config.toml` so incompatible fields
/// are surfaced in the migration report instead of silently discarded.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LegacyYtmdConfig {
    general: Option<LegacyGeneral>,
    playback: Option<LegacyPlayback>,
    integrations: Option<LegacyIntegrations>,
    rooms: Option<LegacyRooms>,
    window: Option<LegacyWindow>,
    #[serde(flatten)]
    extra: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LegacyGeneral {
    hide_to_tray_on_close: Option<bool>,
    start_minimized: Option<bool>,
    continue_where_left_off: Option<bool>,
    yt_dlp_path: Option<String>,
    #[serde(flatten)]
    extra: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LegacyPlayback {
    volume: Option<f32>,
    muted: Option<bool>,
    shuffle: Option<bool>,
    repeat_mode: Option<RepeatMode>,
    last_track_id: Option<String>,
    eq_enabled: Option<bool>,
    eq_preset: Option<EqPreset>,
    eq_bands: Option<[f32; EQ_BAND_COUNT]>,
    #[serde(flatten)]
    extra: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LegacyIntegrations {
    discord_rpc_enabled: Option<bool>,
    smtc_enabled: Option<bool>,
    tray_enabled: Option<bool>,
    #[serde(flatten)]
    extra: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LegacyRooms {
    server_url: Option<String>,
    display_name: Option<String>,
    collaborative: Option<bool>,
    #[serde(flatten)]
    extra: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LegacyWindow {
    width: Option<f32>,
    height: Option<f32>,
    maximized: Option<bool>,
    #[serde(flatten)]
    extra: BTreeMap<String, toml::Value>,
}

/// Resolves legacy YTMD config and RustyPipe cache locations (`directories::ProjectDirs`).
pub fn legacy_ytmd_locations() -> Option<(PathBuf, PathBuf)> {
    let dirs = ProjectDirs::from(LEGACY_QUALIFIER, LEGACY_ORG, LEGACY_APP)?;
    let cfg = dirs.config_dir().join("config.toml");
    let rp = dirs.cache_dir().join("rustypipe");
    Some((cfg, rp))
}

/// Runs the non-destructive legacy YTMD -> Sona migration on the standard platform paths.
///
/// Pipeline:
/// 1. Legacy deserialization
/// 2. Validation (clamping & recording unrecognized keys)
/// 3. Conversion to `AppConfig` (+ non-destructive RustyPipe session copy)
/// 4. Atomic write to `%APPDATA%\Sona\config.toml`
/// 5. Read-back verification from disk
/// 6. Persist `migration_report.json` (legacy files are preserved untouched)
pub fn migrate_legacy_if_needed() -> MigrationOutcome {
    let Some(target_paths) = SonaPaths::default_root() else {
        return MigrationOutcome::NotNeeded;
    };
    let Some((legacy_cfg, legacy_rp)) = legacy_ytmd_locations() else {
        return MigrationOutcome::NotNeeded;
    };

    migrate_from_paths(&legacy_cfg, Some(&legacy_rp), &target_paths)
}

/// Executes the 6-step migration against explicit source and target paths (testable offline).
pub fn migrate_from_paths(
    legacy_config_path: &Path,
    legacy_rustypipe_dir: Option<&Path>,
    target_paths: &SonaPaths,
) -> MigrationOutcome {
    let target_cfg_path = target_paths.config_file();

    // Never overwrite an existing Sona configuration.
    if target_cfg_path.exists() || !legacy_config_path.exists() {
        return MigrationOutcome::NotNeeded;
    }

    match run_migration_pipeline(legacy_config_path, legacy_rustypipe_dir, target_paths) {
        Ok(report) => {
            tracing::info!(
                source = %report.legacy_config_path,
                target = %report.target_config_path,
                warnings = report.warnings.len(),
                unrecognized = report.unrecognized_keys.len(),
                "Migrated legacy YTMD configuration to Sona"
            );
            MigrationOutcome::Migrated(report)
        }
        Err(err) => {
            tracing::warn!(
                source = %legacy_config_path.display(),
                error = %err,
                "Legacy YTMD configuration migration failed; legacy files preserved untouched"
            );
            MigrationOutcome::Failed {
                source: legacy_config_path.to_path_buf(),
                error: err.to_string(),
            }
        }
    }
}

/// Loads the persisted migration report if one was previously written to `%APPDATA%\Sona\migration_report.json`.
pub fn load_saved_report(paths: &SonaPaths) -> Option<MigrationReport> {
    let raw = std::fs::read_to_string(paths.migration_report_file()).ok()?;
    serde_json::from_str(&raw).ok()
}

fn run_migration_pipeline(
    legacy_config_path: &Path,
    legacy_rustypipe_dir: Option<&Path>,
    target_paths: &SonaPaths,
) -> Result<MigrationReport> {
    // Step 1: Legacy deserialization (read-only).
    let raw = std::fs::read_to_string(legacy_config_path).with_context(|| {
        format!(
            "failed to read legacy config at {}",
            legacy_config_path.display()
        )
    })?;
    let legacy: LegacyYtmdConfig = toml::from_str(&raw).with_context(|| {
        format!(
            "failed to parse legacy TOML at {}",
            legacy_config_path.display()
        )
    })?;

    // Step 2 & 3: Validation + Conversion (never silently discard unknown keys).
    let mut unrecognized_keys = Vec::new();
    let mut warnings = Vec::new();
    let mut migrated_sections = Vec::new();

    for key in legacy.extra.keys() {
        unrecognized_keys.push(key.clone());
    }

    let mut cfg = AppConfig {
        schema_version: CONFIG_SCHEMA_VERSION,
        ..AppConfig::default()
    };

    if let Some(g) = legacy.general {
        migrated_sections.push("general".to_owned());
        collect_extra("general", &g.extra, &mut unrecognized_keys);
        let mut general = GeneralConfig::default();
        if let Some(v) = g.hide_to_tray_on_close {
            general.hide_to_tray_on_close = v;
        }
        if let Some(v) = g.start_minimized {
            general.start_minimized = v;
        }
        if let Some(v) = g.continue_where_left_off {
            general.continue_where_left_off = v;
        }
        if let Some(p) = g.yt_dlp_path {
            let trimmed = p.trim().to_owned();
            if trimmed.is_empty() {
                warnings.push("Cleared blank legacy general.yt_dlp_path".to_owned());
                general.yt_dlp_path = None;
            } else {
                general.yt_dlp_path = Some(trimmed);
            }
        }
        cfg.general = general;
    }

    if let Some(p) = legacy.playback {
        migrated_sections.push("playback".to_owned());
        collect_extra("playback", &p.extra, &mut unrecognized_keys);
        let mut playback = PlaybackConfig::default();
        if let Some(vol) = p.volume {
            if !vol.is_finite() || !(0.0..=1.0).contains(&vol) {
                let clamped = if vol.is_finite() {
                    vol.clamp(0.0, 1.0)
                } else {
                    0.75
                };
                warnings.push(format!(
                    "Clamped legacy playback.volume from {vol} to {clamped}"
                ));
                playback.volume = clamped;
            } else {
                playback.volume = vol;
            }
        }
        if let Some(v) = p.muted {
            playback.muted = v;
        }
        if let Some(v) = p.shuffle {
            playback.shuffle = v;
        }
        if let Some(v) = p.repeat_mode {
            playback.repeat_mode = v;
        }
        if let Some(v) = p.last_track_id {
            playback.last_track_id = Some(v);
        }
        if let Some(v) = p.eq_enabled {
            cfg.equalizer.enabled = v;
        }
        if let Some(v) = p.eq_preset {
            cfg.equalizer.preset = v;
        }
        if let Some(mut bands) = p.eq_bands {
            for (idx, b) in bands.iter_mut().enumerate() {
                if !b.is_finite() || !(*b >= EQ_MIN_DB && *b <= EQ_MAX_DB) {
                    let fixed = if b.is_finite() {
                        b.clamp(EQ_MIN_DB, EQ_MAX_DB)
                    } else {
                        0.0
                    };
                    warnings.push(format!(
                        "Clamped legacy playback.eq_bands[{idx}] from {b} to {fixed}"
                    ));
                    *b = fixed;
                }
            }
            cfg.equalizer.bands = bands;
        }
        cfg.playback = playback;
    }

    if let Some(i) = legacy.integrations {
        migrated_sections.push("integrations".to_owned());
        collect_extra("integrations", &i.extra, &mut unrecognized_keys);
        let mut integrations = IntegrationsConfig::default();
        if let Some(v) = i.discord_rpc_enabled {
            integrations.discord_rpc_enabled = v;
        }
        if let Some(v) = i.smtc_enabled {
            integrations.smtc_enabled = v;
        }
        if let Some(v) = i.tray_enabled {
            integrations.tray_enabled = v;
        }
        cfg.integrations = integrations;
    }

    if let Some(r) = legacy.rooms {
        migrated_sections.push("rooms".to_owned());
        collect_extra("rooms", &r.extra, &mut unrecognized_keys);
        let mut rooms = RoomsConfig::default();
        if let Some(v) = r.server_url
            && !v.trim().is_empty()
        {
            rooms.server_url = v.trim().to_owned();
        }
        if let Some(v) = r.display_name
            && !v.trim().is_empty()
        {
            rooms.display_name = v.trim().to_owned();
        }
        if let Some(v) = r.collaborative {
            rooms.collaborative = v;
        }
        cfg.rooms = rooms;
    }

    if let Some(w) = legacy.window {
        migrated_sections.push("window".to_owned());
        collect_extra("window", &w.extra, &mut unrecognized_keys);
        let mut window = WindowConfig::default();
        if let Some(width) = w.width {
            let clamped = if width.is_finite() {
                width.clamp(900.0, 7680.0)
            } else {
                1280.0
            };
            if (clamped - width).abs() > f32::EPSILON {
                warnings.push(format!(
                    "Clamped legacy window.width from {width} to {clamped}"
                ));
            }
            window.width = clamped;
        }
        if let Some(height) = w.height {
            let clamped = if height.is_finite() {
                height.clamp(600.0, 4320.0)
            } else {
                720.0
            };
            if (clamped - height).abs() > f32::EPSILON {
                warnings.push(format!(
                    "Clamped legacy window.height from {height} to {clamped}"
                ));
            }
            window.height = clamped;
        }
        if let Some(v) = w.maximized {
            window.maximized = v;
        }
        cfg.window = window;
    }

    cfg.sanitize();

    // Ensure full `%APPDATA%\Sona` directory hierarchy exists before writing.
    target_paths.ensure_all()?;

    // Step 4: Atomic write to target `config.toml`.
    let target_cfg_path = target_paths.config_file();
    cfg.save_to(&target_cfg_path)?;

    // Step 5: Verification — read back from disk and assert parity.
    let verified_cfg = AppConfig::load_from(&target_cfg_path)
        .with_context(|| format!("verification read failed for {}", target_cfg_path.display()))?;
    if verified_cfg != cfg {
        bail!("migrated config verification mismatch after atomic write");
    }

    // Non-destructively copy legacy RustyPipe session files if present and target is empty.
    let rustypipe_files_copied = match legacy_rustypipe_dir {
        Some(src) if src.is_dir() => copy_dir_non_destructive(src, &target_paths.rustypipe_dir()),
        _ => 0,
    };

    // Step 6: Build and atomically persist the migration report.
    let report = MigrationReport {
        migrated_at_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        legacy_config_path: legacy_config_path.display().to_string(),
        target_config_path: target_cfg_path.display().to_string(),
        legacy_preserved: legacy_config_path.exists(),
        verified: true,
        migrated_sections,
        rustypipe_files_copied,
        unrecognized_keys,
        warnings,
    };

    write_report_atomic(&target_paths.migration_report_file(), &report)?;
    Ok(report)
}

fn collect_extra(section: &str, extra: &BTreeMap<String, toml::Value>, out: &mut Vec<String>) {
    for key in extra.keys() {
        out.push(format!("{section}.{key}"));
    }
}

fn copy_dir_non_destructive(src: &Path, dst: &Path) -> usize {
    if std::fs::create_dir_all(dst).is_err() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(src) else {
        return 0;
    };
    let mut copied = 0usize;
    for entry in entries.flatten() {
        let src_path = entry.path();
        if src_path.is_file() {
            let dst_path = dst.join(entry.file_name());
            if !dst_path.exists() && std::fs::copy(&src_path, &dst_path).is_ok() {
                copied += 1;
            }
        }
    }
    copied
}

fn write_report_atomic(path: &Path, report: &MigrationReport) -> Result<()> {
    let json =
        serde_json::to_string_pretty(report).context("failed to serialize migration report")?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)
        .with_context(|| format!("failed to write temp report {}", tmp.display()))?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path).with_context(|| {
            format!(
                "failed to replace migration report {} (first error: {err})",
                path.display()
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("sona_mig_{tag}_{}_{nanos}", std::process::id()))
    }

    #[test]
    fn migrates_legacy_config_records_unknown_keys_and_preserves_legacy_files() {
        let root = temp_root("valid");
        let legacy_cfg = root.join("legacy").join("config.toml");
        let legacy_rp = root.join("legacy").join("rustypipe");
        let sona_paths = SonaPaths::from_root(root.join("Sona"));

        std::fs::create_dir_all(legacy_cfg.parent().expect("parent")).expect("mkdir");
        std::fs::create_dir_all(&legacy_rp).expect("mkdir rp");
        std::fs::write(legacy_rp.join("rustypipe_cache.json"), "{}").expect("write rp");

        let legacy_toml = r#"
legacy_top_level_flag = true

[general]
hide_to_tray_on_close = false
yt_dlp_path = "C:\\Tools\\yt-dlp.exe"
deprecated_flag = "keep-note"

[playback]
volume = 1.8
muted = true
shuffle = true
repeat_mode = "All"

[integrations]
discord_rpc_enabled = false

[window]
width = 1600.0
height = 960.0
"#;
        std::fs::write(&legacy_cfg, legacy_toml).expect("write legacy");

        let outcome = migrate_from_paths(&legacy_cfg, Some(&legacy_rp), &sona_paths);
        let MigrationOutcome::Migrated(report) = outcome else {
            panic!("expected Migrated, got {outcome:?}");
        };

        assert!(report.verified);
        assert!(report.legacy_preserved);
        assert!(legacy_cfg.exists(), "legacy config must remain intact");
        assert_eq!(report.rustypipe_files_copied, 1);
        assert!(
            sona_paths
                .rustypipe_dir()
                .join("rustypipe_cache.json")
                .exists()
        );
        assert!(
            report
                .unrecognized_keys
                .contains(&"legacy_top_level_flag".to_owned())
        );
        assert!(
            report
                .unrecognized_keys
                .contains(&"general.deprecated_flag".to_owned())
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("playback.volume")),
            "expected volume clamping warning: {:?}",
            report.warnings
        );

        let loaded = AppConfig::load_from(&sona_paths.config_file()).expect("load migrated");
        assert_eq!(loaded.schema_version, CONFIG_SCHEMA_VERSION);
        assert!(!loaded.general.hide_to_tray_on_close);
        assert_eq!(
            loaded.general.yt_dlp_path.as_deref(),
            Some("C:\\Tools\\yt-dlp.exe")
        );
        assert_eq!(loaded.playback.volume, 1.0);
        assert!(loaded.playback.muted);
        assert!(loaded.playback.shuffle);
        assert_eq!(loaded.playback.repeat_mode, RepeatMode::All);
        assert!(!loaded.integrations.discord_rpc_enabled);
        assert_eq!(loaded.window.width, 1600.0);

        // Saved report exists and parses cleanly.
        let saved_report = load_saved_report(&sona_paths).expect("saved report");
        assert_eq!(saved_report, report);

        // Second run is a clean no-op because Sona config now exists.
        assert_eq!(
            migrate_from_paths(&legacy_cfg, Some(&legacy_rp), &sona_paths),
            MigrationOutcome::NotNeeded
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn corrupted_legacy_config_fails_safely_without_deleting_legacy_file() {
        let root = temp_root("corrupt");
        let legacy_cfg = root.join("legacy").join("config.toml");
        let sona_paths = SonaPaths::from_root(root.join("Sona"));

        std::fs::create_dir_all(legacy_cfg.parent().expect("parent")).expect("mkdir");
        std::fs::write(&legacy_cfg, "not valid = [ toml").expect("write corrupt");

        let outcome = migrate_from_paths(&legacy_cfg, None, &sona_paths);
        assert!(matches!(outcome, MigrationOutcome::Failed { .. }));
        assert!(legacy_cfg.exists());
        assert!(!sona_paths.config_file().exists());

        let _ = std::fs::remove_dir_all(root);
    }
}
