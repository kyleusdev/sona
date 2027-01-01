use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};

/// Serializes all background & synchronous `config.toml` saves so rapid slider drags never race on
/// temp files or delete/rename `config.toml` concurrently on Windows.
static CONFIG_SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub use crate::app::theme::ThemePreset;
use crate::app::theme::{THEME_FORMAT_VERSION, ThemeDefinition};
use crate::audio::commands::{AudioQualitySettings, LoudnessTarget, RepeatMode};
use crate::audio::eq::{EQ_BAND_COUNT, EqPreset, sanitize_eq_bands, sanitize_preamp_db};

pub const APP_NAME: &str = "Sona";
pub const CONFIG_SCHEMA_VERSION: u32 = 2;

/// Default bounded audio disk cache limits (`1024 MiB`, up to `500` tracks).
pub const DEFAULT_AUDIO_CACHE_MAX_MB: u64 = 1024;
pub const DEFAULT_AUDIO_CACHE_MAX_FILES: usize = 500;
pub const MIN_AUDIO_CACHE_MB: u64 = 128;
pub const MAX_AUDIO_CACHE_MB: u64 = 32_768;
pub const MIN_AUDIO_CACHE_FILES: usize = 60;
pub const MAX_AUDIO_CACHE_FILES: usize = 10_000;

/// Supported interface languages (applied live without restarting).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Ru,
    En,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::Ru, Self::En];

    pub fn is_en(self) -> bool {
        matches!(self, Self::En)
    }

    pub fn index(self) -> usize {
        match self {
            Self::Ru => 0,
            Self::En => 1,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ru => "Русский",
            Self::En => "English",
        }
    }
}

/// Convenient disk cache size presets selectable in Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AudioCachePreset {
    Mb512,
    #[default]
    Gb1,
    Gb2,
    Gb5,
}

impl AudioCachePreset {
    pub const ALL: [Self; 4] = [Self::Mb512, Self::Gb1, Self::Gb2, Self::Gb5];

    pub fn max_mb(self) -> u64 {
        match self {
            Self::Mb512 => 512,
            Self::Gb1 => 1024,
            Self::Gb2 => 2048,
            Self::Gb5 => 5120,
        }
    }

    pub fn max_files(self) -> usize {
        match self {
            Self::Mb512 => 250,
            Self::Gb1 => 500,
            Self::Gb2 => 1000,
            Self::Gb5 => 2500,
        }
    }

    pub fn from_mb(mb: u64) -> Self {
        if mb <= 768 {
            Self::Mb512
        } else if mb <= 1536 {
            Self::Gb1
        } else if mb <= 3584 {
            Self::Gb2
        } else {
            Self::Gb5
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&p| p == self).unwrap_or(1)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Mb512, Language::Ru) => "512 МБ",
            (Self::Gb1, Language::Ru) => "1 ГБ",
            (Self::Gb2, Language::Ru) => "2 ГБ",
            (Self::Gb5, Language::Ru) => "5 ГБ",
            (Self::Mb512, Language::En) => "512 MB",
            (Self::Gb1, Language::En) => "1 GB",
            (Self::Gb2, Language::En) => "2 GB",
            (Self::Gb5, Language::En) => "5 GB",
        }
    }
}

