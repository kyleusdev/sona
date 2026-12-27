use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, Stroke};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::app::message::Message;
use crate::app::theme::{self, palette};
use crate::storage::config::SeekBarStyle;

/// Interactive multi-style playback seek bar supporting 5 Quiet Precision designs:
/// - `Classic` (slim precision line + hover thumb)
/// - `Capsule` (glass rounded pill rail with luminous edge highlight)
/// - `Wavy` (animated sinusoidal played rail that flattens gracefully when paused)
/// - `Equalizer` (deterministic per-track waveform bars with subtle live energy pulse)
/// - `Segmented` (discrete micro-capsules with fractional active fill)
///
/// Clicking or dragging anywhere along the rail emits `Message::SeekPreview(0.0..=1.0)` in real
/// time and `Message::SeekCommit` on release with zero lag.
#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    progress: f32,
    style: SeekBarStyle,
    accent: Color,
    wave_phase: f32,
    playing: bool,
    rms_energy: f32,
    track_seed: u64,
    height: f32,
) -> Element<'a, Message> {
    Canvas::new(InteractiveSeekBar {
        progress: progress.clamp(0.0, 1.0),
        style,
        accent,
        wave_phase,
        playing,
        rms_energy: rms_energy.clamp(0.0, 1.0),
        track_seed,
        interactive: true,
    })
    .width(Length::Fill)
    .height(Length::Fixed(height.max(16.0)))
    .into()
}

/// Non-interactive live preview of any [`SeekBarStyle`] rendered inside Settings cards.
pub fn preview<'a>(
    style: SeekBarStyle,
    accent: Color,
    wave_phase: f32,
    playing: bool,
) -> Element<'a, Message> {
    Canvas::new(InteractiveSeekBar {
        progress: 0.62,
        style,
        accent,
        wave_phase,
        playing,
        rms_energy: if playing { 0.45 } else { 0.0 },
        track_seed: 0x504E_415F_5345_454B,
        interactive: false,
    })
    .width(Length::Fill)
    .height(Length::Fixed(22.0))
    .into()
}

#[derive(Default)]
struct SeekBarState {
    hovered: bool,
    dragging: bool,
    hover_frac: Option<f32>,
}

struct InteractiveSeekBar {
    progress: f32,
    style: SeekBarStyle,
    accent: Color,
    wave_phase: f32,
    playing: bool,
    rms_energy: f32,
    track_seed: u64,
    interactive: bool,
}

impl InteractiveSeekBar {
    #[inline]
    fn pad_x(&self) -> f32 {
        if self.interactive { 6.0 } else { 2.0 }
    }

    #[inline]
    fn fraction_at(&self, bounds: Rectangle, cursor_x: f32) -> f32 {
        let pad = self.pad_x();
        let usable = (bounds.width - pad * 2.0).max(1.0);
        ((cursor_x - bounds.x - pad) / usable).clamp(0.0, 1.0)
    }
}

