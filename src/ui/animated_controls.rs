use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::widget::{container, space, stack, text};
use iced::{Background, Color, Element, Length, Padding, Point, Rectangle, Renderer, Size, Theme};

use crate::app::message::Message;
use crate::app::theme::{self, typo};
use crate::ui::animation_presets::{fade_color, lerp};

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

/// Maps an inner horizontal coordinate `local_x` (`0.0..=inner_w`) to the slot index in an
/// equal-width segmented slidebar, splitting adjacent slots cleanly at the midpoint of each gap.
pub fn equal_pill_hit_index(count: usize, inner_w: f32, spacing: f32, local_x: f32) -> usize {
    if count <= 1 || inner_w <= 0.0 {
        return 0;
    }
    let total_gaps = spacing * (count - 1) as f32;
    let slot_w = ((inner_w - total_gaps) / count as f32).max(1.0);
    let stride = slot_w + spacing;
    let idx = ((local_x.clamp(0.0, inner_w) + spacing * 0.5) / stride).floor() as isize;
    idx.clamp(0, (count - 1) as isize) as usize
}

/// Maps a continuous thumb center coordinate `center_x` (`0.0..=inner_w`) to a continuous
/// slot position (`0.0..=(count - 1) as f32`) and nearest active slot index without overflowing.
pub fn equal_pill_drag_pos(
    count: usize,
    inner_w: f32,
    spacing: f32,
    center_x: f32,
) -> (f32, usize) {
    if count <= 1 || inner_w <= 0.0 {
        return (0.0, 0);
    }
    let total_gaps = spacing * (count - 1) as f32;
    let slot_w = ((inner_w - total_gaps) / count as f32).max(1.0);
    let stride = slot_w + spacing;
    let max_idx = (count - 1) as f32;
    let clamped_center = center_x.clamp(slot_w * 0.5, (inner_w - slot_w * 0.5).max(slot_w * 0.5));
    let pos = ((clamped_center - slot_w * 0.5) / stride).clamp(0.0, max_idx);
    let idx = pos.round().clamp(0.0, max_idx) as usize;
    (pos, idx)
}

/// Non-interactive centered text label slot placed above an `interactive_equal_slidebar` canvas
/// so all pointer press, drag, hover, and wheel events pass straight through to the slidebar.
pub fn slidebar_label<'a>(
    label: impl text::IntoFragment<'a>,
    active: bool,
    size: f32,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    container(
        text(label)
            .size(size)
            .font(if active {
                typo::semibold()
            } else {
                typo::regular()
            })
            .color(if active { tk.text } else { tk.muted }),
    )
    .width(Length::FillPortion(1))
    .height(Length::Fill)
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .into()
}

// ============================================================================
// Smooth Animated Disclosures, Rotating Chevrons & Fade-Slide Transitions
// ============================================================================

/// Vector disclosure chevron that smoothly rotates `0°` (`›`, closed) to `90°` (`∨`, open)
/// while softly brightening its stroke as `progress` eases `0.0 -> 1.0`.
pub fn animated_chevron<'a>(progress: f32, size: f32, color: Color) -> Element<'a, Message> {
    let s = size.max(8.0);
    Canvas::new(AnimatedChevronProgram {
        progress: progress.clamp(0.0, 1.0),
        color,
    })
    .width(Length::Fixed(s))
    .height(Length::Fixed(s))
    .into()
}

struct AnimatedChevronProgram {
    progress: f32,
    color: Color,
}

impl canvas::Program<Message> for AnimatedChevronProgram {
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
        let cx = bounds.width * 0.5;
        let cy = bounds.height * 0.5;
        let scale = bounds.width.min(bounds.height) / 24.0;
        let angle = self.progress * std::f32::consts::FRAC_PI_2;
        let (sin_a, cos_a) = angle.sin_cos();

        let rot = |dx: f32, dy: f32| -> Point {
            let sx = dx * scale;
            let sy = dy * scale;
            Point::new(cx + sx * cos_a - sy * sin_a, cy + sx * sin_a + sy * cos_a)
        };

        let p0 = rot(-2.5, -5.5);
        let p1 = rot(3.0, 0.0);
        let p2 = rot(-2.5, 5.5);

        let path = Path::new(|b| {
            b.move_to(p0);
            b.line_to(p1);
            b.line_to(p2);
        });