/// Default Cloudflare Workers Listening Rooms backend URL so standalone builds connect out of
/// the box without manual server setup. Override at build time with `SONA_ROOMS_SERVER_URL`.
pub const DEFAULT_ROOMS_SERVER_URL: &str = match option_env!("SONA_ROOMS_SERVER_URL") {
    Some(url) => url,
    None => "https://sona-rooms-server.pupsik-153287919.workers.dev",
};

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

    /// Persistent bounded LRU cache of measured track loudness (LUFS + sample peak).
    pub fn loudness_cache_file(&self) -> PathBuf {
        self.metadata_cache_dir().join("loudness.json")
    }

    /// Disk cache of per-track decoded waveform peak arrays (`140` bytes/track).
    pub fn waveforms_cache_dir(&self) -> PathBuf {
        self.metadata_cache_dir().join("waveforms")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("bin")
    }

    pub fn media_dir(&self) -> PathBuf {
        self.root.join("media")
    }

    pub fn fonts_dir(&self) -> PathBuf {
        self.root.join("fonts")
    }

    pub fn presets_dir(&self) -> PathBuf {
        self.root.join("presets")
    }

    pub fn media_library_file(&self) -> PathBuf {
        self.data_dir().join("media_library.json")
    }

    pub fn track_sound_file(&self) -> PathBuf {
        self.data_dir().join("track_sound.json")
    }

    pub fn history_file(&self) -> PathBuf {
        self.data_dir().join("history.json")
    }

    pub fn queue_file(&self) -> PathBuf {
        self.data_dir().join("queue.json")
    }

    pub fn library_file(&self) -> PathBuf {
        self.data_dir().join("library.json")
    }

    /// Persistent Personal Wave taste profile, multi-horizon preferences, and artist/co-occurrence graph.
    pub fn taste_profile_file(&self) -> PathBuf {
        self.data_dir().join("taste_profile.json")
    }

    /// Netscape-format cookies exported on YouTube Music sign-in for optional 256 kbps Premium streams.
    pub fn ytm_cookies_file(&self) -> PathBuf {
        self.data_dir().join("ytm_cookies.txt")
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
            self.waveforms_cache_dir(),
            self.logs_dir(),
            self.data_dir(),
            self.bin_dir(),
            self.media_dir(),
            self.fonts_dir(),
            self.presets_dir(),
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
    pub appearance: AppearanceConfig,
    pub audio: AudioConfig,
    pub equalizer: EqualizerConfig,
    pub playback: PlaybackConfig,
    pub integrations: IntegrationsConfig,
    pub rooms: RoomsConfig,
    pub connect: ConnectConfig,
    pub window: WindowConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            general: GeneralConfig::default(),
            appearance: AppearanceConfig::default(),
            audio: AudioConfig::default(),
            equalizer: EqualizerConfig::default(),
            playback: PlaybackConfig::default(),
            integrations: IntegrationsConfig::default(),
            rooms: RoomsConfig::default(),
            connect: ConnectConfig::default(),
            window: WindowConfig::default(),
        }
    }
}

/// Window backdrop source mode (`Цвет / Цвета обложки / Картинка, GIF или видео`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundMode {
    #[default]
    Solid,
    CoverColors,
    Image,
}

impl BackgroundMode {
    pub const ALL: [Self; 3] = [Self::Solid, Self::CoverColors, Self::Image];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Solid, Language::Ru) => "Цвет темы",
            (Self::CoverColors, Language::Ru) => "Цвета обложки",
            (Self::Image, Language::Ru) => "Картинка / Видео",
            (Self::Solid, Language::En) => "Theme Color",
            (Self::CoverColors, Language::En) => "Cover Colors",
            (Self::Image, Language::En) => "Image / Video",
        }
    }
}

/// Visual effects quality tier trading GPU/CPU load for shaders & particles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectQuality {
    #[default]
    High,
    Eco,
    Off,
}

impl EffectQuality {
    pub const ALL: [Self; 3] = [Self::High, Self::Eco, Self::Off];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::High, Language::Ru) => "Высокое",
            (Self::Eco, Language::Ru) => "Экономное",
            (Self::Off, Language::Ru) => "Без эффектов",
            (Self::High, Language::En) => "High",
            (Self::Eco, Language::En) => "Eco",
            (Self::Off, Language::En) => "Off",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&q| q == self).unwrap_or(0)
    }
}

/// Restrained accent color choices (including live cover-art adaptive accent).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentPreset {
    #[default]
    Monochrome,
    DynamicCover,
    Violet,
    Sky,
    Emerald,
    Amber,
    Rose,
    Crimson,
}

