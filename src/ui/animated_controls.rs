use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, Stroke};
use iced::widget::{container, stack};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::app::message::Message;
use crate::app::theme::{self, palette};
use crate::ui::animation_presets::lerp;

/// Fixed pixel widths for the topbar source filter pills (`Все`, `YouTube Music`, `SoundCloud`,
/// `Локальные`) so the sliding pill indicator knows exact `(x, width)` coordinates with zero jitter.
pub const SOURCE_PILL_WIDTHS: [f32; 4] = [48.0, 134.0, 112.0, 104.0];
pub const SOURCE_PILL_SPACING: f32 = 4.0;
pub const SOURCE_PILL_HEIGHT: f32 = 30.0;

/// Fixed pixel widths for Home "Моя волна" mood filter pills (`По вкусу`, `Бодрое`, `Спокойное`,
/// `Фокус`, `Новое`).
pub const WAVE_MOOD_PILL_WIDTHS: [f32; 5] = [86.0, 74.0, 96.0, 68.0, 68.0];
pub const WAVE_MOOD_PILL_SPACING: f32 = 4.0;
pub const WAVE_MOOD_PILL_HEIGHT: f32 = 28.0;

/// Computes exact `(x, width)` coordinates for item `index` in a variable-width horizontal pill bar.
pub fn variable_pill_slot(widths: &[f32], spacing: f32, index: usize) -> (f32, f32) {
    if widths.is_empty() {
        return (0.0, 0.0);
    }
    let idx = index.min(widths.len() - 1);
    let mut x = 0.0_f32;
    for w in &widths[..idx] {
        x += *w + spacing;
    }
    (x, widths[idx])
}

/// Computes the total horizontal width of a variable-width pill strip.
pub fn variable_pill_total_width(widths: &[f32], spacing: f32) -> f32 {
    if widths.is_empty() {
        return 0.0;
    }
    widths.iter().sum::<f32>() + spacing * (widths.len() - 1) as f32
}

/// Maps an inner horizontal coordinate `local_x` (`0.0..=total_width`) to the slot index whose
/// visual region contains it, splitting adjacent slots cleanly at the midpoint of each gap.
pub fn variable_pill_hit_index(widths: &[f32], spacing: f32, local_x: f32) -> usize {
    if widths.len() <= 1 {
        return 0;
    }
    let mut x = 0.0_f32;
    for (idx, &w) in widths.iter().enumerate() {
        let boundary = x + w + spacing * 0.5;
        if idx + 1 == widths.len() || local_x < boundary {
            return idx;
        }
        x += w + spacing;
    }
    widths.len() - 1
}

/// Continuously interpolates `(pill_x, pill_w, active_index)` as a slidebar thumb's center moves
/// to `center_x` across variable-width slots, keeping the thumb centered under `center_x` while
/// smoothly morphing its width and never overflowing `[0.0, total_width]`.
pub fn interpolate_variable_pill(widths: &[f32], spacing: f32, center_x: f32) -> (f32, f32, usize) {
    if widths.is_empty() {
        return (0.0, 0.0, 0);
    }
    if widths.len() == 1 {
        return (0.0, widths[0], 0);
    }

    let mut prev_x = 0.0_f32;
    let mut prev_w = widths[0];
    let mut prev_center = prev_w * 0.5;

    if center_x <= prev_center {
        return (prev_x, prev_w, 0);
    }

    for &next_w in &widths[1..] {
        let next_x = prev_x + prev_w + spacing;
        let next_center = next_x + next_w * 0.5;
        if center_x <= next_center {
            let span = (next_center - prev_center).max(0.0001);
            let t = ((center_x - prev_center) / span).clamp(0.0, 1.0);
            let pill_x = lerp(prev_x, next_x, t);
            let pill_w = lerp(prev_w, next_w, t);
            let active_idx = variable_pill_hit_index(widths, spacing, center_x);
            return (pill_x, pill_w, active_idx);
        }
        prev_x = next_x;
        prev_w = next_w;
        prev_center = next_center;
    }

    (prev_x, prev_w, widths.len() - 1)
}

