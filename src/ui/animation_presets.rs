use std::time::{Duration, Instant};

use iced::Color;
use iced::animation::Easing;

/// Supported easing curves for Sona's **Quiet Precision** motion language.
///
/// Motion is restrained, purposeful, and free of overshoot or bounce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionCurve {
    Linear,
    EaseOutCubic,
    EaseOutQuart,
    EaseInOutCubic,
    EaseOutExpo,
}

impl MotionCurve {
    /// Evaluates the easing curve for `t` in `0.0..=1.0`.
    #[inline]
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => {
                let inv = 1.0 - t;
                1.0 - inv * inv * inv
            }
            Self::EaseOutQuart => {
                let inv = 1.0 - t;
                let inv2 = inv * inv;
                1.0 - inv2 * inv2
            }
            Self::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let inv = -2.0 * t + 2.0;
                    1.0 - (inv * inv * inv) * 0.5
                }
            }
            Self::EaseOutExpo => {
                if t >= 1.0 {
                    1.0
                } else {
                    1.0 - 2.0_f32.powf(-10.0 * t)
                }
            }
        }
    }

    /// Maps into Iced's built-in `Easing` enum for `iced::Animation<T>` bindings.
    #[inline]
    pub fn to_iced_easing(self) -> Easing {
        match self {
            Self::Linear => Easing::Linear,
            Self::EaseOutCubic | Self::EaseOutQuart => Easing::EaseOutCubic,
            Self::EaseInOutCubic => Easing::EaseInOutCubic,
            Self::EaseOutExpo => Easing::EaseOutExpo,
        }
    }
}

/// Reusable animation timing + curve preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationPreset {
    pub duration: Duration,
    pub curve: MotionCurve,
}

impl AnimationPreset {
    pub const fn new(duration_ms: u64, curve: MotionCurve) -> Self {
        Self {
            duration: Duration::from_millis(duration_ms),
            curve,
        }
    }

    #[inline]
    pub fn sample_elapsed(self, elapsed: Duration) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        let raw = (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0);
        self.curve.sample(raw)
    }
}

/// Centralized **Quiet Precision** motion presets covering every UI transition category.
pub mod presets {
    use super::{AnimationPreset, MotionCurve};

    // Fade in / fade out
    pub const FADE_IN: AnimationPreset = AnimationPreset::new(180, MotionCurve::EaseOutCubic);
    pub const FADE_OUT: AnimationPreset = AnimationPreset::new(140, MotionCurve::EaseOutCubic);

    // Slide & navigation transitions
    pub const SLIDE_ROUTE: AnimationPreset = AnimationPreset::new(190, MotionCurve::EaseOutCubic);
    pub const SLIDE_PANEL: AnimationPreset = AnimationPreset::new(250, MotionCurve::EaseOutQuart);

    // Subtle scale transitions (restrained, never bouncy)
    pub const SCALE_SUBTLE: AnimationPreset = AnimationPreset::new(160, MotionCurve::EaseOutCubic);

    // Hover & press feedback
    pub const HOVER_FEEDBACK: AnimationPreset =
        AnimationPreset::new(120, MotionCurve::EaseOutCubic);
    pub const PRESS_FEEDBACK: AnimationPreset = AnimationPreset::new(90, MotionCurve::EaseOutCubic);

    // Panel opening and closing
    pub const SIDEBAR_TOGGLE: AnimationPreset =
        AnimationPreset::new(230, MotionCurve::EaseOutCubic);
    pub const PLAYLISTS_COLLAPSE: AnimationPreset =
        AnimationPreset::new(210, MotionCurve::EaseOutQuart);
    pub const DISCLOSURE_SLIDE: AnimationPreset =
        AnimationPreset::new(230, MotionCurve::EaseOutQuart);
    pub const TAB_SWITCH: AnimationPreset = AnimationPreset::new(180, MotionCurve::EaseOutCubic);
    pub const LIKE_POP: AnimationPreset = AnimationPreset::new(280, MotionCurve::EaseOutCubic);
    pub const FULLSCREEN_OVERLAY: AnimationPreset =
        AnimationPreset::new(260, MotionCurve::EaseOutQuart);
    pub const FULLSCREEN_SIDE_PANEL: AnimationPreset =
        AnimationPreset::new(260, MotionCurve::EaseOutCubic);