impl AccentPreset {
    pub const ALL: [Self; 8] = [
        Self::Monochrome,
        Self::DynamicCover,
        Self::Violet,
        Self::Sky,
        Self::Emerald,
        Self::Amber,
        Self::Rose,
        Self::Crimson,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Monochrome, Language::Ru) => "Монохром",
            (Self::DynamicCover, Language::Ru) => "Обложка",
            (Self::Violet, Language::Ru) => "Сирень",
            (Self::Sky, Language::Ru) => "Небо",
            (Self::Emerald, Language::Ru) => "Изумруд",
            (Self::Amber, Language::Ru) => "Янтарь",
            (Self::Rose, Language::Ru) => "Коралл",
            (Self::Crimson, Language::Ru) => "Рубин",
            (Self::Monochrome, Language::En) => "Monochrome",
            (Self::DynamicCover, Language::En) => "Cover Art",
            (Self::Violet, Language::En) => "Violet",
            (Self::Sky, Language::En) => "Sky",
            (Self::Emerald, Language::En) => "Emerald",
            (Self::Amber, Language::En) => "Amber",
            (Self::Rose, Language::En) => "Coral",
            (Self::Crimson, Language::En) => "Crimson",
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    /// Fixed RGB (`0..=1`) when not using `DynamicCover`.
    pub fn fixed_rgb(self) -> Option<[f32; 3]> {
        match self {
            Self::Monochrome => Some([0.93, 0.93, 0.95]),
            Self::DynamicCover => None,
            Self::Violet => Some([0.66, 0.38, 0.97]),
            Self::Sky => Some([0.24, 0.74, 0.98]),
            Self::Emerald => Some([0.22, 0.83, 0.60]),
            Self::Amber => Some([0.96, 0.64, 0.14]),
            Self::Rose => Some([0.98, 0.45, 0.56]),
            Self::Crimson => Some([0.93, 0.29, 0.34]),
        }
    }

    pub fn swatch_rgb(self) -> [f32; 3] {
        self.fixed_rgb().unwrap_or([0.68, 0.52, 0.94])
    }
}

/// Visual styles for the interactive playback progress bar (player bar & fullscreen).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeekBarStyle {
    #[default]
    Classic,
    Waveform,
    Capsule,
    Wavy,
    Equalizer,
    Segmented,
}

impl SeekBarStyle {
    pub const ALL: [Self; 6] = [
        Self::Classic,
        Self::Waveform,
        Self::Capsule,
        Self::Wavy,
        Self::Equalizer,
        Self::Segmented,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Classic, Language::Ru) => "Линия",
            (Self::Waveform, Language::Ru) => "Волна трека",
            (Self::Capsule, Language::Ru) => "Капсула",
            (Self::Wavy, Language::Ru) => "Волна",
            (Self::Equalizer, Language::Ru) => "Штрихи",
            (Self::Segmented, Language::Ru) => "Сегменты",
            (Self::Classic, Language::En) => "Line",
            (Self::Waveform, Language::En) => "Waveform",
            (Self::Capsule, Language::En) => "Capsule",
            (Self::Wavy, Language::En) => "Wave",
            (Self::Equalizer, Language::En) => "Bars",
            (Self::Segmented, Language::En) => "Segments",
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
}

/// Background artwork style for the Home `"Моя волна"` hero banner.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeroWaveStyle {
    #[default]
    DotBlob,
    Mesh3d,
    Ribbon,
    Spectrum,
    Minimal,
}

impl HeroWaveStyle {
    pub const ALL: [Self; 5] = [
        Self::DotBlob,
        Self::Mesh3d,
        Self::Ribbon,
        Self::Spectrum,
        Self::Minimal,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::DotBlob, Language::Ru) => "Точки",
            (Self::Mesh3d, Language::Ru) => "Линии",
            (Self::Ribbon, Language::Ru) => "Аврора",
            (Self::Spectrum, Language::Ru) => "Спектр",
            (Self::Minimal, Language::Ru) => "Скрыта",
            (Self::DotBlob, Language::En) => "Dot Blob",
            (Self::Mesh3d, Language::En) => "Lines",
            (Self::Ribbon, Language::En) => "Aurora",
            (Self::Spectrum, Language::En) => "Spectrum",
            (Self::Minimal, Language::En) => "Minimal",
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
}

/// Corner roundness preset applied consistently to window edges, cards, dock, covers, and controls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CornerStyle {
    None,
    Sharp,
    #[default]
    Rounded,
    Pill,
}

