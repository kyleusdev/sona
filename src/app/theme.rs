use iced::widget::{
    button, container, progress_bar, rule, slider, text_input, toggler, vertical_slider,
};
use iced::{Background, Border, Color, Font, Theme, font, theme};

use crate::storage::config::{CornerStyle, ThemePreset};

/// Embedded static Inter font weights (Regular, Medium, SemiBold, Bold) with full Cyrillic coverage.
pub mod fonts {
    pub const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
    pub const INTER_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Inter-Medium.ttf");
    pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
    pub const INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-Bold.ttf");
}

/// Pure Black Minimalist palette faithfully matching the reference desktop music player:
/// deep matte obsidian canvas (`#09090B`), neutral graphite surfaces (`#111113`, `#17171A`, `#202024`),
/// whisper-thin `rgba(255,255,255,0.06)` dividers, and crisp monochrome white primary controls.
pub mod palette {
    use iced::Color;

    // ------------------------------------------------------------------------
    // Pure Obsidian & Neutral Graphite Surface Hierarchy
    // ------------------------------------------------------------------------
    /// Primary pitch-black obsidian canvas (`#09090B`).
    pub const BG_BASE: Color = Color::from_rgb(9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0);
    /// Surface 1: sidebar, topbar (`#0D0D0F`).
    pub const SURFACE_1: Color = Color::from_rgb(13.0 / 255.0, 13.0 / 255.0, 15.0 / 255.0);
    /// Surface 2: floating dock, modals, cards, inputs (`#151518`).
    pub const SURFACE_2: Color = Color::from_rgb(21.0 / 255.0, 21.0 / 255.0, 24.0 / 255.0);
    /// Surface 3: elevated controls, hover states, active pills (`#1F1F23`).
    pub const SURFACE_3: Color = Color::from_rgb(31.0 / 255.0, 31.0 / 255.0, 35.0 / 255.0);

    // Semantic aliases
    pub const BG_TOPBAR: Color = BG_BASE;
    pub const BG_SIDEBAR: Color = SURFACE_1;
    pub const BG_PLAYER: Color = SURFACE_2;
    pub const BG_SURFACE: Color = SURFACE_2;
    pub const BG_SEARCH_PILL: Color = SURFACE_2;
    pub const BG_ELEVATED: Color = SURFACE_3;
    pub const BG_ACTIVE: Color = SURFACE_3;

    // ------------------------------------------------------------------------
    // Whisper-Thin Neutral Hairlines
    // ------------------------------------------------------------------------
    pub const BORDER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.065);
    pub const BORDER_HOVER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.14);
    pub const BORDER_DIVIDER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.055);
    pub const BORDER_PLAYER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.08);
    pub const BORDER_SUBTLE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.06);
    pub const BORDER_GLASS: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.09);
    pub const BORDER_STRONG: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.18);

    // ------------------------------------------------------------------------
    // Crisp Monochrome Typography
    // ------------------------------------------------------------------------
    pub const WHITE: Color = Color::WHITE;
    pub const TEXT_PRIMARY: Color = Color::from_rgb(244.0 / 255.0, 244.0 / 255.0, 246.0 / 255.0);
    pub const TEXT_HEADER: Color = Color::from_rgb(235.0 / 255.0, 235.0 / 255.0, 240.0 / 255.0);
    pub const TEXT_SECONDARY: Color = Color::from_rgb(154.0 / 255.0, 154.0 / 255.0, 162.0 / 255.0);
    pub const TEXT_MUTED: Color = Color::from_rgb(98.0 / 255.0, 98.0 / 255.0, 106.0 / 255.0);

    // ------------------------------------------------------------------------
    // Restrained Monochrome Accent & Subtle Source Indicators
    // ------------------------------------------------------------------------
    /// Default subtle platinum/silver RGB for neutral fallback (used only for EQ curve / fullscreen tint).
    pub const DEFAULT_ACCENT_RGB: [f32; 3] = [0.88, 0.88, 0.91];
    pub const PLAY_WHITE: Color = Color::from_rgb(245.0 / 255.0, 245.0 / 255.0, 247.0 / 255.0);
    pub const ACCENT: Color = Color::from_rgb(236.0 / 255.0, 236.0 / 255.0, 240.0 / 255.0);
    pub const ACCENT_HOVER: Color = Color::WHITE;
    pub const ACCENT_SOFT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.09);

    /// Tiny source brand indicator dots (only 6px next to artist name / filter pill).
    pub const SOURCE_YTM: Color = Color::from_rgb(0.68, 0.48, 0.88);
    pub const SOURCE_SOUNDCLOUD: Color = Color::from_rgb(0.95, 0.45, 0.18);
    pub const SOURCE_LOCAL: Color = Color::from_rgb(0.55, 0.62, 0.72);

    /// Semantic status colors (used sparingly for real status feedback).
    pub const SUCCESS: Color = Color::from_rgb(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0);
    pub const SUCCESS_BG: Color =
        Color::from_rgba(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0, 0.12);
    pub const WARNING: Color = Color::from_rgb(251.0 / 255.0, 191.0 / 255.0, 36.0 / 255.0);
    pub const WARNING_BG: Color =
        Color::from_rgba(251.0 / 255.0, 191.0 / 255.0, 36.0 / 255.0, 0.12);
    pub const DANGER: Color = Color::from_rgb(240.0 / 255.0, 118.0 / 255.0, 118.0 / 255.0);
    pub const DANGER_BG: Color =
        Color::from_rgba(240.0 / 255.0, 118.0 / 255.0, 118.0 / 255.0, 0.14);
    pub const CLOSE_HOVER_BG: Color =
        Color::from_rgba(225.0 / 255.0, 62.0 / 255.0, 62.0 / 255.0, 0.86);

    // ------------------------------------------------------------------------
    // Overlay, Vignette & Graph Tokens
    // ------------------------------------------------------------------------
    pub const MODAL_SCRIM: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.62);
    pub const SHADOW_DEEP: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.56);
    pub const LYRICS_VIGNETTE: Color =
        Color::from_rgba(8.0 / 255.0, 8.0 / 255.0, 10.0 / 255.0, 0.78);
    pub const GLASS_FILL_SUBTLE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.05);
    pub const GLASS_FILL_HOVER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.085);
    pub const GLASS_FILL_PRESSED: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.12);
    pub const GLASS_BORDER_SUBTLE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.09);

    pub const LYRICS_PLAIN_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.82);
    pub const LYRICS_HOVER_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.75);
    pub const LYRICS_UPCOMING_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.30);
    pub const LYRICS_PASSED_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.22);

    pub const GRAPH_ZERO_LINE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.13);
    pub const GRAPH_GRID_LINE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.045);
    pub const GRAPH_RAIL_LINE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.04);
    pub const SLIDER_RAIL_ACTIVE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.85);
    pub const SLIDER_RAIL_MUTED: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.25);
    pub const SLIDER_TRACK_BG: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.12);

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

    /// Kept purely neutral obsidian-graphite (never washes surfaces purple).
    #[inline]
    pub fn glass_tint(_accent: Color, _tint_amount: f32, alpha: f32) -> Color {
        with_alpha(SURFACE_2, alpha)
    }

    /// Subtle brightened tone for restrained highlights.
    #[inline]
    pub fn accent_bright(accent: Color) -> Color {
        mix(accent, Color::WHITE, 0.45)
    }
}

