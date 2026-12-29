//! Kinetic smooth scrolling and velocity-reactive directional vertical motion blur for text.
//!
//! - [`SmoothScroll`] wraps any `iced::widget::Scrollable` and converts stepped mouse-wheel
//!   `ScrollDelta::Lines` impulses into frame-paced exponential kinetic `ScrollDelta::Pixels`
//!   scrolling at the monitor's native refresh rate (60–240+ Hz), while tracking instantaneous
//!   vertical scroll velocity.
//! - During [`SmoothScroll::draw`], a scoped thread-local RAII guard publishes this pane's active
//!   vertical shutter blur radius (`px`) so **only** [`MotionText`] widgets inside the currently
//!   scrolling pane blur — stationary UI (topbar, player bar, other panes, and the background
//!   wallpaper) remains 100% crisp with zero redraw overhead at rest.
//! - [`MotionText`] is a drop-in builder-compatible replacement for `iced::widget::text` that
//!   draws a single sharp paragraph at rest and switches seamlessly to a tightly-spaced
//!   (<= 1.15 px) `SrcOver`-energy-conserving multi-tap vertical shutter blur while scrolling.

use std::cell::Cell;
use std::time::Instant;

use iced::advanced::layout;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::text as core_text;
use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget};
use iced::alignment;
use iced::mouse;
use iced::widget::text as widget_text;
use iced::window;
use iced::{Color, Element, Event, Length, Pixels, Point, Rectangle, Size, Theme, Vector};

use crate::ui::animation_presets::exp_approach;

/// Pixels scrolled per mouse wheel `Lines` notch (generous, effortless inertial glide).
const PX_PER_LINE: f32 = 96.0;
/// Exponential kinetic glide rate (`1/s`): ~128 ms half-life gives a silky ~600–750 ms
/// inertial coasting tail after releasing the mouse wheel.
const KINETIC_DECAY: f32 = 5.4;
/// Maximum queued kinetic travel (`px`) so rapid wheel flicks carry long, smooth momentum.
const MAX_PENDING_PX: f32 = 4_200.0;
/// Sub-pixel snap threshold below which kinetic scrolling settles cleanly to 0% idle CPU.
const SETTLE_EPSILON_PX: f32 = 0.45;
/// Maximum vertical directional motion-blur half-span in logical pixels (`±6.5 px` = `13 px` streak).
pub const MAX_TEXT_BLUR_PX: f32 = 6.5;
/// Minimum half-span below which `MotionText` takes the 1-draw-call razor-sharp fast path.
const BLUR_ACTIVE_THRESHOLD_PX: f32 = 0.25;

thread_local! {
    /// Global view-time toggle mirroring `!state.config.appearance.reduce_animations`.
    static SMOOTH_SCROLL_ENABLED: Cell<bool> = const { Cell::new(true) };
    /// Scoped vertical motion-blur half-span (`px`, signed by scroll direction) active during
    /// `SmoothScroll::draw` for the currently painted scrollable pane.
    static ACTIVE_SCROLL_BLUR_Y: Cell<f32> = const { Cell::new(0.0) };
    /// Set by child wheel-consuming widgets (3D carousel, segmented pill sliders) during
    /// `CursorMoved` so `SmoothScroll` passes raw wheel events straight through when hovered.
    static INNER_WHEEL_HOVER: Cell<bool> = const { Cell::new(false) };
    /// True while `SmoothScroll` is injecting a synthetic `ScrollDelta::Pixels` frame step so
    /// child wheel-consuming widgets never misfire mid-glide.
    static IN_SYNTHETIC_SCROLL: Cell<bool> = const { Cell::new(false) };
}

struct ScrollBlurGuard(f32);

impl ScrollBlurGuard {
    fn push(blur_px: f32) -> Self {
        let prev = ACTIVE_SCROLL_BLUR_Y.with(|cell| cell.replace(blur_px));
        Self(prev)
    }
}

impl Drop for ScrollBlurGuard {
    fn drop(&mut self) {
        ACTIVE_SCROLL_BLUR_Y.with(|cell| cell.set(self.0));
    }
}

struct SyntheticScrollGuard(bool);

impl SyntheticScrollGuard {
    fn enter() -> Self {
        let prev = IN_SYNTHETIC_SCROLL.with(|cell| cell.replace(true));
        Self(prev)
    }
}

