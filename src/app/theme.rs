use iced::widget::{
    button, container, progress_bar, rule, slider, text_input, toggler, vertical_slider,
};
use iced::{Background, Border, Color, Font, Shadow, Theme, font, theme};

/// Embedded static Inter font weights (Regular, Medium, SemiBold, Bold).
pub mod fonts {
    pub const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
    pub const INTER_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Inter-Medium.ttf");
    pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
    pub const INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-Bold.ttf");
}

/// Centralized "Quiet Precision" monochrome dark design tokens (Master Specification).
///
/// Every UI color in Sona is defined here; UI views must never construct raw `Color::from_rgb*`
/// literals directly.
pub mod palette {
    use iced::Color;

    // ------------------------------------------------------------------------
    // Core Surface Hierarchy
    // ------------------------------------------------------------------------
    /// Primary application canvas (`#09090B`).
    pub const BG_BASE: Color = Color::from_rgb(9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0);
    /// Surface 1: topbar, sidebar, and persistent bottom player bar (`#0E0E11`).
    pub const SURFACE_1: Color = Color::from_rgb(14.0 / 255.0, 14.0 / 255.0, 17.0 / 255.0);
    /// Surface 2: cards, inputs, search pill, floating modals (`#131317`).
    pub const SURFACE_2: Color = Color::from_rgb(19.0 / 255.0, 19.0 / 255.0, 23.0 / 255.0);
    /// Surface 3: hover states, active nav pills, elevated controls (`#19191F`).
    pub const SURFACE_3: Color = Color::from_rgb(25.0 / 255.0, 25.0 / 255.0, 31.0 / 255.0);

    // Semantic aliases mapped cleanly onto Surface 1..3
    pub const BG_TOPBAR: Color = SURFACE_1;
    pub const BG_SIDEBAR: Color = SURFACE_1;
    pub const BG_PLAYER: Color = SURFACE_1;
    pub const BG_SURFACE: Color = SURFACE_2;
    pub const BG_SEARCH_PILL: Color = SURFACE_2;
    pub const BG_ELEVATED: Color = SURFACE_3;
    pub const BG_ACTIVE: Color = SURFACE_3;

    // ------------------------------------------------------------------------
    // Borders
    // ------------------------------------------------------------------------
    /// Standard 1px hairline border (`#22222A`).
    pub const BORDER: Color = Color::from_rgb(34.0 / 255.0, 34.0 / 255.0, 42.0 / 255.0);
    /// Hover & focus 1px border (`#30303A`).
    pub const BORDER_HOVER: Color = Color::from_rgb(48.0 / 255.0, 48.0 / 255.0, 58.0 / 255.0);

    pub const BORDER_DIVIDER: Color = BORDER;
    pub const BORDER_PLAYER: Color = BORDER;
    pub const BORDER_SUBTLE: Color = BORDER;
    pub const BORDER_GLASS: Color = BORDER;
    pub const BORDER_STRONG: Color = BORDER_HOVER;

    // ------------------------------------------------------------------------
    // Typography
    // ------------------------------------------------------------------------
    /// Primary text (`#F4F4F5`).
    pub const TEXT_PRIMARY: Color = Color::from_rgb(244.0 / 255.0, 244.0 / 255.0, 245.0 / 255.0);
    /// Section headers (`#E4E4E7`).
    pub const TEXT_HEADER: Color = Color::from_rgb(228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0);
    /// Secondary text, artists, descriptions (`#A1A1AA`).
    pub const TEXT_SECONDARY: Color = Color::from_rgb(161.0 / 255.0, 161.0 / 255.0, 170.0 / 255.0);
    /// Muted labels, timestamps, badges, placeholders (`#71717A`).
    pub const TEXT_MUTED: Color = Color::from_rgb(113.0 / 255.0, 113.0 / 255.0, 122.0 / 255.0);

    // ------------------------------------------------------------------------
    // Monochrome Accent & Semantic Status
    // ------------------------------------------------------------------------
    /// Pure white for high-contrast active foregrounds (`#FFFFFF`).
    pub const WHITE: Color = Color::WHITE;
    /// High-contrast Play/Pause circle fill (`#F4F4F5`).
    pub const PLAY_WHITE: Color = TEXT_PRIMARY;
    /// Monochrome Quiet Precision accent (`#E4E4E7`).
    pub const ACCENT: Color = Color::from_rgb(228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0);
    /// Hover state for primary accent (`#F4F4F5`).
    pub const ACCENT_HOVER: Color = TEXT_PRIMARY;
    /// Subtle translucent accent surface for active rows & pills.
    pub const ACCENT_SOFT: Color =
        Color::from_rgba(228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0, 0.10);