/// Shared typography scale & weights bound to the bundled Inter family.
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

    pub const SIZE_HERO: f32 = 46.0;
    pub const SIZE_TITLE: f32 = 24.0;
    pub const SIZE_SECTION: f32 = 17.0;
    pub const SIZE_BODY: f32 = 13.0;
    pub const SIZE_SECONDARY: f32 = 12.0;
    pub const SIZE_CAPTION: f32 = 11.0;
    pub const SIZE_MICRO: f32 = 10.0;
}

/// Shared layout geometry constants.
pub mod layout {
    pub const TOPBAR_HEIGHT: f32 = 48.0;
    pub const SIDEBAR_WIDTH: f32 = 224.0;
    pub const SIDEBAR_COLLAPSED_WIDTH: f32 = 66.0;
    pub const PLAYER_BAR_HEIGHT: f32 = 72.0;
    pub const PLAYER_DOCK_TOTAL_HEIGHT: f32 = 86.0;
    pub const CONTENT_MAX_WIDTH: f32 = 880.0;
    pub const SEARCH_PILL_MAX_WIDTH: f32 = 340.0;
    pub const PAGE_PAD_X: f32 = 28.0;
    pub const PAGE_PAD_TOP: f32 = 18.0;
    pub const PAGE_PAD_BOTTOM: f32 = 28.0;
    pub const RADIUS_SM: f32 = 8.0;
    pub const RADIUS_MD: f32 = 10.0;
    pub const RADIUS_LG: f32 = 14.0;
    pub const RADIUS_XL: f32 = 18.0;
    pub const HAIRLINE: f32 = 1.0;
}

/// Derived surface hierarchy computed directly from the active `iced::Theme` palette in O(1)
/// with zero allocations, so switching `ThemePreset` or `AccentPreset` updates every panel,
/// sidebar, modal, dock, slider, and indicator instantaneously and consistently.
#[derive(Debug, Clone, Copy)]
pub struct SurfaceColors {
    pub bg_base: Color,
    pub surface_1: Color,
    pub surface_2: Color,
    pub surface_3: Color,
    pub dock_bg: Color,
    pub modal_bg: Color,
    pub well_bg: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub is_monochrome: bool,
}