impl Drop for SyntheticScrollGuard {
    fn drop(&mut self) {
        IN_SYNTHETIC_SCROLL.with(|cell| cell.set(self.0));
    }
}

/// Sets whether kinetic smooth scrolling and text motion blur are active for the current frame
/// (disabled when `AppearanceConfig::reduce_animations` is enabled).
#[inline]
pub fn set_enabled(enabled: bool) {
    SMOOTH_SCROLL_ENABLED.with(|cell| cell.set(enabled));
}

/// Returns whether kinetic smooth scrolling and text motion blur are currently enabled.
#[inline]
pub fn is_enabled() -> bool {
    SMOOTH_SCROLL_ENABLED.with(Cell::get)
}

/// Returns the active vertical motion-blur half-span (`px`) for the enclosing scrolling pane.
#[inline]
pub fn current_scroll_blur_y() -> f32 {
    ACTIVE_SCROLL_BLUR_Y.with(Cell::get)
}

/// Called by inner wheel-consuming custom widgets (`carousel_queue`, segmented sliders) on
/// `CursorMoved` while hovered so `SmoothScroll` does not intercept their wheel gestures.
#[inline]
pub fn note_inner_wheel_hover() {
    INNER_WHEEL_HOVER.with(|cell| cell.set(true));
}

/// Returns `true` when the current `WheelScrolled` event is a synthetic kinetic scroll step from
/// [`SmoothScroll`] rather than a direct hardware wheel gesture.
#[inline]
pub fn is_synthetic_smooth_scroll() -> bool {
    IN_SYNTHETIC_SCROLL.with(Cell::get)
}

/// Scroll axis handled by a [`SmoothScroll`] wrapper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAxis {
    Vertical,
    Horizontal,
    Both,
}

/// Converts instantaneous vertical scroll velocity (`px/s`) into a smooth camera-shutter motion
/// blur half-span (`px`), clamped to `[-MAX_TEXT_BLUR_PX, +MAX_TEXT_BLUR_PX]`.
pub fn velocity_to_blur_px(vel_px_per_sec: f32) -> f32 {
    let speed = vel_px_per_sec.abs();
    if speed < 150.0 {
        return 0.0;
    }
    let excess = (speed - 150.0) / 1_550.0;
    let mag = MAX_TEXT_BLUR_PX * (1.0 - (-excess * 0.78).exp());
    mag.copysign(vel_px_per_sec)
}

/// Wraps a vertical `scrollable(...)` (or any vertical scroll container) with silky kinetic
/// mouse-wheel inertia and draw-time vertical text motion blur.
pub fn smooth_scroll<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    SmoothScroll::new(content.into(), ScrollAxis::Vertical, is_enabled(), 0.0).into()
}

/// Wraps a `scrollable(...)` on an explicit [`ScrollAxis`] with kinetic inertia and text motion blur.
pub fn smooth_scroll_axis<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    axis: ScrollAxis,
) -> Element<'a, Message> {
    SmoothScroll::new(content.into(), axis, is_enabled(), 0.0).into()
}

/// Wraps a `scrollable(...)` with kinetic inertia plus an external programmatic blur source
/// (for example, synced lyrics auto-scrolling via `lyrics_scroll_spring.velocity`).
pub fn smooth_scroll_with_extra_blur<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    axis: ScrollAxis,
    extra_blur_px: f32,
) -> Element<'a, Message> {
    SmoothScroll::new(content.into(), axis, is_enabled(), extra_blur_px).into()
}

/// Kinetic smooth-scroll wrapper widget that intercepts discrete wheel steps, feeds frame-paced
/// sub-pixel `ScrollDelta::Pixels` steps into its wrapped `Scrollable`, and scopes vertical text
/// motion blur strictly to its own subtree during `draw`.
pub struct SmoothScroll<'a, Message> {
    content: Element<'a, Message>,
    axis: ScrollAxis,
    enabled: bool,
    extra_blur_px: f32,
}