impl CornerStyle {
    pub const ALL: [Self; 4] = [Self::None, Self::Sharp, Self::Rounded, Self::Pill];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::None, Language::Ru) => "Нет",
            (Self::Sharp, Language::Ru) => "Маленькое",
            (Self::Rounded, Language::Ru) => "Среднее",
            (Self::Pill, Language::Ru) => "Большое",
            (Self::None, Language::En) => "None",
            (Self::Sharp, Language::En) => "Small",
            (Self::Rounded, Language::En) => "Medium",
            (Self::Pill, Language::En) => "Large",
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(2)
    }

    pub fn window_radius(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Sharp => 6.0,
            Self::Rounded => 12.0,
            Self::Pill => 16.0,
        }
    }

    pub fn card_radius(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Sharp => 8.0,
            Self::Rounded => 14.0,
            Self::Pill => 20.0,
        }
    }

    pub fn dock_radius(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Sharp => 8.0,
            Self::Rounded => 15.0,
            Self::Pill => 22.0,
        }
    }

    pub fn cover_radius(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Sharp => 5.0,
            Self::Rounded => 10.0,
            Self::Pill => 14.0,
        }
    }
}

/// Navigation layout style (full collapsible sidebar, Dotify-style icon rail, or horizontal top tabs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavMode {
    #[default]
    FullSidebar,
    IconRail,
    TopTabs,
}

impl NavMode {
    pub const ALL: [Self; 3] = [Self::FullSidebar, Self::IconRail, Self::TopTabs];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::FullSidebar, Language::Ru) => "Полный сайдбар",
            (Self::IconRail, Language::Ru) => "Рейл иконок",
            (Self::TopTabs, Language::Ru) => "Верхние вкладки",
            (Self::FullSidebar, Language::En) => "Full Sidebar",
            (Self::IconRail, Language::En) => "Icon Rail",
            (Self::TopTabs, Language::En) => "Top Tabs",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&m| m == self).unwrap_or(0)
    }
}

/// Screen edge where the primary navigation bar is anchored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavPosition {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

impl NavPosition {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Left, Language::Ru) => "Слева",
            (Self::Right, Language::Ru) => "Справа",
            (Self::Top, Language::Ru) => "Сверху",
            (Self::Bottom, Language::Ru) => "Снизу",
            (Self::Left, Language::En) => "Left",
            (Self::Right, Language::En) => "Right",
            (Self::Top, Language::En) => "Top",
            (Self::Bottom, Language::En) => "Bottom",
        }
    }

    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&p| p == self).unwrap_or(0)
    }
}

/// Presentation style of the unified Big Player (`Обычный / Пластинка / Большой`, plus `Минимал / Старый`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerStyle {
    #[default]
    Classic,
    Vinyl,
    Large,
    Minimal,
    Retro,
}

impl PlayerStyle {
    /// Primary Dotify player layouts shown as the 3-segment pill bar (`Обычный / Пластинка / Большой`).
    pub const PRIMARY: [Self; 3] = [Self::Classic, Self::Vinyl, Self::Large];
    /// Extra compact/classic layouts (`Минимал / Старый`).
    pub const EXTRA: [Self; 2] = [Self::Minimal, Self::Retro];
    pub const ALL: [Self; 5] = [
        Self::Classic,
        Self::Vinyl,
        Self::Large,
        Self::Minimal,
        Self::Retro,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Classic, Language::Ru) => "Обычный",
            (Self::Vinyl, Language::Ru) => "Пластинка",
            (Self::Large, Language::Ru) => "Большой",
            (Self::Minimal, Language::Ru) => "Минимал",
            (Self::Retro, Language::Ru) => "Старый",
            (Self::Classic, Language::En) => "Default",
            (Self::Vinyl, Language::En) => "Vinyl",
            (Self::Large, Language::En) => "Large",
            (Self::Minimal, Language::En) => "Minimal",
            (Self::Retro, Language::En) => "Retro",
        }
    }
}

/// Horizontal alignment of track title & artist in the Player (`Слева / По центру / Справа`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerTitleAlign {
    Left,
    #[default]
    Center,
    Right,
}