        let tk = theme::active_tokens();
        let stroke_color = theme::mix(self.color, tk.text, self.progress * 0.45);
        frame.stroke(
            &path,
            Stroke::default()
                .with_width((1.7 * scale).max(1.2))
                .with_color(stroke_color)
                .with_line_cap(LineCap::Round)
                .with_line_join(LineJoin::Round),
        );

        vec![frame.into_geometry()]
    }
}

/// Smooth clipped height-unfold + fade-in drawer for collapsible sections (`Дополнительно`,
/// manual cookies, context menu playlists, room drawers, LRC import).
///
/// Once fully open (`progress >= 0.995`), switches cleanly to unconstrained `Length::Shrink` so
/// dynamic/wrapped content is never clipped.
pub fn animated_collapse<'a>(
    progress: f32,
    expanded_height: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.01 {
        return container(space::horizontal())
            .width(Length::Fill)
            .height(Length::Fixed(0.0))
            .into();
    }
    if p >= 0.995 {
        return container(content).width(Length::Fill).into();
    }

    let current_h = (expanded_height.max(24.0) * p).max(1.0);
    let slide_top = (1.0 - p) * 5.0;
    let veil_alpha = (1.0 - p).powf(1.35) * 0.92;

    let body = container(content)
        .padding(Padding {
            top: slide_top,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(Length::Fill);

    let veil = container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |t| {
            let s = theme::surfaces_from_theme(t);
            container::Style {
                background: Some(Background::Color(fade_color(s.bg_base, veil_alpha))),
                ..Default::default()
            }
        });

    container(stack![body, veil])
        .width(Length::Fill)
        .height(Length::Fixed(current_h))
        .clip(true)
        .into()
}

/// Subtle vertical rise + soft opacity reveal used for route switches, Settings tabs, and Search tabs.
/// Keeps a constant `Stack([container(content), veil_slot])` topology even when settled so finishing
/// a transition never changes widget types or resets nested `scrollable` offsets.
pub fn animated_fade_slide<'a>(
    progress: f32,
    slide_px: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let p = progress.clamp(0.0, 1.0);
    let settled = p >= 0.995;
    let slide_top = if settled {
        0.0
    } else {
        (1.0 - p) * slide_px.max(0.0)
    };

    let body = container(content)
        .padding(Padding {
            top: slide_top,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(Length::Fill)
        .height(Length::Fill);

    let veil: Element<'a, Message> = if settled {
        space::horizontal()
            .width(Length::Fixed(0.0))
            .height(Length::Fixed(0.0))
            .into()
    } else {
        let veil_alpha = (1.0 - p).powf(1.45) * 0.62;
        container(space::horizontal())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |t| {
                let s = theme::surfaces_from_theme(t);
                container::Style {
                    background: Some(Background::Color(fade_color(s.bg_base, veil_alpha))),
                    ..Default::default()
                }
            })
            .into()
    };

    stack![body, veil]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Same subtle rise + fade reveal for Shrink-height blocks (such as tab content inside a Scrollable).
