use serde::{Deserialize, Serialize};

use crate::storage::config::Language;

use super::tokens::{THEME_FORMAT_VERSION, ThemeDefinition};

/// 24 curated built-in themes (16 dark & color-tinted dark + 8 clean light themes) plus `Custom`.
///
/// Retains exact legacy enum variant names (`Obsidian`, `Midnight`, `Emerald`, `Amethyst`,
/// `Carbon`, `Crimson`) so existing `config.toml` files load without breaking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreset {
    // Row 1 — Core dark & rich tinted darks
    #[default]
    Obsidian,
    Graphite,
    AmberDark,
    GoldDark,
    Amethyst,
    Midnight,
    Emerald,
    Crimson,
    // Row 2 — Saturated atmosphere darks
    TealDark,
    RoseDark,
    MagentaDark,
    CyanDark,
    Carbon,
    LimeDark,
    IndigoDark,
    SunsetDark,
    // Row 3 — Clean light themes
    LightPaper,
    LightSky,
    LightSage,
    LightLavender,
    LightRose,
    LightSand,
    LightIce,
    LightPeach,
    // User-authored custom theme (configured via `AppearanceConfig::custom_theme`)
    Custom,
}

impl ThemePreset {
    /// The 24 built-in themes arranged in 3 rows of 8 cards for Settings → Appearance.
    pub const BUILTIN: [Self; 24] = [
        Self::Obsidian,
        Self::Graphite,
        Self::AmberDark,
        Self::GoldDark,
        Self::Amethyst,
        Self::Midnight,
        Self::Emerald,
        Self::Crimson,
        Self::TealDark,
        Self::RoseDark,
        Self::MagentaDark,
        Self::CyanDark,
        Self::Carbon,
        Self::LimeDark,
        Self::IndigoDark,
        Self::SunsetDark,
        Self::LightPaper,
        Self::LightSky,
        Self::LightSage,
        Self::LightLavender,
        Self::LightRose,
        Self::LightSand,
        Self::LightIce,
        Self::LightPeach,
    ];

    /// Backwards-compatible slice referencing all built-in presets.
    pub const ALL: [Self; 24] = Self::BUILTIN;

    pub fn is_light(self) -> bool {
        matches!(
            self,
            Self::LightPaper
                | Self::LightSky
                | Self::LightSage
                | Self::LightLavender
                | Self::LightRose
                | Self::LightSand
                | Self::LightIce
                | Self::LightPeach
        )
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Obsidian, Language::Ru) => "Тёмная",
            (Self::Graphite, Language::Ru) => "Графит",
            (Self::AmberDark, Language::Ru) => "Оранжевая",
            (Self::GoldDark, Language::Ru) => "Жёлтая",
            (Self::Amethyst, Language::Ru) => "Фиолетовая",
            (Self::Midnight, Language::Ru) => "Синяя",
            (Self::Emerald, Language::Ru) => "Зелёная",
            (Self::Crimson, Language::Ru) => "Красная",
            (Self::TealDark, Language::Ru) => "Бирюзовая",
            (Self::RoseDark, Language::Ru) => "Розовая",
            (Self::MagentaDark, Language::Ru) => "Пурпурная",
            (Self::CyanDark, Language::Ru) => "Голубая",
            (Self::Carbon, Language::Ru) => "Янтарная",
            (Self::LimeDark, Language::Ru) => "Лаймовая",
            (Self::IndigoDark, Language::Ru) => "Индиго",
            (Self::SunsetDark, Language::Ru) => "Закат",
            (Self::LightPaper, Language::Ru) => "Светлая",
            (Self::LightSky, Language::Ru) => "Небо",
            (Self::LightSage, Language::Ru) => "Шалфей",
            (Self::LightLavender, Language::Ru) => "Лаванда",
            (Self::LightRose, Language::Ru) => "Пудра",
            (Self::LightSand, Language::Ru) => "Песок",
            (Self::LightIce, Language::Ru) => "Лёд",
            (Self::LightPeach, Language::Ru) => "Персик",
            (Self::Custom, Language::Ru) => "Своя",