// ============================================================================
// Smooth Animated Monochrome Toggle Switch (Zero Shadow, Tactile Press Stretch)
// ============================================================================

/// Renders a Quiet Precision animated pill toggle switch whose circular thumb smoothly glides
/// between Off (`progress = 0.0`) and On (`progress = 1.0`) with synchronized color transitions
/// and subtle tactile thumb elongation while pressed.
pub fn animated_toggle<'a>(
    progress: f32,
    value: bool,
    height: f32,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    let h = height.max(14.0);
    let w = (h * 1.9).round();
    Canvas::new(AnimatedToggleProgram {
        progress: progress.clamp(0.0, 1.0),
        value,
        on_toggle: Box::new(on_toggle),
    })
    .width(Length::Fixed(w))
    .height(Length::Fixed(h))
    .into()
}

#[derive(Default)]
struct ToggleCanvasState {
    hovered: bool,
    pressed: bool,
}

struct AnimatedToggleProgram<'a> {
    progress: f32,
    value: bool,
    on_toggle: Box<dyn Fn(bool) -> Message + 'a>,
}

impl canvas::Program<Message> for AnimatedToggleProgram<'_> {
    type State = ToggleCanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let inside = cursor.is_over(bounds);
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.hovered != inside {
                    state.hovered = inside;
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                if state.hovered || state.pressed {
                    state.hovered = false;
                    state.pressed = false;
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if inside => {
                state.pressed = true;
                return Some(canvas::Action::request_redraw().and_capture());
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                if inside {
                    let msg = (self.on_toggle)(!self.value);
                    return Some(canvas::Action::publish(msg).and_capture());
                }
                return Some(canvas::Action::request_redraw());
            }
            _ => {}
        }
        None
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        iced_theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        if w < 4.0 || h < 4.0 {
            return vec![frame.into_geometry()];
        }

        let t = self.progress;
        let radius = h * 0.5;
        let s = theme::surfaces_from_theme(iced_theme);
        let on_base = if s.is_monochrome {
            palette::PLAY_WHITE
        } else {
            s.accent
        };

        // Track fill smoothly shifts from muted graphite -> active monochrome or theme accent.
        let off_track = if state.hovered {
            Color::from_rgba(1.0, 1.0, 1.0, 0.17)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.12)
        };
        let on_track = if state.hovered {
            if s.is_monochrome {
                Color::WHITE
            } else {
                palette::mix(on_base, Color::WHITE, 0.12)
            }
        } else {
            on_base
        };
        let track_fill = lerp_color(off_track, on_track, t);

        let off_border = if state.hovered {
            Color::from_rgba(1.0, 1.0, 1.0, 0.28)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.20)
        };
        let on_border = if s.is_monochrome {
            Color::from_rgba(1.0, 1.0, 1.0, 0.94)
        } else {
            palette::mix(on_base, Color::WHITE, 0.22)
        };
        let border_color = lerp_color(off_border, on_border, t);

        let track_path = Path::rounded_rectangle(
            Point::new(0.5, 0.5),
            Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
            (radius - 0.5).max(1.0).into(),
        );
        frame.fill(&track_path, track_fill);
        frame.stroke(
            &track_path,
            Stroke::default().with_width(1.0).with_color(border_color),
        );

        // Circular thumb with subtle horizontal elongation while held down.
        let pad = (h * 0.14).clamp(2.2, 3.2);
        let thumb_d = (h - pad * 2.0).max(4.0);
        let stretch = if state.pressed {
            (thumb_d * 0.20).min(3.0)
        } else {
            0.0
        };
        let thumb_w = thumb_d + stretch;
        let travel = (w - pad * 2.0 - thumb_w).max(0.0);
        let thumb_x = pad + travel * t;
        let thumb_y = pad;

        let thumb_on_color = if s.is_monochrome {
            palette::BG_BASE
        } else {
            s.accent_fg
        };
        let thumb_color = lerp_color(
            if state.hovered {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SECONDARY
            },
            thumb_on_color,
            t,
        );

        let thumb_path = Path::rounded_rectangle(
            Point::new(thumb_x, thumb_y),
            Size::new(thumb_w, thumb_d),
            (thumb_d * 0.5).into(),
        );
        frame.fill(&thumb_path, thumb_color);

        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