impl PlayerTitleAlign {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];
}

/// Cover artwork frame shape in the player & bottom bar (`Квадрат / Скруглённый / Круг / Винил`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoverShape {
    Square,
    #[default]
    Rounded,
    Circle,
    Vinyl,
}

impl CoverShape {
    pub const ALL: [Self; 4] = [Self::Square, Self::Rounded, Self::Circle, Self::Vinyl];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Square, Language::Ru) => "Квадрат",
            (Self::Rounded, Language::Ru) => "Скруглённый",
            (Self::Circle, Language::Ru) => "Круг",
            (Self::Vinyl, Language::Ru) => "Винил",
            (Self::Square, Language::En) => "Square",
            (Self::Rounded, Language::En) => "Rounded",
            (Self::Circle, Language::En) => "Circle",
            (Self::Vinyl, Language::En) => "Vinyl",
        }
    }

    pub fn radius_for(self, size: f32, default_rounded: f32) -> f32 {
        match self {
            Self::Square => 2.0,
            Self::Rounded => default_rounded,
            Self::Circle | Self::Vinyl => size * 0.5,
        }
    }
}

/// Position of the Queue panel relative to the Player card (`Снизу / Слева / Справа`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueuePosition {
    #[default]
    Bottom,
    Left,
    Right,
}

impl QueuePosition {
    pub const ALL: [Self; 3] = [Self::Bottom, Self::Left, Self::Right];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Bottom, Language::Ru) => "Снизу",
            (Self::Left, Language::Ru) => "Слева",
            (Self::Right, Language::Ru) => "Справа",
            (Self::Bottom, Language::En) => "Bottom",
            (Self::Left, Language::En) => "Left",
            (Self::Right, Language::En) => "Right",
        }
    }
}

/// Ambient shader particle overlay mode (`Выкл / Дождь / Снег / Пыль`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticleMode {
    #[default]
    Off,
    Rain,
    Snow,
    Dust,
}

impl ParticleMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Rain, Self::Snow, Self::Dust];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Off, Language::Ru) => "Выкл",
            (Self::Rain, Language::Ru) => "Дождь",
            (Self::Snow, Language::Ru) => "Снег",
            (Self::Dust, Language::Ru) => "Пыль",
            (Self::Off, Language::En) => "Off",
            (Self::Rain, Language::En) => "Rain",
            (Self::Snow, Language::En) => "Snow",
            (Self::Dust, Language::En) => "Dust",
        }
    }
}

/// Player audio visualizer style (`Столбики / Волна / GIF / Выкл`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisualizerStyle {
    #[default]
    Bars,
    Wave,
    Gif,
    Off,
}

impl VisualizerStyle {
    pub const ALL: [Self; 4] = [Self::Bars, Self::Wave, Self::Gif, Self::Off];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Bars, Language::Ru) => "Столбики",
            (Self::Wave, Language::Ru) => "Волна",
            (Self::Gif, Language::Ru) => "GIF",
            (Self::Off, Language::Ru) => "Выкл",
            (Self::Bars, Language::En) => "Bars",
            (Self::Wave, Language::En) => "Wave",
            (Self::Gif, Language::En) => "GIF",
            (Self::Off, Language::En) => "Off",
        }
    }
}

/// Bottom player bar presentation style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerDockStyle {
    Floating,
    #[default]
    EdgeToEdge,
}

impl PlayerDockStyle {
    pub const ALL: [Self; 2] = [Self::EdgeToEdge, Self::Floating];

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::EdgeToEdge, Language::Ru) => "Прозрачная",
            (Self::Floating, Language::Ru) => "Плавающая пилюля",
            (Self::EdgeToEdge, Language::En) => "Transparent",
            (Self::Floating, Language::En) => "Floating Pill",
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
}