impl<'a, Message> SmoothScroll<'a, Message> {
    pub fn new(
        content: Element<'a, Message>,
        axis: ScrollAxis,
        enabled: bool,
        extra_blur_px: f32,
    ) -> Self {
        Self {
            content,
            axis,
            enabled,
            extra_blur_px: if enabled {
                extra_blur_px.clamp(-MAX_TEXT_BLUR_PX, MAX_TEXT_BLUR_PX)
            } else {
                0.0
            },
        }
    }
}

#[derive(Debug, Default)]
struct SmoothScrollState {
    pending_x: f32,
    pending_y: f32,
    vel_y: f32,
    blur_px: f32,
    shift_held: bool,
    child_captures_wheel: bool,
    last_frame: Option<Instant>,
    last_wheel_at: Option<Instant>,
    flick_boost: f32,
    direct_px_accum_y: f32,
}

impl SmoothScrollState {
    #[cfg(test)]
    fn queue_wheel_delta(&mut self, dx: f32, dy: f32) {
        self.queue_wheel_delta_at(dx, dy, None);
    }

    fn queue_wheel_delta_at(&mut self, dx: f32, dy: f32, now: Option<Instant>) {
        // Reverse-direction flicks cancel leftover inertia immediately so braking feels crisp.
        let reversed_x =
            dx != 0.0 && self.pending_x != 0.0 && self.pending_x.signum() != dx.signum();
        let reversed_y =
            dy != 0.0 && self.pending_y != 0.0 && self.pending_y.signum() != dy.signum();

        let boost = if let Some(t) = now {
            let rapid_same_dir = !reversed_x
                && !reversed_y
                && self
                    .last_wheel_at
                    .is_some_and(|prev| t.saturating_duration_since(prev).as_secs_f32() < 0.18);
            self.last_wheel_at = Some(t);
            if rapid_same_dir {
                self.flick_boost = (self.flick_boost + 0.14).min(0.55);
            } else {
                self.flick_boost = 0.0;
            }
            1.0 + self.flick_boost
        } else {
            1.0
        };

        let adj_dx = dx * boost;
        let adj_dy = dy * boost;

        if adj_dx != 0.0 {
            if reversed_x {
                self.pending_x = adj_dx;
            } else {
                self.pending_x = (self.pending_x + adj_dx).clamp(-MAX_PENDING_PX, MAX_PENDING_PX);
            }
        }
        if adj_dy != 0.0 {
            if reversed_y {
                self.pending_y = adj_dy;
            } else {
                self.pending_y = (self.pending_y + adj_dy).clamp(-MAX_PENDING_PX, MAX_PENDING_PX);
            }
        }
    }

    fn step_kinetic(&mut self, dt: f32) -> (f32, f32) {
        let factor = 1.0 - (-KINETIC_DECAY * dt).exp();
        let step_x = if self.pending_x.abs() <= SETTLE_EPSILON_PX {
            let s = self.pending_x;
            self.pending_x = 0.0;
            s
        } else {
            let s = self.pending_x * factor;
            self.pending_x -= s;
            s
        };
        let step_y = if self.pending_y.abs() <= SETTLE_EPSILON_PX {
            let s = self.pending_y;
            self.pending_y = 0.0;
            s
        } else {
            let s = self.pending_y * factor;
            self.pending_y -= s;
            s
        };
        (step_x, step_y)
    }

    fn is_active(&self) -> bool {
        self.pending_x.abs() > 0.01
            || self.pending_y.abs() > 0.01
            || self.blur_px.abs() > 0.05
            || self.vel_y.abs() > 15.0
            || self.direct_px_accum_y.abs() > 0.05
    }

