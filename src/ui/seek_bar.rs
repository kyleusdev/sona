use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::app::message::Message;
use crate::app::theme::{self, palette};
use crate::storage::config::SeekBarStyle;
use crate::ui::animation_presets::lerp;

/// Interactive multi-style playback seek bar supporting 5 Quiet Precision designs:
/// - `Classic` (slim precision line + smooth glowing hover thumb)
/// - `Capsule` (glass rounded pill rail with luminous edge highlight)
/// - `Wavy` (flowing sinusoidal liquid wave that smoothly flattens when paused)
/// - `Equalizer` (deterministic per-track waveform bars with live energy pulse + magnetic hover lift)
/// - `Segmented` (discrete micro-capsules with fractional active fill + hover preview)
///
/// Clicking or dragging anywhere along the rail emits `Message::SeekPreview(0.0..=1.0)` in real
/// time and `Message::SeekCommit` on release with zero lag.
#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    progress: f32,
    style: SeekBarStyle,
    accent: Color,
    wave_phase: f32,
    play_blend: f32,
    hover_t: f32,
    rms_energy: f32,
    track_seed: u64,
    height: f32,
) -> Element<'a, Message> {
    Canvas::new(InteractiveSeekBar {
        progress: progress.clamp(0.0, 1.0),
        style,
        accent,
        wave_phase,
        play_blend: play_blend.clamp(0.0, 1.0),
        hover_t: hover_t.clamp(0.0, 1.0),
        preview_hover_frac: None,
        rms_energy: rms_energy.clamp(0.0, 1.0),
        track_seed,
        interactive: true,
    })
    .width(Length::Fill)
    .height(Length::Fixed(height.max(16.0)))
    .into()
}

/// Interactive-feeling live preview of any [`SeekBarStyle`] rendered inside Settings cards.
/// Hovering a card smoothly wakes up a live animated demonstration (`hover_t: 0.0..=1.0`,
/// `demo_phase`) so the user immediately sees how each bar flows, pulses, and responds in motion.
pub fn preview<'a>(
    style: SeekBarStyle,
    accent: Color,
    hover_t: f32,
    demo_phase: f32,
    wave_phase: f32,
    playing: bool,
) -> Element<'a, Message> {
    let ht = hover_t.clamp(0.0, 1.0);
    // Smoothly sweep progress out of resting 0.62 when hovered so every style demonstrates motion.
    let sweep = 0.56 + 0.30 * (demo_phase * 1.25 - 0.35).sin();
    let progress = lerp(0.62, sweep, ht);
    let combined_phase = wave_phase + demo_phase * 1.55;
    let demo_play_blend = lerp(if playing { 0.85 } else { 0.55 }, 1.0, ht);
    let demo_rms = lerp(
        if playing { 0.38 } else { 0.08 },
        0.52 + 0.34 * (demo_phase * 3.1).sin().abs(),
        ht,
    );
    let preview_hover_frac = (ht > 0.05).then_some((progress + 0.14).min(0.95));

    Canvas::new(InteractiveSeekBar {
        progress,
        style,
        accent,
        wave_phase: combined_phase,
        play_blend: demo_play_blend,
        hover_t: ht,
        preview_hover_frac,
        rms_energy: demo_rms,
        track_seed: 0x504E_415F_5345_454B,
        interactive: false,
    })
    .width(Length::Fill)
    .height(Length::Fixed(24.0))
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
    play_blend: f32,
    hover_t: f32,
    preview_hover_frac: Option<f32>,
    rms_energy: f32,
    track_seed: u64,
    interactive: bool,
}