#[inline]
fn lift_color(c: Color, delta: f32) -> Color {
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

#[inline]
pub fn accent_contrast_fg(accent: Color) -> Color {
    // Perceived sRGB luminance (Rec.709)
    let lum = 0.2126 * accent.r + 0.7152 * accent.g + 0.0722 * accent.b;
    if lum > 0.54 {
        palette::BG_BASE
    } else {
        palette::WHITE
    }
}

#[inline]
pub fn surfaces_from_theme(t: &Theme) -> SurfaceColors {
    let p = t.palette();
    let bg = p.background;
    let accent = p.primary;
    let is_mono = is_monochrome_color(accent);
    SurfaceColors {
        bg_base: bg,
        surface_1: lift_color(bg, 4.0 / 255.0),
        surface_2: lift_color(bg, 12.0 / 255.0),
        surface_3: lift_color(bg, 22.0 / 255.0),
        dock_bg: lift_color(bg, 11.0 / 255.0),
        modal_bg: lift_color(bg, 13.0 / 255.0),
        well_bg: lift_color(bg, 2.0 / 255.0),
        accent,
        accent_fg: accent_contrast_fg(accent),
        is_monochrome: is_mono,
    }
}

pub fn quiet_precision() -> Theme {
    quiet_precision_with_theme(ThemePreset::Obsidian, palette::ACCENT)
}

pub fn quiet_precision_with_accent(accent: Color) -> Theme {
    quiet_precision_with_theme(ThemePreset::Obsidian, accent)
}

pub fn quiet_precision_with_theme(preset: ThemePreset, accent: Color) -> Theme {
    let [r, g, b] = preset.bg_base_rgb();
    let bg = Color::from_rgb(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    );
    Theme::custom(
        format!("Sona {}", preset.label_ru()),
        theme::Palette {
            background: bg,
            text: palette::TEXT_PRIMARY,
            primary: accent,
            success: palette::SUCCESS,
            warning: palette::WARNING,
            danger: palette::DANGER,
        },
    )
}

pub fn window_frame_container(maximized: bool, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(s.bg_base)),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: if maximized {
                    Color::TRANSPARENT
                } else {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.09)
                },
                width: if maximized { 0.0 } else { layout::HAIRLINE },
                radius: if maximized { 0.0.into() } else { radius.into() },
            },
            ..Default::default()
        }
    }
}

/// Matte themed shell canvas derived cleanly from the selected `ThemePreset`.
pub fn ambient_shell_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(s.bg_base)),
            text_color: Some(palette::TEXT_PRIMARY),
            ..Default::default()
        }
    }
}

pub fn base_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: None,
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

pub fn topbar_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(s.bg_base)),
            text_color: Some(palette::TEXT_PRIMARY),
            ..Default::default()
        }
    }
}

pub fn search_pill_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.045))),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.075),
            width: layout::HAIRLINE,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn kbd_hint_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.05))),
        text_color: Some(palette::TEXT_MUTED),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.07),
            width: layout::HAIRLINE,
            radius: 5.0.into(),
        },
        ..Default::default()
    }
}

pub fn sidebar_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(s.surface_1)),
            text_color: Some(palette::TEXT_PRIMARY),
            ..Default::default()
        }
    }
}

/// Sleek themed floating player dock (crisp hairline border, configurable corner roundness).
pub fn floating_player_dock(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    floating_player_dock_rounded(14.0)
}

pub fn floating_player_dock_rounded(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(s.dock_bg)),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                width: layout::HAIRLINE,
                radius: radius.into(),
            },
            ..Default::default()
        }
    }
}

/// Edge-to-edge full-width bottom player bar style (Spotify / Apple Music layout option).
pub fn edge_player_dock(theme: &Theme) -> container::Style {
    let s = surfaces_from_theme(theme);
    container::Style {
        background: Some(Background::Color(s.dock_bg)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

/// Completely seamless frameless hero container so the wave floats directly over the active canvas.
pub fn hero_wave_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: None,
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

pub fn player_bar_container(theme: &Theme) -> container::Style {
    floating_player_dock(palette::ACCENT)(theme)
}

pub fn card_container(theme: &Theme) -> container::Style {
    let s = surfaces_from_theme(theme);
    container::Style {
        background: Some(Background::Color(s.surface_2)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_LG.into(),
        },
        ..Default::default()
    }
}

pub fn glass_card_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    glass_card_rounded(layout::RADIUS_LG)
}

pub fn glass_card_rounded(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(palette::with_alpha(s.surface_2, 0.92))),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: palette::BORDER,
                width: layout::HAIRLINE,
                radius: radius.into(),
            },
            ..Default::default()
        }
    }
}

pub fn elevated_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.045))),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_MD.into(),
        },
        ..Default::default()
    }
}

/// Recessed graph well inside the Equalizer modal.
pub fn eq_canvas_well(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(s.well_bg)),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.065),
                width: layout::HAIRLINE,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Dark segmented pill track for EQ presets and Room tabs (`Очередь | Чат | Участники`).