    fn reset(&mut self) {
        self.pending_x = 0.0;
        self.pending_y = 0.0;
        self.vel_y = 0.0;
        self.blur_px = 0.0;
        self.flick_boost = 0.0;
        self.last_wheel_at = None;
        self.direct_px_accum_y = 0.0;
        self.last_frame = None;
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for SmoothScroll<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SmoothScrollState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SmoothScrollState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<SmoothScrollState>();
        let bounds = layout.bounds();

        if !self.enabled {
            if state.is_active() {
                state.reset();
            }
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            return;
        }

        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)) => {
                state.shift_held = mods.shift();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let prev = INNER_WHEEL_HOVER.with(|c| c.replace(false));
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
                let child_hovered = INNER_WHEEL_HOVER.with(|c| c.replace(prev));
                state.child_captures_wheel = child_hovered;
                if child_hovered {
                    INNER_WHEEL_HOVER.with(|c| c.set(true));
                }
                return;
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if !is_synthetic_smooth_scroll()
                    && !shell.is_event_captured()
                    && cursor.is_over(bounds)
                    && !state.child_captures_wheel =>
            {
                match *delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        let (eff_x, eff_y) = if state.shift_held { (y, x) } else { (x, y) };
                        let (take_x, take_y) = match self.axis {
                            ScrollAxis::Vertical => (0.0, eff_y),
                            ScrollAxis::Horizontal => (eff_x, 0.0),
                            ScrollAxis::Both => (eff_x, eff_y),
                        };

                        if take_x.abs() > 0.001 || take_y.abs() > 0.001 {
                            let now = Instant::now();
                            state.queue_wheel_delta_at(
                                take_x * PX_PER_LINE,
                                take_y * PX_PER_LINE,
                                Some(now),
                            );
                            // Kick off a gentle initial slice so scrolling starts with zero lag
                            // while preserving ~92% of the impulse for the silky inertial glide tail.
                            let first_x = state.pending_x * 0.08;
                            let first_y = state.pending_y * 0.08;
                            state.pending_x -= first_x;
                            state.pending_y -= first_y;

                            let synth_event = Event::Mouse(mouse::Event::WheelScrolled {
                                delta: mouse::ScrollDelta::Pixels {
                                    x: first_x,
                                    y: first_y,
                                },
                            });
                            let _guard = SyntheticScrollGuard::enter();
                            self.content.as_widget_mut().update(
                                &mut tree.children[0],
                                &synth_event,
                                layout,
                                cursor,
                                renderer,
                                clipboard,
                                shell,
                                viewport,
                            );

                            if shell.is_event_captured() {
                                if first_y.abs() > 0.01 {
                                    let est_vel = first_y * 60.0;
                                    state.vel_y = state.vel_y * 0.35 + est_vel * 0.65;
                                    let target_blur = velocity_to_blur_px(state.vel_y);
                                    state.blur_px = state.blur_px * 0.45 + target_blur * 0.55;
                                }
                                state.last_frame = Some(Instant::now());
                                shell.request_redraw();
                                return;
                            } else {
                                // At top/bottom/side scroll boundary: drop queued momentum cleanly
                                // so an outer scrollable (e.g. page around a shelf) can take over.
                                state.pending_x = 0.0;
                                state.pending_y = 0.0;
                                state.vel_y = 0.0;
                                return;
                            }
                        }
                    }
                    mouse::ScrollDelta::Pixels { x: _, y } => {
                        // Precision touchpad / pixel wheel: forward directly, track velocity for blur.
                        self.content.as_widget_mut().update(
                            &mut tree.children[0],
                            event,
                            layout,
                            cursor,
                            renderer,
                            clipboard,
                            shell,
                            viewport,
                        );
                        if shell.is_event_captured()
                            && matches!(self.axis, ScrollAxis::Vertical | ScrollAxis::Both)
                            && y.abs() > 0.1
                        {
                            state.direct_px_accum_y += y;
                            state.last_frame.get_or_insert_with(Instant::now);
                            shell.request_redraw();
                        }
                        return;
                    }
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) if state.is_active() => {
                let dt = state
                    .last_frame
                    .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
                    .unwrap_or(1.0 / 60.0)
                    .clamp(0.001, 0.04);
                state.last_frame = Some(*now);

                let (step_x, step_y) = state.step_kinetic(dt);
                let mut moved_y = state.direct_px_accum_y;
                state.direct_px_accum_y = 0.0;

                if step_x.abs() > 0.001 || step_y.abs() > 0.001 {
                    let synth_cursor = if cursor.is_over(bounds) {
                        cursor
                    } else {
                        mouse::Cursor::Available(bounds.center())
                    };
                    let synth_event = Event::Mouse(mouse::Event::WheelScrolled {
                        delta: mouse::ScrollDelta::Pixels {
                            x: step_x,
                            y: step_y,
                        },
                    });
                    // Isolate `synth_event`'s capture status from the outer `RedrawRequested` shell
                    // so sibling widgets never see a falsely captured `RedrawRequested` event.
                    let mut synth_messages = Vec::new();
                    let mut synth_shell = Shell::new(&mut synth_messages);
                    {
                        let _guard = SyntheticScrollGuard::enter();
                        self.content.as_widget_mut().update(
                            &mut tree.children[0],
                            &synth_event,
                            layout,
                            synth_cursor,
                            renderer,
                            clipboard,
                            &mut synth_shell,
                            viewport,
                        );
                    }
                    let step_captured = synth_shell.is_event_captured();
                    let need_layout = synth_shell.is_layout_invalid();
                    let need_widgets = synth_shell.are_widgets_invalid();
                    let redraw_req = synth_shell.redraw_request();
                    for msg in synth_messages {
                        shell.publish(msg);
                    }
                    if need_layout {
                        shell.invalidate_layout();
                    }
                    if need_widgets {
                        shell.invalidate_widgets();
                    }
                    if redraw_req != window::RedrawRequest::Wait {
                        shell.request_redraw_at(redraw_req);
                    }
                    if step_captured {
                        moved_y += step_y;
                    } else {
                        // Hit scroll edge: stop residual inertia cleanly.
                        state.pending_x = 0.0;
                        state.pending_y = 0.0;
                    }
                }

                let inst_vel_y = moved_y / dt;
                let vel_rate = if inst_vel_y.abs() > state.vel_y.abs() {
                    26.0
                } else {
                    15.0
                };
                let (next_vel, _) = exp_approach(state.vel_y, inst_vel_y, vel_rate, dt, 10.0);
                state.vel_y = next_vel;

                let target_blur = velocity_to_blur_px(state.vel_y);
                let blur_rate = if target_blur.abs() > state.blur_px.abs() {
                    28.0
                } else {
                    16.0
                };
                let (next_blur, _) = exp_approach(state.blur_px, target_blur, blur_rate, dt, 0.04);
                state.blur_px = next_blur;

                // Forward the normal `RedrawRequested` event so the wrapped Scrollable stays in sync.
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );

                if state.is_active() {
                    shell.request_redraw();
                } else {
                    state.last_frame = None;
                }
                return;
            }
            _ => {}
        }

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<SmoothScrollState>();
        let blur_px = if self.enabled {
            (state.blur_px + self.extra_blur_px).clamp(-MAX_TEXT_BLUR_PX, MAX_TEXT_BLUR_PX)
        } else {
            0.0
        };
        let _guard = ScrollBlurGuard::push(blur_px);
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            defaults,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<SmoothScroll<'a, Message>> for Element<'a, Message> {
    fn from(widget: SmoothScroll<'a, Message>) -> Self {
        Element::new(widget)
    }
}

