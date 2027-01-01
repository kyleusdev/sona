use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::storage::config::{AppearanceConfig, Language};
use crate::storage::media_library::{MediaSlot, is_safe_filename};

/// Current preset file schema version.
pub const PRESET_FORMAT_VERSION: u32 = 1;
/// Hard safety limit for imported preset files (2 MB).
pub const MAX_PRESET_FILE_BYTES: usize = 2 * 1024 * 1024;

/// Checkboxes selecting which appearance categories to capture or apply in a preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetSections {
    pub theme: bool,
    pub background_and_glass: bool,
    pub font: bool,
    pub layout: bool,
    pub player: bool,
    pub effects: bool,
}

impl Default for PresetSections {
    fn default() -> Self {
        Self {
            theme: true,
            background_and_glass: true,
            font: true,
            layout: true,
            player: true,
            effects: true,
        }
    }
}

/// Exportable / importable appearance preset (treated strictly as untrusted input on import).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearancePreset {
    pub version: u32,
    pub name: String,
    pub sections: PresetSections,
    pub appearance: AppearanceConfig,
    /// Optional single-segment filenames referencing items already in `%APPDATA%\Sona\media\`.
    pub media_filenames: HashMap<MediaSlot, String>,
}

impl Default for AppearancePreset {
    fn default() -> Self {
        Self {
            version: PRESET_FORMAT_VERSION,
            name: "Preset".to_owned(),
            sections: PresetSections::default(),
            appearance: AppearanceConfig::default(),
            media_filenames: HashMap::new(),
        }
    }
}

impl AppearancePreset {
    /// Captures a new preset from the active [`AppearanceConfig`].
    pub fn capture(
        name: String,
        sections: PresetSections,
        appearance: &AppearanceConfig,
        media_filenames: HashMap<MediaSlot, String>,
    ) -> Self {
        let mut preset = Self {
            version: PRESET_FORMAT_VERSION,
            name: sanitize_preset_name(&name),
            sections,
            appearance: appearance.clone(),
            media_filenames,
        };
        preset.sanitize_untrusted();
        preset
    }

    /// Strict untrusted-input sanitization:
    /// - Strips ANY file paths escaping `%APPDATA%\Sona\` (no `/`, `\`, `..`, `:`, drive letters)
    /// - Clamps all numeric visual parameters to safe readable bounds
    /// - Never executes commands or references external binaries.
    pub fn sanitize_untrusted(&mut self) {
        use crate::storage::atomic::sanitize_f32;
        self.version = PRESET_FORMAT_VERSION;
        self.name = sanitize_preset_name(&self.name);
        self.appearance.glass_opacity =
            sanitize_f32(self.appearance.glass_opacity, 0.76, 0.35, 0.96);
        self.appearance.glass_blur = sanitize_f32(self.appearance.glass_blur, 14.0, 0.0, 32.0);
        self.appearance.background_dim =
            sanitize_f32(self.appearance.background_dim, 0.35, 0.0, 0.92);
        self.appearance.background_blur =
            sanitize_f32(self.appearance.background_blur, 18.0, 0.0, 32.0);
        self.appearance.particle_density =
            sanitize_f32(self.appearance.particle_density, 0.45, 0.15, 1.0);

        if let Some(bg) = &self.appearance.background_image_path
            && !is_safe_filename(bg)
        {
            self.appearance.background_image_path = None;
        }
        if let Some(font_file) = &self.appearance.custom_font_file
            && !is_safe_filename(font_file)
        {
            self.appearance.custom_font_file = None;
        }
        self.media_filenames
            .retain(|_, fname| is_safe_filename(fname));
    }

    /// Applies ONLY the selected [`PresetSections`] onto `target`.
    pub fn apply_onto(&self, target: &mut AppearanceConfig) {
        let src = &self.appearance;
        if self.sections.theme {
            target.theme = src.theme;
            target.custom_theme = src.custom_theme.clone();
            target.accent = src.accent;
            target.cover_adaptive_theme = src.cover_adaptive_theme;
        }
        if self.sections.background_and_glass {
            target.background_mode = src.background_mode;
            target.background_dim = src.background_dim.clamp(0.0, 0.92);
            target.background_blur = src.background_blur.clamp(0.0, 32.0);
            target.glass_enabled = src.glass_enabled;
            target.glass_opacity = src.glass_opacity.clamp(0.35, 0.96);
            target.glass_blur = src.glass_blur.clamp(0.0, 32.0);
        }
        if self.sections.font {
            target.font_family = src.font_family.clone();
            if src
                .custom_font_file
                .as_deref()
                .is_some_and(is_safe_filename)
            {
                target.custom_font_file = src.custom_font_file.clone();
            }
        }
        if self.sections.layout {
            target.nav_mode = src.nav_mode;
            target.nav_position = src.nav_position;
            target.queue_position = src.queue_position;
            target.player_dock_style = src.player_dock_style;
            target.corner_style = src.corner_style;
        }
        if self.sections.player {
            target.player_style = src.player_style;
            target.cover_shape = src.cover_shape;
            target.seek_bar_style = src.seek_bar_style;
            target.show_tracks_listened = src.show_tracks_listened;
            target.lyrics_centered = src.lyrics_centered;
            target.lyrics_active_pill = src.lyrics_active_pill;
            target.queue_carousel_mode = src.queue_carousel_mode;
        }
        if self.sections.effects {
            target.wave_style = src.wave_style;
            target.reduce_animations = src.reduce_animations;
            target.effect_quality = src.effect_quality;
            target.particle_mode = src.particle_mode;
            target.particle_density = src.particle_density.clamp(0.15, 1.0);
            target.particle_parallax = src.particle_parallax;
            target.visualizer_style = src.visualizer_style;
            target.cover_visualizer_enabled = src.cover_visualizer_enabled;
        }
    }