// ============================================================================
// Smooth Sliding Pill Indicator (Variable-Width & Equal-Width Segmented Bars)
// ============================================================================

/// Interactive variable-width segmented slidebar supporting click-to-switch, grab-and-drag
/// sliding across slots with real-time width morphing, and mouse-wheel stepping.
///
/// Captures all left mouse & wheel interactions across the entire track capsule (including outer
/// padding and inter-slot gaps) so embedding inside a draggable frameless topbar never triggers
/// accidental window dragging.
#[allow(clippy::too_many_arguments)]
pub fn interactive_variable_slidebar<'a>(
    widths: &'static [f32],
    spacing: f32,
    active_index: usize,
    pill_x: f32,
    pill_w: f32,
    height: f32,
    padding: f32,
    on_select: impl Fn(usize) -> Message + 'a,
    on_drag: impl Fn(f32) -> Message + 'a,
    on_release: impl Fn(usize) -> Message + 'a,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let total_w = variable_pill_total_width(widths, spacing);
    let outer_w = total_w + padding * 2.0;
    let outer_h = height + padding * 2.0;

    let backdrop = Canvas::new(InteractiveVariableSlidebarProgram {
        widths,
        spacing,
        total_w,
        active_index,
        pill_x,
        pill_w,
        padding,
        on_select: Box::new(on_select),
        on_drag: Box::new(on_drag),
        on_release: Box::new(on_release),
    })
    .width(Length::Fixed(outer_w))
    .height(Length::Fixed(outer_h));

    let labels = container(content)
        .padding(padding)
        .width(Length::Fixed(outer_w))
        .height(Length::Fixed(outer_h))
        .align_y(Vertical::Center);

    stack![backdrop, labels]
        .width(Length::Fixed(outer_w))
        .height(Length::Fixed(outer_h))
        .into()
}

/// Layers a smoothly gliding & width-morphing capsule pill directly underneath a variable-width
/// button row (e.g. Home "Моя волна" mood filter pills).
pub fn variable_sliding_pill_bar<'a>(
    pill_x: f32,
    pill_w: f32,
    total_w: f32,
    height: f32,
    radius: f32,
    padding: u16,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let backdrop = Canvas::new(VariableSlidingPillProgram {
        pill_x,
        pill_w,
        radius,
        alpha: 1.0,
    })
    .width(Length::Fixed(total_w))
    .height(Length::Fixed(height));

    let layered = stack![
        backdrop,
        container(content)
            .width(Length::Fixed(total_w))
            .height(Length::Fixed(height))
            .align_y(Vertical::Center),
    ]
    .width(Length::Fixed(total_w))
    .height(Length::Fixed(height));

    container(layered)
        .padding(padding)
        .style(theme::sliding_pill_track_container(radius + padding as f32))
        .into()
}

/// Layers a smoothly gliding pill directly underneath an equal-width segmented tab row
/// (`FillPortion(1)` per item — works cleanly for both fixed-width and `Length::Fill` bars).
#[allow(clippy::too_many_arguments)]
pub fn equal_sliding_segmented_bar<'a>(
    active_pos: f32,
    count: usize,
    spacing: f32,
    width: Length,
    height: f32,
    pill_radius: f32,
    padding: u16,
    pill_alpha: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let backdrop = Canvas::new(EqualSlidingPillProgram {
        active_pos,
        count: count.max(1),
        spacing,
        radius: pill_radius,
        alpha: pill_alpha.clamp(0.0, 1.0),
    })
    .width(Length::Fill)
    .height(Length::Fixed(height));

    let layered = stack![
        backdrop,
        container(content)
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(height));

    container(layered)
        .width(width)
        .padding(padding)
        .style(theme::sliding_pill_track_container(
            pill_radius + padding as f32,
        ))
        .into()
}

