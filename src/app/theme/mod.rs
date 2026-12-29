pub mod fonts_mgr;
pub mod presets;
pub mod styles;
pub mod tokens;

pub use presets::ThemePreset;
pub use styles::*;
pub use tokens::*;

/// Compatibility helper module used by the standalone installer (`sona-setup`) and color math helpers.
/// Sona's UI widgets must read resolved tokens via `state.tokens` / `theme::active_tokens()`.
pub mod palette {
    use iced::Color;

    pub const BG_BASE: Color = Color::from_rgb(11.0 / 255.0, 11.0 / 255.0, 12.0 / 255.0);
    pub const SURFACE_1: Color = Color::from_rgb(20.0 / 255.0, 20.0 / 255.0, 22.0 / 255.0);
    pub const SURFACE_2: Color = Color::from_rgb(20.0 / 255.0, 20.0 / 255.0, 22.0 / 255.0);
    pub const SURFACE_3: Color = Color::from_rgb(28.0 / 255.0, 28.0 / 255.0, 31.0 / 255.0);
    pub const WHITE: Color = Color::WHITE;
    pub const TEXT_PRIMARY: Color = Color::WHITE;
    pub const TEXT_HEADER: Color = Color::from_rgb(240.0 / 255.0, 240.0 / 255.0, 244.0 / 255.0);
    pub const TEXT_SECONDARY: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.55);
    pub const TEXT_MUTED: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.35);
    pub const DEFAULT_ACCENT_RGB: [f32; 3] = [0.95, 0.95, 0.97];
    pub const ACCENT: Color = Color::WHITE;
    pub const SUCCESS: Color = Color::from_rgb(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0);
    pub const SUCCESS_BG: Color =
        Color::from_rgba(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0, 0.12);
    pub const WARNING: Color = Color::from_rgb(251.0 / 255.0, 191.0 / 255.0, 36.0 / 255.0);
    pub const WARNING_BG: Color =
        Color::from_rgba(251.0 / 255.0, 191.0 / 255.0, 36.0 / 255.0, 0.12);
    pub const DANGER: Color = Color::from_rgb(240.0 / 255.0, 118.0 / 255.0, 118.0 / 255.0);
    pub const DANGER_BG: Color =
        Color::from_rgba(240.0 / 255.0, 118.0 / 255.0, 118.0 / 255.0, 0.14);
    pub const BORDER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.075);
    pub const BORDER_HOVER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.14);
    pub const BORDER_GLASS: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.09);

    #[inline]
    pub fn with_alpha(c: Color, a: f32) -> Color {
        super::tokens::with_alpha(c, a)
    }

    #[inline]
    pub fn mix(a: Color, b: Color, t: f32) -> Color {
        super::tokens::mix(a, b, t)
    }

    #[inline]
    pub fn accent_bright(accent: Color) -> Color {
        super::tokens::accent_bright(accent)
    }
}