    /// Success (`#4ADE80`).
    pub const SUCCESS: Color = Color::from_rgb(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0);
    pub const SUCCESS_BG: Color =
        Color::from_rgba(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0, 0.12);
    /// Warning (`#FBBF24`).
    pub const WARNING: Color = Color::from_rgb(251.0 / 255.0, 191.0 / 255.0, 36.0 / 255.0);
    pub const WARNING_BG: Color =
        Color::from_rgba(251.0 / 255.0, 191.0 / 255.0, 36.0 / 255.0, 0.12);
    /// Error / Danger (`#F87171`).
    pub const DANGER: Color = Color::from_rgb(248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0);
    pub const DANGER_BG: Color =
        Color::from_rgba(248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0, 0.14);
    /// Close button hover fill (`#F87171` at 85% opacity).
    pub const CLOSE_HOVER_BG: Color =
        Color::from_rgba(248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0, 0.85);

    // ------------------------------------------------------------------------
    // Glass, Vignette, Shadow & Graph Tokens
    // ------------------------------------------------------------------------
    pub const MODAL_SCRIM: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.58);
    pub const SHADOW_DEEP: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.60);
    pub const LYRICS_VIGNETTE: Color =
        Color::from_rgba(9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0, 0.76);
    pub const GLASS_FILL_SUBTLE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.06);
    pub const GLASS_FILL_PRESSED: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.10);
    pub const GLASS_BORDER_SUBTLE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.12);

    pub const LYRICS_PLAIN_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.82);
    pub const LYRICS_HOVER_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.72);
    pub const LYRICS_UPCOMING_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.30);
    pub const LYRICS_PASSED_TEXT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.24);

    pub const GRAPH_ZERO_LINE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.15);
    pub const GRAPH_GRID_LINE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.05);
    pub const GRAPH_RAIL_LINE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.06);
    pub const GRAPH_FILL_ACTIVE: Color =
        Color::from_rgba(228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0, 0.12);
    pub const GRAPH_FILL_MUTED: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.04);
    pub const SLIDER_RAIL_ACTIVE: Color =
        Color::from_rgba(228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0, 0.55);
    pub const SLIDER_RAIL_MUTED: Color =
        Color::from_rgba(113.0 / 255.0, 113.0 / 255.0, 122.0 / 255.0, 0.35);
    pub const SLIDER_TRACK_BG: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.08);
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

    pub const SIZE_TITLE: f32 = 24.0;
    pub const SIZE_SECTION: f32 = 15.0;
    pub const SIZE_BODY: f32 = 13.0;
    pub const SIZE_SECONDARY: f32 = 12.0;
    pub const SIZE_CAPTION: f32 = 11.0;
    pub const SIZE_MICRO: f32 = 10.0;
}

/// Shared layout geometry constants.
pub mod layout {
    pub const TOPBAR_HEIGHT: f32 = 42.0;
    pub const SIDEBAR_WIDTH: f32 = 220.0;
    pub const SIDEBAR_COLLAPSED_WIDTH: f32 = 64.0;
    pub const PLAYER_BAR_HEIGHT: f32 = 78.0;
    pub const CONTENT_MAX_WIDTH: f32 = 860.0;
    pub const SEARCH_PILL_MAX_WIDTH: f32 = 420.0;
    pub const PAGE_PAD_X: f32 = 32.0;
    pub const PAGE_PAD_TOP: f32 = 28.0;
    pub const PAGE_PAD_BOTTOM: f32 = 40.0;
    pub const RADIUS_SM: f32 = 6.0;
    pub const RADIUS_MD: f32 = 8.0;
    pub const RADIUS_LG: f32 = 10.0;
    pub const HAIRLINE: f32 = 1.0;
}

