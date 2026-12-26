use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};

use crate::audio::commands::RepeatMode;
use crate::audio::eq::{EQ_BAND_COUNT, EqPreset, sanitize_eq_bands};

pub const APP_NAME: &str = "Sona";
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Resolved directory & file paths rooted at `%APPDATA%\Sona` on Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SonaPaths {
    pub root: PathBuf,
}

impl SonaPaths {
    pub fn from_root(root: PathBuf) -> Self {
        Self { root }
    }

    /// Resolves `%APPDATA%\Sona` on Windows (or platform-equivalent config root).
    pub fn default_root() -> Option<Self> {
        BaseDirs::new().map(|dirs| Self::from_root(dirs.config_dir().join(APP_NAME)))
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    pub fn playlists_file(&self) -> PathBuf {
        self.root.join("playlists.json")
    }

    pub fn migration_report_file(&self) -> PathBuf {
        self.root.join("migration_report.json")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn artwork_cache_dir(&self) -> PathBuf {
        self.cache_dir().join("artwork")
    }

    pub fn blurred_cache_dir(&self) -> PathBuf {
        self.cache_dir().join("blurred")
    }

    pub fn audio_cache_dir(&self) -> PathBuf {
        self.cache_dir().join("audio")
    }

    pub fn lyrics_cache_dir(&self) -> PathBuf {
        self.cache_dir().join("lyrics")
    }

    pub fn metadata_cache_dir(&self) -> PathBuf {
        self.cache_dir().join("metadata")
    }

    pub fn rustypipe_dir(&self) -> PathBuf {
        self.metadata_cache_dir().join("rustypipe")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }

    pub fn history_file(&self) -> PathBuf {
        self.data_dir().join("history.json")
    }

    pub fn queue_file(&self) -> PathBuf {
        self.data_dir().join("queue.json")
    }

    /// Ensures the full `%APPDATA%\Sona` directory hierarchy exists.
    pub fn ensure_all(&self) -> Result<()> {
        for dir in [
            self.root.clone(),
            self.cache_dir(),
            self.artwork_cache_dir(),
            self.blurred_cache_dir(),
            self.audio_cache_dir(),
            self.lyrics_cache_dir(),
            self.metadata_cache_dir(),
            self.logs_dir(),
            self.data_dir(),
        ] {
            std::fs::create_dir_all(&dir)
                .with_context(|| format!("failed to create directory {}", dir.display()))?;
        }
        Ok(())
    }
}

/// Persistent user configuration saved to `%APPDATA%\Sona\config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub general: GeneralConfig,
    pub equalizer: EqualizerConfig,
    pub playback: PlaybackConfig,
    pub integrations: IntegrationsConfig,
    pub rooms: RoomsConfig,
    pub window: WindowConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            general: GeneralConfig::default(),
            equalizer: EqualizerConfig::default(),
            playback: PlaybackConfig::default(),
            integrations: IntegrationsConfig::default(),
            rooms: RoomsConfig::default(),
            window: WindowConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqualizerConfig {
    pub enabled: bool,
    pub preset: EqPreset,
    pub bands: [f32; EQ_BAND_COUNT],
}

impl Default for EqualizerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: EqPreset::Flat,
            bands: [0.0; EQ_BAND_COUNT],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub hide_to_tray_on_close: bool,
    pub start_minimized: bool,
    pub continue_where_left_off: bool,
    pub yt_dlp_path: Option<String>,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            hide_to_tray_on_close: true,
            start_minimized: false,
            continue_where_left_off: true,
            yt_dlp_path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackConfig {
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub last_track_id: Option<String>,
    /// Legacy fields retained for backwards-compatible deserialization only (migrated into `[equalizer]`).
    #[serde(skip_serializing)]
    eq_enabled: Option<bool>,
    #[serde(skip_serializing)]
    eq_preset: Option<EqPreset>,
    #[serde(skip_serializing)]
    eq_bands: Option<[f32; EQ_BAND_COUNT]>,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            volume: 0.75,
            muted: false,
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            last_track_id: None,
            eq_enabled: None,
            eq_preset: None,
            eq_bands: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IntegrationsConfig {
    pub discord_rpc_enabled: bool,
    pub smtc_enabled: bool,
    pub tray_enabled: bool,
}

impl Default for IntegrationsConfig {
    fn default() -> Self {
        Self {
            discord_rpc_enabled: true,
            smtc_enabled: true,
            tray_enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomsConfig {
    pub enabled: bool,
    pub server_url: String,
    pub display_name: String,
    pub collaborative: bool,
    pub drift_threshold_ms: u64,
}

impl Default for RoomsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            server_url: "http://127.0.0.1:8787".to_owned(),
            display_name: "Listener".to_owned(),
            collaborative: true,
            drift_threshold_ms: 1_500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowConfig {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 720.0,
            maximized: false,
        }
    }
}

impl AppConfig {
    /// Returns `%APPDATA%\Sona` on Windows (or platform-appropriate config directory).
    pub fn app_data_dir() -> Option<PathBuf> {
        SonaPaths::default_root().map(|p| p.root)
    }

    /// Returns `%APPDATA%\Sona\config.toml` on Windows.
    pub fn config_path() -> Option<PathBuf> {
        SonaPaths::default_root().map(|p| p.config_file())
    }

    /// Returns `%APPDATA%\Sona\playlists.json` on Windows.
    pub fn playlists_path() -> Option<PathBuf> {
        SonaPaths::default_root().map(|p| p.playlists_file())
    }

    /// Returns `%APPDATA%\Sona\cache` on Windows.
    pub fn cache_dir() -> Option<PathBuf> {
        SonaPaths::default_root().map(|p| p.cache_dir())
    }

    /// Ensures the full `%APPDATA%\Sona` directory hierarchy exists on disk.
    pub fn ensure_storage_layout() -> Result<SonaPaths> {
        let paths =
            SonaPaths::default_root().context("could not resolve platform config directory")?;
        paths.ensure_all()?;
        Ok(paths)
    }

    /// Loads config from `%APPDATA%\Sona\config.toml`, falling back gracefully to defaults if missing or invalid.
    pub fn load_or_default() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        match Self::load_from(&path) {
            Ok(mut cfg) => {
                cfg.sanitize();
                cfg
            }
            Err(err) => {
                if path.exists() {
                    tracing::warn!(
                        error = %err,
                        path = %path.display(),
                        "Failed to parse config.toml; using defaults"
                    );
                }
                Self::default()
            }
        }
    }

    /// Reads and parses an `AppConfig` from an explicit file path.
    pub fn load_from(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config at {}", path.display()))?;
        let mut cfg: Self = toml::from_str(&raw)
            .with_context(|| format!("failed to parse TOML at {}", path.display()))?;
        cfg.sanitize();
        Ok(cfg)
    }

    /// Atomically persists the configuration to `%APPDATA%\Sona\config.toml`.
    pub fn save(&self) -> Result<()> {
        let path =
            Self::config_path().context("could not resolve platform configuration directory")?;
        self.save_to(&path)
    }

    /// Atomically persists the configuration to an explicit path (`*.tmp` + rename).
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create config dir {}", parent.display()))?;
        }

        let serialized = toml::to_string_pretty(self).context("failed to serialize config TOML")?;
        let tmp_path = path.with_extension("toml.tmp");
        std::fs::write(&tmp_path, serialized)
            .with_context(|| format!("failed to write temp config {}", tmp_path.display()))?;

        if let Err(rename_err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(path);
            std::fs::rename(&tmp_path, path).with_context(|| {
                format!(
                    "failed to atomically replace {} (initial rename error: {rename_err})",
                    path.display()
                )
            })?;
        }

        Ok(())
    }

    /// Spawns a non-blocking background save task so config writes never block the UI thread.
    pub fn save_in_background(&self) {
        let cloned = self.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(err) = cloned.save() {
                tracing::warn!(error = %err, "Failed to persist config.toml");
            }
        });
    }

    pub(crate) fn sanitize(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = CONFIG_SCHEMA_VERSION;
        }
        // Seamless upgrade: if an older config stored EQ keys under `[playback]`, lift them into `[equalizer]`.
        if let Some(enabled) = self.playback.eq_enabled.take()
            && !self.equalizer.enabled
        {
            self.equalizer.enabled = enabled;
        }
        if let Some(preset) = self.playback.eq_preset.take()
            && self.equalizer.preset == EqPreset::Flat
        {
            self.equalizer.preset = preset;
        }
        if let Some(bands) = self.playback.eq_bands.take()
            && self.equalizer.bands == [0.0; EQ_BAND_COUNT]
        {
            self.equalizer.bands = bands;
        }
        self.playback.volume = self.playback.volume.clamp(0.0, 1.0);
        sanitize_eq_bands(&mut self.equalizer.bands);
        self.window.width = self.window.width.clamp(900.0, 7680.0);
        self.window.height = self.window.height.clamp(600.0, 4320.0);
        if let Some(ref p) = self.general.yt_dlp_path
            && p.trim().is_empty()
        {
            self.general.yt_dlp_path = None;
        }
    }
}
