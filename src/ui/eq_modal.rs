use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, Stroke};
use iced::widget::{button, column, container, mouse_area, row, slider, space, text};
use iced::{Color, Element, Length, Padding, Point, Rectangle, Renderer, Theme};

use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::audio::eq::{
    EQ_BAND_COUNT, EQ_FREQUENCIES, EQ_MAX_DB, EQ_MIN_DB, EQ_PREAMP_MAX_DB, EQ_PREAMP_MIN_DB,
    EQ_SHORT_LABELS, EqPreset, log_freq_position,
};
use crate::audio::visualizer::{SPECTRUM_BAR_COUNT, VisualizerMode, WAVEFORM_POINTS};
use crate::ui::animated_controls::{animated_toggle, equal_sliding_segmented_bar};
use crate::ui::{audio_visualizer, icons};

const GRAPH_HEIGHT: f32 = 210.0;
const SPLINE_PAD_Y: f32 = 16.0;

/// Floating matte-obsidian Equalizer modal with real-time audio visualization:
/// - Header: EQ sliders icon + `"Эквалайзер"`, live visualizer mode selector (`Спектр | Волна | Скрыть`),
///   monochrome toggle switch, close `×`
/// - Full-width segmented preset bar (`Flat`, `Club`, `Bass boost`, `Vocal`, `Air`)
/// - Direct-drag 10-band Catmull-Rom spline overlaid directly on real-time FFT spectrum / waveform
///   output aligned to the exact same `32 Hz .. 16 kHz` logarithmic axis
/// - Preamp section (`Предусилитель`) with live dB pill badge & smooth slider.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let enabled = state.config.equalizer.enabled;
    let active_preset = state.config.equalizer.preset;
    let display_bands = state.anim.display_eq_bands;
    let preamp_db = state.anim.display_preamp_db;
    let progress = state
        .anim
        .eq_modal
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    let mut vis_pills = row![]
        .spacing(2)
        .width(Length::Fill)
        .align_y(Vertical::Center);
    for mode in VisualizerMode::ALL {
        let active = state.visualizer.mode == mode;
        vis_pills = vis_pills.push(
            button(
                container(text(mode.label_ru()).size(10).font(if active {
                    typo::FONT_SEMIBOLD
                } else {
                    typo::FONT_REGULAR
                }))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding(0)
            .style(theme::sliding_pill_button(active, 12.0))
            .on_press(Message::SelectVisualizerMode(mode)),
        );
    }
    let vis_switcher = equal_sliding_segmented_bar(
        state.anim.vis_mode_pill.value,
        VisualizerMode::ALL.len(),
        2.0,
        Length::Fixed(186.0),
        24.0,
        12.0,
        2,
        1.0,
        vis_pills,
    );

    let header = row![
        row![
            icons::sliders(
                18.0,
                if enabled {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                }
            ),
            text("Эквалайзер")
                .size(20)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::WHITE),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
        space::horizontal(),
        row![
            vis_switcher,
            animated_toggle(
                state.anim.toggles.eq_enabled,
                enabled,
                20.0,
                Message::ToggleEqEnabled,
            ),
            button(icons::x(15.0, palette::TEXT_SECONDARY))
                .padding(6)
                .style(theme::ghost_button)
                .on_press(Message::ToggleEqModal),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    ]
    .align_y(Vertical::Center)
    .width(Length::Fill);

    // Full-width segmented preset selector (Flat | Club | Bass boost | Vocal | Air)
    let mut presets_row = row![].spacing(4).width(Length::Fill).height(Length::Fill);
    for preset in EqPreset::BUILTIN {
        let is_active = active_preset == preset;
        presets_row = presets_row.push(
            button(
                container(text(preset.label()).size(12).font(if is_active {
                    typo::FONT_SEMIBOLD
                } else {
                    typo::FONT_REGULAR
                }))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding(0)
            .style(theme::sliding_pill_button(is_active, 8.0))
            .on_press(Message::SelectEqPreset(preset)),
        );
    }

    let preset_bar = equal_sliding_segmented_bar(
        state.anim.eq_preset_pill.value,
        EqPreset::BUILTIN.len(),
        4.0,
        Length::Fill,
        32.0,
        8.0,
        4,
        state.anim.eq_preset_pill_alpha,
        presets_row,
    );

    // Scale axis labels on the left (+12 / +6 / 0 / -6 / -12)
    let scale_axis = column![
        text("+12")
            .size(10)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        space::vertical(),
        text("+6")
            .size(10)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        space::vertical(),
        text("0")
            .size(10)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_SECONDARY),
        space::vertical(),
        text("-6")
            .size(10)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        space::vertical(),
        text("-12")
            .size(10)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    ]
    .width(Length::Fixed(28.0))
    .height(Length::Fixed(GRAPH_HEIGHT))
    .padding(Padding {
        top: 6.0,
        right: 4.0,
        bottom: 6.0,
        left: 0.0,
    })
    .align_x(Horizontal::Right);

    // Interactive 10-band EQ spline + real-time FFT spectrum / oscilloscope waveform backdrop
    let spline_canvas = Canvas::new(EqSplineProgram {
        bands: display_bands,
        spectrum: state.visualizer.spectrum,
        peaks: state.visualizer.peaks,
        waveform: state.visualizer.waveform,
        vis_mode_blend: state.anim.visualizer_mode_blend,
        vis_visibility: state.anim.visualizer_visibility,
        enabled,
        accent,
    })
    .width(Length::Fill)
    .height(Length::Fixed(GRAPH_HEIGHT));

    // Frequency + live dB readouts aligned underneath each band node
    let mut band_readouts = row![].spacing(0).width(Length::Fill);
    for (idx, label) in EQ_SHORT_LABELS.iter().enumerate() {
        let gain = state.config.equalizer.bands[idx];
        let db_str = if gain > 0.05 {
            format!("+{:.0}", gain)
        } else if gain < -0.05 {
            format!("{:.0}", gain)
        } else {
            "0".to_owned()
        };
        let db_color = if !enabled {
            palette::TEXT_MUTED
        } else if gain.abs() > 0.05 {
            palette::WHITE
        } else {
            palette::TEXT_MUTED
        };
        band_readouts = band_readouts.push(
            container(
                column![
                    text(*label)
                        .size(11)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_SECONDARY),
                    text(db_str).size(10).font(typo::FONT_MONO).color(db_color),
                ]
                .spacing(2)
                .align_x(Horizontal::Center),
            )
            .width(Length::FillPortion(1))
            .align_x(Horizontal::Center),
        );
    }

    let graph_well = container(
        column![
            row![scale_axis, spline_canvas]
                .spacing(6)
                .width(Length::Fill),
            row![
                space::horizontal().width(Length::Fixed(34.0)),
                band_readouts,
            ]
            .width(Length::Fill),
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .padding(Padding {
        top: 14.0,
        right: 16.0,
        bottom: 14.0,
        left: 12.0,
    })
    .width(Length::Fill)
    .style(theme::eq_canvas_well(accent));

    // Preamp section ("Предусилитель" + live dB pill badge + Reset + slider)
    let preamp_label = if preamp_db > 0.05 {
        format!("+{preamp_db:.0} дБ")
    } else if preamp_db < -0.05 {
        format!("{preamp_db:.0} дБ")
    } else {
        "0 дБ".to_owned()
    };

    let preamp_section = column![
        row![
            text("Предусилитель")
                .size(14)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_PRIMARY),
            space::horizontal(),
            button(text("Сбросить").size(11).color(palette::TEXT_MUTED))
                .padding([4, 8])
                .style(theme::ghost_button)
                .on_press(Message::ResetEq),
            container(text(preamp_label).size(12).font(typo::FONT_MONO).color(
                if enabled && preamp_db.abs() > 0.05 {
                    palette::WHITE
                } else {
                    palette::TEXT_PRIMARY
                }
            ),)
            .padding([4, 12])
            .style(theme::status_badge(
                Color::from_rgba(1.0, 1.0, 1.0, 0.07),
                palette::BORDER_GLASS,
            )),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        slider(
            EQ_PREAMP_MIN_DB..=EQ_PREAMP_MAX_DB,
            state.config.equalizer.preamp_db,
            Message::EqPreampChanged,
        )
        .step(0.5_f32)
        .style(theme::glow_slider(accent))
        .width(Length::Fill),
    ]
    .spacing(10)
    .width(Length::Fill);

    let card_body = column![header, preset_bar, graph_well, preamp_section]
        .spacing(16)
        .width(Length::Fill);

    let slide_offset = (1.0 - progress) * 18.0;

    let card = mouse_area(
        container(card_body)
            .padding(22)
            .width(Length::Fixed(650.0))
            .style(theme::glass_modal_tinted(accent, 0.25 + 0.75 * progress)),
    )
    .on_press(Message::Noop);

    mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(Padding {
                top: 24.0 + slide_offset,
                right: 24.0,
                bottom: layout::PLAYER_DOCK_TOTAL_HEIGHT + 16.0,
                left: 24.0,
            })
            .style(theme::modal_backdrop_animated(progress)),
    )
    .on_press(Message::ToggleEqModal)
    .into()
}

#[derive(Default)]
struct EqCanvasState {
    dragging_band: Option<usize>,
    hovered_band: Option<usize>,
    grid_cache: canvas::Cache,
}

struct EqSplineProgram {
    bands: [f32; EQ_BAND_COUNT],
    spectrum: [f32; SPECTRUM_BAR_COUNT],
    peaks: [f32; SPECTRUM_BAR_COUNT],
    waveform: [f32; WAVEFORM_POINTS],
    vis_mode_blend: f32,
    vis_visibility: f32,
    enabled: bool,
    accent: Color,
}

impl EqSplineProgram {
    fn band_x(width: f32, idx: usize) -> f32 {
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
                if let Some(_active_band) = state.dragging_band
                    && let Some(p) = cursor.position()
                {
                    let local_x = (p.x - bounds.x).clamp(0.0, bounds.width);
                    let local_y = p.y - bounds.y;
                    let band = Self::nearest_band(bounds.width, local_x);
                    state.dragging_band = Some(band);
                    state.hovered_band = Some(band);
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
            mouse::Interaction::Pointer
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
        let w = bounds.width;
        let h = bounds.height;
        if w <= 4.0 || h <= 4.0 {
            return vec![];
        }

        // Layer 1 (Cached): Static horizontal dB grid & vertical frequency column rails.
        let grid_geo = state.grid_cache.draw(renderer, bounds.size(), |frame| {
            for db in [12.0_f32, 6.0, 0.0, -6.0, -12.0] {
                let y = Self::gain_to_y(h, db);
                let color = if db == 0.0 {
                    palette::GRAPH_ZERO_LINE
                } else {
                    palette::GRAPH_GRID_LINE
                };
                frame.stroke(
                    &Path::line(Point::new(0.0, y), Point::new(w, y)),
                    Stroke::default().with_width(1.0).with_color(color),
                );
            }
            for i in 0..EQ_BAND_COUNT {
                let x = Self::band_x(w, i);
                frame.stroke(
                    &Path::line(
                        Point::new(x, SPLINE_PAD_Y * 0.5),
                        Point::new(x, h - SPLINE_PAD_Y * 0.5),
                    ),
                    Stroke::default()
                        .with_width(1.0)
                        .with_color(palette::GRAPH_RAIL_LINE),
                );
            }
        });

        // Layer 2 (Dynamic): Real-time audio FFT spectrum / waveform + 10-band EQ spline & nodes.
        let mut frame = Frame::new(renderer, bounds.size());

        // Real-time audio output visualization directly behind the EQ curve.
        audio_visualizer::draw_realtime_audio_layer(
            &mut frame,
            w,
            h,
            SPLINE_PAD_Y,
            &self.spectrum,
            &self.peaks,
            &self.waveform,
            self.vis_mode_blend,
            self.vis_visibility,
            self.accent,
            self.enabled,
        );

        let zero_y = Self::gain_to_y(h, 0.0);

        // Zero-allocation stack array for the 10 band anchor positions.
        let pts: [Point; EQ_BAND_COUNT] = std::array::from_fn(|i| {
            Point::new(Self::band_x(w, i), Self::gain_to_y(h, self.bands[i]))
        });

        let curve = build_catmull_rom_path(&pts, false, zero_y);
        let area = build_catmull_rom_path(&pts, true, zero_y);

        let neon = if self.enabled {
            self.accent
        } else {
            palette::TEXT_MUTED
        };
        let core = if self.enabled {
            palette::mix(Color::WHITE, self.accent, 0.28)
        } else {
            palette::TEXT_SECONDARY
        };

        frame.fill(
            &area,
            palette::with_alpha(neon, if self.enabled { 0.07 } else { 0.025 }),
        );

        if self.enabled {
            frame.stroke(
                &curve,
                Stroke::default()
                    .with_width(6.0)
                    .with_color(palette::with_alpha(neon, 0.14)),
            );
        }
        frame.stroke(&curve, Stroke::default().with_width(2.0).with_color(core));

        for (idx, p) in pts.iter().enumerate() {
            let is_active = state.dragging_band == Some(idx) || state.hovered_band == Some(idx);

            if self.enabled && is_active {
                frame.fill(&Path::circle(*p, 11.0), palette::with_alpha(neon, 0.18));
            }

            let ring_r = if is_active { 6.0 } else { 4.8 };
            frame.fill(&Path::circle(*p, ring_r), palette::BG_BASE);
            frame.stroke(
                &Path::circle(*p, ring_r),
                Stroke::default()
                    .with_width(if is_active { 2.2 } else { 1.8 })
                    .with_color(if is_active { Color::WHITE } else { core }),
            );
        }

        vec![grid_geo, frame.into_geometry()]
    }
}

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