impl canvas::Program<Message> for InteractiveSeekBar {
    type State = SeekBarState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if !self.interactive {
            return None;
        }
        let inside = cursor.is_over(bounds);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if inside => {
                state.dragging = true;
                state.hovered = true;
                if let Some(pos) = cursor.position() {
                    let frac = self.fraction_at(bounds, pos.x);
                    state.hover_frac = Some(frac);
                    return Some(canvas::Action::publish(Message::SeekPreview(frac)).and_capture());
                }
                return Some(canvas::Action::request_redraw().and_capture());
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if state.dragging {
                    let frac = self.fraction_at(bounds, position.x);
                    state.hover_frac = Some(frac);
                    return Some(canvas::Action::publish(Message::SeekPreview(frac)).and_capture());
                }
                if inside {
                    state.hovered = true;
                    state.hover_frac = Some(self.fraction_at(bounds, position.x));
                    return Some(canvas::Action::request_redraw());
                } else if state.hovered {
                    state.hovered = false;
                    state.hover_frac = None;
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                if !state.dragging && state.hovered {
                    state.hovered = false;
                    state.hover_frac = None;
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.dragging => {
                state.dragging = false;
                state.hovered = inside;
                if !inside {
                    state.hover_frac = None;
                }
                return Some(canvas::Action::publish(Message::SeekCommit).and_capture());
            }
            _ => {}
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
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        let pad = self.pad_x();
        let usable = (w - pad * 2.0).max(1.0);
        if usable < 4.0 || h < 4.0 {
            return vec![frame.into_geometry()];
        }

        let active_ui = state.hovered || state.dragging;
        let is_mono = theme::is_monochrome_color(self.accent);
        let fill_color = if is_mono {
            if active_ui {
                palette::WHITE
            } else {
                Color::from_rgb(0.88, 0.88, 0.90)
            }
        } else if active_ui {
            palette::mix(self.accent, palette::WHITE, 0.16)
        } else {
            self.accent
        };
        let track_color = Color::from_rgba(1.0, 1.0, 1.0, if active_ui { 0.18 } else { 0.13 });
        let thumb_color = if is_mono {
            palette::WHITE
        } else {
            palette::mix(self.accent, palette::WHITE, 0.34)
        };

        let mid_y = h * 0.5;
        let frac = self.progress.clamp(0.0, 1.0);
        let split_x = pad + usable * frac;

        match self.style {
            SeekBarStyle::Classic => {
                let rail_h = if active_ui { 4.2 } else { 3.0 };
                let r = rail_h * 0.5;
                let bg = Path::rounded_rectangle(
                    Point::new(pad, mid_y - r),
                    Size::new(usable, rail_h),
                    r.into(),
                );
                frame.fill(&bg, track_color);

                // Subtle hover seek preview ghost segment
                if let Some(hf) = state.hover_frac
                    && active_ui
                    && hf > frac
                {
                    let hover_w = ((hf - frac) * usable).max(0.0);
                    let ghost = Path::rounded_rectangle(
                        Point::new(split_x, mid_y - r),
                        Size::new(hover_w, rail_h),
                        r.into(),
                    );
                    frame.fill(&ghost, Color::from_rgba(1.0, 1.0, 1.0, 0.14));
                }

                let played_w = (split_x - pad).max(0.0);
                if played_w > 0.5 {
                    let fg = Path::rounded_rectangle(
                        Point::new(pad, mid_y - r),
                        Size::new(played_w, rail_h),
                        r.into(),
                    );
                    frame.fill(&fg, fill_color);
                }

                if active_ui {
                    let thumb_r = if state.dragging { 6.0 } else { 5.2 };
                    let thumb = Path::circle(Point::new(split_x, mid_y), thumb_r);
                    frame.fill(&thumb, thumb_color);
                }
            }

            SeekBarStyle::Capsule => {
                let rail_h = if active_ui { 8.4 } else { 7.0 };
                let r = rail_h * 0.5;
                let bg = Path::rounded_rectangle(
                    Point::new(pad, mid_y - r),
                    Size::new(usable, rail_h),
                    r.into(),
                );
                frame.fill(&bg, Color::from_rgba(1.0, 1.0, 1.0, 0.085));
                frame.stroke(
                    &bg,
                    Stroke::default()
                        .with_width(1.0)
                        .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.13)),
                );

                let played_w = (split_x - pad).max(0.0);
                if played_w > 1.0 {
                    let fg = Path::rounded_rectangle(
                        Point::new(pad, mid_y - r),
                        Size::new(played_w.max(rail_h.min(usable)), rail_h),
                        r.into(),
                    );
                    frame.fill(&fg, fill_color);

                    // Crisp luminous inner specular pip at the progress tip
                    let tip_x = (pad + played_w - 3.5).max(pad + 2.0);
                    let tip = Path::rounded_rectangle(
                        Point::new(tip_x, mid_y - rail_h * 0.28),
                        Size::new(2.2, rail_h * 0.56),
                        1.1.into(),
                    );
                    frame.fill(
                        &tip,
                        palette::with_alpha(theme::accent_contrast_fg(fill_color), 0.45),
                    );
                }
            }

            SeekBarStyle::Wavy => {
                let unplayed_w = (pad + usable - split_x).max(0.0);
                if unplayed_w > 1.0 {
                    let right_h = 2.4;
                    let right_rail = Path::rounded_rectangle(
                        Point::new(split_x, mid_y - right_h * 0.5),
                        Size::new(unplayed_w, right_h),
                        (right_h * 0.5).into(),
                    );
                    frame.fill(&right_rail, track_color);
                }

                let played_w = (split_x - pad).max(0.0);
                if played_w > 1.0 {
                    // Gently flattens when paused; smoothly oscillates forward during playback.
                    let amp = if self.playing {
                        (3.1 + self.rms_energy * 1.1).min(h * 0.34)
                    } else if !self.interactive {
                        2.8
                    } else {
                        0.0
                    };
                    let freq = 0.24_f32;
                    let phase = self.wave_phase * 2.6;
                    let steps = ((played_w / 2.2).ceil() as usize).clamp(8, 220);

                    let wave_path = Path::new(|b| {
                        for i in 0..=steps {
                            let u = i as f32 / steps as f32;
                            let x = pad + u * played_w;
                            // Smooth taper near endpoints so wave joins thumb cleanly
                            let edge_in = (u * 8.0).clamp(0.0, 1.0);
                            let edge_out = ((1.0 - u) * 8.0).clamp(0.0, 1.0);
                            let env = edge_in.min(edge_out);
                            let y = mid_y + (x * freq - phase).sin() * amp * env;
                            if i == 0 {
                                b.move_to(Point::new(x, y));
                            } else {
                                b.line_to(Point::new(x, y));
                            }
                        }
                    });

                    frame.stroke(
                        &wave_path,
                        Stroke::default()
                            .with_width(if active_ui { 3.0 } else { 2.5 })
                            .with_color(fill_color),
                    );
                }

                // Vertical rounded bar thumb (Material You / Apple-inspired precision marker)
                let thumb_w = if state.dragging { 3.6 } else { 2.8 };
                let thumb_h = (if active_ui { 13.0_f32 } else { 10.5_f32 }).min(h - 2.0);
                let thumb = Path::rounded_rectangle(
                    Point::new(split_x - thumb_w * 0.5, mid_y - thumb_h * 0.5),
                    Size::new(thumb_w, thumb_h),
                    (thumb_w * 0.5).into(),
                );
                frame.fill(&thumb, thumb_color);
            }

            SeekBarStyle::Equalizer => {
                let bar_count = ((usable / 5.2).round() as usize).clamp(16, 76);
                let slot = usable / bar_count as f32;
                let bar_w = (slot * 0.56).clamp(1.8, 3.2);
                let max_h = (h - 3.0).clamp(6.0, 18.0);
                let min_h = (max_h * 0.20).max(2.4);

                for i in 0..bar_count {
                    let u = (i as f32 + 0.5) / bar_count as f32;
                    let x = pad + i as f32 * slot + (slot - bar_w) * 0.5;
                    let mut profile = deterministic_bar_height(self.track_seed, i, bar_count);

                    // Subtle living pulse right around the active playhead while playing
                    let dist = (u - frac).abs();
                    if self.playing && dist < 0.06 {
                        let local_boost = (1.0 - dist / 0.06) * self.rms_energy * 0.30;
                        profile = (profile + local_boost).clamp(0.15, 1.0);
                    }

                    let bar_h = (min_h + profile * (max_h - min_h)).clamp(min_h, max_h);
                    let y = mid_y - bar_h * 0.5;
                    let bar_color = if u <= frac {
                        fill_color
                    } else if let Some(hf) = state.hover_frac
                        && active_ui
                        && u <= hf
                    {
                        palette::with_alpha(fill_color, 0.42)
                    } else {
                        track_color
                    };

                    let rect = Path::rounded_rectangle(
                        Point::new(x, y),
                        Size::new(bar_w, bar_h),
                        (bar_w * 0.5).into(),
                    );
                    frame.fill(&rect, bar_color);
                }
            }

            SeekBarStyle::Segmented => {
                let seg_count = ((usable / 13.0).round() as usize).clamp(10, 32);
                let gap = 3.0_f32;
                let seg_w = ((usable - gap * (seg_count - 1) as f32) / seg_count as f32).max(2.0);
                let seg_h = if active_ui { 5.4 } else { 4.2 };
                let r = seg_h * 0.5;
                let exact_pos = frac * seg_count as f32;

                for i in 0..seg_count {
                    let x = pad + i as f32 * (seg_w + gap);
                    let y = mid_y - r;
                    let seg_fill = (exact_pos - i as f32).clamp(0.0, 1.0);

                    let bg = Path::rounded_rectangle(
                        Point::new(x, y),
                        Size::new(seg_w, seg_h),
                        r.into(),
                    );
                    frame.fill(&bg, track_color);

                    if seg_fill > 0.01 {
                        let fw = (seg_w * seg_fill).max(seg_h.min(seg_w));
                        let fg = Path::rounded_rectangle(
                            Point::new(x, y),
                            Size::new(fw.min(seg_w), seg_h),
                            r.into(),
                        );
                        frame.fill(&fg, fill_color);
                    }
                }
            }
        }

        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if !self.interactive {
            return mouse::Interaction::default();
        }
        if state.dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

/// Deterministic, musical-looking bar amplitude in `0.15..=1.0` for `SeekBarStyle::Equalizer`
/// derived from the current track's seed so every song displays a distinct, stable waveform profile.
fn deterministic_bar_height(seed: u64, index: usize, total: usize) -> f32 {
    let u = index as f32 / total.max(1) as f32;
    // Gentle intro / outro dynamic curve
    let macro_env = 0.45 + 0.55 * (u * std::f32::consts::PI).sin().powf(0.55);
    let mut h = seed.wrapping_add((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    let rand01 = ((h >> 40) as f32) / 16_777_216.0;
    let ripple = ((u * 13.0 + (seed % 17) as f32 * 0.4).sin() * 0.5 + 0.5) * 0.35;
    ((0.22 + rand01 * 0.55 + ripple) * macro_env).clamp(0.16, 1.0)
}