#[derive(Default)]
struct InteractiveSlidebarState {
    hovered_bar: bool,
    hovered_index: Option<usize>,
    pressed: bool,
    dragging: bool,
    press_x: f32,
    grab_offset: f32,
    last_drag_center_x: f32,
}

struct InteractiveVariableSlidebarProgram<'a> {
    widths: &'static [f32],
    spacing: f32,
    total_w: f32,
    active_index: usize,
    pill_x: f32,
    pill_w: f32,
    padding: f32,
    on_select: Box<dyn Fn(usize) -> Message + 'a>,
    on_drag: Box<dyn Fn(f32) -> Message + 'a>,
    on_release: Box<dyn Fn(usize) -> Message + 'a>,
}

impl canvas::Program<Message> for InteractiveVariableSlidebarProgram<'_> {
    type State = InteractiveSlidebarState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if self.widths.is_empty() {
            return None;
        }
        let inside = cursor.is_over(bounds);

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if inside => {
                let pos = cursor.position_in(bounds)?;
                let local_x = (pos.x - self.padding).clamp(0.0, self.total_w);
                let hit_idx = variable_pill_hit_index(self.widths, self.spacing, local_x);
                let on_thumb = local_x >= self.pill_x && local_x <= self.pill_x + self.pill_w;

                state.pressed = true;
                state.press_x = local_x;
                state.hovered_bar = true;
                state.hovered_index = Some(hit_idx);

                if on_thumb {
                    let thumb_center = self.pill_x + self.pill_w * 0.5;
                    state.grab_offset = local_x - thumb_center;
                    state.last_drag_center_x = thumb_center;
                    state.dragging = true;
                    return Some(canvas::Action::request_redraw().and_capture());
                }

                state.grab_offset = 0.0;
                state.last_drag_center_x = local_x;
                state.dragging = false;
                return Some(canvas::Action::publish((self.on_select)(hit_idx)).and_capture());
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if state.pressed {
                    let local_x = (position.x - bounds.x - self.padding).clamp(0.0, self.total_w);
                    if !state.dragging && (local_x - state.press_x).abs() > 4.0 {
                        state.dragging = true;
                    }
                    if state.dragging {
                        let center_x = (local_x - state.grab_offset).clamp(0.0, self.total_w);
                        state.last_drag_center_x = center_x;
                        state.hovered_index =
                            Some(variable_pill_hit_index(self.widths, self.spacing, center_x));
                        return Some(
                            canvas::Action::publish((self.on_drag)(center_x)).and_capture(),
                        );
                    }
                    return Some(canvas::Action::request_redraw().and_capture());
                }

                if inside {
                    if let Some(pos) = cursor.position_in(bounds) {
                        let local_x = (pos.x - self.padding).clamp(0.0, self.total_w);
                        let hit = Some(variable_pill_hit_index(self.widths, self.spacing, local_x));
                        if state.hovered_index != hit || !state.hovered_bar {
                            state.hovered_bar = true;
                            state.hovered_index = hit;
                            return Some(canvas::Action::request_redraw());
                        }
                    }
                } else if state.hovered_bar || state.hovered_index.is_some() {
                    state.hovered_bar = false;
                    state.hovered_index = None;
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                if !state.pressed && (state.hovered_bar || state.hovered_index.is_some()) {
                    state.hovered_bar = false;
                    state.hovered_index = None;
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                let was_dragging = state.dragging;
                state.pressed = false;
                state.dragging = false;

                if let Some(pos) = cursor.position_in(bounds) {
                    let local_x = (pos.x - self.padding).clamp(0.0, self.total_w);
                    state.hovered_bar = true;
                    state.hovered_index =
                        Some(variable_pill_hit_index(self.widths, self.spacing, local_x));
                } else {
                    state.hovered_bar = false;
                    state.hovered_index = None;
                }

                if was_dragging {
                    let final_idx = variable_pill_hit_index(
                        self.widths,
                        self.spacing,
                        state.last_drag_center_x,
                    );
                    return Some(
                        canvas::Action::publish((self.on_release)(final_idx)).and_capture(),
                    );
                }
                return Some(canvas::Action::request_redraw().and_capture());
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if inside && !state.pressed => {
                let step: i32 = match delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        let v = if x.abs() > y.abs() { -x } else { -y };
                        if v > 0.05 {
                            1
                        } else if v < -0.05 {
                            -1
                        } else {
                            0
                        }
                    }
                    mouse::ScrollDelta::Pixels { x, y } => {
                        let v = if x.abs() > y.abs() { -x } else { -y };
                        if v > 6.0 {
                            1
                        } else if v < -6.0 {
                            -1
                        } else {
                            0
                        }
                    }
                };
                if step != 0 {
                    let max_idx = self.widths.len().saturating_sub(1) as i32;
                    let next = (self.active_index as i32 + step).clamp(0, max_idx) as usize;
                    if next != self.active_index {
                        return Some(canvas::Action::publish((self.on_select)(next)).and_capture());
                    }
                    return Some(canvas::Action::request_redraw().and_capture());
                }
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
        let pad = self.padding;
        let inner_w = (w - pad * 2.0).max(0.0);
        let inner_h = (h - pad * 2.0).max(0.0);
        if inner_w <= 4.0 || inner_h <= 2.0 {
            return vec![frame.into_geometry()];
        }

        // 1. Sleek matte graphite capsule rail — unmistakably visible on `#09090B` topbar.
        let track_radius = (h * 0.5).max(1.0);
        let track_fill = if state.dragging {
            Color::from_rgb(22.0 / 255.0, 22.0 / 255.0, 26.0 / 255.0)
        } else {
            Color::from_rgb(19.0 / 255.0, 19.0 / 255.0, 22.0 / 255.0)
        };
        let track_border = if state.dragging {
            Color::from_rgba(1.0, 1.0, 1.0, 0.19)
        } else if state.hovered_bar {
            Color::from_rgba(1.0, 1.0, 1.0, 0.145)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.105)
        };
        let track_path = Path::rounded_rectangle(
            Point::new(0.5, 0.5),
            Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
            (track_radius - 0.5).max(1.0).into(),
        );
        frame.fill(&track_path, track_fill);
        frame.stroke(
            &track_path,
            Stroke::default().with_width(1.0).with_color(track_border),
        );

        let thumb_w = self.pill_w.min(inner_w).max(0.0);
        let thumb_x = self.pill_x.clamp(0.0, (inner_w - thumb_w).max(0.0));
        let inner_radius = inner_h * 0.5;

        // 2. Subtle hairline stop ticks between inactive segments that smoothly vanish under
        //    the gliding thumb or hovered slot.
        let mut cursor_x = 0.0_f32;
        for (idx, &slot_w) in self.widths.iter().enumerate() {
            if idx + 1 < self.widths.len() {
                let div_x = cursor_x + slot_w + self.spacing * 0.5;
                let hovered_adjacent = !state.dragging
                    && matches!(state.hovered_index, Some(h_idx) if h_idx == idx || h_idx == idx + 1);
                let dist_to_thumb = if div_x < thumb_x {
                    thumb_x - div_x
                } else if div_x > thumb_x + thumb_w {
                    div_x - (thumb_x + thumb_w)
                } else {
                    0.0
                };
                let fade = ((dist_to_thumb - 1.0) / 10.0).clamp(0.0, 1.0);
                if !hovered_adjacent && fade > 0.05 {
                    let tick_h = (inner_h * 0.42).clamp(8.0, 13.0);
                    let tick_y = pad + (inner_h - tick_h) * 0.5;
                    let gx = (pad + div_x).round() + 0.5;
                    let tick = Path::line(Point::new(gx, tick_y), Point::new(gx, tick_y + tick_h));
                    frame.stroke(
                        &tick,
                        Stroke::default()
                            .with_width(1.0)
                            .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.08 * fade)),
                    );
                }
            }
            cursor_x += slot_w + self.spacing;
        }

        // 3. Soft hover pill on inactive segments when pointing (hidden while dragging).
        if !state.dragging
            && let Some(h_idx) = state.hovered_index
            && h_idx != self.active_index
            && h_idx < self.widths.len()
        {
            let (hx, hw) = variable_pill_slot(self.widths, self.spacing, h_idx);
            let hover_path = Path::rounded_rectangle(
                Point::new(pad + hx + 0.5, pad + 0.5),
                Size::new((hw - 1.0).max(1.0), (inner_h - 1.0).max(1.0)),
                (inner_radius - 0.5).max(1.0).into(),
            );
            frame.fill(&hover_path, Color::from_rgba(1.0, 1.0, 1.0, 0.055));
        }

        // 4. Tactile gliding & width-morphing slider thumb capsule.
        if thumb_w > 2.0 {
            draw_slidebar_thumb(
                &mut frame,
                pad + thumb_x,
                pad,
                thumb_w,
                inner_h,
                inner_radius,
                state.dragging,
            );
        }

        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.dragging {
            return mouse::Interaction::Grabbing;
        }
        if let Some(pos) = cursor.position_in(bounds) {
            let local_x = pos.x - self.padding;
            if local_x >= self.pill_x && local_x <= self.pill_x + self.pill_w {
                mouse::Interaction::Grab
            } else {
                mouse::Interaction::Pointer
            }
        } else {
            mouse::Interaction::default()
        }
    }
}

