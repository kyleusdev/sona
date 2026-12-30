use iced::widget::{
    button, container, progress_bar, rule, slider, text_input, toggler, vertical_slider,
};
use iced::{Background, Border, Color, Shadow, Theme, Vector, theme};

use crate::storage::config::{CornerStyle, ThemePreset};

use super::tokens::{
    ThemeTokens, active_tokens, best_on_color, is_monochrome_color, layout, lift_color, mix,
    radius, with_alpha,
};

/// Derived surface hierarchy kept for compatibility with callers inspecting surface tiers.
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
pub fn surfaces_from_theme(_t: &Theme) -> SurfaceColors {
    let t = active_tokens();
    SurfaceColors {
        bg_base: t.background,
        surface_1: t.surface,
        surface_2: t.panel_surface(),
        surface_3: t.panel_raised(),
        dock_bg: t.panel_surface(),
        modal_bg: t.panel_raised(),
        well_bg: t.well,
        accent: t.accent,
        accent_fg: t.on_accent,
        is_monochrome: t.is_monochrome,
    }
}

pub fn quiet_precision() -> Theme {
    iced_theme_from_tokens("Sona Dark".to_owned(), ThemeTokens::dark_default())
}

pub fn quiet_precision_with_accent(accent: Color) -> Theme {
    let tokens = ThemePreset::Obsidian
        .definition()
        .to_tokens(Some(accent), false, 1.0);
    iced_theme_from_tokens("Sona".to_owned(), tokens)
}

pub fn quiet_precision_with_theme(preset: ThemePreset, accent: Color) -> Theme {
    let tokens = preset.definition().to_tokens(Some(accent), false, 1.0);
    iced_theme_from_tokens(format!("Sona {}", preset.label_ru()), tokens)
}

pub fn iced_theme_from_tokens(name: String, tokens: ThemeTokens) -> Theme {
    Theme::custom(
        name,
        theme::Palette {
            background: tokens.background,
            text: tokens.text,
            primary: tokens.accent,
            success: tokens.success,
            warning: tokens.warning,
            danger: tokens.danger,
        },
    )
}

pub fn window_frame_container(maximized: bool, rad: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.background)),
            text_color: Some(t.text),
            border: Border {
                color: if maximized {
                    Color::TRANSPARENT
                } else {
                    t.border_hover
                },
                width: if maximized { 0.0 } else { layout::HAIRLINE },
                radius: if maximized { 0.0.into() } else { rad.into() },
            },
            ..Default::default()
        }
    }
}

pub fn ambient_shell_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.background)),
            text_color: Some(t.text),
            ..Default::default()
        }
    }
}

pub fn base_container(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: None,
        text_color: Some(t.text),
        ..Default::default()
    }
}

pub fn topbar_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(if t.glass_enabled {
                with_alpha(t.background, t.glass_opacity * 0.85)
            } else {
                t.background
            })),
            text_color: Some(t.text),
            ..Default::default()
        }
    }
}

pub fn search_pill_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.fill_subtle)),
            text_color: Some(t.text),
            border: Border {
                color: t.border,
                width: layout::HAIRLINE,
                radius: radius::COVER.into(),
            },
            ..Default::default()
        }
    }
}

pub fn kbd_hint_container(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(t.fill_subtle)),
        text_color: Some(t.subtle),
        border: Border {
            color: t.border,
            width: layout::HAIRLINE,
            radius: 5.0.into(),
        },
        ..Default::default()
    }
}

pub fn sidebar_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.panel_surface())),
            text_color: Some(t.text),
            ..Default::default()
        }
    }
}

/// Floating glass sidebar dock capsule visually paired with `floating_player_dock_rounded`.
pub fn floating_sidebar_card(rad: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.panel_surface())),
            text_color: Some(t.text),
            border: Border {
                color: t.border,
                width: layout::HAIRLINE,
                radius: rad.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, if t.is_light { 0.06 } else { 0.24 }),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 16.0,
            },
            ..Default::default()
        }
    }
}

/// Subtle horizontal section divider inside the icon rail (`22px × 1px`).
pub fn rail_divider(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(t.divider)),
        border: Border {
            radius: 1.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn floating_player_dock(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    floating_player_dock_rounded(radius::PANEL)
}

pub fn floating_player_dock_rounded(rad: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.panel_surface())),
            text_color: Some(t.text),
            border: Border {
                color: t.border,
                width: layout::HAIRLINE,
                radius: rad.into(),
            },
            ..Default::default()
        }
    }
}

