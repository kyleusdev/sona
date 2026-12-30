use std::cell::Cell;

use iced::{Color, Font, font};
use serde::{Deserialize, Serialize};

/// Current serialized format version for custom theme definitions & presets.
pub const THEME_FORMAT_VERSION: u32 = 1;

/// Embedded static Inter font weights (Regular, Medium, SemiBold, Bold) with full Cyrillic coverage.
pub mod fonts {
    pub const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
    pub const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
    pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
    pub const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");
}

/// 4px baseline spacing grid tokens (`4, 8, 12, 16, 24, 32, 48`).
pub mod spacing {
    pub const XXS: f32 = 4.0;
    pub const XS: f32 = 8.0;
    pub const SM: f32 = 12.0;
    pub const MD: f32 = 16.0;
    pub const LG: f32 = 24.0;
    pub const XL: f32 = 32.0;
    pub const XXL: f32 = 48.0;
}

/// Corner radius tokens (pills 999, cards & covers 10–12, panels & modals 16–20).
pub mod radius {
    pub const SM: f32 = 8.0;
    pub const COVER: f32 = 10.0;
    pub const CARD: f32 = 12.0;
    pub const PANEL: f32 = 18.0;
    pub const MODAL: f32 = 18.0;
    pub const PILL: f32 = 999.0;
}

/// Motion timing tokens (ms, ease-out).
pub mod motion {
    pub const HOVER_MS: u64 = 120;
    pub const PANEL_MS: u64 = 240;
    pub const COVER_COLOR_MS: u64 = 600;
}

/// Shared typography scale & weights bound to the bundled Inter family (overridable at runtime).
pub mod typo {
    use super::*;

    const INTER: font::Family = font::Family::Name("Inter");

    pub const FONT_REGULAR: Font = Font {
        family: INTER,
        weight: font::Weight::Normal,
        ..Font::DEFAULT
    };
    pub const FONT_MEDIUM: Font = Font {
        family: INTER,
        weight: font::Weight::Medium,
        ..Font::DEFAULT
    };
    pub const FONT_SEMIBOLD: Font = Font {
        family: INTER,
        weight: font::Weight::Semibold,
        ..Font::DEFAULT
    };
    pub const FONT_BOLD: Font = Font {
        family: INTER,
        weight: font::Weight::Bold,
        ..Font::DEFAULT
    };
    pub const FONT_MONO: Font = Font::MONOSPACE;

    #[inline]
    fn resolve_weight(default_w: font::Weight) -> font::Weight {
        match super::active_font_weight() {
            400 => font::Weight::Normal,
            500 => font::Weight::Medium,
            600 => font::Weight::Semibold,
            700 => font::Weight::Bold,
            _ => default_w,
        }
    }

    #[inline]
    pub fn regular() -> Font {
        Font {
            family: super::active_font_family(),
            weight: resolve_weight(font::Weight::Normal),
            ..Font::DEFAULT
        }
    }

    #[inline]
    pub fn medium() -> Font {
        Font {
            family: super::active_font_family(),
            weight: resolve_weight(font::Weight::Medium),
            ..Font::DEFAULT
        }
    }

    #[inline]
    pub fn semibold() -> Font {
        Font {
            family: super::active_font_family(),
            weight: resolve_weight(font::Weight::Semibold),
            ..Font::DEFAULT
        }
    }

    #[inline]
    pub fn bold() -> Font {
        Font {
            family: super::active_font_family(),
            weight: match super::active_font_weight() {
                400 => font::Weight::Semibold,
                500 => font::Weight::Semibold,
                _ => font::Weight::Bold,
            },
            ..Font::DEFAULT
        }
    }

    pub const SIZE_HERO: f32 = 44.0;
    pub const SIZE_TITLE: f32 = 24.0;
    pub const SIZE_SECTION: f32 = 19.0;
    pub const SIZE_BODY: f32 = 13.5;
    pub const SIZE_SECONDARY: f32 = 12.0;
    pub const SIZE_CAPTION: f32 = 11.5;
    pub const SIZE_MICRO: f32 = 10.0;
}