pub fn segmented_bar_container(theme: &Theme) -> container::Style {
    sliding_pill_track_container(10.0)(theme)
}

/// Matte themed rounded track container behind any smoothly sliding pill indicator.
pub fn sliding_pill_track_container(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(lift_color(s.bg_base, 8.0 / 255.0))),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.095),
                width: layout::HAIRLINE,
                radius: radius.into(),
            },
            ..Default::default()
        }
    }
}

/// Transparent tab button layered above an animated sliding pill indicator so the gliding pill
/// capsule beneath shines through cleanly with subtle hover feedback on inactive items.
pub fn sliding_pill_button(
    active: bool,
    radius: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, text_color) = if active {
            (Color::TRANSPARENT, palette::WHITE)
        } else {
            match status {
                button::Status::Hovered => (
                    Color::from_rgba(1.0, 1.0, 1.0, 0.045),
                    palette::TEXT_PRIMARY,
                ),
                button::Status::Pressed => (Color::from_rgba(1.0, 1.0, 1.0, 0.075), palette::WHITE),
                _ => (Color::TRANSPARENT, palette::TEXT_SECONDARY),
            }
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius.into(),
            },
            ..Default::default()
        }
    }
}

pub fn segmented_tab_button(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, text_color) = match (active, status) {
            (true, _) => (
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.11))),
                palette::WHITE,
            ),
            (false, button::Status::Hovered) => (
                Some(Background::Color(palette::GLASS_FILL_SUBTLE)),
                palette::TEXT_PRIMARY,
            ),
            (false, _) => (None, palette::TEXT_SECONDARY),
        };

        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn cover_placeholder(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_3)),
        text_color: Some(palette::TEXT_MUTED),
        border: Border {
            color: palette::BORDER,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_SM.into(),
        },
        ..Default::default()
    }
}

/// Clean minimalist monochrome brand mark container (zero neon glow).
pub fn logo_badge_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.08))),
        text_color: Some(palette::WHITE),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.12),
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn active_accent_bar(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(if is_monochrome_color(accent) {
            palette::WHITE
        } else {
            accent
        })),
        border: Border {
            radius: 2.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn live_dot(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            radius: 4.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn status_badge(bg: Color, border_color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: border_color,
            width: layout::HAIRLINE,
            radius: 100.0.into(),
        },
        ..Default::default()
    }
}

pub fn tooltip_container(theme: &Theme) -> container::Style {
    let s = surfaces_from_theme(theme);
    container::Style {
        background: Some(Background::Color(lift_color(s.surface_2, 6.0 / 255.0))),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER_HOVER,
            width: layout::HAIRLINE,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

/// Deep atmospheric black vignette over blurred album art in Fullscreen mode.
pub fn fullscreen_vignette(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(palette::LYRICS_VIGNETTE)),
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Clean framed album art in Fullscreen mode (crisp subtle rim, zero software shadow corruption).
pub fn fullscreen_cover_frame(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(palette::SURFACE_3)),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            width: 1.0,
            radius: 18.0.into(),
        },
        ..Default::default()
    }
}

/// Frosted themed Queue card inside Fullscreen `"Сейчас играет"`.
pub fn fullscreen_queue_card(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(palette::with_alpha(s.dock_bg, 0.92))),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                width: layout::HAIRLINE,
                radius: 16.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Large `44px` Play/Pause circle for Fullscreen mode (monochrome white or harmonized accent).