pub fn edge_player_dock(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: None,
        text_color: Some(t.text),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn hero_wave_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: None,
            text_color: Some(t.text),
            ..Default::default()
        }
    }
}

pub fn player_bar_container(theme: &Theme) -> container::Style {
    floating_player_dock(active_tokens().accent)(theme)
}

pub fn card_container(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(t.panel_surface())),
        text_color: Some(t.text),
        border: Border {
            color: if t.glass_enabled {
                t.ink(0.14)
            } else {
                t.border
            },
            width: layout::HAIRLINE,
            radius: super::tokens::active_card_radius().into(),
        },
        ..Default::default()
    }
}

pub fn glass_card_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    glass_card_rounded(radius::CARD)
}

pub fn glass_card_rounded(rad: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(with_alpha(
                t.surface,
                if t.glass_enabled {
                    t.glass_opacity
                } else {
                    0.95
                },
            ))),
            text_color: Some(t.text),
            border: Border {
                color: t.border,
                width: layout::HAIRLINE,
                radius: rad.into(),
            },
            ..Default::default()
        }
    }
}

pub fn elevated_container(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(t.fill_subtle)),
        text_color: Some(t.text),
        border: Border {
            color: t.border,
            width: layout::HAIRLINE,
            radius: radius::COVER.into(),
        },
        ..Default::default()
    }
}

pub fn eq_canvas_well(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.well)),
            text_color: Some(t.text),
            border: Border {
                color: t.border,
                width: layout::HAIRLINE,
                radius: radius::CARD.into(),
            },
            ..Default::default()
        }
    }
}

pub fn segmented_bar_container(theme: &Theme) -> container::Style {
    sliding_pill_track_container(radius::COVER)(theme)
}

pub fn sliding_pill_track_container(rad: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.panel_surface())),
            text_color: Some(t.text),
            border: Border {
                color: t.border,
                width: layout::HAIRLINE,
                radius: rad.into(),
            },
            ..Default::default()
        }
    }
}

pub fn sliding_pill_button(
    active: bool,
    rad: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, text_color) = if active {
            (Color::TRANSPARENT, t.text)
        } else {
            match status {
                button::Status::Hovered => (t.fill_subtle, t.text),
                button::Status::Pressed => (t.fill_hover, t.text),
                _ => (Color::TRANSPARENT, t.muted),
            }
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: rad.into(),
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
        let t = active_tokens();
        let (bg, text_color) = match (active, status) {
            (true, _) => (Some(Background::Color(t.fill_active)), t.text),
            (false, button::Status::Hovered) => (Some(Background::Color(t.fill_subtle)), t.text),
            (false, _) => (None, t.muted),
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
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(t.raised)),
        text_color: Some(t.subtle),
        border: Border {
            color: t.border,
            width: layout::HAIRLINE,
            radius: radius::SM.into(),
        },
        ..Default::default()
    }
}

pub fn logo_badge_container(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.fill_hover)),
            text_color: Some(t.text),
            border: Border {
                color: t.border_hover,
                width: 1.0,
                radius: radius::SM.into(),
            },
            ..Default::default()
        }
    }
}

pub fn active_accent_bar(accent: Color) -> impl Fn(&Theme) -> container::Style {
    active_accent_bar_alpha(accent, 1.0)
}

/// Active vertical accent indicator bar with alpha modulation for smooth fade-in/out while gliding.
pub fn active_accent_bar_alpha(accent: Color, alpha: f32) -> impl Fn(&Theme) -> container::Style {
    let a = alpha.clamp(0.0, 1.0);
    move |_theme| {
        let t = active_tokens();
        let color = if is_monochrome_color(accent) {
            t.accent
        } else {
            accent
        };
        container::Style {
            background: (a > 0.004).then(|| Background::Color(with_alpha(color, color.a * a))),
            border: Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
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
            radius: radius::PILL.into(),
        },
        ..Default::default()
    }
}

pub fn tooltip_container(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(t.raised)),
        text_color: Some(t.text),
        border: Border {
            color: t.border_hover,
            width: layout::HAIRLINE,
            radius: radius::SM.into(),
        },
        ..Default::default()
    }
}

pub fn fullscreen_vignette(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(t.fullscreen_scrim)),
            text_color: Some(t.fullscreen_text),
            ..Default::default()
        }
    }
}

pub fn fullscreen_cover_frame(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(Color::from_rgb(0.11, 0.11, 0.12))),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            width: 1.0,
            radius: radius::PANEL.into(),
        },
        ..Default::default()
    }
}