/// Shared layout geometry constants.
pub mod layout {
    pub const TOPBAR_HEIGHT: f32 = 48.0;
    pub const SIDEBAR_WIDTH: f32 = 224.0;
    pub const SIDEBAR_COLLAPSED_WIDTH: f32 = 64.0;
    pub const NAV_RAIL_WIDTH: f32 = 54.0;
    pub const NAV_TOP_TABS_HEIGHT: f32 = 48.0;
    pub const PLAYER_BAR_HEIGHT: f32 = 72.0;
    pub const PLAYER_DOCK_TOTAL_HEIGHT: f32 = 86.0;
    pub const CONTENT_MAX_WIDTH: f32 = 880.0;
    pub const SEARCH_PILL_MAX_WIDTH: f32 = 340.0;
    pub const PAGE_PAD_X: f32 = 28.0;
    pub const PAGE_PAD_TOP: f32 = 18.0;
    pub const PAGE_PAD_BOTTOM: f32 = 28.0;
    pub const RADIUS_SM: f32 = super::radius::SM;
    pub const RADIUS_MD: f32 = super::radius::COVER;
    pub const RADIUS_LG: f32 = super::radius::CARD;
    pub const RADIUS_XL: f32 = super::radius::PANEL;
    pub const HAIRLINE: f32 = 1.0;
}

/// Serializable theme specification with forward/backward-compatible defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeDefinition {
    pub version: u32,
    pub name: String,
    pub is_light: bool,
    pub background: [u8; 3],
    pub surface: [u8; 3],
    pub raised: [u8; 3],
    pub border_alpha: f32,
    pub text: [u8; 3],
    pub muted_alpha: f32,
    pub accent: [u8; 3],
    pub on_accent: [u8; 3],
    pub danger: [u8; 3],
}

impl Default for ThemeDefinition {
    fn default() -> Self {
        Self::dark_base()
    }
}

impl ThemeDefinition {
    /// Base Dotify-inspired neutral dark theme (`#0B0B0C / #141416 / #1C1C1F`, white accent).
    pub fn dark_base() -> Self {
        Self {
            version: THEME_FORMAT_VERSION,
            name: "Obsidian".to_owned(),
            is_light: false,
            background: [11, 11, 12],
            surface: [20, 20, 22],
            raised: [28, 28, 31],
            border_alpha: 0.075,
            text: [255, 255, 255],
            muted_alpha: 0.55,
            accent: [255, 255, 255],
            on_accent: [11, 11, 12],
            danger: [240, 118, 118],
        }
    }