    // Modal & popover transitions
    pub const MODAL_TRANSITION: AnimationPreset =
        AnimationPreset::new(210, MotionCurve::EaseOutCubic);
    pub const CONTEXT_MENU: AnimationPreset = AnimationPreset::new(150, MotionCurve::EaseOutQuart);
    pub const TOAST_TRANSITION: AnimationPreset =
        AnimationPreset::new(190, MotionCurve::EaseOutCubic);

    // Track & metadata coordinated transitions
    pub const TRACK_TRANSITION: AnimationPreset =
        AnimationPreset::new(340, MotionCurve::EaseOutQuart);

    // Artwork & background crossfade transitions
    pub const ARTWORK_CROSSFADE: AnimationPreset =
        AnimationPreset::new(320, MotionCurve::EaseOutCubic);
    pub const BACKDROP_CROSSFADE: AnimationPreset =
        AnimationPreset::new(520, MotionCurve::EaseInOutCubic);
    pub const ARTWORK_LOAD_REVEAL: AnimationPreset =
        AnimationPreset::new(220, MotionCurve::EaseOutCubic);

    // Lyrics emphasis & transitions
    pub const LYRIC_LINE_TRANSITION: AnimationPreset =
        AnimationPreset::new(240, MotionCurve::EaseOutCubic);
    pub const LYRIC_WORD_TRANSITION: AnimationPreset =
        AnimationPreset::new(110, MotionCurve::EaseOutCubic);

    // Loading indicator & progress smoothing constants
    pub const LOADING_CYCLE_SECS: f32 = 1.4;
    pub const ACCENT_LERP_RATE: f32 = 5.5;
    pub const EQ_CURVE_LERP_RATE: f32 = 13.0;
    pub const PROGRESS_LERP_RATE: f32 = 18.0;
    pub const VOLUME_LERP_RATE: f32 = 16.0;
    pub const LYRICS_SCROLL_OMEGA: f32 = 11.0;
    pub const NAV_INDICATOR_OMEGA: f32 = 16.0;
}

/// Reusable one-shot transition timer (`0.0 -> 1.0`) driven cleanly by `Instant`.
#[derive(Debug, Clone)]
pub struct TimedTransition {
    preset: AnimationPreset,
    started_at: Option<Instant>,
    completed: bool,
}

impl TimedTransition {
    pub fn settled(preset: AnimationPreset) -> Self {
        Self {
            preset,
            started_at: None,
            completed: true,
        }
    }

    /// Starts (or restarts) the transition from `0.0` at `now`.
    pub fn trigger(&mut self, now: Instant) {
        self.started_at = Some(now);
        self.completed = false;
    }

    /// Immediately finishes the transition at `1.0`.
    pub fn finish(&mut self) {
        self.started_at = None;
        self.completed = true;
    }

    /// Returns eased progress in `0.0..=1.0`.
    pub fn progress(&self, now: Instant) -> f32 {
        if self.completed {
            return 1.0;
        }
        let Some(start) = self.started_at else {
            return 1.0;
        };
        let elapsed = now.saturating_duration_since(start);
        self.preset.sample_elapsed(elapsed)
    }

    /// Advances internal completion flag and returns `true` if still actively animating.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.completed {
            return false;
        }
        let Some(start) = self.started_at else {
            self.completed = true;
            return false;
        };
        if now.saturating_duration_since(start) >= self.preset.duration {
            self.completed = true;
            self.started_at = None;
            false
        } else {
            true
        }
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        if self.completed {
            return false;
        }
        match self.started_at {
            Some(start) => now.saturating_duration_since(start) < self.preset.duration,
            None => false,
        }
    }
}

/// Zero-overshoot critically-damped spring for fluid scrolling and selection indicators.
#[derive(Debug, Clone, Copy)]
pub struct CriticallyDampedSpring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    omega: f32,
    epsilon: f32,
}