            (Self::Obsidian, Language::En) => "Obsidian",
            (Self::Graphite, Language::En) => "Graphite",
            (Self::AmberDark, Language::En) => "Amber",
            (Self::GoldDark, Language::En) => "Gold",
            (Self::Amethyst, Language::En) => "Amethyst",
            (Self::Midnight, Language::En) => "Midnight",
            (Self::Emerald, Language::En) => "Emerald",
            (Self::Crimson, Language::En) => "Crimson",
            (Self::TealDark, Language::En) => "Teal",
            (Self::RoseDark, Language::En) => "Rose",
            (Self::MagentaDark, Language::En) => "Magenta",
            (Self::CyanDark, Language::En) => "Cyan",
            (Self::Carbon, Language::En) => "Carbon",
            (Self::LimeDark, Language::En) => "Lime",
            (Self::IndigoDark, Language::En) => "Indigo",
            (Self::SunsetDark, Language::En) => "Sunset",
            (Self::LightPaper, Language::En) => "Light",
            (Self::LightSky, Language::En) => "Sky Light",
            (Self::LightSage, Language::En) => "Sage Light",
            (Self::LightLavender, Language::En) => "Lavender",
            (Self::LightRose, Language::En) => "Blush",
            (Self::LightSand, Language::En) => "Sand",
            (Self::LightIce, Language::En) => "Ice",
            (Self::LightPeach, Language::En) => "Peach",
            (Self::Custom, Language::En) => "Custom",
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    /// Full token definition for this preset. For `Self::Custom`, returns the dark base fallback
    /// (callers should prefer `config.appearance.custom_theme` when `self == Self::Custom`).
    pub fn definition(self) -> ThemeDefinition {
        let dark = |name: &str, bg: [u8; 3], surf: [u8; 3], raised: [u8; 3], acc: [u8; 3]| {
            ThemeDefinition {
                version: THEME_FORMAT_VERSION,
                name: name.to_owned(),
                is_light: false,
                background: bg,
                surface: surf,
                raised,
                border_alpha: 0.075,
                text: [255, 255, 255],
                muted_alpha: 0.56,
                accent: acc,
                on_accent: [11, 11, 12],
                danger: [240, 118, 118],
            }
        };
        let light = |name: &str, bg: [u8; 3], surf: [u8; 3], raised: [u8; 3], acc: [u8; 3]| {
            ThemeDefinition {
                version: THEME_FORMAT_VERSION,
                name: name.to_owned(),
                is_light: true,
                background: bg,
                surface: surf,
                raised,
                border_alpha: 0.085,
                text: [18, 18, 22],
                muted_alpha: 0.60,
                accent: acc,
                on_accent: [255, 255, 255],
                danger: [212, 54, 64],
            }
        };

        match self {
            Self::Obsidian | Self::Custom => ThemeDefinition::dark_base(),
            Self::Graphite => dark(
                "Graphite",
                [17, 17, 20],
                [26, 26, 30],
                [36, 36, 42],
                [238, 238, 242],
            ),
            Self::AmberDark => dark(
                "Amber",
                [20, 14, 9],
                [30, 21, 13],
                [42, 30, 18],
                [245, 166, 66],
            ),
            Self::GoldDark => dark(
                "Gold",
                [20, 18, 9],
                [30, 27, 14],
                [42, 38, 20],
                [236, 202, 74],
            ),
            Self::Amethyst => dark(
                "Amethyst",
                [16, 11, 24],
                [25, 18, 36],
                [36, 26, 52],
                [176, 120, 248],
            ),
            Self::Midnight => dark(
                "Midnight",
                [9, 13, 24],
                [15, 21, 37],
                [23, 32, 54],
                [94, 174, 250],
            ),
            Self::Emerald => dark(
                "Emerald",
                [8, 19, 14],
                [14, 29, 22],
                [21, 42, 32],
                [68, 214, 154],
            ),
            Self::Crimson => dark(
                "Crimson",
                [22, 10, 13],
                [34, 16, 20],
                [48, 23, 29],
                [238, 94, 112],
            ),

            Self::TealDark => dark(
                "Teal",
                [8, 20, 21],
                [14, 31, 33],
                [21, 44, 47],
                [64, 214, 206],
            ),
            Self::RoseDark => dark(
                "Rose",
                [22, 11, 17],
                [34, 18, 27],
                [48, 26, 39],
                [246, 114, 168],
            ),
            Self::MagentaDark => dark(
                "Magenta",
                [21, 10, 23],
                [32, 16, 36],
                [46, 24, 52],
                [216, 108, 244],
            ),
            Self::CyanDark => dark(
                "Cyan",
                [8, 18, 24],
                [14, 28, 37],
                [22, 40, 52],
                [72, 204, 246],
            ),
            Self::Carbon => dark(
                "Carbon",
                [20, 17, 14],
                [30, 26, 22],
                [42, 36, 30],
                [224, 182, 128],
            ),
            Self::LimeDark => dark(
                "Lime",
                [14, 20, 9],
                [22, 31, 15],
                [32, 44, 22],
                [174, 226, 78],
            ),
            Self::IndigoDark => dark(
                "Indigo",
                [11, 12, 26],
                [18, 20, 40],
                [27, 30, 58],
                [134, 146, 252],
            ),
            Self::SunsetDark => dark(
                "Sunset",
                [23, 12, 14],
                [35, 19, 22],
                [50, 28, 32],
                [248, 132, 104],
            ),

            Self::LightPaper => light(
                "Light",
                [244, 244, 246],
                [255, 255, 255],
                [233, 233, 238],
                [20, 20, 24],
            ),
            Self::LightSky => light(
                "Sky Light",
                [236, 243, 250],
                [248, 251, 255],
                [222, 234, 247],
                [36, 110, 204],
            ),
            Self::LightSage => light(
                "Sage Light",
                [236, 246, 240],
                [248, 253, 250],
                [220, 238, 228],
                [28, 138, 88],
            ),
            Self::LightLavender => light(
                "Lavender",
                [242, 238, 250],
                [251, 249, 255],
                [230, 223, 245],
                [112, 70, 196],
            ),
            Self::LightRose => light(
                "Blush",
                [250, 239, 243],
                [255, 249, 251],
                [244, 224, 232],
                [192, 54, 102],
            ),
            Self::LightSand => light(
                "Sand",
                [247, 243, 234],
                [254, 252, 248],
                [236, 229, 214],
                [156, 102, 34],
            ),
            Self::LightIce => light(
                "Ice",
                [234, 245, 247],
                [248, 253, 254],
                [218, 236, 240],
                [22, 128, 146],
            ),
            Self::LightPeach => light(
                "Peach",
                [250, 241, 235],
                [255, 250, 247],
                [242, 226, 216],
                [184, 72, 34],
            ),
        }
    }