    /// Resolves this theme definition into complete runtime [`ThemeTokens`], optionally applying
    /// an accent override (from AccentPreset or DynamicCover) and WCAG contrast guarantees.
    pub fn to_tokens(
        &self,
        accent_override: Option<Color>,
        glass_enabled: bool,
        glass_opacity: f32,
    ) -> ThemeTokens {
        let background = rgb_u8(self.background);
        let surface = rgb_u8(self.surface);
        let raised = rgb_u8(self.raised);
        let is_light = self.is_light || relative_luminance(background) > 0.45;

        let raw_text = rgb_u8(self.text);
        let text = ensure_contrast(raw_text, background, 7.0);
        let text_on_surface = ensure_contrast(text, surface, 4.5);

        let muted_alpha = self.muted_alpha.clamp(0.45, 0.78);
        let muted = mix(background, text, muted_alpha);
        let subtle = mix(background, text, (muted_alpha * 0.64).clamp(0.32, 0.52));
        let text_header = mix(text, muted, 0.08);

        let raw_accent = accent_override.unwrap_or_else(|| rgb_u8(self.accent));
        let accent = ensure_contrast(raw_accent, surface, 3.0);
        let raw_on_accent = rgb_u8(self.on_accent);
        let on_accent = if contrast_ratio(raw_on_accent, accent) >= 4.5 {
            raw_on_accent
        } else {
            best_on_color(accent)
        };

        let danger = ensure_contrast(rgb_u8(self.danger), surface, 3.5);
        let success = if is_light {
            Color::from_rgb(22.0 / 255.0, 148.0 / 255.0, 74.0 / 255.0)
        } else {
            Color::from_rgb(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0)
        };
        let warning = if is_light {
            Color::from_rgb(186.0 / 255.0, 120.0 / 255.0, 10.0 / 255.0)
        } else {
            Color::from_rgb(251.0 / 255.0, 191.0 / 255.0, 36.0 / 255.0)
        };

        let ink = if is_light { Color::BLACK } else { Color::WHITE };
        let base_border_a = self.border_alpha.clamp(0.05, 0.20);
        let border = with_alpha(
            ink,
            if is_light {
                base_border_a * 1.45
            } else {
                base_border_a
            },
        );
        let border_hover = with_alpha(ink, if is_light { 0.20 } else { 0.14 });
        let border_strong = with_alpha(ink, if is_light { 0.28 } else { 0.22 });
        let divider = with_alpha(ink, if is_light { 0.09 } else { 0.065 });

        let fill_subtle = with_alpha(ink, 0.045);
        let fill_hover = with_alpha(ink, if is_light { 0.075 } else { 0.085 });
        let fill_pressed = with_alpha(ink, if is_light { 0.12 } else { 0.13 });
        let fill_active = with_alpha(ink, if is_light { 0.10 } else { 0.095 });

        let is_monochrome = is_monochrome_color(accent);
        let clamped_opacity = glass_opacity.clamp(0.10, 1.0);
        let effective_glass = glass_enabled || clamped_opacity < 0.995;
        let opacity = if effective_glass {
            clamped_opacity
        } else {
            1.0
        };

        ThemeTokens {
            background,
            surface,
            raised,
            well: if is_light {
                mix(background, Color::BLACK, 0.04)
            } else {
                mix(background, surface, 0.35)
            },
            border,
            border_hover,
            border_strong,
            divider,
            text: text_on_surface,
            text_header,
            muted,
            subtle,
            accent,
            on_accent,
            accent_soft: with_alpha(accent, if is_light { 0.14 } else { 0.12 }),
            danger,
            danger_bg: with_alpha(danger, 0.14),
            success,
            success_bg: with_alpha(success, 0.14),
            warning,
            warning_bg: with_alpha(warning, 0.14),
            close_hover_bg: Color::from_rgba(225.0 / 255.0, 62.0 / 255.0, 62.0 / 255.0, 0.88),
            fill_subtle,
            fill_hover,
            fill_pressed,
            fill_active,
            scrim: Color::from_rgba(0.0, 0.0, 0.0, if is_light { 0.42 } else { 0.62 }),
            source_ytm: Color::from_rgb(0.68, 0.48, 0.88),
            source_soundcloud: Color::from_rgb(0.95, 0.45, 0.18),
            source_local: Color::from_rgb(0.55, 0.62, 0.72),
            graph_zero: with_alpha(ink, if is_light { 0.18 } else { 0.13 }),
            graph_grid: with_alpha(ink, if is_light { 0.08 } else { 0.045 }),
            graph_rail: with_alpha(ink, if is_light { 0.07 } else { 0.04 }),
            slider_track: with_alpha(ink, if is_light { 0.16 } else { 0.13 }),
            slider_muted: with_alpha(ink, if is_light { 0.30 } else { 0.25 }),
            fullscreen_text: Color::WHITE,
            fullscreen_muted: Color::from_rgba(1.0, 1.0, 1.0, 0.62),
            fullscreen_subtle: Color::from_rgba(1.0, 1.0, 1.0, 0.34),
            fullscreen_scrim: Color::from_rgba(8.0 / 255.0, 8.0 / 255.0, 10.0 / 255.0, 0.78),
            is_light,
            is_monochrome,
            glass_enabled: effective_glass,
            glass_opacity: opacity,
        }
    }
}