impl InteractiveSeekBar {
    #[inline]
    fn pad_x(&self) -> f32 {
        if self.interactive { 6.0 } else { 3.0 }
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
                return Some(
                    canvas::Action::publish(Message::SeekBarHoverChanged(true)).and_capture(),
                );
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if state.dragging {
                    let frac = self.fraction_at(bounds, position.x);
                    state.hover_frac = Some(frac);
                    return Some(canvas::Action::publish(Message::SeekPreview(frac)).and_capture());
                }
                if inside {
                    let was_hovered = state.hovered;
                    state.hovered = true;
                    state.hover_frac = Some(self.fraction_at(bounds, position.x));
                    if !was_hovered {
                        return Some(canvas::Action::publish(Message::SeekBarHoverChanged(true)));
                    }
                    return Some(canvas::Action::request_redraw());
                } else if state.hovered {
                    state.hovered = false;
                    state.hover_frac = None;
                    return Some(canvas::Action::publish(Message::SeekBarHoverChanged(false)));
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                if !state.dragging && state.hovered {
                    state.hovered = false;
                    state.hover_frac = None;
                    return Some(canvas::Action::publish(Message::SeekBarHoverChanged(false)));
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

        let hover_t = if self.interactive {
            if state.dragging {
                1.0
            } else {
                self.hover_t.max(if state.hovered { 0.15 } else { 0.0 })
            }
        } else {
            self.hover_t
        };
        let drag_t = if self.interactive && state.dragging {
            1.0_f32
        } else {
            0.0_f32
        };
        let effective_hover_frac = if self.interactive {
            state.hover_frac
        } else {
            self.preview_hover_frac
        };

        let is_mono = theme::is_monochrome_color(self.accent);
        let fill_color = if is_mono {
            palette::mix(Color::from_rgb(0.88, 0.88, 0.90), palette::WHITE, hover_t)
        } else {
            palette::mix(self.accent, palette::WHITE, 0.16 * hover_t)
        };
        let track_color = Color::from_rgba(1.0, 1.0, 1.0, lerp(0.13, 0.20, hover_t));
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
                let rail_h = lerp(3.0, 4.6, hover_t);
                let r = rail_h * 0.5;
                let bg = Path::rounded_rectangle(
                    Point::new(pad, mid_y - r),
                    Size::new(usable, rail_h),
                    r.into(),
                );
                frame.fill(&bg, track_color);

                // Smooth hover seek preview ghost segment
                if let Some(hf) = effective_hover_frac
                    && hover_t > 0.02
                    && hf > frac
                {
                    let hover_w = ((hf - frac) * usable).max(0.0);
                    let ghost = Path::rounded_rectangle(
                        Point::new(split_x, mid_y - r),
                        Size::new(hover_w, rail_h),
                        r.into(),
                    );
                    frame.fill(&ghost, Color::from_rgba(1.0, 1.0, 1.0, 0.15 * hover_t));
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

                if hover_t > 0.02 {
                    let thumb_r = lerp(0.0, 5.2, hover_t) + drag_t * 1.1;
                    // Soft luminous halo behind thumb on hover/drag
                    let halo = Path::circle(Point::new(split_x, mid_y), thumb_r + 3.4 * hover_t);
                    frame.fill(
                        &halo,
                        palette::with_alpha(thumb_color, 0.16 * hover_t + 0.06 * drag_t),
                    );
                    let thumb = Path::circle(Point::new(split_x, mid_y), thumb_r);
                    frame.fill(&thumb, palette::with_alpha(thumb_color, hover_t));
                }
            }

            SeekBarStyle::Capsule => {
                let rail_h = lerp(7.0, 8.8, hover_t);
                let r = rail_h * 0.5;
                let bg = Path::rounded_rectangle(
                    Point::new(pad, mid_y - r),
                    Size::new(usable, rail_h),
                    r.into(),
                );
                frame.fill(
                    &bg,
                    Color::from_rgba(1.0, 1.0, 1.0, lerp(0.085, 0.125, hover_t)),
                );
                frame.stroke(
                    &bg,
                    Stroke::default()
                        .with_width(1.0)
                        .with_color(Color::from_rgba(1.0, 1.0, 1.0, lerp(0.13, 0.24, hover_t))),
                );

                if let Some(hf) = effective_hover_frac
                    && hover_t > 0.02
                    && hf > frac
                {
                    let hover_w = ((hf - frac) * usable).max(0.0);
                    let ghost = Path::rounded_rectangle(
                        Point::new(split_x, mid_y - r),
                        Size::new(hover_w, rail_h),
                        r.into(),
                    );
                    frame.fill(&ghost, Color::from_rgba(1.0, 1.0, 1.0, 0.11 * hover_t));
                }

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
                        Size::new(2.2 + hover_t * 0.6, rail_h * 0.56),
                        1.2.into(),
                    );
                    frame.fill(
                        &tip,
                        palette::with_alpha(
                            theme::accent_contrast_fg(fill_color),
                            lerp(0.42, 0.68, hover_t),
                        ),
                    );
                }
            }

            SeekBarStyle::Wavy => {
                let unplayed_w = (pad + usable - split_x).max(0.0);
                if unplayed_w > 1.0 {
                    let right_h = lerp(2.4, 3.0, hover_t);
                    let right_rail = Path::rounded_rectangle(
                        Point::new(split_x, mid_y - right_h * 0.5),
                        Size::new(unplayed_w, right_h),
                        (right_h * 0.5).into(),
                    );
                    frame.fill(&right_rail, track_color);

                    if let Some(hf) = effective_hover_frac
                        && hover_t > 0.02
                        && hf > frac
                    {
                        let hover_w = ((hf - frac) * usable).max(0.0);
                        let ghost = Path::rounded_rectangle(
                            Point::new(split_x, mid_y - right_h * 0.5),
                            Size::new(hover_w, right_h),
                            (right_h * 0.5).into(),
                        );
                        frame.fill(&ghost, Color::from_rgba(1.0, 1.0, 1.0, 0.16 * hover_t));
                    }
                }

                let played_w = (split_x - pad).max(0.0);
                if played_w > 1.0 {
                    // Fluid Material-inspired sinusoidal wave:
                    // - Smooth broader wavelength (~38px, freq = 0.165) instead of cramped zig-zags
                    // - Lively unmistakable forward liquid flow (phase = wave_phase * 5.2 -> ~31 px/s)
                    // - Fixed-pixel endpoint taper (8px left, 10px before thumb) so the wave stays
                    //   full-amplitude across the entire bar at any song progress
                    // - Smooth `play_blend` morph so pause/play flattens & ripples gracefully.
                    let base_amp = (3.4 + self.rms_energy * 1.15 + hover_t * 0.55).min(h * 0.36);
                    let amp = base_amp * self.play_blend;
                    let freq = if self.interactive {
                        0.165_f32
                    } else {
                        0.22_f32
                    };
                    let phase = self.wave_phase * 5.2;
                    let steps = ((played_w / 1.5).ceil() as usize).clamp(12, 420);

                    let wave_path = Path::new(|b| {
                        for i in 0..=steps {
                            let u = i as f32 / steps as f32;
                            let x = pad + u * played_w;
                            let dist_left = x - pad;
                            let dist_right = split_x - x;
                            let env = (dist_left / 8.0)
                                .clamp(0.0, 1.0)
                                .min((dist_right / 10.0).clamp(0.0, 1.0));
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
                            .with_width(lerp(2.6, 3.2, hover_t))
                            .with_color(fill_color)
                            .with_line_cap(LineCap::Round)
                            .with_line_join(LineJoin::Round),
                    );
                }

                // Vertical rounded bar thumb with smooth hover expansion & soft glow
                let thumb_w = lerp(2.8, 3.4, hover_t) + drag_t * 0.5;
                let thumb_h = (lerp(10.5, 13.6, hover_t) + drag_t * 1.4).min(h - 2.0);
                if hover_t > 0.04 {
                    let glow = Path::rounded_rectangle(
                        Point::new(split_x - thumb_w * 0.5 - 2.2, mid_y - thumb_h * 0.5 - 1.5),
                        Size::new(thumb_w + 4.4, thumb_h + 3.0),
                        ((thumb_w + 4.4) * 0.5).into(),
                    );
                    frame.fill(&glow, palette::with_alpha(thumb_color, 0.14 * hover_t));
                }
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

                    // Subtle living wave right around the active playhead while playing
                    let dist = (u - frac).abs();
                    if self.play_blend > 0.02 && dist < 0.08 {
                        let ripple = ((self.wave_phase * 4.5 + i as f32 * 0.7).sin() * 0.5 + 0.5)
                            * 0.18
                            + self.rms_energy * 0.28;
                        let local_boost = (1.0 - dist / 0.08) * ripple * self.play_blend;
                        profile = (profile + local_boost).clamp(0.15, 1.0);
                    }

                    // Magnetic gentle lift around hovered cursor position
                    if let Some(hf) = effective_hover_frac
                        && hover_t > 0.02
                    {
                        let hdist = (u - hf).abs();
                        if hdist < 0.09 {
                            let lift = (-((hdist / 0.045).powi(2))).exp() * 0.26 * hover_t;
                            profile = (profile + lift).clamp(0.15, 1.0);
                        }
                    }

                    let bar_h = (min_h + profile * (max_h - min_h)).clamp(min_h, max_h);
                    let y = mid_y - bar_h * 0.5;
                    let bar_color = if u <= frac {
                        fill_color
                    } else if let Some(hf) = effective_hover_frac
                        && hover_t > 0.02
                        && u <= hf
                    {
                        palette::with_alpha(fill_color, 0.42 * hover_t + 0.13 * (1.0 - hover_t))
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
                let base_h = lerp(4.2, 5.6, hover_t);
                let exact_pos = frac * seg_count as f32;
                let hover_pos = effective_hover_frac.map(|hf| hf * seg_count as f32);

                for i in 0..seg_count {
                    let x = pad + i as f32 * (seg_w + gap);
                    let seg_fill = (exact_pos - i as f32).clamp(0.0, 1.0);
                    let is_hovered_seg = hover_pos
                        .is_some_and(|hp| (hp - (i as f32 + 0.5)).abs() < 0.75 && hover_t > 0.02);
                    let seg_h = if is_hovered_seg {
                        base_h + 1.2 * hover_t
                    } else {
                        base_h
                    };
                    let r = seg_h * 0.5;
                    let y = mid_y - r;

                    let bg = Path::rounded_rectangle(
                        Point::new(x, y),
                        Size::new(seg_w, seg_h),
                        r.into(),
                    );
                    frame.fill(&bg, track_color);

                    if let Some(hp) = hover_pos
                        && hover_t > 0.02
                        && (i as f32) < hp
                        && seg_fill < 0.99
                    {
                        let hfill = (hp - i as f32).clamp(0.0, 1.0);
                        let hw = (seg_w * hfill).max(seg_h.min(seg_w));
                        let ghost = Path::rounded_rectangle(
                            Point::new(x, y),
                            Size::new(hw.min(seg_w), seg_h),
                            r.into(),
                        );
                        frame.fill(&ghost, Color::from_rgba(1.0, 1.0, 1.0, 0.16 * hover_t));
                    }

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