struct VariableSlidingPillProgram {
    pill_x: f32,
    pill_w: f32,
    radius: f32,
    alpha: f32,
}

impl canvas::Program<Message> for VariableSlidingPillProgram {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        if self.alpha <= 0.01 || self.pill_w <= 2.0 || bounds.height <= 2.0 {
            return vec![frame.into_geometry()];
        }
        draw_glass_pill(
            &mut frame,
            self.pill_x
                .clamp(0.0, (bounds.width - self.pill_w).max(0.0)),
            0.0,
            self.pill_w.min(bounds.width),
            bounds.height,
            self.radius,
            self.alpha,
        );
        vec![frame.into_geometry()]
    }
}

struct EqualSlidingPillProgram {
    active_pos: f32,
    count: usize,
    spacing: f32,
    radius: f32,
    alpha: f32,
}

impl canvas::Program<Message> for EqualSlidingPillProgram {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        if self.alpha <= 0.01 || self.count == 0 || bounds.width <= 4.0 || bounds.height <= 2.0 {
            return vec![frame.into_geometry()];
        }
        let total_gaps = self.spacing * self.count.saturating_sub(1) as f32;
        let slot_w = ((bounds.width - total_gaps) / self.count as f32).max(2.0);
        let max_idx = self.count.saturating_sub(1) as f32;
        let pos = self.active_pos.clamp(0.0, max_idx);
        let x = pos * (slot_w + self.spacing);
        draw_glass_pill(
            &mut frame,
            x,
            0.0,
            slot_w,
            bounds.height,
            self.radius,
            self.alpha,
        );
        vec![frame.into_geometry()]
    }
}