/// Persistent visual customization settings stored under `[appearance]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme_version: u32,
    pub theme: ThemePreset,
    pub custom_theme: ThemeDefinition,
    pub cover_adaptive_theme: bool,
    pub accent: AccentPreset,
    pub seek_bar_style: SeekBarStyle,
    pub wave_style: HeroWaveStyle,
    pub corner_style: CornerStyle,
    pub nav_mode: NavMode,
    pub nav_position: NavPosition,
    pub player_style: PlayerStyle,
    pub player_title_align: PlayerTitleAlign,
    pub show_artist_avatars: bool,
    pub cover_shape: CoverShape,
    pub queue_position: QueuePosition,
    pub show_tracks_listened: bool,
    pub lyrics_centered: bool,
    pub lyrics_active_pill: bool,
    pub player_dock_style: PlayerDockStyle,
    pub reduce_animations: bool,
    pub effect_quality: EffectQuality,
    pub background_mode: BackgroundMode,
    pub background_dim: f32,
    pub background_blur: f32,
    pub background_image_path: Option<String>,
    pub glass_enabled: bool,
    pub glass_opacity: f32,
    pub glass_blur: f32,
    pub font_family: String,
    /// Global UI font weight override (`0` = auto hierarchy, or `400 / 500 / 600 / 700`).
    pub font_weight: u16,
    pub custom_font_file: Option<String>,
    pub particle_mode: ParticleMode,
    pub particle_density: f32,
    pub particle_parallax: bool,
    pub visualizer_style: VisualizerStyle,
    pub cover_visualizer_enabled: bool,
    pub queue_carousel_mode: bool,
    pub ui_scale: f32,
    pub mini_player_compact: bool,
    pub mini_player_rounded: bool,
    /// 3×3 screen anchor index (`0` = top-left .. `8` = bottom-right).
    pub mini_player_anchor: u8,
    pub mini_player_opacity: f32,
    pub mini_player_width: f32,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme_version: THEME_FORMAT_VERSION,
            theme: ThemePreset::Obsidian,
            custom_theme: ThemeDefinition::dark_base(),
            cover_adaptive_theme: false,
            accent: AccentPreset::Monochrome,
            seek_bar_style: SeekBarStyle::Classic,
            wave_style: HeroWaveStyle::DotBlob,
            corner_style: CornerStyle::Rounded,
            nav_mode: NavMode::FullSidebar,
            nav_position: NavPosition::Left,
            player_style: PlayerStyle::Classic,
            player_title_align: PlayerTitleAlign::Center,
            show_artist_avatars: true,
            cover_shape: CoverShape::Rounded,
            queue_position: QueuePosition::Bottom,
            show_tracks_listened: false,
            lyrics_centered: false,
            lyrics_active_pill: false,
            player_dock_style: PlayerDockStyle::EdgeToEdge,
            reduce_animations: false,
            effect_quality: EffectQuality::High,
            background_mode: BackgroundMode::Solid,
            background_dim: 0.48,
            background_blur: 10.0,
            background_image_path: None,
            glass_enabled: false,
            glass_opacity: 0.72,
            glass_blur: 14.0,
            font_family: "Inter".to_owned(),
            font_weight: 0,
            custom_font_file: None,
            particle_mode: ParticleMode::Off,
            particle_density: 0.55,
            particle_parallax: true,
            visualizer_style: VisualizerStyle::Bars,
            cover_visualizer_enabled: false,
            queue_carousel_mode: false,
            ui_scale: 1.0,
            mini_player_compact: false,
            mini_player_rounded: true,
            mini_player_anchor: 8,
            mini_player_opacity: 0.96,
            mini_player_width: 356.0,
        }
    }
}

