use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, Stroke};
use iced::widget::{
    button, column, container, mouse_area, row, rule, space, stack, text, toggler, vertical_slider,
};
use iced::{Element, Length, Padding, Point, Rectangle, Renderer, Theme};

use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, palette, typo};
use crate::audio::eq::{
    EQ_BAND_COUNT, EQ_FREQUENCIES, EQ_LABELS, EQ_MAX_DB, EQ_MIN_DB, EqPreset, log_freq_position,
};
use crate::ui::icons;

const SLIDER_HEIGHT: f32 = 168.0;
const SPLINE_PAD_Y: f32 = 8.0;

/// Floating dark glassmorphic 10-Band Equalizer modal (`#131317`, `1px` `#22222A`, `12px` radius)
/// with preset pills, On/Off toggle, Reset button, 10 vertical sliders, and an interactive
/// logarithmic `iced::widget::canvas` frequency response curve with draggable control points.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let enabled = state.config.equalizer.enabled;
    let active_preset = state.config.equalizer.preset;
    let bands = state.config.equalizer.bands;

    // Header: Icon + Title + On/Off toggle | Reset + Close
    let header = row![
        row![
            icons::sliders(
                16.0,
                if enabled {
                    palette::TEXT_PRIMARY
                } else {
                    palette::TEXT_SECONDARY
                }
            ),
            text("Equalizer")
                .size(15)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
            toggler(enabled)
                .on_toggle(Message::ToggleEqEnabled)
                .size(16)
                .style(theme::quiet_toggler),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
        space::horizontal(),
        row![
            button(text("Reset").size(11).font(typo::FONT_MEDIUM))
                .padding([5, 10])
                .style(theme::secondary_button)
                .on_press(Message::ResetEq),
            button(icons::x(14.0, palette::TEXT_SECONDARY))
                .padding(6)
                .style(theme::ghost_button)
                .on_press(Message::ToggleEqModal),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    ]
    .align_y(Vertical::Center)
    .width(Length::Fill);

    // Preset pills row
    let mut presets_row = row![].spacing(6).align_y(Vertical::Center);
    for preset in EqPreset::ALL {
        let is_active = active_preset == preset;
        presets_row = presets_row.push(
            button(text(preset.label()).size(11).font(if is_active {
                typo::FONT_MEDIUM
            } else {
                typo::FONT_REGULAR
            }))
            .padding([5, 11])
            .style(theme::eq_preset_pill(is_active))
            .on_press(Message::SelectEqPreset(preset)),
        );
    }

    // dB readouts aligned directly above each band
    let mut db_labels = row![].spacing(0).width(Length::Fill);
    for gain in bands {
        let label = if gain > 0.05 {
            format!("+{gain:.1}")
        } else if gain < -0.05 {
            format!("{gain:.1}")
        } else {
            "0.0".to_owned()
        };
        let color = if !enabled {
            palette::TEXT_MUTED
        } else if gain.abs() >= 0.05 {
            palette::TEXT_PRIMARY
        } else {
            palette::TEXT_SECONDARY
        };
        db_labels = db_labels.push(
            container(text(label).size(10).font(typo::FONT_MONO).color(color))
                .width(Length::FillPortion(1))
                .align_x(Horizontal::Center),
        );
    }

    // Interactive logarithmic frequency response canvas + synchronized vertical sliders
    let spline_canvas = Canvas::new(EqSplineProgram { bands, enabled })
        .width(Length::Fill)
        .height(Length::Fixed(SLIDER_HEIGHT));

    let mut sliders_row = row![].spacing(0).width(Length::Fill);
    for (idx, gain) in bands.into_iter().enumerate() {
        let s = vertical_slider(EQ_MIN_DB..=EQ_MAX_DB, gain, move |val| {
            Message::EqBandChanged {
                band: idx,
                gain_db: val,
            }
        })
        .step(0.5_f32)
        .width(20.0)
        .height(Length::Fixed(SLIDER_HEIGHT))
        .style(theme::eq_vertical_slider(enabled));

        sliders_row = sliders_row.push(
            container(s)
                .width(Length::FillPortion(1))
                .align_x(Horizontal::Center),
        );
    }

    let graph_and_sliders = stack![spline_canvas, sliders_row]
        .width(Length::Fill)
        .height(Length::Fixed(SLIDER_HEIGHT));

    // Frequency labels aligned directly below each slider column
    let mut freq_labels = row![].spacing(0).width(Length::Fill);
    for label in EQ_LABELS {
        freq_labels = freq_labels.push(
            container(
                text(label)
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(palette::TEXT_MUTED),
            )
            .width(Length::FillPortion(1))
            .align_x(Horizontal::Center),
        );
    }

    // Scale legend on the left (+12 / 0 / -12 dB)
    let scale_axis = column![
        text("+12")
            .size(9)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        space::vertical(),
        text("0 dB")
            .size(9)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_SECONDARY),
        space::vertical(),
        text("-12")
            .size(9)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    ]
    .width(Length::Fixed(28.0))
    .height(Length::Fixed(SLIDER_HEIGHT))
    .align_x(Horizontal::Right);

    let eq_grid = row![
        column![
            space::vertical().height(Length::Fixed(18.0)),
            scale_axis,
            space::vertical().height(Length::Fixed(18.0)),
        ],
        column![db_labels, graph_and_sliders, freq_labels]
            .spacing(6)
            .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);

    let card_body = column![
        header,
        presets_row,
        rule::horizontal(1).style(theme::hairline_rule),
        eq_grid,
    ]
    .spacing(14)
    .width(Length::Fill);

    let card = mouse_area(
        container(card_body)
            .padding(20)
            .width(Length::Fixed(620.0))
            .style(theme::glass_modal_container),
    )
    .on_press(Message::Noop);

    let backdrop = mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(Padding {
                top: 24.0,
                right: 24.0,
                bottom: theme::layout::PLAYER_BAR_HEIGHT + 24.0,
                left: 24.0,
            })
            .style(theme::modal_backdrop),
    )
    .on_press(Message::ToggleEqModal);

    backdrop.into()
}