pub fn play_circle_large_button(accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let is_mono = is_monochrome_color(accent);
        let base = if is_mono { palette::PLAY_WHITE } else { accent };
        let bg = match status {
            button::Status::Hovered => {
                if is_mono {
                    palette::WHITE
                } else {
                    palette::mix(base, palette::WHITE, 0.14)
                }
            }
            button::Status::Pressed => palette::mix(base, Color::BLACK, 0.14),
            button::Status::Disabled => palette::SURFACE_3,
            button::Status::Active => base,
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if is_mono {
                palette::BG_BASE
            } else {
                accent_contrast_fg(base)
            },
            border: Border {
                radius: 22.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn lyric_line_button(
    is_active: bool,
    is_passed: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered => Some(Background::Color(palette::GLASS_FILL_SUBTLE)),
            button::Status::Pressed => Some(Background::Color(palette::GLASS_FILL_PRESSED)),
            _ => None,
        };

        let text_color = if is_active {
            palette::WHITE
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            palette::LYRICS_HOVER_TEXT
        } else if is_passed {
            palette::LYRICS_PASSED_TEXT
        } else {
            palette::LYRICS_UPCOMING_TEXT
        };

        button::Style {
            background: bg,
            text_color,
            border: Border {
                radius: layout::RADIUS_MD.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn modal_backdrop_animated(progress: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(Color::from_rgba(
            0.0,
            0.0,
            0.0,
            (0.60 * progress).clamp(0.0, 0.68),
        ))),
        ..Default::default()
    }
}

pub fn modal_backdrop(_theme: &Theme) -> container::Style {
    modal_backdrop_animated(1.0)(_theme)
}

/// Matte themed floating modal (crisp 1px elevated border, zero unclipped shadow bug).
pub fn glass_modal_tinted(_accent: Color, opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        let a = (0.98 * opacity).clamp(0.0, 1.0);
        container::Style {
            background: Some(Background::Color(palette::with_alpha(s.modal_bg, a))),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.13 * opacity.clamp(0.0, 1.0)),
                width: layout::HAIRLINE,
                radius: 16.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn glass_modal_container(theme: &Theme) -> container::Style {
    glass_modal_tinted(palette::ACCENT, 1.0)(theme)
}

/// Crisp primary pill CTA (`▶ Слушать` / `⏸ Пауза`) — monochrome white or active accent color.
pub fn hero_primary_pill(theme: &Theme, status: button::Status) -> button::Style {
    let s = surfaces_from_theme(theme);
    let base = if s.is_monochrome {
        palette::PLAY_WHITE
    } else {
        s.accent
    };
    let bg = match status {
        button::Status::Hovered => {
            if s.is_monochrome {
                palette::WHITE
            } else {
                palette::mix(base, palette::WHITE, 0.14)
            }
        }
        button::Status::Pressed => palette::mix(base, Color::BLACK, 0.14),
        button::Status::Disabled => s.surface_3,
        button::Status::Active => base,
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color: if s.is_monochrome {
            palette::BG_BASE
        } else {
            s.accent_fg
        },
        border: Border {
            radius: 100.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Understated matte dark-glass pill button (`Настроить`, `Пригласить`).
pub fn glass_pill_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border, text_color) = match status {
        button::Status::Hovered => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.12),
            palette::BORDER_HOVER,
            palette::WHITE,
        ),
        button::Status::Pressed => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.16),
            palette::BORDER_STRONG,
            palette::WHITE,
        ),
        button::Status::Disabled => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.03),
            palette::BORDER,
            palette::TEXT_MUTED,
        ),
        button::Status::Active => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.065),
            palette::BORDER,
            palette::TEXT_PRIMARY,
        ),
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: border,
            width: layout::HAIRLINE,
            radius: 100.0.into(),
        },
        ..Default::default()
    }
}

/// Minimalist topbar source pill (`Все`, `YouTube Music`, `SoundCloud`, `Локальные`).
pub fn source_filter_pill(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, text_color) = match (active, status) {
            (true, _) => (
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.11))),
                palette::WHITE,
            ),
            (false, button::Status::Hovered) => (
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
                palette::TEXT_PRIMARY,
            ),
            (false, _) => (None, palette::TEXT_SECONDARY),
        };

        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 100.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Minimalist circular dark button (pagination `< >`, topbar room/profile).
pub fn circle_glass_button(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border, text_color) = match (active, status) {
            (true, _) => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.13),
                palette::BORDER_HOVER,
                palette::WHITE,
            ),
            (false, button::Status::Hovered) => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                palette::BORDER_HOVER,
                palette::WHITE,
            ),
            (false, button::Status::Pressed) => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.14),
                palette::BORDER_STRONG,
                palette::WHITE,
            ),
            (false, button::Status::Disabled) => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.025),
                palette::BORDER,
                palette::TEXT_MUTED,
            ),
            (false, button::Status::Active) => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.05),
                palette::BORDER,
                palette::TEXT_SECONDARY,
            ),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border,
                width: layout::HAIRLINE,
                radius: 100.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Restrained dark-ruby button (`Завершить`).
pub fn danger_glass_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border, text_color) = match status {
        button::Status::Hovered => (
            Color::from_rgba(235.0 / 255.0, 95.0 / 255.0, 95.0 / 255.0, 0.24),
            Color::from_rgba(235.0 / 255.0, 95.0 / 255.0, 95.0 / 255.0, 0.50),
            palette::WHITE,
        ),
        button::Status::Pressed => (
            Color::from_rgba(235.0 / 255.0, 95.0 / 255.0, 95.0 / 255.0, 0.32),
            palette::DANGER,
            palette::WHITE,
        ),
        _ => (
            Color::from_rgba(235.0 / 255.0, 95.0 / 255.0, 95.0 / 255.0, 0.13),
            Color::from_rgba(235.0 / 255.0, 95.0 / 255.0, 95.0 / 255.0, 0.26),
            palette::DANGER,
        ),
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: border,
            width: layout::HAIRLINE,
            radius: 100.0.into(),
        },
        ..Default::default()
    }
}

pub fn eq_preset_pill(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    segmented_tab_button(active, palette::ACCENT)
}