/// Complete resolved visual token set consumed by every widget and style closure in Sona.
///
/// `Copy` and zero-allocation so it can be read freely in `view()` and `iced` style callbacks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeTokens {
    // Core surfaces
    pub background: Color,
    pub surface: Color,
    pub raised: Color,
    pub well: Color,

    // Borders & hairlines
    pub border: Color,
    pub border_hover: Color,
    pub border_strong: Color,
    pub divider: Color,

    // Typography hierarchy
    pub text: Color,
    pub text_header: Color,
    pub muted: Color,
    pub subtle: Color,

    // Accent & semantic states
    pub accent: Color,
    pub on_accent: Color,
    pub accent_soft: Color,
    pub danger: Color,
    pub danger_bg: Color,
    pub success: Color,
    pub success_bg: Color,
    pub warning: Color,
    pub warning_bg: Color,
    pub close_hover_bg: Color,

    // Interactive neutral fills (auto-adapted for dark & light themes)
    pub fill_subtle: Color,
    pub fill_hover: Color,
    pub fill_pressed: Color,
    pub fill_active: Color,
    pub scrim: Color,

    // Source indicators
    pub source_ytm: Color,
    pub source_soundcloud: Color,
    pub source_local: Color,

    // Graphs & sliders
    pub graph_zero: Color,
    pub graph_grid: Color,
    pub graph_rail: Color,
    pub slider_track: Color,
    pub slider_muted: Color,

    // Fullscreen overlay (always sits over a dark dimmed album backdrop)
    pub fullscreen_text: Color,
    pub fullscreen_muted: Color,
    pub fullscreen_subtle: Color,
    pub fullscreen_scrim: Color,

    // Flags & glass state
    pub is_light: bool,
    pub is_monochrome: bool,
    pub glass_enabled: bool,
    pub glass_opacity: f32,
}

impl ThemeTokens {
    pub fn dark_default() -> Self {
        ThemeDefinition::dark_base().to_tokens(None, false, 1.0)
    }

    /// Surface color modulated by active interface opacity when glass/translucency is active.
    #[inline]
    pub fn panel_surface(self) -> Color {
        if self.glass_enabled {
            with_alpha(self.surface, self.glass_opacity.clamp(0.10, 1.0))
        } else {
            self.surface
        }
    }

    /// Raised surface color modulated by active interface opacity when glass/translucency is active.
    #[inline]
    pub fn panel_raised(self) -> Color {
        if self.glass_enabled {
            with_alpha(self.raised, (self.glass_opacity + 0.08).clamp(0.16, 1.0))
        } else {
            self.raised
        }
    }