#[derive(Default)]
struct EqCanvasState {
    dragging_band: Option<usize>,
    hovered_band: Option<usize>,
}

struct EqSplineProgram {
    bands: [f32; EQ_BAND_COUNT],
    enabled: bool,
}

impl EqSplineProgram {
    fn band_x(width: f32, idx: usize) -> f32 {
        // Aligns logarithmically across the 10 ISO octave bands within the padded slider columns.
        let half_col = width / (EQ_BAND_COUNT as f32 * 2.0);
        let span = (width - half_col * 2.0).max(1.0);
        half_col + log_freq_position(EQ_FREQUENCIES[idx]) * span
    }

    fn gain_to_y(height: f32, db: f32) -> f32 {
        let usable_h = (height - SPLINE_PAD_Y * 2.0).max(1.0);
        let norm = (db.clamp(EQ_MIN_DB, EQ_MAX_DB) - EQ_MIN_DB) / (EQ_MAX_DB - EQ_MIN_DB);
        SPLINE_PAD_Y + (1.0 - norm) * usable_h
    }

    fn y_to_gain(height: f32, y: f32) -> f32 {
        let usable_h = (height - SPLINE_PAD_Y * 2.0).max(1.0);
        let norm = 1.0 - ((y - SPLINE_PAD_Y) / usable_h).clamp(0.0, 1.0);
        let raw = EQ_MIN_DB + norm * (EQ_MAX_DB - EQ_MIN_DB);
        // Snap cleanly to 0.5 dB steps matching the vertical sliders.
        (raw * 2.0).round() * 0.5
    }

    fn nearest_band(width: f32, x: f32) -> usize {
        let mut best_idx = 0usize;
        let mut best_dist = f32::MAX;
        for i in 0..EQ_BAND_COUNT {
            let d = (Self::band_x(width, i) - x).abs();
            if d < best_dist {
                best_dist = d;
                best_idx = i;
            }
        }
        best_idx
    }
}

impl canvas::Program<Message> for EqSplineProgram {
    type State = EqCanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let pos = cursor.position_in(bounds);

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(p) = pos {
                    let band = Self::nearest_band(bounds.width, p.x);
                    state.dragging_band = Some(band);
                    state.hovered_band = Some(band);
                    let gain_db = Self::y_to_gain(bounds.height, p.y);
                    return Some(
                        canvas::Action::publish(Message::EqBandChanged { band, gain_db })
                            .and_capture(),
                    );
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(band) = state.dragging_band
                    && let Some(p) = cursor.position()
                {
                    let local_y = p.y - bounds.y;
                    let gain_db = Self::y_to_gain(bounds.height, local_y);
                    return Some(
                        canvas::Action::publish(Message::EqBandChanged { band, gain_db })
                            .and_capture(),
                    );
                }
                let prev = state.hovered_band;
                state.hovered_band = pos.map(|p| Self::nearest_band(bounds.width, p.x));
                if state.hovered_band != prev {
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.dragging_band.take().is_some() {
                    return Some(canvas::Action::request_redraw());
                }
            }
            _ => {}
        }