/// Preserves constant `Stack([container(content), veil_slot])` topology when settled.
pub fn animated_fade_slide_shrink<'a>(
    progress: f32,
    slide_px: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let p = progress.clamp(0.0, 1.0);
    let settled = p >= 0.995;
    let slide_top = if settled {
        0.0
    } else {
        (1.0 - p) * slide_px.max(0.0)
    };

    let body = container(content)
        .padding(Padding {
            top: slide_top,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(Length::Fill);

    let veil: Element<'a, Message> = if settled {
        space::horizontal()
            .width(Length::Fixed(0.0))
            .height(Length::Fixed(0.0))
            .into()
    } else {
        let veil_alpha = (1.0 - p).powf(1.45) * 0.62;
        container(space::horizontal())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |t| {
                let s = theme::surfaces_from_theme(t);
                container::Style {
                    background: Some(Background::Color(fade_color(s.bg_base, veil_alpha))),
                    ..Default::default()
                }
            })
            .into()
    };

    stack![body, veil].width(Length::Fill).into()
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
        let tk = theme::active_tokens();
        let _ = iced_theme;
        let on_base = tk.accent;

        // Track fill smoothly shifts from muted surface -> active theme accent.
        let off_track = if state.hovered {
            tk.ink(if tk.is_light { 0.22 } else { 0.17 })
        } else {
            tk.slider_track
        };
        let on_track = if state.hovered {
            if tk.is_light {
                theme::mix(on_base, Color::BLACK, 0.12)
            } else {
                theme::mix(on_base, Color::WHITE, 0.12)
            }
        } else {
            on_base
        };
        let track_fill = lerp_color(off_track, on_track, t);

        let off_border = if state.hovered {
            tk.border_strong
        } else {
            tk.border_hover
        };
        let on_border = theme::mix(on_base, tk.text, 0.14);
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

        let thumb_color = lerp_color(
            if state.hovered { tk.text } else { tk.muted },
            tk.on_accent,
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

/// Interactive equal-width segmented slidebar supporting click-to-switch, grab-and-drag
/// sliding left/right across segments with live selection updates, hover slot feedback, and
/// mouse-wheel stepping.
///
/// Children placed in `content` MUST be non-interactive (`container(text(...))` / `slidebar_label`)
/// so pointer events pass directly through to the canvas track underneath.
#[allow(clippy::too_many_arguments)]
pub fn interactive_equal_slidebar<'a>(
    count: usize,
    active_index: usize,
    active_pos: f32,
    spacing: f32,
    width: Length,
    height: f32,
    pill_radius: f32,
    padding: f32,
    pill_alpha: f32,
    on_select: impl Fn(usize) -> Message + 'a,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let outer_h = height + padding * 2.0;

    let backdrop = Canvas::new(InteractiveEqualSlidebarProgram {
        count: count.max(1),
        active_index: active_index.min(count.saturating_sub(1)),
        active_pos,
        spacing,
        pill_radius,
        padding,
        pill_alpha: pill_alpha.clamp(0.0, 1.0),
        on_select: Box::new(on_select),
    })
    .width(Length::Fill)
    .height(Length::Fixed(outer_h));

    let labels = container(content)
        .padding(padding)
        .width(Length::Fill)
        .height(Length::Fixed(outer_h))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    stack![backdrop, labels]
        .width(width)
        .height(Length::Fixed(outer_h))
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
                    crate::ui::smooth_scroll::note_inner_wheel_hover();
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
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if inside
                    && !state.pressed
                    && !crate::ui::smooth_scroll::is_synthetic_smooth_scroll() =>
            {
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

        let tk = theme::active_tokens();
        let track_radius = (h * 0.5).max(1.0);
        let track_fill = if state.dragging {
            tk.raised
        } else {
            tk.surface
        };
        let track_border = if state.dragging {
            tk.border_strong
        } else if state.hovered_bar {
            tk.border_hover
        } else {
            tk.border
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
                            .with_color(tk.ink(0.08 * fade)),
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
            frame.fill(&hover_path, tk.fill_subtle);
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
                1.0,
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

#[derive(Default)]
struct InteractiveEqualState {
    hovered_bar: bool,
    hovered_index: Option<usize>,
    pressed: bool,
    dragging: bool,
    press_x: f32,
    grab_offset: f32,
    drag_pos: f32,
    last_emitted: Option<usize>,
}

struct InteractiveEqualSlidebarProgram<'a> {
    count: usize,
    active_index: usize,
    active_pos: f32,
    spacing: f32,
    pill_radius: f32,
    padding: f32,
    pill_alpha: f32,
    on_select: Box<dyn Fn(usize) -> Message + 'a>,
}

impl InteractiveEqualSlidebarProgram<'_> {
    fn metrics(&self, bounds: Rectangle) -> (f32, f32, f32, f32) {
        let inner_w = (bounds.width - self.padding * 2.0).max(4.0);
        let total_gaps = self.spacing * self.count.saturating_sub(1) as f32;
        let slot_w = ((inner_w - total_gaps) / self.count.max(1) as f32).max(2.0);
        let stride = slot_w + self.spacing;
        let max_idx = self.count.saturating_sub(1) as f32;
        (inner_w, slot_w, stride, max_idx)
    }
}

impl canvas::Program<Message> for InteractiveEqualSlidebarProgram<'_> {
    type State = InteractiveEqualState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if self.count == 0 {
            return None;
        }
        let inside = cursor.is_over(bounds);
        let (inner_w, slot_w, stride, max_idx) = self.metrics(bounds);
        let thumb_x = self.active_pos.clamp(0.0, max_idx) * stride;

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if inside => {
                let pos = cursor.position_in(bounds)?;
                let local_x = (pos.x - self.padding).clamp(0.0, inner_w);
                let hit_idx = equal_pill_hit_index(self.count, inner_w, self.spacing, local_x);
                let on_thumb =
                    self.pill_alpha > 0.05 && local_x >= thumb_x && local_x <= thumb_x + slot_w;

                state.pressed = true;
                state.press_x = local_x;
                state.hovered_bar = true;
                state.hovered_index = Some(hit_idx);

                if on_thumb {
                    let thumb_center = thumb_x + slot_w * 0.5;
                    state.grab_offset = local_x - thumb_center;
                    state.drag_pos = self.active_pos.clamp(0.0, max_idx);
                    state.dragging = true;
                    state.last_emitted = Some(self.active_index);
                    return Some(canvas::Action::request_redraw().and_capture());
                }

                state.grab_offset = 0.0;
                state.drag_pos = hit_idx as f32;
                state.dragging = false;
                state.last_emitted = Some(hit_idx);
                return Some(canvas::Action::publish((self.on_select)(hit_idx)).and_capture());
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if state.pressed {
                    let local_x = (position.x - bounds.x - self.padding).clamp(0.0, inner_w);
                    if !state.dragging && (local_x - state.press_x).abs() > 3.0 {
                        state.dragging = true;
                    }
                    if state.dragging {
                        let center_x = local_x - state.grab_offset;
                        let (drag_pos, hit_idx) =
                            equal_pill_drag_pos(self.count, inner_w, self.spacing, center_x);
                        state.drag_pos = drag_pos;
                        state.hovered_index = Some(hit_idx);
                        if state.last_emitted != Some(hit_idx) {
                            state.last_emitted = Some(hit_idx);
                            return Some(
                                canvas::Action::publish((self.on_select)(hit_idx)).and_capture(),
                            );
                        }
                        return Some(canvas::Action::request_redraw().and_capture());
                    }
                    return Some(canvas::Action::request_redraw().and_capture());
                }

                if inside {
                    crate::ui::smooth_scroll::note_inner_wheel_hover();
                    if let Some(pos) = cursor.position_in(bounds) {
                        let local_x = (pos.x - self.padding).clamp(0.0, inner_w);
                        let hit = Some(equal_pill_hit_index(
                            self.count,
                            inner_w,
                            self.spacing,
                            local_x,
                        ));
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
                    let local_x = (pos.x - self.padding).clamp(0.0, inner_w);
                    state.hovered_bar = true;
                    state.hovered_index = Some(equal_pill_hit_index(
                        self.count,
                        inner_w,
                        self.spacing,
                        local_x,
                    ));
                } else {
                    state.hovered_bar = false;
                    state.hovered_index = None;
                }

                if was_dragging {
                    let final_idx = state.drag_pos.round().clamp(0.0, max_idx) as usize;
                    if state.last_emitted != Some(final_idx) {
                        state.last_emitted = Some(final_idx);
                        return Some(
                            canvas::Action::publish((self.on_select)(final_idx)).and_capture(),
                        );
                    }
                }
                return Some(canvas::Action::request_redraw().and_capture());
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if inside
                    && !state.pressed
                    && !crate::ui::smooth_scroll::is_synthetic_smooth_scroll() =>
            {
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
                    let max_i = self.count.saturating_sub(1) as i32;
                    let next = (self.active_index as i32 + step).clamp(0, max_i) as usize;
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
        iced_theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        let pad = self.padding;
        let inner_w = (w - pad * 2.0).max(0.0);
        let inner_h = (h - pad * 2.0).max(0.0);
        if inner_w <= 4.0 || inner_h <= 2.0 || self.count == 0 {
            return vec![frame.into_geometry()];
        }

        let (_, slot_w, stride, max_idx) = self.metrics(bounds);
        let inner_radius = self.pill_radius.min(inner_h * 0.5);
        let track_radius = (inner_radius + pad).min(h * 0.5).max(1.0);
        let tk = theme::active_tokens();
        let _ = iced_theme;

        // 1. Sleek matte capsule rail matching the active theme surface.
        let track_fill = if state.dragging {
            tk.raised
        } else {
            tk.surface
        };
        let track_border = if state.dragging {
            tk.border_strong
        } else if state.hovered_bar {
            tk.border_hover
        } else {
            tk.border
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

        let render_pos = if state.dragging {
            state.drag_pos
        } else {
            self.active_pos
        }
        .clamp(0.0, max_idx);
        let thumb_x = render_pos * stride;
        let thumb_alpha = if state.dragging { 1.0 } else { self.pill_alpha };

        // 2. Subtle hairline stop ticks between inactive segments that fade out near the thumb.
        for idx in 0..self.count.saturating_sub(1) {
            let div_x = idx as f32 * stride + slot_w + self.spacing * 0.5;
            let hovered_adjacent = !state.dragging
                && matches!(state.hovered_index, Some(h_idx) if h_idx == idx || h_idx == idx + 1);
            let dist_to_thumb = if thumb_alpha <= 0.05 {
                99.0
            } else if div_x < thumb_x {
                thumb_x - div_x
            } else if div_x > thumb_x + slot_w {
                div_x - (thumb_x + slot_w)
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
                        .with_color(tk.ink(0.08 * fade)),
                );
            }
        }

        // 3. Soft hover pill on inactive segments when pointing (hidden while dragging).
        if !state.dragging
            && let Some(h_idx) = state.hovered_index
            && (h_idx != self.active_index || self.pill_alpha <= 0.05)
            && h_idx < self.count
        {
            let hx = h_idx as f32 * stride;
            let hover_path = Path::rounded_rectangle(
                Point::new(pad + hx + 0.5, pad + 0.5),
                Size::new((slot_w - 1.0).max(1.0), (inner_h - 1.0).max(1.0)),
                (inner_radius - 0.5).max(1.0).into(),
            );
            frame.fill(&hover_path, tk.fill_subtle);
        }

        // 4. Tactile gliding slider thumb.
        if thumb_alpha > 0.01 && slot_w > 2.0 {
            draw_slidebar_thumb(
                &mut frame,
                pad + thumb_x,
                pad,
                slot_w,
                inner_h,
                inner_radius,
                state.dragging,
                thumb_alpha,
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
            let (inner_w, slot_w, stride, max_idx) = self.metrics(bounds);
            let local_x = (pos.x - self.padding).clamp(0.0, inner_w);
            let thumb_x = self.active_pos.clamp(0.0, max_idx) * stride;
            if self.pill_alpha > 0.05 && local_x >= thumb_x && local_x <= thumb_x + slot_w {
                mouse::Interaction::Grab
            } else {
                mouse::Interaction::Pointer
            }
        } else {
            mouse::Interaction::default()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_slidebar_thumb(
    frame: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    dragging: bool,
    alpha: f32,
) {
    let tk = theme::active_tokens();
    let a = alpha.clamp(0.0, 1.0);
    let r = radius.min(h * 0.5).min(w * 0.5);
    let fill = if tk.is_light {
        theme::with_alpha(tk.raised, if dragging { 0.95 * a } else { 0.85 * a })
    } else if dragging {
        tk.ink(0.19 * a)
    } else {
        tk.ink(0.145 * a)
    };
    let border = if dragging {
        tk.ink(0.32 * a)
    } else {
        tk.ink(0.22 * a)
    };
    let top_highlight = if dragging {
        tk.ink(0.12 * a)
    } else {
        tk.ink(0.08 * a)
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

    #[test]
    fn equal_pill_hit_index_and_drag_pos_stay_exact_and_in_bounds() {
        // 4 equal slots in 412px with 4px spacing -> slot_w = 100px, stride = 104px.
        // Slot 0: [0..100], gap [100..104] (midpoint 102)
        // Slot 1: [104..204], gap [204..208] (midpoint 206)
        // Slot 2: [208..308], gap [308..312] (midpoint 310)
        // Slot 3: [312..412]
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, -5.0), 0);
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, 101.9), 0);
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, 102.1), 1);
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, 205.9), 1);
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, 206.1), 2);
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, 309.9), 2);
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, 310.1), 3);
        assert_eq!(equal_pill_hit_index(4, 412.0, 4.0, 999.0), 3);

        // Dragging from left clamp to right clamp moves smoothly from 0.0 to 3.0.
        assert_eq!(equal_pill_drag_pos(4, 412.0, 4.0, 0.0), (0.0, 0));
        let (mid_pos, mid_idx) = equal_pill_drag_pos(4, 412.0, 4.0, 154.0);
        assert!((mid_pos - 1.0).abs() < 0.001);
        assert_eq!(mid_idx, 1);

        let (end_pos, end_idx) = equal_pill_drag_pos(4, 412.0, 4.0, 500.0);
        assert!((end_pos - 3.0).abs() < 0.001);
        assert_eq!(end_idx, 3);
    }
}