pub fn fullscreen_queue_card(_accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(Color::from_rgba(
                0.08,
                0.08,
                0.095,
                if t.glass_enabled {
                    t.glass_opacity
                } else {
                    0.90
                },
            ))),
            text_color: Some(t.fullscreen_text),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                width: layout::HAIRLINE,
                radius: radius::PANEL.into(),
            },
            ..Default::default()
        }
    }
}

pub fn play_circle_large_button(accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let base = if is_monochrome_color(accent) {
            Color::WHITE
        } else {
            accent
        };
        let bg = match status {
            button::Status::Hovered => mix(base, Color::WHITE, 0.14),
            button::Status::Pressed => mix(base, Color::BLACK, 0.14),
            button::Status::Disabled => t.raised,
            button::Status::Active => base,
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: best_on_color(bg),
            border: Border {
                radius: radius::PILL.into(),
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
            button::Status::Hovered => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.05)))
            }
            button::Status::Pressed => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.10)))
            }
            _ => None,
        };

        let text_color = if is_active {
            Color::WHITE
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Color::from_rgba(1.0, 1.0, 1.0, 0.75)
        } else if is_passed {
            Color::from_rgba(1.0, 1.0, 1.0, 0.25)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.32)
        };

        button::Style {
            background: bg,
            text_color,
            border: Border {
                radius: radius::COVER.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn modal_backdrop_animated(progress: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        let max_a = if t.is_light { 0.42 } else { 0.62 };
        container::Style {
            background: Some(Background::Color(Color::from_rgba(
                0.0,
                0.0,
                0.0,
                (max_a * progress).clamp(0.0, 0.72),
            ))),
            ..Default::default()
        }
    }
}

pub fn modal_backdrop(theme: &Theme) -> container::Style {
    modal_backdrop_animated(1.0)(theme)
}

pub fn glass_modal_tinted(_accent: Color, opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        let base_alpha = if t.glass_enabled {
            (t.glass_opacity + 0.10).min(0.96)
        } else {
            0.98
        };
        let op = opacity.clamp(0.0, 1.0);
        let a = (base_alpha * op).clamp(0.0, 1.0);
        container::Style {
            background: Some(Background::Color(with_alpha(t.surface, a))),
            text_color: Some(t.text),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius::MODAL.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(
                    0.0,
                    0.0,
                    0.0,
                    if t.is_light { 0.18 * op } else { 0.52 * op },
                ),
                offset: Vector::new(0.0, 14.0),
                blur_radius: 36.0,
            },
            ..Default::default()
        }
    }
}

pub fn glass_modal_container(theme: &Theme) -> container::Style {
    glass_modal_tinted(active_tokens().accent, 1.0)(theme)
}

/// Primary pill CTA (`▶ Слушать` / `⏸ Пауза`) — theme accent with guaranteed contrasting text.
pub fn hero_primary_pill(_theme: &Theme, status: button::Status) -> button::Style {
    let t = active_tokens();
    let base = t.accent;
    let bg = match status {
        button::Status::Hovered => {
            if t.is_light {
                mix(base, Color::BLACK, 0.12)
            } else {
                mix(base, Color::WHITE, 0.14)
            }
        }
        button::Status::Pressed => mix(base, Color::BLACK, 0.18),
        button::Status::Disabled => t.raised,
        button::Status::Active => base,
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color: if matches!(status, button::Status::Disabled) {
            t.subtle
        } else {
            best_on_color(bg)
        },
        border: Border {
            radius: radius::PILL.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn glass_pill_button(_theme: &Theme, status: button::Status) -> button::Style {
    let t = active_tokens();
    let (bg, border, text_color) = match status {
        button::Status::Hovered => (t.fill_hover, t.border_hover, t.text),
        button::Status::Pressed => (t.fill_pressed, t.border_strong, t.text),
        button::Status::Disabled => (t.fill_subtle, t.border, t.subtle),
        button::Status::Active => (t.fill_subtle, t.border, t.text),
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: border,
            width: layout::HAIRLINE,
            radius: radius::PILL.into(),
        },
        ..Default::default()
    }
}

pub fn source_filter_pill(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, text_color) = match (active, status) {
            (true, _) => (Some(Background::Color(t.fill_active)), t.text),
            (false, button::Status::Hovered) => (Some(Background::Color(t.fill_subtle)), t.text),
            (false, _) => (None, t.muted),
        };

        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius::PILL.into(),
            },
            ..Default::default()
        }
    }
}