/// Audiophile DSP, Hi-Res DAC output, and Lossless/256k source quality settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// 32-tap Blackman-Harris windowed-sinc polyphase resampler when source rate != DAC rate.
    pub sinc_resampler: bool,
    /// Transparent stereo-linked True-Peak soft-knee limiter (-0.25 dBFS) protecting EQ peaks.
    pub true_peak_limiter: bool,
    /// Open WASAPI output at the track's native sample rate (44.1 / 48 / 96 / 192 kHz) when supported.
    pub prefer_native_sample_rate: bool,
    /// Automatically substitute a verified local Lossless (FLAC/WAV/ALAC/AIFF) file when available.
    pub prefer_local_lossless: bool,
    /// Forward saved YouTube Music cookies to `yt-dlp` to unlock 256 kbps Premium streams.
    pub use_ytm_premium_cookies: bool,
    /// Equalize perceived loudness across quiet and loud tracks (ReplayGain / ITU-R BS.1770-4 LUFS).
    pub loudness_normalization: bool,
    /// Target integrated loudness level when `loudness_normalization` is enabled.
    pub loudness_target: LoudnessTarget,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sinc_resampler: true,
            true_peak_limiter: true,
            prefer_native_sample_rate: true,
            prefer_local_lossless: true,
            use_ytm_premium_cookies: true,
            loudness_normalization: true,
            loudness_target: LoudnessTarget::Normal,
        }
    }
}

