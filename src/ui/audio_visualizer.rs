use iced::mouse;
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::app::message::Message;
use crate::app::theme;
use crate::audio::visualizer::{MINI_BAR_COUNT, SPECTRUM_BAR_COUNT, WAVEFORM_POINTS};

// ============================================================================
// 1. Real-Audio 4-Band Indicator Bars (Zero Fake Random/Sine Data)
// ============================================================================

/// Renders a crisp 4-bar audio level indicator driven strictly by real audio output energy
/// (`[f32; 4]` from `AudioVisualizerState::mini_bars`), settling calmly to a flat minimal resting
/// baseline when paused or silent.
pub fn mini_bars_canvas<'a>(
    levels: [f32; MINI_BAR_COUNT],
    color: Color,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    Canvas::new(RealMiniBars { levels, color })
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .into()
}

struct RealMiniBars {
    levels: [f32; MINI_BAR_COUNT],
    color: Color,
}

impl canvas::Program<Message> for RealMiniBars {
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
        let w = bounds.width;
        let h = bounds.height;
        if w < 4.0 || h < 4.0 {
            return vec![frame.into_geometry()];
        }

        let bar_count = MINI_BAR_COUNT;
        let gap = (w * 0.14).max(1.5);
        let bar_w = ((w - gap * (bar_count as f32 - 1.0)) / bar_count as f32).max(2.0);
        let min_h = (h * 0.16).max(2.2);

        for (i, &lvl) in self.levels.iter().enumerate() {
            let clamped = lvl.clamp(0.0, 1.0);
            let bar_h = (min_h + clamped * (h - min_h)).clamp(min_h, h);
            let x = i as f32 * (bar_w + gap);
            let y = h - bar_h;
            let alpha = 0.42 + clamped * 0.58;

            let rect = Path::rounded_rectangle(
                Point::new(x, y),
                Size::new(bar_w, bar_h),
                (bar_w * 0.5).into(),
            );
            frame.fill(&rect, theme::with_alpha(self.color, alpha));
        }

        vec![frame.into_geometry()]
    }
}

// ============================================================================
// 2. Real-Time Spectrum + Waveform Renderer (Embedded inside Equalizer Graph)
// ============================================================================