pub fn circle_glass_button(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, border, text_color) = match (active, status) {
            (true, _) => (t.fill_active, t.border_hover, t.text),
            (false, button::Status::Hovered) => (t.fill_hover, t.border_hover, t.text),
            (false, button::Status::Pressed) => (t.fill_pressed, t.border_strong, t.text),
            (false, button::Status::Disabled) => (t.fill_subtle, t.border, t.subtle),
            (false, button::Status::Active) => (t.fill_subtle, t.border, t.muted),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border,
                width: layout::HAIRLINE,
                radius: radius::PILL.into(),
            },
            ..Default::default()
        }
    }
}

pub fn danger_glass_button(_theme: &Theme, status: button::Status) -> button::Style {
    let t = active_tokens();
    let (bg, border, text_color) = match status {
        button::Status::Hovered => (
            with_alpha(t.danger, 0.24),
            with_alpha(t.danger, 0.55),
            t.text,
        ),
        button::Status::Pressed => (with_alpha(t.danger, 0.34), t.danger, t.text),
        _ => (t.danger_bg, with_alpha(t.danger, 0.30), t.danger),
    };

    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: border,
            width: layout::HAIRLINE,
            radius: radius::PILL.into(),
        },
        ..Default::default()
    }
}

/// Guaranteed high-contrast reset button that stays readable even on broken custom themes.
pub fn safe_reset_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.22, 0.12, 0.13),
        button::Status::Pressed => Color::from_rgb(0.30, 0.14, 0.15),
        _ => Color::from_rgb(0.14, 0.10, 0.11),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::WHITE,
        border: Border {
            color: Color::from_rgb(0.92, 0.44, 0.46),
            width: 1.2,
            radius: radius::PILL.into(),
        },
        ..Default::default()
    }
}

pub fn eq_preset_pill(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    segmented_tab_button(active, active_tokens().accent)
}

pub fn eq_vertical_slider(
    enabled: bool,
) -> impl Fn(&Theme, vertical_slider::Status) -> vertical_slider::Style {
    move |_theme, status| {
        let t = active_tokens();
        let interactive = matches!(
            status,
            vertical_slider::Status::Hovered | vertical_slider::Status::Dragged
        );
        let fill_color = if !enabled {
            t.slider_muted
        } else if interactive {
            t.accent
        } else {
            with_alpha(t.accent, 0.85)
        };

        vertical_slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(fill_color),
                    Background::Color(t.slider_track),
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
                background: Background::Color(if enabled { t.accent } else { t.subtle }),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

pub fn quiet_progress(_theme: &Theme) -> progress_bar::Style {
    let t = active_tokens();
    progress_bar::Style {
        background: Background::Color(t.raised),
        bar: Background::Color(t.accent),
        border: Border {
            radius: 2.0.into(),
            ..Default::default()
        },
    }
}

pub fn toast_container(_accent: Color, is_error: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(with_alpha(t.raised, 0.98))),
            text_color: Some(t.text),
            border: Border {
                color: if is_error {
                    with_alpha(t.danger, 0.55)
                } else {
                    t.border_hover
                },
                width: layout::HAIRLINE,
                radius: radius::PILL.into(),
            },
            ..Default::default()
        }
    }
}

pub fn nav_button_accent(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, text_color) = match (active, status) {
            (true, _) => (Some(Background::Color(t.fill_active)), t.text),
            (false, button::Status::Hovered) => (Some(Background::Color(t.fill_subtle)), t.text),
            (false, button::Status::Pressed) => (Some(Background::Color(t.fill_hover)), t.text),
            (false, _) => (None, t.muted),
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
    nav_button_accent(active, active_tokens().accent)
}

pub fn track_row_glass(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let bg = match (active, status) {
            (true, button::Status::Hovered) => Some(Background::Color(t.fill_pressed)),
            (true, _) => Some(Background::Color(t.fill_active)),
            (false, button::Status::Hovered) => Some(Background::Color(t.fill_subtle)),
            (false, button::Status::Pressed) => Some(Background::Color(t.fill_hover)),
            (false, _) => None,
        };

        button::Style {
            background: bg,
            text_color: t.text,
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
    track_row_glass(active, active_tokens().accent)
}

pub fn quick_pick_card_button(_accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let bg = match status {
            button::Status::Hovered => Some(Background::Color(t.fill_subtle)),
            button::Status::Pressed => Some(Background::Color(t.fill_hover)),
            _ => None,
        };

        button::Style {
            background: bg,
            text_color: t.text,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius::CARD.into(),
            },
            ..Default::default()
        }
    }
}

pub fn card_button(theme: &Theme, status: button::Status) -> button::Style {
    quick_pick_card_button(active_tokens().accent)(theme, status)
}