fn draw_slidebar_thumb(
    frame: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    dragging: bool,
) {
    let r = radius.min(h * 0.5).min(w * 0.5);
    let fill = if dragging {
        Color::from_rgba(1.0, 1.0, 1.0, 0.19)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.145)
    };
    let border = if dragging {
        Color::from_rgba(1.0, 1.0, 1.0, 0.36)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.24)
    };
    let top_highlight = if dragging {
        Color::from_rgba(1.0, 1.0, 1.0, 0.15)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.09)
    };

    let path = Path::rounded_rectangle(
        Point::new(x + 0.5, y + 0.5),
        Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
        (r - 0.5).max(1.0).into(),
    );
    frame.fill(&path, fill);
    frame.stroke(&path, Stroke::default().with_width(1.0).with_color(border));

    if w > 12.0 && h > 10.0 {
        let inset_w = (w - r.max(6.0) * 1.4).max(2.0);
        let inset_x = x + (w - inset_w) * 0.5;
        let glint = Path::line(
            Point::new(inset_x, y + 1.5),
            Point::new(inset_x + inset_w, y + 1.5),
        );
        frame.stroke(
            &glint,
            Stroke::default().with_width(1.0).with_color(top_highlight),
        );
    }
}

fn draw_glass_pill(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, radius: f32, alpha: f32) {
    let r = radius.min(h * 0.5).min(w * 0.5);
    let fill = Color::from_rgba(1.0, 1.0, 1.0, 0.13 * alpha);
    let border = Color::from_rgba(1.0, 1.0, 1.0, 0.20 * alpha);
    let top_highlight = Color::from_rgba(1.0, 1.0, 1.0, 0.06 * alpha);

    let path = Path::rounded_rectangle(
        Point::new(x + 0.5, y + 0.5),
        Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
        (r - 0.5).max(1.0).into(),
    );
    frame.fill(&path, fill);
    frame.stroke(&path, Stroke::default().with_width(1.0).with_color(border));

    // Subtle crisp inner highlight across the upper edge for refined tactile depth (zero Shadow).
    if w > 12.0 && h > 10.0 {
        let inset_w = (w - r.max(6.0) * 1.4).max(2.0);
        let inset_x = x + (w - inset_w) * 0.5;
        let glint = Path::line(
            Point::new(inset_x, y + 1.5),
            Point::new(inset_x + inset_w, y + 1.5),
        );
        frame.stroke(
            &glint,
            Stroke::default().with_width(1.0).with_color(top_highlight),
        );
    }
}