impl AudioConfig {
    pub fn to_engine_settings(&self) -> AudioQualitySettings {
        AudioQualitySettings {
            sinc_resampler: self.sinc_resampler,
            true_peak_limiter: self.true_peak_limiter,
            prefer_native_sample_rate: self.prefer_native_sample_rate,
            loudness_normalization: self.loudness_normalization,
            loudness_target: self.loudness_target,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqualizerConfig {
    pub enabled: bool,
    pub preset: EqPreset,
    pub bands: [f32; EQ_BAND_COUNT],
    pub preamp_db: f32,
    pub custom_presets: Vec<crate::audio::eq::CustomEqPreset>,
    pub active_custom_preset_id: Option<String>,
    pub sound_effects: crate::audio::commands::SoundEffectsSettings,
}

impl Default for EqualizerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: EqPreset::Flat,
            bands: [0.0; EQ_BAND_COUNT],
            preamp_db: 0.0,
            custom_presets: Vec::new(),
            active_custom_preset_id: None,
            sound_effects: crate::audio::commands::SoundEffectsSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub language: Language,
    pub hide_to_tray_on_close: bool,
    pub start_minimized: bool,
    pub continue_where_left_off: bool,
    pub yt_dlp_path: Option<String>,
    pub auto_update_yt_dlp: bool,
    pub audio_cache_max_mb: u64,
    pub audio_cache_max_files: usize,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: Language::Ru,
            hide_to_tray_on_close: true,
            start_minimized: false,
            continue_where_left_off: true,
            yt_dlp_path: None,
            auto_update_yt_dlp: true,
            audio_cache_max_mb: DEFAULT_AUDIO_CACHE_MAX_MB,
            audio_cache_max_files: DEFAULT_AUDIO_CACHE_MAX_FILES,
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
            server_url: DEFAULT_ROOMS_SERVER_URL.to_owned(),
            display_name: "Listener".to_owned(),
            collaborative: true,
            drift_threshold_ms: crate::rooms::DEFAULT_DRIFT_THRESHOLD_MS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectConfig {
    pub pair_key: String,
    pub device_name: String,
    pub auto_connect: bool,
}

impl Default for ConnectConfig {
    fn default() -> Self {
        Self {
            pair_key: String::new(),
            device_name: crate::connect::default_pc_name(),
            auto_connect: true,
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

static CONFIG_SAVE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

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

    /// Loads config from `%APPDATA%\Sona\config.toml`, automatically recovering from the last
    /// known-good `config.toml.bak` backup if the primary file was interrupted mid-write.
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
                let bak_path = path.with_extension("toml.bak");
                if bak_path.exists()
                    && let Ok(mut recovered) = Self::load_from(&bak_path)
                {
                    tracing::warn!(
                        error = %err,
                        path = %path.display(),
                        backup = %bak_path.display(),
                        "Recovered config.toml from backup"
                    );
                    recovered.sanitize();
                    let _ = recovered.save_to(&path);
                    return recovered;
                }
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

    /// Atomically persists the configuration to an explicit path with a global write lock,
    /// unique temp filename, and `.bak` recovery snapshot so rapid slider saves never corrupt it.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let lock = CONFIG_SAVE_LOCK.get_or_init(|| Mutex::new(()));
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create config dir {}", parent.display()))?;
        }

        let serialized = toml::to_string_pretty(self).context("failed to serialize config TOML")?;
        crate::storage::atomic::write_atomic_with_backup(path, serialized.as_bytes())
            .with_context(|| format!("failed to persist config {}", path.display()))
    }

    /// Spawns a non-blocking serialized background save task so older snapshots never overwrite
    /// newer settings and disk I/O never blocks the UI thread.
    pub fn save_in_background(&self) {
        let cloned = self.clone();
        let sequence = CONFIG_SAVE_SEQUENCE
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        tokio::task::spawn_blocking(move || {
            let Some(path) = Self::config_path() else {
                return;
            };
            let serialized = match toml::to_string_pretty(&cloned) {
                Ok(s) => s,
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to serialize config.toml");
                    return;
                }
            };
            let lock = CONFIG_SAVE_LOCK.get_or_init(|| Mutex::new(()));
            if let Err(err) = crate::storage::atomic::write_atomic_serialized(
                lock,
                &CONFIG_SAVE_SEQUENCE,
                sequence,
                &path,
                serialized.as_bytes(),
            ) {
                tracing::warn!(error = %err, "Failed to persist config.toml");
            }
        });
    }

    pub fn sanitize(&mut self) {
        use crate::storage::atomic::sanitize_f32;
        if self.schema_version < CONFIG_SCHEMA_VERSION {
            let trimmed_rooms = self.rooms.server_url.trim();
            if trimmed_rooms.is_empty() || trimmed_rooms == "http://127.0.0.1:8787" {
                self.rooms.server_url = DEFAULT_ROOMS_SERVER_URL.to_owned();
            }
            self.schema_version = CONFIG_SCHEMA_VERSION;
        } else if self.rooms.server_url.trim().is_empty() {
            self.rooms.server_url = DEFAULT_ROOMS_SERVER_URL.to_owned();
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
        self.playback.volume = sanitize_f32(self.playback.volume, 0.85, 0.0, 1.0);
        sanitize_eq_bands(&mut self.equalizer.bands);
        self.equalizer.preamp_db = sanitize_preamp_db(self.equalizer.preamp_db);
        self.window.width = sanitize_f32(self.window.width, 1280.0, 900.0, 7680.0);
        self.window.height = sanitize_f32(self.window.height, 800.0, 600.0, 4320.0);
        self.appearance.ui_scale = sanitize_f32(self.appearance.ui_scale, 1.0, 0.75, 1.25);
        self.appearance.glass_opacity =
            sanitize_f32(self.appearance.glass_opacity, 0.76, 0.10, 1.0);
        self.appearance.glass_blur = sanitize_f32(self.appearance.glass_blur, 14.0, 0.0, 32.0);
        self.appearance.background_dim =
            sanitize_f32(self.appearance.background_dim, 0.35, 0.0, 0.92);
        self.appearance.background_blur =
            sanitize_f32(self.appearance.background_blur, 18.0, 0.0, 32.0);
        self.appearance.particle_density =
            sanitize_f32(self.appearance.particle_density, 0.45, 0.15, 1.0);
        if !matches!(self.appearance.font_weight, 0 | 400 | 500 | 600 | 700) {
            self.appearance.font_weight = 0;
        }
        self.appearance.mini_player_opacity =
            sanitize_f32(self.appearance.mini_player_opacity, 0.94, 0.50, 1.0);
        self.appearance.mini_player_width =
            sanitize_f32(self.appearance.mini_player_width, 340.0, 280.0, 520.0);
        self.appearance.mini_player_anchor = self.appearance.mini_player_anchor.min(8);
        self.general.audio_cache_max_mb = self
            .general
            .audio_cache_max_mb
            .clamp(MIN_AUDIO_CACHE_MB, MAX_AUDIO_CACHE_MB);
        self.general.audio_cache_max_files = self
            .general
            .audio_cache_max_files
            .clamp(MIN_AUDIO_CACHE_FILES, MAX_AUDIO_CACHE_FILES);
        if let Some(ref p) = self.general.yt_dlp_path
            && p.trim().is_empty()
        {
            self.general.yt_dlp_path = None;
        }
    }
}