    /// Primary canvas background RGB (`0..=255`).
    pub fn bg_base_rgb(self) -> [u8; 3] {
        self.definition().background
    }

    /// Subtle elevated window border RGB (`0..=255`) for Windows 11 DWM rounded frame.
    pub fn dwm_border_rgb(self) -> [u8; 3] {
        let def = self.definition();
        let [r, g, b] = def.background;
        if def.is_light {
            [
                r.saturating_sub(36),
                g.saturating_sub(36),
                b.saturating_sub(36),
            ]
        } else {
            [
                r.saturating_add(34),
                g.saturating_add(34),
                b.saturating_add(38),
            ]
        }
    }

    /// Preview surface swatch RGB (`0..=255`) for theme selector cards.
    pub fn surface_preview_rgb(self) -> [u8; 3] {
        self.definition().surface
    }

    /// Harmonized signature hint RGB (`0..=1`) displayed on theme cards and dynamic fallbacks.
    pub fn hint_accent_rgb(self) -> [f32; 3] {
        let [r, g, b] = self.definition().accent;
        [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::theme::tokens::contrast_ratio;

    #[test]
    fn all_24_builtin_themes_pass_wcag_aa_contrast() {
        for preset in ThemePreset::BUILTIN {
            let tokens = preset.definition().to_tokens(None, false, 1.0);
            let text_bg = contrast_ratio(tokens.text, tokens.background);
            let text_surf = contrast_ratio(tokens.text, tokens.surface);
            let on_acc = contrast_ratio(tokens.on_accent, tokens.accent);
            assert!(
                text_bg >= 4.5,
                "Theme {:?} failed text/background contrast: {text_bg:.2}",
                preset
            );
            assert!(
                text_surf >= 4.5,
                "Theme {:?} failed text/surface contrast: {text_surf:.2}",
                preset
            );
            assert!(
                on_acc >= 4.5,
                "Theme {:?} failed on_accent/accent contrast: {on_acc:.2}",
                preset
            );
        }
    }
}