/// Builds the custom Iced dark theme implementing "Quiet Precision".
pub fn quiet_precision() -> Theme {
    Theme::custom(
        "Quiet Precision".to_owned(),
        theme::Palette {
            background: palette::BG_BASE,
            text: palette::TEXT_PRIMARY,
            primary: palette::ACCENT,
            success: palette::SUCCESS,
            warning: palette::WARNING,
            danger: palette::DANGER,
        },
    )
}

pub fn window_frame_container(maximized: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(palette::BG_BASE)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: if maximized {
                Color::TRANSPARENT
            } else {
                palette::BORDER
            },
            width: if maximized { 0.0 } else { layout::HAIRLINE },
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn base_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::BG_BASE)),
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

pub fn topbar_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_1)),
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

pub fn search_pill_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_2)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER,
            width: layout::HAIRLINE,
            radius: 15.0.into(),
        },
        ..Default::default()
    }
}

pub fn kbd_hint_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_3)),
        text_color: Some(palette::TEXT_MUTED),
        border: Border {
            color: palette::BORDER,
            width: layout::HAIRLINE,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn sidebar_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_1)),
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

pub fn player_bar_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_1)),
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

pub fn card_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_2)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_LG.into(),
        },
        ..Default::default()
    }
}

pub fn elevated_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_3)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_MD.into(),
        },
        ..Default::default()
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

pub fn active_accent_bar(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::ACCENT)),
        border: Border {
            radius: 1.0.into(),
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

/// Dark glass vignette layered over the blurred album cover in Fullscreen Lyrics mode.
pub fn lyrics_vignette(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::LYRICS_VIGNETTE)),
        text_color: Some(palette::TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Framed large album cover container in Fullscreen Lyrics mode (`16px` radius + soft shadow).
pub fn lyrics_cover_frame(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_3)),
        border: Border {
            color: palette::GLASS_BORDER_SUBTLE,
            width: layout::HAIRLINE,
            radius: 16.0.into(),
        },
        shadow: Shadow {
            color: palette::SHADOW_DEEP,
            offset: iced::Vector::new(0.0, 14.0),
            blur_radius: 36.0,
        },
        ..Default::default()
    }
}

/// Large `42px` high-contrast circular Play/Pause button for Fullscreen Lyrics mode.
pub fn play_circle_large_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => palette::WHITE,
        button::Status::Pressed => palette::ACCENT,
        button::Status::Disabled => palette::SURFACE_3,
        button::Status::Active => palette::PLAY_WHITE,
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color: palette::BG_BASE,
        border: Border {
            radius: 21.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Interactive clickable synced lyric line button.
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

/// Dimmed modal overlay scrim behind floating glass modals.
pub fn modal_backdrop(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::MODAL_SCRIM)),
        ..Default::default()
    }
}

/// Dark floating modal card (`#131317`, `1px` `#30303A` border, `12px` radius).
/// Avoids large wgpu drop-shadow blur inside alpha scrim stacks so hover redraws stay crisp.
pub fn glass_modal_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_2)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER_HOVER,
            width: layout::HAIRLINE,
            radius: 12.0.into(),
        },
        ..Default::default()
    }
}

/// Compact pill selector for EQ presets.
pub fn eq_preset_pill(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border, text_color) = match (active, status) {
            (true, _) => (palette::ACCENT_SOFT, palette::ACCENT, palette::WHITE),
            (false, button::Status::Hovered) => (
                palette::SURFACE_3,
                palette::BORDER_HOVER,
                palette::TEXT_PRIMARY,
            ),
            (false, button::Status::Pressed) => (
                palette::SURFACE_3,
                palette::BORDER_HOVER,
                palette::TEXT_PRIMARY,
            ),
            (false, _) => (palette::SURFACE_2, palette::BORDER, palette::TEXT_SECONDARY),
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

/// Sleek minimal vertical slider for the 10-band EQ modal (subtle rail, crisp thumb over spline).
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
            palette::ACCENT_HOVER
        } else {
            palette::SLIDER_RAIL_ACTIVE
        };

        let handle_bg = if !enabled {
            palette::TEXT_MUTED
        } else if interactive {
            palette::WHITE
        } else {
            palette::PLAY_WHITE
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
                    radius: if interactive { 6.5 } else { 5.5 },
                },
                background: Background::Color(handle_bg),
                border_width: 1.5,
                border_color: if enabled {
                    palette::ACCENT
                } else {
                    palette::BORDER_HOVER
                },
            },
        }
    }
}