// ============================================================================
// MotionText — Drop-in Text Widget with Real Directional Vertical Motion Blur
// ============================================================================

/// Creates a [`MotionText`] widget with the same builder API as `iced::widget::text`.
///
/// Renders identically to `iced::widget::text` when stationary (1 single crisp draw call) and
/// applies smooth `SrcOver`-calibrated vertical directional motion blur while its enclosing
/// [`SmoothScroll`] pane is actively scrolling.
pub fn motion_text<'a>(fragment: impl text::IntoFragment<'a>) -> MotionText<'a> {
    MotionText::new(fragment)
}

/// Computes `(dy_offset_px, tap_alpha)` pairs for a symmetric raised-Gaussian vertical directional
/// motion-blur kernel whose `SrcOver` stack preserves exact optical energy at any `base_alpha`.
pub fn compute_blur_taps(blur_px: f32, base_alpha: f32) -> Vec<(f32, f32)> {
    let span = blur_px.abs().min(MAX_TEXT_BLUR_PX);
    let base_a = base_alpha.clamp(0.0, 1.0);
    if span < BLUR_ACTIVE_THRESHOLD_PX || base_a <= 0.001 {
        return vec![(0.0, base_a)];
    }

    // Keep adjacent tap spacing <= ~1.15 px so the eye perceives a seamless optical streak
    // with zero double-vision ghost copies.
    let tap_count: usize = if span <= 1.8 {
        5
    } else if span <= 3.1 {
        7
    } else if span <= 4.5 {
        9
    } else {
        11
    };

    // Smooth onset ramp (`0.0 -> 1.0`) for subtle cinema-shutter luminance dispersion.
    let engage = ((span - BLUR_ACTIVE_THRESHOLD_PX) / 1.8).clamp(0.0, 1.0);
    let effective_a = (base_a * (1.0 - 0.14 * engage)).clamp(0.0, 0.985);
    let one_minus_a = (1.0 - effective_a).max(1e-4);

    let mut raw_weights = Vec::with_capacity(tap_count);
    let mut weight_sum = 0.0_f32;
    let denom = (tap_count - 1) as f32;
    for i in 0..tap_count {
        let u = (2.0 * i as f32 / denom) - 1.0; // [-1.0, +1.0]
        let w = (-2.15 * u * u).exp();
        raw_weights.push((u, w));
        weight_sum += w;
    }

    raw_weights
        .into_iter()
        .map(|(u, w)| {
            let norm_w = w / weight_sum;
            // Exact SrcOver inversion: ∏(1 - α_i) = (1 - effective_a)^Σw_i = 1 - effective_a
            let tap_alpha = (1.0 - one_minus_a.powf(norm_w)).clamp(0.0, 1.0);
            (u * span, tap_alpha)
        })
        .collect()
}

