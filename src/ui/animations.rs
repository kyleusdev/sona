use iced::mouse;
use iced::widget::canvas::{self, Canvas, Geometry, Path, Stroke};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::app::message::Message;
use crate::app::theme;
use crate::audio::visualizer::SPECTRUM_BAR_COUNT;
use crate::storage::config::HeroWaveStyle;

// ============================================================================
// Customizable Hero Wave ("Моя волна"): 3D Mesh | Aurora Ribbon | Live Spectrum | Minimal
// ============================================================================

/// Renders the `"Моя волна"` hero backdrop according to the user's selected [`HeroWaveStyle`],
/// seamlessly tinted by the active accent color and cached via `canvas::Cache` when paused for
/// ~0% idle GUI CPU.
pub fn wave_mesh_canvas<'a>(
    phase: f32,
    playing: bool,
    rms_energy: f32,
    accent: Color,
    style: HeroWaveStyle,
    spectrum: [f32; SPECTRUM_BAR_COUNT],
) -> Element<'a, Message> {
    if style == HeroWaveStyle::Minimal {
        return iced::widget::space::horizontal()
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }
    if style == HeroWaveStyle::DotBlob {
        let tk = theme::active_tokens();
        let dot_color = if theme::is_monochrome_color(accent) {
            tk.text
        } else {
            theme::mix(tk.text, accent, 0.35)
        };
        let energy = if playing { rms_energy } else { 0.0 };
        let opacity = if tk.is_light { 0.72 } else { 0.92 };
        return crate::ui::shaders::dot_blob::view(phase, energy, dot_color, opacity);
    }

    Canvas::new(HeroWaveMesh {
        phase,
        playing,
        rms_energy: rms_energy.clamp(0.0, 1.0),
        accent,
        style,
        spectrum,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

#[derive(Default)]
struct HeroWaveState {
    cache: canvas::Cache,
    last_phase_bucket: u64,
    last_playing: bool,
    last_style: Option<HeroWaveStyle>,
    last_accent_key: u32,
}

struct HeroWaveMesh {
    phase: f32,
    playing: bool,
    rms_energy: f32,
    accent: Color,
    style: HeroWaveStyle,
    spectrum: [f32; SPECTRUM_BAR_COUNT],
}

impl HeroWaveMesh {
    fn accent_key(&self) -> u32 {
        let r = (self.accent.r.clamp(0.0, 1.0) * 255.0) as u32;
        let g = (self.accent.g.clamp(0.0, 1.0) * 255.0) as u32;
        let b = (self.accent.b.clamp(0.0, 1.0) * 255.0) as u32;
        (r << 16) | (g << 8) | b
    }
}

impl canvas::Program<Message> for HeroWaveMesh {
    type State = HeroWaveState;

    fn update(
        &self,
        state: &mut Self::State,
        _event: &canvas::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let ak = self.accent_key();
        if self.playing != state.last_playing
            || state.last_style != Some(self.style)
            || state.last_accent_key != ak
        {
            state.last_playing = self.playing;
            state.last_style = Some(self.style);
            state.last_accent_key = ak;
            state.cache.clear();
        } else if self.playing {
            let bucket = (self.phase * 60.0) as u64;
            if bucket != state.last_phase_bucket {
                state.last_phase_bucket = bucket;
                state.cache.clear();
            }
        }
        None
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let w = bounds.width;
        let h = bounds.height;
        if w < 16.0 || h < 16.0 {
            return vec![];
        }

        // Serve directly from cached Geometry when paused/idle for ~0% CPU.
        if !self.playing {
            let frozen_phase = self.phase;
            let style = self.style;
            let accent = self.accent;
            let spectrum = self.spectrum;
            let geo = state.cache.draw(renderer, bounds.size(), |frame| {
                draw_hero_style(frame, w, h, frozen_phase, 0.80, accent, style, &spectrum);
            });
            return vec![geo];
        }

        let amp_scale = 0.84 + self.rms_energy * 0.28;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        draw_hero_style(
            &mut frame,
            w,
            h,
            self.phase,
            amp_scale,
            self.accent,
            self.style,
            &self.spectrum,
        );
        vec![frame.into_geometry()]
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hero_style(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    t: f32,
    amp_scale: f32,
    accent: Color,
    style: HeroWaveStyle,
    spectrum: &[f32; SPECTRUM_BAR_COUNT],
) {
    match style {
        HeroWaveStyle::DotBlob => {}
        HeroWaveStyle::Mesh3d => draw_wave_layers(frame, w, h, t, amp_scale, accent),
        HeroWaveStyle::Ribbon => draw_aurora_ribbons(frame, w, h, t, amp_scale, accent),
        HeroWaveStyle::Spectrum => draw_hero_spectrum(frame, w, h, t, accent, spectrum),
        HeroWaveStyle::Minimal => {}
    }
}

fn draw_wave_layers(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    t: f32,
    amp_scale: f32,
    accent: Color,
) {
    let tk = theme::active_tokens();
    let layers: usize = 30;
    let steps: usize = 64;

    let is_mono = theme::is_monochrome_color(accent);
    let bright_crest = if is_mono {
        tk.text
    } else {
        theme::mix(accent, tk.text, 0.36)
    };
    let mid_strand = if is_mono {
        tk.muted
    } else {
        theme::mix(accent, tk.muted, 0.35)
    };
    let deep_strand = if is_mono {
        tk.subtle
    } else {
        theme::mix(accent, tk.background, 0.65)
    };

    for layer in (0..layers).rev() {
        let z = layer as f32 / (layers.saturating_sub(1)) as f32;
        let depth_fade = 1.0 - z * 0.80;
        let base_y = h * (0.54 + (z - 0.5) * 0.46);

        let path = Path::new(|b| {
            for s in 0..=steps {
                let u = s as f32 / steps as f32;
                let x = u * w;

                let left_env = smoothstep(0.04, 0.30, u);
                let right_env = 1.0 - 0.10 * smoothstep(0.92, 1.0, u);

                let ridge_1 = (-((u - 0.55) / 0.18).powi(2)).exp();
                let ridge_2 = (-((u - 0.84) / 0.16).powi(2)).exp();
                let macro_ridge = (0.24 + 0.94 * ridge_1 + 1.02 * ridge_2) * left_env * right_env;

                let w1 = (u * 5.6 - t + z * 3.0).sin() * 0.54;
                let w2 = (u * 9.8 + t * 0.72 - z * 4.4).cos() * 0.26;
                let w3 = (u * 15.2 - t * 1.12 + z * 6.2).sin() * 0.12;
                let elevation = (w1 + w2 + w3) * macro_ridge * (h * 0.38) * amp_scale;

                let z_lift = (z * std::f32::consts::PI - 1.1).sin() * (h * 0.10) * left_env;
                let y = (base_y - elevation - z_lift).clamp(2.0, h - 2.0);

                if s == 0 {
                    b.move_to(Point::new(x, y));
                } else {
                    b.line_to(Point::new(x, y));
                }
            }
        });

        let strand_color = if z < 0.45 {
            theme::mix(bright_crest, mid_strand, z / 0.45)
        } else {
            theme::mix(mid_strand, deep_strand, (z - 0.45) / 0.55)
        };
        let alpha = (0.05 + 0.40 * depth_fade * depth_fade).clamp(0.04, 0.45);
        let width = 0.70 + 0.72 * (1.0 - z);

        frame.stroke(
            &path,
            Stroke::default()
                .with_width(width)
                .with_color(theme::with_alpha(strand_color, alpha)),
        );
    }
}

/// Flowing translucent silk-like aurora ribbons across the right side of the hero banner.
fn draw_aurora_ribbons(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    t: f32,
    amp_scale: f32,
    accent: Color,
) {
    let tk = theme::active_tokens();
    let is_mono = theme::is_monochrome_color(accent);
    let primary = if is_mono { tk.text } else { accent };
    let secondary = if is_mono {
        tk.muted
    } else {
        theme::mix(accent, tk.text, 0.35)
    };

    let steps = 56usize;
    for band in 0..5usize {
        let f = band as f32 / 4.0;
        let thickness = h * (0.26 - f * 0.032);
        let base_y = h * (0.34 + f * 0.11);
        let speed = 0.75 + f * 0.28;

        let ribbon = Path::new(|b| {
            // Top contour left -> right
            for s in 0..=steps {
                let u = s as f32 / steps as f32;
                let x = u * w;
                let env = smoothstep(0.16, 0.50, u) * (1.0 - 0.12 * smoothstep(0.88, 1.0, u));
                let wave = (u * (4.2 + f * 1.4) - t * speed + f * 1.9).sin() * 0.65
                    + (u * 7.8 + t * 0.45 - f * 2.3).cos() * 0.35;
                let y = (base_y - wave * h * 0.19 * amp_scale * env - thickness * 0.5 * env)
                    .clamp(2.0, h - 2.0);
                if s == 0 {
                    b.move_to(Point::new(x, y));
                } else {
                    b.line_to(Point::new(x, y));
                }
            }
            // Bottom contour right -> left
            for s in (0..=steps).rev() {
                let u = s as f32 / steps as f32;
                let x = u * w;
                let env = smoothstep(0.16, 0.50, u) * (1.0 - 0.12 * smoothstep(0.88, 1.0, u));
                let wave = (u * (4.2 + f * 1.4) - t * speed + f * 1.9).sin() * 0.65
                    + (u * 7.8 + t * 0.45 - f * 2.3).cos() * 0.35;
                let y = (base_y - wave * h * 0.19 * amp_scale * env + thickness * 0.5 * env)
                    .clamp(2.0, h - 2.0);
                b.line_to(Point::new(x, y));
            }
            b.close();
        });

        let col = theme::mix(primary, secondary, f);
        let fill_alpha = 0.032 + (1.0 - f) * 0.042;
        frame.fill(&ribbon, theme::with_alpha(col, fill_alpha));

        // Crisp luminous top edge highlight
        let crest = Path::new(|b| {
            for s in 0..=steps {
                let u = s as f32 / steps as f32;
                let x = u * w;
                let env = smoothstep(0.16, 0.50, u) * (1.0 - 0.12 * smoothstep(0.88, 1.0, u));
                let wave = (u * (4.2 + f * 1.4) - t * speed + f * 1.9).sin() * 0.65
                    + (u * 7.8 + t * 0.45 - f * 2.3).cos() * 0.35;
                let y = (base_y - wave * h * 0.19 * amp_scale * env - thickness * 0.5 * env)
                    .clamp(2.0, h - 2.0);
                if s == 0 {
                    b.move_to(Point::new(x, y));
                } else {
                    b.line_to(Point::new(x, y));
                }
            }
        });
        frame.stroke(
            &crest,
            Stroke::default()
                .with_width(1.1)
                .with_color(theme::with_alpha(
                    theme::mix(col, tk.text, 0.4),
                    0.14 + (1.0 - f) * 0.14,
                )),
        );
    }
}

/// Real-audio FFT spectrum visualizer columns integrated cleanly into the right side of the hero.
fn draw_hero_spectrum(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    t: f32,
    accent: Color,
    spectrum: &[f32; SPECTRUM_BAR_COUNT],
) {
    let tk = theme::active_tokens();
    let is_mono = theme::is_monochrome_color(accent);
    let tint = if is_mono {
        tk.text
    } else {
        theme::mix(accent, tk.text, 0.22)
    };

    let start_x = w * 0.36;
    let region_w = (w - start_x - 12.0).max(40.0);
    let count = SPECTRUM_BAR_COUNT;
    let slot = region_w / count as f32;
    let bar_w = (slot * 0.54).clamp(3.0, 10.0);
    let bottom_y = h - 14.0;
    let max_h = (h - 28.0).max(20.0);

    for (i, &lvl) in spectrum.iter().enumerate() {
        let u = i as f32 / (count.saturating_sub(1).max(1)) as f32;
        let fade = smoothstep(0.0, 0.22, u) * (1.0 - 0.18 * smoothstep(0.86, 1.0, u));
        // Gentle resting floor so the hero still has clean visual structure when paused
        let rest = 0.055 + 0.025 * (u * 5.0 + t * 0.2).sin().abs();
        let energy = lvl.clamp(0.0, 1.0).max(rest);
        let bar_h = (energy * max_h * (0.45 + 0.55 * fade)).max(3.0);
        let x = start_x + i as f32 * slot + (slot - bar_w) * 0.5;
        let y = bottom_y - bar_h;

        let alpha = ((0.10 + energy * 0.36) * fade).clamp(0.03, 0.46);
        let rect = Path::rounded_rectangle(
            Point::new(x, y),
            Size::new(bar_w, bar_h),
            (bar_w * 0.5).into(),
        );
        frame.fill(&rect, theme::with_alpha(tint, alpha));

        // Subtle bright top cap when active audio energy is present
        if lvl > 0.06 {
            let cap = Path::rounded_rectangle(
                Point::new(x, (y - 3.5).max(4.0)),
                Size::new(bar_w, 2.0),
                1.0.into(),
            );
            frame.fill(
                &cap,
                theme::with_alpha(tk.text, (0.20 + lvl * 0.45) * fade),
            );
        }
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