/// Helper mapping any `bool` to `0.0` or `1.0` for smooth toggle interpolation.
pub const fn bool_target(value: bool) -> f32 {
    if value { 1.0 } else { 0.0 }
}

/// Smoothness check for toggle progress convergence.
pub fn toggle_is_moving(current: f32, target: bool) -> bool {
    (current - bool_target(target)).abs() > 0.002
}

/// Smooth exponential approach step specialized for crisp 160ms monochrome toggle switches.
pub fn step_toggle(current: f32, target: bool, dt: f32) -> f32 {
    let tgt = bool_target(target);
    let diff = tgt - current;
    if diff.abs() <= 0.002 {
        tgt
    } else {
        let factor = 1.0 - (-20.0 * dt.max(0.0)).exp();
        (current + diff * factor).clamp(0.0, 1.0)
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let f = t.clamp(0.0, 1.0);
    Color::from_rgba(
        lerp(a.r, b.r, f),
        lerp(a.g, b.g, f),
        lerp(a.b, b.b, f),
        lerp(a.a, b.a, f),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_pill_hit_index_splits_at_gap_midpoints() {
        // Slots: [0..48], [52..186], [190..302], [306..410] with midpoints at 50, 188, 304.
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, -10.0),
            0
        );
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 49.9),
            0
        );
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 50.1),
            1
        );
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 187.9),
            1
        );
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 188.1),
            2
        );
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 303.9),
            2
        );
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 304.1),
            3
        );
        assert_eq!(
            variable_pill_hit_index(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 999.0),
            3
        );
    }

    #[test]
    fn interpolate_variable_pill_tracks_center_and_stays_in_bounds() {
        let total = variable_pill_total_width(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING);

        // Left clamp -> exact slot 0
        let (x0, w0, idx0) =
            interpolate_variable_pill(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 0.0);
        assert_eq!((x0, w0, idx0), (0.0, 48.0, 0));

        // Right clamp -> exact slot 3
        let (x3, w3, idx3) =
            interpolate_variable_pill(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, total + 50.0);
        assert!((x3 - 306.0).abs() < 0.01);
        assert!((w3 - 104.0).abs() < 0.01);
        assert_eq!(idx3, 3);

        // Continuous sweep: thumb center matches target center and never overflows [0, total]
        for step in 24..=358 {
            let cx = step as f32;
            let (px, pw, idx) =
                interpolate_variable_pill(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, cx);
            assert!(px >= -0.001, "pill left overflow at {cx}: {px}");
            assert!(
                px + pw <= total + 0.001,
                "pill right overflow at {cx}: {} > {total}",
                px + pw
            );
            assert!(
                ((px + pw * 0.5) - cx).abs() < 0.01,
                "thumb center drifted at {cx}: got {}",
                px + pw * 0.5
            );
            assert!(idx < SOURCE_PILL_WIDTHS.len());
        }
    }
}