        None
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.dragging_band.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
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
        if w <= 2.0 || h <= 2.0 {
            return vec![frame.into_geometry()];
        }

        let zero_y = Self::gain_to_y(h, 0.0);

        // 1. Horizontal gain grid lines (+12, +6, 0, -6, -12 dB)
        for db in [12.0_f32, 6.0, 0.0, -6.0, -12.0] {
            let y = Self::gain_to_y(h, db);
            let color = if db == 0.0 {
                palette::GRAPH_ZERO_LINE
            } else {
                palette::GRAPH_GRID_LINE
            };
            let line = Path::line(Point::new(0.0, y), Point::new(w, y));
            frame.stroke(&line, Stroke::default().with_width(1.0).with_color(color));
        }

        // 2. Logarithmic frequency anchor points
        let pts: Vec<Point> = self
            .bands
            .iter()
            .enumerate()
            .map(|(i, &db)| Point::new(Self::band_x(w, i), Self::gain_to_y(h, db)))
            .collect();

        // 3. Vertical frequency rails + bottom axis ticks
        for p in &pts {
            let rail = Path::line(
                Point::new(p.x, SPLINE_PAD_Y),
                Point::new(p.x, h - SPLINE_PAD_Y),
            );
            frame.stroke(
                &rail,
                Stroke::default()
                    .with_width(1.0)
                    .with_color(palette::GRAPH_RAIL_LINE),
            );
            let tick = Path::line(Point::new(p.x, h - 4.0), Point::new(p.x, h));
            frame.stroke(
                &tick,
                Stroke::default()
                    .with_width(1.0)
                    .with_color(palette::GRAPH_ZERO_LINE),
            );
        }

        // 4. Smooth Catmull-Rom cubic Bezier frequency response curve & area fill
        let curve = build_catmull_rom_path(&pts, false, zero_y);
        let area = build_catmull_rom_path(&pts, true, zero_y);

        let (stroke_color, fill_color) = if self.enabled {
            (palette::ACCENT, palette::GRAPH_FILL_ACTIVE)
        } else {
            (palette::TEXT_MUTED, palette::GRAPH_FILL_MUTED)
        };

        frame.fill(&area, fill_color);
        frame.stroke(
            &curve,
            Stroke::default().with_width(2.0).with_color(stroke_color),
        );

        // 5. Interactive control point halos for active/hovered band
        for (idx, p) in pts.iter().enumerate() {
            let is_active = state.dragging_band == Some(idx) || state.hovered_band == Some(idx);
            if is_active {
                let halo = Path::circle(*p, 9.0);
                frame.fill(&halo, palette::ACCENT_SOFT);
            }
        }

        vec![frame.into_geometry()]
    }
}

/// Converts 10 band anchor points into a smooth Catmull-Rom cubic Bezier path (open stroke or
/// closed area anchored to the `0 dB` centerline).
fn build_catmull_rom_path(pts: &[Point], close_to_zero: bool, zero_y: f32) -> Path {
    Path::new(|builder| {
        if pts.is_empty() {
            return;
        }
        builder.move_to(pts[0]);

        for i in 0..pts.len().saturating_sub(1) {
            let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
            let p1 = pts[i];
            let p2 = pts[i + 1];
            let p3 = if i + 2 < pts.len() {
                pts[i + 2]
            } else {
                pts[pts.len() - 1]
            };

            let c1 = Point::new(p1.x + (p2.x - p0.x) / 6.0, p1.y + (p2.y - p0.y) / 6.0);
            let c2 = Point::new(p2.x - (p3.x - p1.x) / 6.0, p2.y - (p3.y - p1.y) / 6.0);
            builder.bezier_curve_to(c1, c2, p2);
        }

        if close_to_zero && let (Some(first), Some(last)) = (pts.first(), pts.last()) {
            builder.line_to(Point::new(last.x, zero_y));
            builder.line_to(Point::new(first.x, zero_y));
            builder.close();
        }
    })
}