pub fn eq_vertical_slider(
    enabled: bool,
) -> impl Fn(&Theme, vertical_slider::Status) -> vertical_slider::Style {
    move |_theme, status| {
        let interactive = matches!(
            status,
            vertical_slider::Status::Hovered | vertical_slider::Status::Dragged
        );
        let fill_color = if !enabled {
            palette::SLIDER_RAIL_MUTED
        } else if interactive {
            palette::WHITE
        } else {
            palette::SLIDER_RAIL_ACTIVE
        };

        vertical_slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(fill_color),
                    Background::Color(palette::SLIDER_TRACK_BG),
                ),
                width: 3.0,
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle {
                    radius: if interactive { 6.0 } else { 5.0 },
                },
                background: Background::Color(if enabled {
                    palette::WHITE
                } else {
                    palette::TEXT_MUTED
                }),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

pub fn quiet_progress(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(palette::SURFACE_3),
        bar: Background::Color(palette::WHITE),
        border: Border {
            radius: 2.0.into(),
            ..Default::default()
        },
    }
}

/// Matte charcoal floating toast pill (`"Трек добавлен в очередь"`).
pub fn toast_container(_accent: Color, is_error: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        container::Style {
            background: Some(Background::Color(palette::with_alpha(
                lift_color(s.modal_bg, 4.0 / 255.0),
                0.98,
            ))),
            text_color: Some(palette::TEXT_PRIMARY),
            border: Border {
                color: if is_error {
                    palette::with_alpha(palette::DANGER, 0.50)
                } else {
                    palette::BORDER_HOVER
                },
                width: layout::HAIRLINE,
                radius: 100.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Clean flat monochrome sidebar nav button (matches Video 2 00:03 exactly — no neon border!).
pub fn nav_button_accent(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, text_color) = match (active, status) {
            (true, _) => (
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.085))),
                palette::WHITE,
            ),
            (false, button::Status::Hovered) => (
                Some(Background::Color(palette::GLASS_FILL_SUBTLE)),
                palette::TEXT_PRIMARY,
            ),
            (false, button::Status::Pressed) => (
                Some(Background::Color(palette::GLASS_FILL_HOVER)),
                palette::WHITE,
            ),
            (false, _) => (None, palette::TEXT_SECONDARY),
        };

        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 9.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    nav_button_accent(active, palette::ACCENT)
}

/// Ultra-clean track row button directly on black canvas (subtle matte hover, no colored borders).
pub fn track_row_glass(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match (active, status) {
            (true, button::Status::Hovered) => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.11)))
            }
            (true, _) => Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.075))),
            (false, button::Status::Hovered) => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.045)))
            }
            (false, button::Status::Pressed) => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.075)))
            }
            (false, _) => None,
        };

        button::Style {
            background: bg,
            text_color: palette::TEXT_PRIMARY,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 9.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn track_row_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    track_row_glass(active, palette::ACCENT)
}

/// Borderless minimalist Quick Picks / media card (subtle dark hover lift, ZERO boxy chrome!).
pub fn quick_pick_card_button(_accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.055)))
            }
            button::Status::Pressed => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.09)))
            }
            _ => None,
        };

        button::Style {
            background: bg,
            text_color: palette::TEXT_PRIMARY,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn card_button(_theme: &Theme, status: button::Status) -> button::Style {
    quick_pick_card_button(palette::ACCENT)(_theme, status)
}

pub fn context_menu_item(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, text_color) = match status {
        button::Status::Hovered => (
            Some(Background::Color(palette::GLASS_FILL_HOVER)),
            palette::WHITE,
        ),
        button::Status::Pressed => (
            Some(Background::Color(palette::GLASS_FILL_PRESSED)),
            palette::WHITE,
        ),
        _ => (None, palette::TEXT_PRIMARY),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            radius: 9.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border_color, text_color) = match status {
        button::Status::Hovered => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.11),
            palette::BORDER_HOVER,
            palette::WHITE,
        ),
        button::Status::Pressed => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.15),
            palette::BORDER_STRONG,
            palette::WHITE,
        ),
        button::Status::Disabled => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.03),
            palette::BORDER,
            palette::TEXT_MUTED,
        ),
        button::Status::Active => (
            Color::from_rgba(1.0, 1.0, 1.0, 0.06),
            palette::BORDER,
            palette::TEXT_PRIMARY,
        ),
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: border_color,
            width: layout::HAIRLINE,
            radius: 9.0.into(),
        },
        ..Default::default()
    }
}