/// Drop-in text widget supporting velocity-reactive vertical directional motion blur.
pub struct MotionText<'a> {
    fragment: text::Fragment<'a>,
    format: core_text::Format<iced::Font>,
    style: Option<widget_text::StyleFn<'a, Theme>>,
}

impl<'a> MotionText<'a> {
    pub fn new(fragment: impl text::IntoFragment<'a>) -> Self {
        Self {
            fragment: fragment.into_fragment(),
            format: core_text::Format::default(),
            style: None,
        }
    }

    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.format.size = Some(size.into());
        self
    }

    pub fn line_height(mut self, line_height: impl Into<text::LineHeight>) -> Self {
        self.format.line_height = line_height.into();
        self
    }

    pub fn font(mut self, font: impl Into<iced::Font>) -> Self {
        self.format.font = Some(font.into());
        self
    }

    pub fn font_maybe(mut self, font: Option<impl Into<iced::Font>>) -> Self {
        self.format.font = font.map(Into::into);
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.format.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.format.height = height.into();
        self
    }

    pub fn center(self) -> Self {
        self.align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center)
    }

    pub fn align_x(mut self, alignment: impl Into<text::Alignment>) -> Self {
        self.format.align_x = alignment.into();
        self
    }

    pub fn align_y(mut self, alignment: impl Into<alignment::Vertical>) -> Self {
        self.format.align_y = alignment.into();
        self
    }

    pub fn shaping(mut self, shaping: text::Shaping) -> Self {
        self.format.shaping = shaping;
        self
    }

    pub fn wrapping(mut self, wrapping: text::Wrapping) -> Self {
        self.format.wrapping = wrapping;
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> widget_text::Style + 'a) -> Self {
        self.style = Some(Box::new(style));
        self
    }

    pub fn color(self, color: impl Into<Color>) -> Self {
        self.color_maybe(Some(color))
    }

    pub fn color_maybe(self, color: Option<impl Into<Color>>) -> Self {
        let color = color.map(Into::into);
        self.style(move |_theme| widget_text::Style { color })
    }
}

type MotionTextState = core_text::State<<iced::Renderer as text::Renderer>::Paragraph>;

impl<Message> Widget<Message, Theme, iced::Renderer> for MotionText<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<MotionTextState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(MotionTextState::default())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.format.width,
            height: self.format.height,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        core_text::layout(
            tree.state.downcast_mut::<MotionTextState>(),
            renderer,
            limits,
            &self.fragment,
            self.format,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        // Skip paragraphs completely outside the visible scroll viewport (including blur margin).
        if bounds.y + bounds.height + MAX_TEXT_BLUR_PX < viewport.y
            || bounds.y - MAX_TEXT_BLUR_PX > viewport.y + viewport.height
        {
            return;
        }

        let state = tree.state.downcast_ref::<MotionTextState>();
        let paragraph = state.raw();
        let style = self.style.as_ref().map(|f| f(theme)).unwrap_or_default();
        let base_color = style.color.unwrap_or(defaults.text_color);
        let anchor = bounds.anchor(
            paragraph.min_bounds(),
            paragraph.align_x(),
            paragraph.align_y(),
        );

        let blur_px = current_scroll_blur_y();
        if blur_px.abs() < BLUR_ACTIVE_THRESHOLD_PX {
            <iced::Renderer as text::Renderer>::fill_paragraph(
                renderer, paragraph, anchor, base_color, *viewport,
            );
            return;
        }

        for (dy, tap_alpha) in compute_blur_taps(blur_px, base_color.a) {
            if tap_alpha <= 0.002 {
                continue;
            }
            let tap_color = Color {
                a: tap_alpha,
                ..base_color
            };
            <iced::Renderer as text::Renderer>::fill_paragraph(
                renderer,
                paragraph,
                Point::new(anchor.x, anchor.y + dy),
                tap_color,
                *viewport,
            );
        }
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.text(None, layout.bounds(), &self.fragment);
    }
}