pub fn context_menu_item(_theme: &Theme, status: button::Status) -> button::Style {
    let t = active_tokens();
    let (bg, text_color) = match status {
        button::Status::Hovered => (Some(Background::Color(t.fill_hover)), t.text),
        button::Status::Pressed => (Some(Background::Color(t.fill_pressed)), t.text),
        _ => (None, t.text),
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
    let t = active_tokens();
    let (bg, border_color, text_color) = match status {
        button::Status::Hovered => (t.fill_hover, t.border_hover, t.text),
        button::Status::Pressed => (t.fill_pressed, t.border_strong, t.text),
        button::Status::Disabled => (t.fill_subtle, t.border, t.subtle),
        button::Status::Active => (t.fill_subtle, t.border, t.text),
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
    let t = active_tokens();
    let (bg, text_color) = match status {
        button::Status::Hovered => (Some(Background::Color(t.fill_hover)), t.text),
        button::Status::Pressed => (Some(Background::Color(t.fill_pressed)), t.text),
        button::Status::Disabled => (None, t.subtle),
        button::Status::Active => (None, t.muted),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            radius: radius::SM.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn icon_toggle_accent(
    active: bool,
    _accent: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let bg = match (active, status) {
            (true, button::Status::Hovered) => Some(Background::Color(t.fill_pressed)),
            (true, _) => Some(Background::Color(t.fill_active)),
            (false, button::Status::Hovered) => Some(Background::Color(t.fill_hover)),
            (false, button::Status::Pressed) => Some(Background::Color(t.fill_pressed)),
            (false, _) => None,
        };

        button::Style {
            background: bg,
            text_color: if active { t.text } else { t.muted },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius::SM.into(),
            },
            ..Default::default()
        }
    }
}

pub fn icon_toggle_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    icon_toggle_accent(active, active_tokens().accent)
}

pub fn cover_art_button(_theme: &Theme, status: button::Status) -> button::Style {
    let t = active_tokens();
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);

    button::Style {
        background: None,
        text_color: t.text,
        border: Border {
            color: if hovered {
                t.border_hover
            } else {
                Color::TRANSPARENT
            },
            width: if hovered { layout::HAIRLINE } else { 0.0 },
            radius: radius::COVER.into(),
        },
        ..Default::default()
    }
}

pub fn room_pill_button(
    connected: bool,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, border_color) = match (connected, active, status) {
            (true, _, _) => (t.success_bg, with_alpha(t.success, 0.55)),
            (false, true, _) => (t.fill_hover, t.border_hover),
            (false, false, button::Status::Hovered) => (t.fill_hover, t.border_hover),
            (false, false, _) => (t.fill_subtle, t.border),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if connected || active { t.text } else { t.muted },
            border: Border {
                color: border_color,
                width: layout::HAIRLINE,
                radius: radius::PILL.into(),
            },
            ..Default::default()
        }
    }
}

pub fn window_control_button(_theme: &Theme, status: button::Status) -> button::Style {
    let t = active_tokens();
    let (bg, border_color, text_color) = match status {
        button::Status::Hovered => (Some(Background::Color(t.fill_hover)), t.border, t.text),
        button::Status::Pressed => (
            Some(Background::Color(t.fill_pressed)),
            t.border_hover,
            t.text,
        ),
        _ => (None, Color::TRANSPARENT, t.muted),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            color: border_color,
            width: if bg.is_some() { layout::HAIRLINE } else { 0.0 },
            radius: radius::SM.into(),
        },
        ..Default::default()
    }
}