pub fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, text_color) = match status {
        button::Status::Hovered => (
            Some(Background::Color(palette::GLASS_FILL_HOVER)),
            palette::WHITE,
        ),
        button::Status::Pressed => (
            Some(Background::Color(palette::GLASS_FILL_PRESSED)),
            palette::WHITE,
        ),
        button::Status::Disabled => (None, palette::TEXT_MUTED),
        button::Status::Active => (None, palette::TEXT_SECONDARY),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            radius: 8.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Restrained monochrome icon toggle (no neon purple box!).
pub fn icon_toggle_accent(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match (active, status) {
            (true, button::Status::Hovered) => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.13)))
            }
            (true, _) => Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.08))),
            (false, button::Status::Hovered) => Some(Background::Color(palette::GLASS_FILL_HOVER)),
            (false, button::Status::Pressed) => {
                Some(Background::Color(palette::GLASS_FILL_PRESSED))
            }
            (false, _) => None,
        };

        button::Style {
            background: bg,
            text_color: if active {
                palette::WHITE
            } else {
                palette::TEXT_SECONDARY
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn icon_toggle_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    icon_toggle_accent(active, palette::ACCENT)
}

pub fn cover_art_button(_theme: &Theme, status: button::Status) -> button::Style {
    let border_color = match status {
        button::Status::Hovered | button::Status::Pressed => palette::BORDER_HOVER,
        _ => Color::TRANSPARENT,
    };

    button::Style {
        background: None,
        text_color: palette::TEXT_PRIMARY,
        border: Border {
            color: border_color,
            width: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                layout::HAIRLINE
            } else {
                0.0
            },
            radius: 9.0.into(),
        },
        ..Default::default()
    }
}

pub fn room_pill_button(
    connected: bool,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match (connected, active, status) {
            (true, _, _) => (
                palette::SUCCESS_BG,
                palette::with_alpha(palette::SUCCESS, 0.55),
            ),
            (false, true, _) => (palette::GLASS_FILL_HOVER, palette::BORDER_HOVER),
            (false, false, button::Status::Hovered) => {
                (palette::GLASS_FILL_HOVER, palette::BORDER_HOVER)
            }
            (false, false, _) => (palette::GLASS_FILL_SUBTLE, palette::BORDER),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if connected || active {
                palette::WHITE
            } else {
                palette::TEXT_SECONDARY
            },
            border: Border {
                color: border_color,
                width: layout::HAIRLINE,
                radius: 100.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn window_control_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border_color, text_color) = match status {
        button::Status::Hovered => (
            Some(Background::Color(palette::GLASS_FILL_HOVER)),
            Color::from_rgba(1.0, 1.0, 1.0, 0.08),
            palette::WHITE,
        ),
        button::Status::Pressed => (
            Some(Background::Color(palette::GLASS_FILL_PRESSED)),
            Color::from_rgba(1.0, 1.0, 1.0, 0.13),
            palette::WHITE,
        ),
        _ => (None, Color::TRANSPARENT, palette::TEXT_SECONDARY),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            color: border_color,
            width: if bg.is_some() { layout::HAIRLINE } else { 0.0 },
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn window_close_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, text_color) = match status {
        button::Status::Hovered => (
            Some(Background::Color(palette::CLOSE_HOVER_BG)),
            palette::WHITE,
        ),
        button::Status::Pressed => (Some(Background::Color(palette::DANGER)), palette::WHITE),
        _ => (None, palette::TEXT_SECONDARY),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            radius: 8.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Circular Play/Pause button (pure platinum in monochrome, harmonized accent when colored).
pub fn play_circle_accent(accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let is_mono = is_monochrome_color(accent);
        let base = if is_mono { palette::PLAY_WHITE } else { accent };
        let bg = match status {
            button::Status::Hovered => {
                if is_mono {
                    palette::WHITE
                } else {
                    palette::mix(base, palette::WHITE, 0.14)
                }
            }
            button::Status::Pressed => palette::mix(base, Color::BLACK, 0.14),
            button::Status::Disabled => palette::SURFACE_3,
            button::Status::Active => base,
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if is_mono {
                palette::BG_BASE
            } else {
                accent_contrast_fg(base)
            },
            border: Border {
                radius: 19.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn play_circle_button(_theme: &Theme, status: button::Status) -> button::Style {
    play_circle_accent(palette::ACCENT)(_theme, status)
}

pub fn accent_button_tinted(_accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, text_color) = match status {
            button::Status::Hovered => (palette::WHITE, palette::BG_BASE),
            button::Status::Pressed => (Color::from_rgb(0.84, 0.84, 0.86), palette::BG_BASE),
            button::Status::Disabled => (palette::SURFACE_3, palette::TEXT_MUTED),
            button::Status::Active => (palette::PLAY_WHITE, palette::BG_BASE),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                radius: 10.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn accent_button(_theme: &Theme, status: button::Status) -> button::Style {
    accent_button_tinted(palette::ACCENT)(_theme, status)
}

pub fn hairline_rule(_theme: &Theme) -> rule::Style {
    rule::Style {
        color: palette::BORDER_DIVIDER,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

pub fn player_top_rule(_theme: &Theme) -> rule::Style {
    hairline_rule(_theme)
}

/// Crisp monochrome or accent-tinted volume / preamp slider.
pub fn glow_slider(accent: Color) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_theme, status| {
        let is_interactive = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
        let is_mono = is_monochrome_color(accent);
        let active_rail = if is_mono {
            if is_interactive {
                palette::WHITE
            } else {
                Color::from_rgb(0.86, 0.86, 0.88)
            }
        } else if is_interactive {
            palette::mix(accent, palette::WHITE, 0.18)
        } else {
            accent
        };

        slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(active_rail),
                    Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.14)),
                ),
                width: if is_interactive { 4.0 } else { 3.0 },
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle {
                    radius: if is_interactive { 5.5 } else { 0.0 },
                },
                background: Background::Color(if is_mono {
                    palette::WHITE
                } else {
                    palette::mix(accent, palette::WHITE, 0.30)
                }),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

/// Interactive selectable customization card (Theme / SeekBar / Layout cards in Settings).
pub fn customization_option_card(
    selected: bool,
    accent: Color,
    corner_style: CornerStyle,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let s = surfaces_from_theme(theme);
        let is_mono = is_monochrome_color(accent);
        let active_border = if is_mono {
            Color::from_rgba(1.0, 1.0, 1.0, 0.68)
        } else {
            palette::with_alpha(accent, 0.82)
        };
        let (bg, border_color, border_w) = match (selected, status) {
            (true, _) => (
                if is_mono {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.085)
                } else {
                    palette::with_alpha(accent, 0.12)
                },
                active_border,
                1.4,
            ),
            (false, button::Status::Hovered) => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.065),
                palette::BORDER_HOVER,
                1.0,
            ),
            (false, button::Status::Pressed) => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.095),
                palette::BORDER_STRONG,
                1.0,
            ),
            (false, _) => (palette::with_alpha(s.surface_1, 0.80), palette::BORDER, 1.0),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: palette::TEXT_PRIMARY,
            border: Border {
                color: border_color,
                width: border_w,
                radius: (corner_style.card_radius() * 0.85).clamp(7.0, 16.0).into(),
            },
            ..Default::default()
        }
    }
}

pub fn quiet_slider(_theme: &Theme, status: slider::Status) -> slider::Style {
    glow_slider(palette::ACCENT)(_theme, status)
}

pub fn search_pill_input(_theme: &Theme, _status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: palette::TEXT_MUTED,
        placeholder: palette::TEXT_MUTED,
        value: palette::TEXT_PRIMARY,
        selection: palette::ACCENT_SOFT,
    }
}