impl<'a, Message: 'a> From<MotionText<'a>> for Element<'a, Message> {
    fn from(text: MotionText<'a>) -> Self {
        Element::new(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velocity_to_blur_is_monotonic_symmetric_and_clamped() {
        assert_eq!(velocity_to_blur_px(0.0), 0.0);
        assert_eq!(velocity_to_blur_px(90.0), 0.0);

        let b1 = velocity_to_blur_px(500.0);
        let b2 = velocity_to_blur_px(1_800.0);
        let b3 = velocity_to_blur_px(6_000.0);
        assert!(b1 > 0.4 && b2 > b1 && b3 > b2 && b3 <= MAX_TEXT_BLUR_PX);

        // Exact odd symmetry for up vs down scroll velocity.
        assert!((velocity_to_blur_px(-1_800.0) + b2).abs() < 1e-5);
    }

    #[test]
    fn blur_taps_conserve_srcover_energy_and_stay_densely_spaced() {
        // Stationary returns a single unmodified tap.
        let idle = compute_blur_taps(0.1, 0.85);
        assert_eq!(idle.len(), 1);
        assert!((idle[0].1 - 0.85).abs() < 1e-6);

        for (span, base_a) in [(1.2_f32, 1.0_f32), (3.0, 0.54), (6.0, 0.92)] {
            let taps = compute_blur_taps(span, base_a);
            assert!(taps.len() >= 5);
            // Adjacent spacing stays tight so letters streak smoothly with zero double vision.
            for pair in taps.windows(2) {
                let gap = (pair[1].0 - pair[0].0).abs();
                assert!(gap <= 1.35, "tap gap too wide ({gap}px) at span {span}");
            }
            // Exact SrcOver combined coverage matches target effective alpha.
            let combined = 1.0 - taps.iter().fold(1.0_f32, |acc, &(_, a)| acc * (1.0 - a));
            let engage = ((span - BLUR_ACTIVE_THRESHOLD_PX) / 1.8).clamp(0.0, 1.0);
            let expected = (base_a * (1.0 - 0.14 * engage)).clamp(0.0, 0.985);
            assert!(
                (combined - expected).abs() < 0.015,
                "SrcOver mismatch: combined={combined} vs expected={expected}"
            );
        }
    }

    #[test]
    fn kinetic_scroll_converges_and_reverses_snappily() {
        let mut st = SmoothScrollState::default();
        st.queue_wheel_delta(0.0, -192.0);
        let mut total = 0.0_f32;
        // After ~200 ms (12 frames) it should still carry smooth residual inertial glide.
        for _ in 0..12 {
            let (_, dy) = st.step_kinetic(1.0 / 60.0);
            total += dy;
        }
        assert!(
            st.pending_y.abs() > 45.0,
            "expected silky residual glide after 200ms, got pending_y={}",
            st.pending_y
        );
        // Settles cleanly within ~1.6s to exact total with 0% idle CPU.
        for _ in 0..96 {
            let (_, dy) = st.step_kinetic(1.0 / 60.0);
            total += dy;
        }
        assert!((total - (-192.0)).abs() < 0.6);
        assert_eq!(st.pending_y, 0.0);

        // Opposite-direction flick cancels leftover momentum immediately.
        st.queue_wheel_delta(0.0, -300.0);
        st.queue_wheel_delta(0.0, 128.0);
        assert!((st.pending_y - 128.0).abs() < 1e-4);
    }
}