pub fn window_close_button(_theme: &Theme, status: button::Status) -> button::Style {
    let t = active_tokens();
    let (bg, text_color) = match status {
        button::Status::Hovered => (Some(Background::Color(t.close_hover_bg)), Color::WHITE),
        button::Status::Pressed => (Some(Background::Color(t.danger)), Color::WHITE),
        _ => (None, t.muted),
    };

    button::Style {
        background: bg,
        text_color,
        border: Border {
            radius: radius::SM.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn play_circle_accent(accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let base = if is_monochrome_color(accent) {
            t.accent
        } else {
            accent
        };
        let bg = match status {
            button::Status::Hovered => {
                if t.is_light {
                    mix(base, Color::BLACK, 0.12)
                } else {
                    mix(base, Color::WHITE, 0.14)
                }
            }
            button::Status::Pressed => mix(base, Color::BLACK, 0.18),
            button::Status::Disabled => t.raised,
            button::Status::Active => base,
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if matches!(status, button::Status::Disabled) {
                t.subtle
            } else {
                best_on_color(bg)
            },
            border: Border {
                radius: radius::PILL.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn play_circle_button(theme: &Theme, status: button::Status) -> button::Style {
    play_circle_accent(active_tokens().accent)(theme, status)
}

pub fn accent_button_tinted(_accent: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let bg = match status {
            button::Status::Hovered => {
                if t.is_light {
                    mix(t.accent, Color::BLACK, 0.12)
                } else {
                    mix(t.accent, Color::WHITE, 0.14)
                }
            }
            button::Status::Pressed => mix(t.accent, Color::BLACK, 0.18),
            button::Status::Disabled => t.raised,
            button::Status::Active => t.accent,
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if matches!(status, button::Status::Disabled) {
                t.subtle
            } else {
                best_on_color(bg)
            },
            border: Border {
                radius: radius::COVER.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn accent_button(theme: &Theme, status: button::Status) -> button::Style {
    accent_button_tinted(active_tokens().accent)(theme, status)
}

pub fn hairline_rule(_theme: &Theme) -> rule::Style {
    let t = active_tokens();
    rule::Style {
        color: t.divider,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

pub fn player_top_rule(theme: &Theme) -> rule::Style {
    hairline_rule(theme)
}

pub fn glow_slider(accent: Color) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_theme, status| {
        let t = active_tokens();
        let is_interactive = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
        let base = if is_monochrome_color(accent) {
            t.accent
        } else {
            accent
        };
        let active_rail = if is_interactive {
            base
        } else {
            with_alpha(base, 0.88)
        };

        slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(active_rail),
                    Background::Color(t.slider_track),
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
                background: Background::Color(base),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

pub fn customization_option_card(
    selected: bool,
    accent: Color,
    corner_style: CornerStyle,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let is_mono = is_monochrome_color(accent);
        let active_border = if is_mono {
            with_alpha(t.accent, 0.75)
        } else {
            with_alpha(accent, 0.85)
        };
        let (bg, border_color, border_w) = match (selected, status) {
            (true, _) => (
                if is_mono {
                    t.fill_active
                } else {
                    with_alpha(accent, 0.14)
                },
                active_border,
                1.5,
            ),
            (false, button::Status::Hovered) => (t.fill_hover, t.border_hover, 1.0),
            (false, button::Status::Pressed) => (t.fill_pressed, t.border_strong, 1.0),
            (false, _) => (with_alpha(t.surface, 0.85), t.border, 1.0),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: t.text,
            border: Border {
                color: border_color,
                width: border_w,
                radius: (corner_style.card_radius() * 0.85).clamp(7.0, 16.0).into(),
            },
            ..Default::default()
        }
    }
}

pub fn quiet_slider(theme: &Theme, status: slider::Status) -> slider::Style {
    glow_slider(active_tokens().accent)(theme, status)
}

pub fn search_pill_input(_theme: &Theme, _status: text_input::Status) -> text_input::Style {
    let t = active_tokens();
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: t.subtle,
        placeholder: t.subtle,
        value: t.text,
        selection: t.accent_soft,
    }
}

pub fn quiet_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let t = active_tokens();
    let border_color = match status {
        text_input::Status::Focused { .. } => t.border_strong,
        text_input::Status::Hovered => t.border_hover,
        _ => t.border,
    };

    text_input::Style {
        background: Background::Color(t.fill_subtle),
        border: Border {
            color: border_color,
            width: layout::HAIRLINE,
            radius: radius::COVER.into(),
        },
        icon: t.subtle,
        placeholder: t.subtle,
        value: t.text,
        selection: t.accent_soft,
    }
}

pub fn glow_toggler(_accent: Color) -> impl Fn(&Theme, toggler::Status) -> toggler::Style {
    move |_theme, status| {
        let t = active_tokens();
        let is_toggled = matches!(
            status,
            toggler::Status::Active { is_toggled: true }
                | toggler::Status::Hovered { is_toggled: true }
        );
        let bg = if is_toggled { t.accent } else { t.slider_track };

        toggler::Style {
            background: Background::Color(bg),
            background_border_width: layout::HAIRLINE,
            background_border_color: if is_toggled { t.accent } else { t.border_hover },
            foreground: Background::Color(if is_toggled { t.on_accent } else { t.muted }),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: Some(t.text),
            border_radius: Some(radius::PILL.into()),
            padding_ratio: 0.16,
        }
    }
}

pub fn quiet_toggler(theme: &Theme, status: toggler::Status) -> toggler::Style {
    glow_toggler(active_tokens().accent)(theme, status)
}

pub fn collection_header_wash(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        let top_tint = if is_monochrome_color(accent) {
            if t.is_light {
                lift_color(t.background, -10.0 / 255.0)
            } else {
                lift_color(t.background, 14.0 / 255.0)
            }
        } else {
            mix(t.background, accent, if t.is_light { 0.12 } else { 0.16 })
        };
        let gradient = iced::gradient::Linear::new(std::f32::consts::PI)
            .add_stop(0.0, top_tint)
            .add_stop(1.0, t.background);
        container::Style {
            background: Some(Background::Gradient(iced::Gradient::Linear(gradient))),
            text_color: Some(t.text),
            ..Default::default()
        }
    }
}

pub fn subtle_surface_strip(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(if t.glass_enabled {
            t.panel_surface()
        } else {
            t.fill_subtle
        })),
        text_color: Some(t.text),
        border: Border {
            color: if t.glass_enabled {
                t.ink(0.13)
            } else {
                t.border
            },
            width: layout::HAIRLINE,
            radius: super::tokens::active_card_radius().min(14.0).into(),
        },
        ..Default::default()
    }
}

/// Large borderless text tab (Library & Settings tabs): active is full `text`, inactive is `muted`.
pub fn borderless_tab_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let text_color = match (active, status) {
            (true, _) => t.text,
            (false, button::Status::Hovered | button::Status::Pressed) => t.ink(0.82),
            (false, _) => t.muted,
        };
        button::Style {
            background: None,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius::SM.into(),
            },
            ..Default::default()
        }
    }
}

/// Subtle 2px underline indicator for active borderless tabs.
pub fn tab_underline_bar(active: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let t = active_tokens();
        container::Style {
            background: Some(Background::Color(if active {
                t.accent
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                radius: radius::PILL.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

/// Dotify-style horizontal navigation pill bar (`TopTabs` mode).
pub fn top_tabs_shell(_theme: &Theme) -> container::Style {
    let t = active_tokens();
    container::Style {
        background: Some(Background::Color(t.panel_surface())),
        text_color: Some(t.text),
        border: Border {
            color: t.border,
            width: layout::HAIRLINE,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

/// Rounded square Home button alongside `top_tabs_shell`.
pub fn nav_home_square(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, border_color, text_color) = match (active, status) {
            (true, _) => (t.panel_raised(), t.border_strong, t.text),
            (false, button::Status::Hovered) => (t.panel_raised(), t.border_hover, t.text),
            (false, button::Status::Pressed) => (t.fill_pressed, t.border_strong, t.text),
            (false, _) => (t.panel_surface(), t.border, t.muted),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border_color,
                width: layout::HAIRLINE,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Tab item button inside `top_tabs_shell`.
pub fn top_tab_pill(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, text_color) = match (active, status) {
            (true, _) => (Some(Background::Color(t.fill_active)), t.text),
            (false, button::Status::Hovered) => (Some(Background::Color(t.fill_subtle)), t.text),
            (false, button::Status::Pressed) => (Some(Background::Color(t.fill_hover)), t.text),
            (false, _) => (None, t.muted),
        };
        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Smoothly rolling glass highlight pill drawn underneath sidebar navigation buttons.
pub fn nav_sliding_pill(rad: f32, alpha: f32) -> impl Fn(&Theme) -> container::Style {
    let a = alpha.clamp(0.0, 1.0);
    move |_theme| {
        let t = active_tokens();
        if a <= 0.004 {
            return container::Style::default();
        }
        container::Style {
            background: Some(Background::Color(with_alpha(
                t.fill_active,
                t.fill_active.a * a,
            ))),
            border: Border {
                color: with_alpha(t.border_hover, t.border_hover.a * a),
                width: layout::HAIRLINE,
                radius: rad.into(),
            },
            ..Default::default()
        }
    }
}

/// Transparent-active icon rail button paired with `nav_sliding_pill` underneath:
/// active highlight comes smoothly from the rolling pill, while hover/press still react on idle items.
pub fn nav_rail_button_sliding(
    active: bool,
    rad: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, text_color) = match (active, status) {
            (true, _) => (None, t.text),
            (false, button::Status::Hovered) => (Some(Background::Color(t.fill_subtle)), t.text),
            (false, button::Status::Pressed) => (Some(Background::Color(t.fill_hover)), t.text),
            (false, _) => (None, t.muted),
        };
        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: rad.into(),
            },
            ..Default::default()
        }
    }
}

/// Compact rounded icon button for the floating/edge icon rail.
pub fn nav_rail_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    nav_rail_button_rounded(active, 11.0)
}

/// Compact rounded icon button for the icon rail with configurable corner radius.
pub fn nav_rail_button_rounded(
    active: bool,
    rad: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, border_color, border_w, text_color) = match (active, status) {
            (true, _) => (
                Some(Background::Color(t.fill_active)),
                t.border_hover,
                layout::HAIRLINE,
                t.text,
            ),
            (false, button::Status::Hovered) => (
                Some(Background::Color(t.fill_subtle)),
                Color::TRANSPARENT,
                0.0,
                t.text,
            ),
            (false, button::Status::Pressed) => (
                Some(Background::Color(t.fill_hover)),
                t.border,
                layout::HAIRLINE,
                t.text,
            ),
            (false, _) => (None, Color::TRANSPARENT, 0.0, t.muted),
        };
        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: border_color,
                width: border_w,
                radius: rad.into(),
            },
            ..Default::default()
        }
    }
}

/// Equalizer trigger button inside the icon rail: soft translucent highlight when DSP/EQ is
/// enabled without noisy neon corner dots.
pub fn rail_eq_button(
    open: bool,
    eq_enabled: bool,
    rad: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, border_color, border_w, text_color) = match (open, eq_enabled, status) {
            (true, _, _) => (
                Some(Background::Color(t.fill_active)),
                t.border_hover,
                layout::HAIRLINE,
                t.text,
            ),
            (false, true, button::Status::Hovered) => (
                Some(Background::Color(t.fill_hover)),
                t.border_hover,
                layout::HAIRLINE,
                t.text,
            ),
            (false, true, _) => (
                Some(Background::Color(t.fill_subtle)),
                t.border,
                layout::HAIRLINE,
                t.text,
            ),
            (false, false, button::Status::Hovered) => (
                Some(Background::Color(t.fill_subtle)),
                Color::TRANSPARENT,
                0.0,
                t.text,
            ),
            (false, false, button::Status::Pressed) => (
                Some(Background::Color(t.fill_hover)),
                t.border,
                layout::HAIRLINE,
                t.text,
            ),
            (false, false, _) => (None, Color::TRANSPARENT, 0.0, t.muted),
        };
        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: border_color,
                width: border_w,
                radius: rad.into(),
            },
            ..Default::default()
        }
    }
}