/// Thin 4px progress bar for playlist import / matching progress.
pub fn quiet_progress(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(palette::SURFACE_3),
        bar: Background::Color(palette::ACCENT),
        border: Border {
            radius: 2.0.into(),
            ..Default::default()
        },
    }
}

pub fn toast_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::SURFACE_3)),
        text_color: Some(palette::TEXT_PRIMARY),
        border: Border {
            color: palette::BORDER_HOVER,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_MD.into(),
        },
        shadow: Shadow {
            color: palette::SHADOW_DEEP,
            offset: iced::Vector::new(0.0, 6.0),
            blur_radius: 20.0,
        },
        ..Default::default()
    }
}

pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, text_color) = match (active, status) {
            (true, _) => (Some(Background::Color(palette::SURFACE_3)), palette::WHITE),
            (false, button::Status::Hovered) => (
                Some(Background::Color(palette::SURFACE_2)),
                palette::TEXT_PRIMARY,
            ),
            (false, button::Status::Pressed) => (
                Some(Background::Color(palette::SURFACE_3)),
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
                radius: layout::RADIUS_MD.into(),
            },
            ..Default::default()
        }
    }
}

pub fn track_row_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match (active, status) {
            (true, button::Status::Hovered) => Some(Background::Color(palette::SURFACE_3)),
            (true, _) => Some(Background::Color(palette::ACCENT_SOFT)),
            (false, button::Status::Hovered) => Some(Background::Color(palette::SURFACE_2)),
            (false, button::Status::Pressed) => Some(Background::Color(palette::SURFACE_3)),
            (false, _) => None,
        };

        button::Style {
            background: bg,
            text_color: palette::TEXT_PRIMARY,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: layout::RADIUS_SM.into(),
            },
            ..Default::default()
        }
    }
}

pub fn card_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border_color) = match status {
        button::Status::Hovered => (palette::SURFACE_3, palette::BORDER_HOVER),
        button::Status::Pressed => (palette::SURFACE_3, palette::BORDER_HOVER),
        _ => (palette::SURFACE_2, palette::BORDER),
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color: palette::TEXT_PRIMARY,
        border: Border {
            color: border_color,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_LG.into(),
        },
        ..Default::default()
    }
}

pub fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border_color, text_color) = match status {
        button::Status::Hovered => (
            palette::SURFACE_3,
            palette::BORDER_HOVER,
            palette::TEXT_PRIMARY,
        ),
        button::Status::Pressed => (
            palette::SURFACE_3,
            palette::BORDER_HOVER,
            palette::TEXT_PRIMARY,
        ),
        button::Status::Disabled => (palette::SURFACE_1, palette::BORDER, palette::TEXT_MUTED),
        button::Status::Active => (palette::SURFACE_2, palette::BORDER, palette::TEXT_PRIMARY),
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: border_color,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_SM.into(),
        },
        ..Default::default()
    }
}

pub fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, text_color) = match status {
        button::Status::Hovered => (
            Some(Background::Color(palette::SURFACE_3)),
            palette::TEXT_PRIMARY,
        ),
        button::Status::Pressed => (
            Some(Background::Color(palette::SURFACE_3)),
            palette::TEXT_PRIMARY,
        ),
        button::Status::Disabled => (None, palette::TEXT_MUTED),
        button::Status::Active => (None, palette::TEXT_SECONDARY),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            radius: layout::RADIUS_SM.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Subtle icon toggle button for Lyrics / EQ / Fullscreen / Queue actions in the player bar.
pub fn icon_toggle_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match (active, status) {
            (true, button::Status::Hovered) => Some(Background::Color(palette::SURFACE_3)),
            (true, _) => Some(Background::Color(palette::ACCENT_SOFT)),
            (false, button::Status::Hovered) => Some(Background::Color(palette::SURFACE_3)),
            (false, button::Status::Pressed) => Some(Background::Color(palette::SURFACE_3)),
            (false, _) => None,
        };

        button::Style {
            background: bg,
            text_color: if active {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SECONDARY
            },
            border: Border {
                radius: layout::RADIUS_SM.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

/// Transparent hoverable button wrapping the player bar album cover (click to open fullscreen).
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
            radius: layout::RADIUS_SM.into(),
        },
        ..Default::default()
    }
}