/// Draws real-time frequency spectrum bars (with peak-hold caps) and/or oscilloscope waveform
/// directly into an existing `canvas::Frame`, crossfading cleanly via `mode_blend`:
/// - `mode_blend == 0.0` -> Pure logarithmic Spectrum Bars (`32 Hz .. 16 kHz`)
/// - `mode_blend == 1.0` -> Pure real-time Waveform oscilloscope
/// - Values between `0.0..1.0` -> Smooth opacity crossfade during mode switch
/// - `visibility` (`0.0..=1.0`) -> Overall fade (`0.0` when `VisualizerMode::Off`).
#[allow(clippy::too_many_arguments)]
pub fn draw_realtime_audio_layer(
    frame: &mut Frame,
    width: f32,
    height: f32,
    pad_y: f32,
    spectrum: &[f32; SPECTRUM_BAR_COUNT],
    peaks: &[f32; SPECTRUM_BAR_COUNT],
    waveform: &[f32; WAVEFORM_POINTS],
    mode_blend: f32,
    visibility: f32,
    accent: Color,
    eq_enabled: bool,
) {
    let vis = visibility.clamp(0.0, 1.0);
    if vis <= 0.005 || width <= 8.0 || height <= 8.0 {
        return;
    }

    let tk = theme::active_tokens();
    let spectrum_alpha = (1.0 - mode_blend.clamp(0.0, 1.0)) * vis;
    let waveform_alpha = mode_blend.clamp(0.0, 1.0) * vis;
    let tint = if eq_enabled {
        theme::mix(tk.text, accent, 0.35)
    } else {
        tk.muted
    };
    let usable_h = (height - pad_y * 2.0).max(1.0);
    let bottom_y = height - pad_y * 0.6;

    // 1. Logarithmic 32-band Spectrum Bars with subtle natural peak caps
    if spectrum_alpha > 0.01 {
        let count = SPECTRUM_BAR_COUNT as f32;
        let slot_w = width / count;
        let bar_w = (slot_w * 0.62).clamp(2.0, 14.0);
        let x_inset = (slot_w - bar_w) * 0.5;
        let max_bar_h = usable_h * 0.88;

        for i in 0..SPECTRUM_BAR_COUNT {
            let lvl = spectrum[i].clamp(0.0, 1.0);
            let peak = peaks[i].clamp(0.0, 1.0);
            let x = i as f32 * slot_w + x_inset;

            if lvl > 0.004 {
                let bar_h = (lvl * max_bar_h).max(2.0);
                let y = bottom_y - bar_h;
                let bar_alpha = (0.09 + lvl * 0.20) * spectrum_alpha;
                let rect = Path::rounded_rectangle(
                    Point::new(x, y),
                    Size::new(bar_w, bar_h),
                    (bar_w * 0.35).min(3.0).into(),
                );
                frame.fill(&rect, theme::with_alpha(tint, bar_alpha));
            }

            if peak > 0.02 {
                let peak_y = bottom_y - (peak * max_bar_h).max(2.0) - 2.0;
                let cap = Path::rounded_rectangle(
                    Point::new(x, peak_y.max(pad_y * 0.5)),
                    Size::new(bar_w, 1.8),
                    1.0.into(),
                );
                frame.fill(
                    &cap,
                    theme::with_alpha(tk.text, (0.14 + peak * 0.28) * spectrum_alpha),
                );
            }
        }
    }

    // 2. Smooth Real-Time PCM Oscilloscope Waveform
    if waveform_alpha > 0.01 {
        let mid_y = height * 0.5;
        let amp = usable_h * 0.44;
        let step_x = width / (WAVEFORM_POINTS.saturating_sub(1).max(1)) as f32;

        let path = Path::new(|b| {
            for (i, &sample) in waveform.iter().enumerate() {
                let x = i as f32 * step_x;
                let y = (mid_y - sample.clamp(-1.0, 1.0) * amp)
                    .clamp(pad_y * 0.5, height - pad_y * 0.5);
                if i == 0 {
                    b.move_to(Point::new(x, y));
                } else {
                    b.line_to(Point::new(x, y));
                }
            }
        });

        frame.stroke(
            &path,
            Stroke::default()
                .with_width(4.5)
                .with_color(theme::with_alpha(tint, 0.12 * waveform_alpha)),
        );
        frame.stroke(
            &path,
            Stroke::default()
                .with_width(1.6)
                .with_color(theme::with_alpha(tint, 0.42 * waveform_alpha)),
        );
    }
}

/// Standalone horizontal real-audio spectrum bar visualizer strip (used by Retro Player & visualizers).
pub fn spectrum_canvas<'a>(
    spectrum: [f32; SPECTRUM_BAR_COUNT],
    accent: Color,
    rms_energy: f32,
    height: f32,
) -> Element<'a, Message> {
    Canvas::new(StandaloneSpectrum {
        spectrum,
        accent,
        rms_energy: rms_energy.clamp(0.0, 1.0),
    })
    .width(Length::Fill)
    .height(Length::Fixed(height))
    .into()
}

struct StandaloneSpectrum {
    spectrum: [f32; SPECTRUM_BAR_COUNT],
    accent: Color,
    rms_energy: f32,
}

impl canvas::Program<Message> for StandaloneSpectrum {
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
        let w = bounds.width;
        let h = bounds.height;
        if w < 8.0 || h < 6.0 {
            return vec![frame.into_geometry()];
        }
        let tk = theme::active_tokens();
        let tint = if theme::is_monochrome_color(self.accent) {
            tk.text
        } else {
            theme::mix(tk.text, self.accent, 0.55)
        };
        let count = SPECTRUM_BAR_COUNT;
        let slot = w / count as f32;
        let bar_w = (slot * 0.56).clamp(2.0, 8.0);
        let inset = (slot - bar_w) * 0.5;
        let mid_y = h * 0.5;
        let max_h = (h - 4.0).max(4.0);

        for i in 0..count {
            let lvl = (self.spectrum[i] * (0.85 + self.rms_energy * 0.3)).clamp(0.0, 1.0);
            let bh = (3.0 + lvl * (max_h - 3.0)).min(max_h);
            let x = i as f32 * slot + inset;
            let y = mid_y - bh * 0.5;
            let rect = Path::rounded_rectangle(
                Point::new(x, y),
                Size::new(bar_w, bh),
                (bar_w * 0.5).into(),
            );
            frame.fill(&rect, theme::with_alpha(tint, 0.25 + lvl * 0.72));
        }

        vec![frame.into_geometry()]
    }
}