    pub fn export_to_file(&self, path: &Path) -> Result<(), String> {
        let mut clean = self.clone();
        clean.sanitize_untrusted();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(&clean)
            .map_err(|e| format!("Serialize preset failed: {e}"))?;
        std::fs::write(path, json).map_err(|e| format!("Write preset failed: {e}"))
    }

    pub fn import_from_file(path: &Path) -> Result<Self, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("Cannot read preset: {e}"))?;
        if meta.len() as usize > MAX_PRESET_FILE_BYTES {
            return Err("Preset file exceeds 2 MB safety limit.".to_owned());
        }
        let raw = std::fs::read_to_string(path).map_err(|e| format!("Read preset failed: {e}"))?;
        let mut preset: Self = serde_json::from_str(&raw)
            .or_else(|_| toml::from_str(&raw).map_err(|e| format!("Invalid preset format: {e}")))?;
        preset.sanitize_untrusted();
        Ok(preset)
    }
}

/// Lists saved preset files in `%APPDATA%\Sona\presets\`.
pub fn list_saved_presets(presets_dir: &Path) -> Vec<(PathBuf, AppearancePreset)> {
    let Ok(entries) = std::fs::read_dir(presets_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json")
            && let Ok(preset) = AppearancePreset::import_from_file(&path)
        {
            out.push((path, preset));
        }
    }
    out.sort_by_key(|a| a.1.name.to_lowercase());
    out
}

/// Builds a safe single-segment filename for saving a preset inside `presets_dir`.
pub fn preset_file_path(presets_dir: &Path, name: &str) -> PathBuf {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let slug = slug.trim_matches('_');
    let final_slug = if slug.is_empty() { "preset" } else { slug };
    presets_dir.join(format!("{final_slug}.json"))
}

fn sanitize_preset_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "My Preset".to_owned()
    } else {
        cleaned
    }
}

pub fn section_label(key: &str, lang: Language) -> &'static str {
    match (key, lang) {
        ("theme", Language::Ru) => "Тема и цвета",
        ("bg", Language::Ru) => "Фон и стекло",
        ("font", Language::Ru) => "Шрифт",
        ("layout", Language::Ru) => "Расположение",
        ("player", Language::Ru) => "Плеер и текст",
        ("effects", Language::Ru) => "Эффекты",
        ("theme", Language::En) => "Theme & Colors",
        ("bg", Language::En) => "Background & Glass",
        ("font", Language::En) => "Font",
        ("layout", Language::En) => "Layout",
        ("player", Language::En) => "Player & Lyrics",
        (_, Language::En) => "Effects",
        _ => "Оформление",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_preset_sanitizes_traversal_paths_and_out_of_bounds_values() {
        let malicious = r#"{
            "version": 99,
            "name": "Evil\nPreset",
            "sections": { "theme": true, "font": true },
            "appearance": {
                "glass_opacity": 99.0,
                "glass_blur": -50.0,
                "background_dim": 5.0,
                "background_image_path": "../../Windows/System32/cmd.exe",
                "custom_font_file": "C:\\evil\\font.ttf"
            },
            "media_filenames": {
                "Background": "\\\\server\\share\\x.gif",
                "Cursor": "ok_cursor.png"
            }
        }"#;
        let mut parsed: AppearancePreset =
            serde_json::from_str(malicious).expect("deserialize untrusted json");
        parsed.sanitize_untrusted();
        assert_eq!(parsed.appearance.glass_opacity, 0.96);
        assert_eq!(parsed.appearance.glass_blur, 0.0);
        assert_eq!(parsed.appearance.background_dim, 0.92);
        assert_eq!(parsed.appearance.background_image_path, None);
        assert_eq!(parsed.appearance.custom_font_file, None);
        assert!(!parsed.media_filenames.contains_key(&MediaSlot::Background));
        assert_eq!(
            parsed
                .media_filenames
                .get(&MediaSlot::Cursor)
                .map(String::as_str),
            Some("ok_cursor.png")
        );
    }
}