impl CriticallyDampedSpring {
    pub fn new(initial: f32, omega: f32, epsilon: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            omega: omega.max(1.0),
            epsilon: epsilon.max(1e-5),
        }
    }

    pub fn set_target(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Jumps immediately without spring inertia (used for user drag/scroll sync).
    pub fn snap(&mut self, value: f32) {
        if value.is_finite() {
            self.value = value;
            self.target = value;
            self.velocity = 0.0;
        }
    }

    pub fn is_moving(&self) -> bool {
        (self.target - self.value).abs() > self.epsilon || self.velocity.abs() > self.epsilon * 2.0
    }

    /// Exact analytical critically-damped spring step (`dt` in seconds).
    /// Returns `true` while still moving toward `target`.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.is_moving() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let dt = dt.clamp(0.0005, 0.05);
        let x0 = self.value - self.target;
        let v0 = self.velocity;
        let w = self.omega;
        let exp = (-w * dt).exp();

        let next_x = (x0 + (v0 + w * x0) * dt) * exp;
        let next_v = (v0 - w * (v0 + w * x0) * dt) * exp;

        self.value = self.target + next_x;
        self.velocity = next_v;

        if !self.is_moving() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Frame-rate-independent exponential smoothing (`1 - exp(-rate * dt)`).
/// Returns `(new_value, still_moving)`.
#[inline]
pub fn exp_approach(current: f32, target: f32, rate: f32, dt: f32, epsilon: f32) -> (f32, bool) {
    let diff = target - current;
    if diff.abs() <= epsilon {
        (target, false)
    } else {
        let alpha = 1.0 - (-rate * dt.clamp(0.0005, 0.05)).exp();
        let next = current + diff * alpha;
        let moving = (target - next).abs() > epsilon;
        if moving {
            (next, true)
        } else {
            (target, false)
        }
    }
}

/// Maps a normalized master transition progress `t` (`0.0..=1.0`) into a staggered sub-window
/// `[start, end]` with its own easing curve (for coordinated multi-element track transitions).
#[inline]
pub fn staggered(t: f32, start: f32, end: f32, curve: MotionCurve) -> f32 {
    if end <= start {
        return if t >= end { 1.0 } else { 0.0 };
    }
    let local = ((t - start) / (end - start)).clamp(0.0, 1.0);
    curve.sample(local)
}

/// Linear scalar interpolation.
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// Linear RGBA color interpolation.
#[inline]
pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

/// Subtle color alpha scaling helper for fade animations.
#[inline]
pub fn fade_color(color: Color, opacity: f32) -> Color {
    Color::from_rgba(
        color.r,
        color.g,
        color.b,
        (color.a * opacity).clamp(0.0, 1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_curves_satisfy_endpoints_and_monotonicity() {
        for curve in [
            MotionCurve::Linear,
            MotionCurve::EaseOutCubic,
            MotionCurve::EaseOutQuart,
            MotionCurve::EaseInOutCubic,
            MotionCurve::EaseOutExpo,
        ] {
            assert!((curve.sample(0.0) - 0.0).abs() < 1e-5);
            assert!((curve.sample(1.0) - 1.0).abs() < 1e-5);
            let mut prev = 0.0;
            for step in 1..=20 {
                let v = curve.sample(step as f32 / 20.0);
                assert!(v >= prev - 1e-5 && v <= 1.0001);
                prev = v;
            }
        }
    }

    #[test]
    fn critically_damped_spring_converges_without_overshoot() {
        let mut spring = CriticallyDampedSpring::new(0.0, 12.0, 0.001);
        spring.set_target(1.0);
        for _ in 0..120 {
            spring.step(1.0 / 60.0);
            assert!(
                spring.value >= 0.0 && spring.value <= 1.0005,
                "spring overshot: {}",
                spring.value
            );
        }
        assert!(!spring.is_moving());
        assert!((spring.value - 1.0).abs() < 1e-4);
    }

    #[test]
    fn timed_transition_transitions_from_active_to_settled() {
        let start = Instant::now();
        let mut tr = TimedTransition::settled(presets::FADE_IN);
        assert!(!tr.is_animating(start));
        assert_eq!(tr.progress(start), 1.0);

        tr.trigger(start);
        assert!(tr.is_animating(start));
        assert!(tr.progress(start) <= 0.01);

        let mid = start + Duration::from_millis(90);
        let p_mid = tr.progress(mid);
        assert!(p_mid > 0.5 && p_mid < 1.0);
        assert!(tr.tick(mid));

        let end = start + Duration::from_millis(220);
        assert!(!tr.tick(end));
        assert!(!tr.is_animating(end));
        assert_eq!(tr.progress(end), 1.0);
    }
}