/// Calm monochrome circular account pill inside the icon rail footer (replaces neon-green ring).
pub fn rail_avatar_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let t = active_tokens();
        let (bg, border_color, text_color) = match (active, status) {
            (true, _) => (t.fill_active, t.border_strong, t.text),
            (false, button::Status::Hovered) => (t.fill_hover, t.border_strong, t.text),
            (false, button::Status::Pressed) => (t.fill_pressed, t.border_strong, t.text),
            (false, _) => (t.fill_subtle, t.border_hover, t.text),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border_color,
                width: layout::HAIRLINE,
                radius: radius::PILL.into(),
            },
            ..Default::default()
        }
    }
}

/// Thick rounded horizontal capsule slider (used in Sound Panel gain, opacity/blur controls, etc.).
pub fn capsule_slider(_theme: &Theme, status: slider::Status) -> slider::Style {
    let t = active_tokens();
    let interactive = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
    let fill = if interactive {
        t.accent
    } else {
        with_alpha(t.accent, 0.88)
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(fill), Background::Color(t.slider_track)),
            width: 10.0,
            border: Border {
                color: t.border,
                width: layout::HAIRLINE,
                radius: radius::PILL.into(),
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle {
                radius: if interactive { 7.0 } else { 5.0 },
            },
            background: Background::Color(t.accent),
            border_width: 1.5,
            border_color: t.on_accent,
        },
    }
}

/// Thick rounded vertical capsule slider (used in the Dotify-inspired Sound Panel EQ).
pub fn capsule_vertical_slider(
    enabled: bool,
) -> impl Fn(&Theme, vertical_slider::Status) -> vertical_slider::Style {
    move |_theme, status| {
        let t = active_tokens();
        let interactive = matches!(
            status,
            vertical_slider::Status::Hovered | vertical_slider::Status::Dragged
        );
        let fill = if !enabled {
            t.slider_muted
        } else if interactive {
            t.accent
        } else {
            with_alpha(t.accent, 0.88)
        };
        vertical_slider::Style {
            rail: slider::Rail {
                backgrounds: (Background::Color(fill), Background::Color(t.slider_track)),
                width: 18.0,
                border: Border {
                    color: if interactive && enabled {
                        t.border_hover
                    } else {
                        t.border
                    },
                    width: layout::HAIRLINE,
                    radius: 9.0.into(),
                },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Rectangle {
                    width: 14,
                    border_radius: 4.0.into(),
                },
                background: Background::Color(if enabled { t.on_accent } else { t.subtle }),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}