    /// Subtle ink color (`WHITE` on dark themes, `BLACK` on light themes) with custom alpha.
    #[inline]
    pub fn ink(self, alpha: f32) -> Color {
        if self.is_light {
            Color::from_rgba(0.0, 0.0, 0.0, alpha.clamp(0.0, 1.0))
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, alpha.clamp(0.0, 1.0))
        }
    }

    /// Builds an adaptive theme derived cleanly from a dominant cover color while keeping
    /// WCAG AA text contrast intact.
    pub fn from_cover_color(
        cover_rgb: [f32; 3],
        prefer_light: bool,
        glass_enabled: bool,
        glass_opacity: f32,
    ) -> Self {
        let cover = Color::from_rgb(
            cover_rgb[0].clamp(0.0, 1.0),
            cover_rgb[1].clamp(0.0, 1.0),
            cover_rgb[2].clamp(0.0, 1.0),
        );
        if prefer_light {
            let bg = mix(Color::from_rgb(0.96, 0.96, 0.97), cover, 0.10);
            let surf = mix(Color::WHITE, cover, 0.05);
            let raised = mix(Color::from_rgb(0.91, 0.91, 0.93), cover, 0.12);
            let accent = ensure_contrast(mix(cover, Color::BLACK, 0.25), surf, 4.5);
            let def = ThemeDefinition {
                version: THEME_FORMAT_VERSION,
                name: "Cover Adaptive Light".to_owned(),
                is_light: true,
                background: color_to_u8(bg),
                surface: color_to_u8(surf),
                raised: color_to_u8(raised),
                border_alpha: 0.09,
                text: [18, 18, 22],
                muted_alpha: 0.60,
                accent: color_to_u8(accent),
                on_accent: color_to_u8(best_on_color(accent)),
                danger: [214, 58, 66],
            };
            def.to_tokens(None, glass_enabled, glass_opacity)
        } else {
            let bg = mix(Color::from_rgb(0.043, 0.043, 0.047), cover, 0.09);
            let surf = mix(Color::from_rgb(0.078, 0.078, 0.086), cover, 0.11);
            let raised = mix(Color::from_rgb(0.115, 0.115, 0.125), cover, 0.14);
            let accent = ensure_contrast(mix(cover, Color::WHITE, 0.25), surf, 4.5);
            let def = ThemeDefinition {
                version: THEME_FORMAT_VERSION,
                name: "Cover Adaptive".to_owned(),
                is_light: false,
                background: color_to_u8(bg),
                surface: color_to_u8(surf),
                raised: color_to_u8(raised),
                border_alpha: 0.08,
                text: [255, 255, 255],
                muted_alpha: 0.56,
                accent: color_to_u8(accent),
                on_accent: color_to_u8(best_on_color(accent)),
                danger: [240, 118, 118],
            };
            def.to_tokens(None, glass_enabled, glass_opacity)
        }
    }
}

thread_local! {
    static ACTIVE_TOKENS: Cell<ThemeTokens> = Cell::new(ThemeTokens::dark_default());
    static ACTIVE_FONT_FAMILY: Cell<font::Family> = const { Cell::new(font::Family::Name("Inter")) };
    static ACTIVE_FONT_WEIGHT: Cell<u16> = const { Cell::new(0) };
    static ACTIVE_CARD_RADIUS: Cell<f32> = const { Cell::new(14.0) };
}

/// Updates the active UI-thread token snapshot before rendering a frame.
#[inline]
pub fn set_active_tokens(tokens: ThemeTokens) {
    ACTIVE_TOKENS.with(|cell| cell.set(tokens));
}

/// Reads the current resolved [`ThemeTokens`] for the active frame.
#[inline]
pub fn active_tokens() -> ThemeTokens {
    ACTIVE_TOKENS.with(Cell::get)
}

/// Updates the active UI-thread font family for live font switching without restart.
#[inline]
pub fn set_active_font_family(family: font::Family) {
    ACTIVE_FONT_FAMILY.with(|cell| cell.set(family));
}

/// Reads the active font family for the current frame.
#[inline]
pub fn active_font_family() -> font::Family {
    ACTIVE_FONT_FAMILY.with(Cell::get)
}

/// Updates the active UI-thread global font weight (`0` = auto, `400/500/600/700`).
#[inline]
pub fn set_active_font_weight(weight: u16) {
    ACTIVE_FONT_WEIGHT.with(|cell| cell.set(weight));
}

/// Reads the active UI-thread global font weight (`0` = auto).
#[inline]
pub fn active_font_weight() -> u16 {
    ACTIVE_FONT_WEIGHT.with(Cell::get)
}

/// Updates the active card corner radius for the current frame (`CornerStyle::card_radius()`).
#[inline]
pub fn set_active_card_radius(radius: f32) {
    ACTIVE_CARD_RADIUS.with(|cell| cell.set(radius.max(0.0)));
}

/// Reads the active card corner radius for the current frame.
#[inline]
pub fn active_card_radius() -> f32 {
    ACTIVE_CARD_RADIUS.with(Cell::get)
}

// ============================================================================
// Color Math & WCAG 2.1 Contrast Utilities
// ============================================================================

#[inline]
pub fn rgb_u8(rgb: [u8; 3]) -> Color {
    Color::from_rgb(
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
    )
}