pub fn quiet_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => palette::BORDER_STRONG,
        text_input::Status::Hovered => palette::BORDER_HOVER,
        _ => palette::BORDER,
    };

    text_input::Style {
        background: Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.045)),
        border: Border {
            color: border_color,
            width: layout::HAIRLINE,
            radius: 10.0.into(),
        },
        icon: palette::TEXT_MUTED,
        placeholder: palette::TEXT_MUTED,
        value: palette::TEXT_PRIMARY,
        selection: palette::ACCENT_SOFT,
    }
}

/// Crisp monochrome minimalist toggle switch (exact match to Video 1 00:08).
pub fn glow_toggler(_accent: Color) -> impl Fn(&Theme, toggler::Status) -> toggler::Style {
    move |_theme, status| {
        let is_toggled = matches!(
            status,
            toggler::Status::Active { is_toggled: true }
                | toggler::Status::Hovered { is_toggled: true }
        );
        let bg = if is_toggled {
            palette::PLAY_WHITE
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.12)
        };

        toggler::Style {
            background: Background::Color(bg),
            background_border_width: layout::HAIRLINE,
            background_border_color: if is_toggled {
                palette::WHITE
            } else {
                palette::BORDER_HOVER
            },
            foreground: Background::Color(if is_toggled {
                palette::BG_BASE
            } else {
                palette::TEXT_SECONDARY
            }),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: Some(palette::TEXT_PRIMARY),
            border_radius: Some(12.0.into()),
            padding_ratio: 0.16,
        }
    }
}

pub fn quiet_toggler(_theme: &Theme, status: toggler::Status) -> toggler::Style {
    glow_toggler(palette::ACCENT)(_theme, status)
}

/// Subtle borderless ambient gradient wash melting smoothly from an album/playlist tint into the
/// base canvas (used for frameless collection headers instead of heavy glass boxes).
pub fn collection_header_wash(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let s = surfaces_from_theme(theme);
        let top_tint = if is_monochrome_color(accent) {
            lift_color(s.bg_base, 14.0 / 255.0)
        } else {
            palette::mix(s.bg_base, accent, 0.16)
        };
        let gradient = iced::gradient::Linear::new(std::f32::consts::PI)
            .add_stop(0.0, top_tint)
            .add_stop(1.0, s.bg_base);
        container::Style {
            background: Some(Background::Gradient(iced::Gradient::Linear(gradient))),
            text_color: Some(palette::TEXT_PRIMARY),
            ..Default::default()
        }
    }
}

/// Minimal borderless surface strip for inline filter inputs or calm metadata callouts.
pub fn subtle_surface_strip(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.035))),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.06),
            width: layout::HAIRLINE,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}