/// Topbar Room status pill button.
pub fn room_pill_button(
    connected: bool,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match (connected, active, status) {
            (true, _, button::Status::Hovered) => (palette::SURFACE_3, palette::SUCCESS),
            (true, _, _) => (palette::SUCCESS_BG, palette::SUCCESS),
            (false, true, _) => (palette::SURFACE_3, palette::BORDER_HOVER),
            (false, false, button::Status::Hovered) => (palette::SURFACE_3, palette::BORDER_HOVER),
            (false, false, button::Status::Pressed) => (palette::SURFACE_3, palette::BORDER_HOVER),
            (false, false, _) => (palette::SURFACE_2, palette::BORDER),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if connected || active {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SECONDARY
            },
            border: Border {
                color: border_color,
                width: layout::HAIRLINE,
                radius: 14.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Frameless topbar Minimize / Maximize window control button.
pub fn window_control_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, text_color) = match status {
        button::Status::Hovered => (Some(Background::Color(palette::SURFACE_3)), palette::WHITE),
        button::Status::Pressed => (Some(Background::Color(palette::SURFACE_3)), palette::WHITE),
        _ => (None, palette::TEXT_SECONDARY),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            radius: 0.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Frameless topbar Close window control button (subtle red hover ONLY on Close).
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
            radius: 0.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// High-contrast circular white Play/Pause button (`#F4F4F5` fill, `#09090B` icon).
pub fn play_circle_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => palette::WHITE,
        button::Status::Pressed => palette::ACCENT,
        button::Status::Disabled => palette::SURFACE_3,
        button::Status::Active => palette::PLAY_WHITE,
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color: palette::BG_BASE,
        border: Border {
            radius: 18.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Primary high-contrast monochrome action button (`#E4E4E7` fill, `#09090B` foreground).
pub fn accent_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => palette::ACCENT_HOVER,
        button::Status::Pressed => palette::ACCENT,
        button::Status::Disabled => palette::SURFACE_3,
        button::Status::Active => palette::ACCENT,
    };
    let text_color = match status {
        button::Status::Disabled => palette::TEXT_MUTED,
        _ => palette::BG_BASE,
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            radius: layout::RADIUS_MD.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn hairline_rule(_theme: &Theme) -> rule::Style {
    rule::Style {
        color: palette::BORDER,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

pub fn player_top_rule(_theme: &Theme) -> rule::Style {
    rule::Style {
        color: palette::BORDER,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

/// Sleek 4px seek & volume slider with crisp circular handle on hover/drag.
pub fn quiet_slider(_theme: &Theme, status: slider::Status) -> slider::Style {
    let is_interactive = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(if is_interactive {
                    palette::WHITE
                } else {
                    palette::ACCENT
                }),
                Background::Color(palette::SURFACE_3),
            ),
            width: 4.0,
            border: Border {
                radius: 2.0.into(),
                ..Default::default()
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle {
                radius: if is_interactive { 6.0 } else { 0.0 },
            },
            background: Background::Color(palette::WHITE),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

/// Borderless text input embedded cleanly inside the topbar search pill container.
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
        text_input::Status::Focused { .. } => palette::ACCENT,
        text_input::Status::Hovered => palette::BORDER_HOVER,
        _ => palette::BORDER,
    };

    text_input::Style {
        background: Background::Color(palette::SURFACE_2),
        border: Border {
            color: border_color,
            width: layout::HAIRLINE,
            radius: layout::RADIUS_MD.into(),
        },
        icon: palette::TEXT_MUTED,
        placeholder: palette::TEXT_MUTED,
        value: palette::TEXT_PRIMARY,
        selection: palette::ACCENT_SOFT,
    }
}

pub fn quiet_toggler(_theme: &Theme, status: toggler::Status) -> toggler::Style {
    let is_toggled = matches!(
        status,
        toggler::Status::Active { is_toggled: true }
            | toggler::Status::Hovered { is_toggled: true }
    );
    let bg = if is_toggled {
        palette::ACCENT
    } else {
        palette::SURFACE_3
    };

    toggler::Style {
        background: Background::Color(bg),
        background_border_width: layout::HAIRLINE,
        background_border_color: if is_toggled {
            palette::ACCENT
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
        border_radius: Some(10.0.into()),
        padding_ratio: 0.16,
    }
}