#[inline]
pub fn color_to_u8(c: Color) -> [u8; 3] {
    [
        (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

#[inline]
pub fn with_alpha(c: Color, a: f32) -> Color {
    Color::from_rgba(c.r, c.g, c.b, a.clamp(0.0, 1.0))
}

#[inline]
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

#[inline]
pub fn lift_color(c: Color, delta: f32) -> Color {
    Color::from_rgb(
        (c.r + delta).clamp(0.0, 1.0),
        (c.g + delta).clamp(0.0, 1.0),
        (c.b + delta).clamp(0.0, 1.0),
    )
}

#[inline]
pub fn is_monochrome_color(c: Color) -> bool {
    let max_c = c.r.max(c.g).max(c.b);
    let min_c = c.r.min(c.g).min(c.b);
    (max_c - min_c) < 0.08
}

/// Linearized sRGB relative luminance per WCAG 2.1 (`0.0..=1.0`).
#[inline]
pub fn relative_luminance(c: Color) -> f32 {
    #[inline]
    fn lin(v: f32) -> f32 {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG 2.1 contrast ratio between two opaque colors (`1.0..=21.0`).
#[inline]
pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Picks either deep obsidian (`#0B0B0C`) or pure white (`#FFFFFF`) for maximum legibility on `bg`.
#[inline]
pub fn best_on_color(bg: Color) -> Color {
    let dark = Color::from_rgb(11.0 / 255.0, 11.0 / 255.0, 12.0 / 255.0);
    let light = Color::WHITE;
    if contrast_ratio(dark, bg) >= contrast_ratio(light, bg) {
        dark
    } else {
        light
    }
}

/// Alias kept for ergonomics across UI call sites.
#[inline]
pub fn accent_contrast_fg(accent: Color) -> Color {
    best_on_color(accent)
}

/// Adjusts `fg` toward white or dark obsidian until it reaches at least `min_ratio` contrast
/// against `bg` (preserving hue as much as possible).
pub fn ensure_contrast(fg: Color, bg: Color, min_ratio: f32) -> Color {
    if contrast_ratio(fg, bg) >= min_ratio {
        return fg;
    }
    let target = best_on_color(bg);
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..10 {
        let mid = (lo + hi) * 0.5;
        let cand = mix(fg, target, mid);
        if contrast_ratio(cand, bg) >= min_ratio {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(fg, target, hi)
}

/// Subtle brightened tone for restrained highlights.
#[inline]
pub fn accent_bright(accent: Color) -> Color {
    mix(accent, Color::WHITE, 0.45)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_dark_theme_passes_wcag_aa_and_aaa() {
        let tokens = ThemeTokens::dark_default();
        assert!(!tokens.is_light);
        assert!(contrast_ratio(tokens.text, tokens.background) >= 15.0);
        assert!(contrast_ratio(tokens.muted, tokens.background) >= 4.5);
        assert!(contrast_ratio(tokens.on_accent, tokens.accent) >= 15.0);
    }

    #[test]
    fn ensure_contrast_lifts_unreadable_fg() {
        let bg = Color::from_rgb(0.95, 0.95, 0.96);
        let unreadable = Color::from_rgb(0.90, 0.90, 0.92);
        let fixed = ensure_contrast(unreadable, bg, 4.5);
        assert!(contrast_ratio(fixed, bg) >= 4.5);
    }

    #[test]
    fn cover_adaptive_themes_keep_legible_contrast() {
        for sample in [
            [0.95, 0.95, 0.95],
            [0.05, 0.05, 0.08],
            [0.95, 0.85, 0.10],
            [0.78, 0.12, 0.20],
        ] {
            for prefer_light in [false, true] {
                let t = ThemeTokens::from_cover_color(sample, prefer_light, false, 1.0);
                assert!(contrast_ratio(t.text, t.background) >= 4.5);
                assert!(contrast_ratio(t.text, t.surface) >= 4.5);
                assert!(contrast_ratio(t.on_accent, t.accent) >= 4.5);
            }
        }
    }
}
