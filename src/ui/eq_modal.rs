use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, Stroke};
use iced::widget::{
    button, column, container, mouse_area, row, rule, scrollable, slider, space, text_input,
    vertical_slider,
};
use iced::{Color, Element, Length, Padding, Point, Rectangle, Renderer, Theme};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, typo};
use crate::audio::commands::{ReverbPreset, SpatialMode};
use crate::audio::eq::{
    EQ_BAND_COUNT, EQ_FREQUENCIES, EQ_MAX_DB, EQ_MIN_DB, EQ_PREAMP_MAX_DB, EQ_PREAMP_MIN_DB,
    EQ_SHORT_LABELS, EqPreset, log_freq_position,
};
use crate::audio::visualizer::{SPECTRUM_BAR_COUNT, VisualizerMode, WAVEFORM_POINTS};
use crate::ui::animated_controls::{animated_toggle, interactive_equal_slidebar, slidebar_label};
use crate::ui::smooth_scroll::{motion_text as text, smooth_scroll};
use crate::ui::{audio_visualizer, icons};

const GRAPH_HEIGHT: f32 = 196.0;
const SPLINE_PAD_Y: f32 = 16.0;

/// Dotify-inspired Sound Panel anchored over the Equalizer button (`d3_024.png` / `d3_028.png`):
/// - **Скорость**: Slowed (0.85×) / Default (1.0×) / Speed (1.2×) white-selected pills + fine slider
/// - **Эквалайзер**: Built-in & saved custom presets, thick vertical capsule sliders (with 1-click
///   toggle to Sona's Catmull-Rom Spline + live FFT analyzer graph), horizontal `Усиление` capsule
/// - **Пространство**: Circular 8D / 16D spatial audio, Freeverb Echo (Комната / Зал / Атмосфера),
///   and `Запомнить` per-track memory button.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();
    let enabled = state.config.equalizer.enabled;
    let active_preset = state.config.equalizer.preset;
    let display_bands = state.anim.display_eq_bands;
    let preamp_db = state.anim.display_preamp_db;
    let speed = state.player.playback_speed;
    let fx = state.config.equalizer.sound_effects;
    let progress = state
        .anim
        .eq_modal
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    // ------------------------------------------------------------------------
    // Header: Title + Capsules/Graph view toggle + Master EQ toggle + Close ×
    // ------------------------------------------------------------------------
    let header = row![
        row![
            icons::sliders(18.0, if enabled { tk.text } else { tk.muted }),
            text(t(lang, "Панель звука", "Sound Panel"))
                .size(19)
                .font(typo::bold())
                .color(tk.text),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
        space::horizontal(),
        row![
            button(
                text(if state.eq_graph_mode {
                    t(lang, "Капсулы", "Capsules")
                } else {
                    t(lang, "График FFT", "FFT Graph")
                })
                .size(11)
                .font(typo::medium()),
            )
            .padding([5, 11])
            .style(theme::glass_pill_button)
            .on_press(Message::ToggleEqViewMode),
            animated_toggle(
                state.anim.toggles.eq_enabled,
                enabled,
                20.0,
                Message::ToggleEqEnabled,
            ),
            button(icons::x(14.0, tk.muted))
                .padding(6)
                .style(theme::ghost_button)
                .on_press(Message::ToggleEqModal),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
    ]
    .align_y(Vertical::Center)
    .width(Length::Fill);

    // ------------------------------------------------------------------------
    // 1. Скорость (Slowed / Default / Speed + fine slider)
    // ------------------------------------------------------------------------
    let speed_presets: [(&str, f32); 3] = [("Slowed", 0.85), ("Default", 1.0), ("Speed", 1.2)];
    let mut speed_pills = row![].spacing(6).align_y(Vertical::Center);
    for (lbl, val) in speed_presets {
        let active = (speed - val).abs() < 0.02;
        speed_pills = speed_pills.push(
            button(text(lbl).size(11.5).font(if active {
                typo::semibold()
            } else {
                typo::medium()
            }))
            .padding([6, 14])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SetPlaybackSpeed(val)),
        );
    }

    let speed_section = column![
        row![
            text(t(lang, "Скорость", "Speed"))
                .size(13)
                .font(typo::semibold())
                .color(tk.text),
            space::horizontal(),
            speed_pills,
        ]
        .spacing(10)
        .align_y(Vertical::Center),
        row![
            slider(0.50..=2.00_f32, speed, Message::SetPlaybackSpeed)
                .step(0.05_f32)
                .style(theme::capsule_slider)
                .width(Length::Fill),
            text(format!("{speed:.2}×"))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(if (speed - 1.0).abs() > 0.01 {
                    tk.text
                } else {
                    tk.muted
                })
                .width(Length::Fixed(46.0)),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
    ]
    .spacing(8)
    .width(Length::Fill);

    // ------------------------------------------------------------------------
    // 2. Эквалайзер: Built-in presets + Saved custom presets + Capsules OR FFT Graph
    // ------------------------------------------------------------------------
    let active_preset_idx = EqPreset::BUILTIN
        .iter()
        .position(|&p| p == active_preset)
        .unwrap_or(0);
    let mut preset_labels = row![].spacing(4).width(Length::Fill).height(Length::Fill);
    for preset in EqPreset::BUILTIN {
        let lbl = match (preset, lang.is_en()) {
            (EqPreset::Flat, false) => "Нейтральный",
            (EqPreset::BassBoost, false) => "Басы",
            (EqPreset::Club, false) => "Клуб",
            (EqPreset::Vocal, false) => "Вокал",
            (EqPreset::Air, false) => "Высокие",
            _ => preset.label(),
        };
        preset_labels = preset_labels.push(slidebar_label(
            lbl,
            active_preset == preset && state.config.equalizer.active_custom_preset_id.is_none(),
            11.5,
        ));
    }

    let preset_bar = interactive_equal_slidebar(
        EqPreset::BUILTIN.len(),
        active_preset_idx,
        state.anim.eq_preset_pill.value,
        4.0,
        Length::Fill,
        30.0,
        8.0,
        4.0,
        if state.config.equalizer.active_custom_preset_id.is_some() {
            0.0
        } else {
            state.anim.eq_preset_pill_alpha
        },
        |idx| Message::SelectEqPreset(EqPreset::BUILTIN[idx]),
        preset_labels,
    );

    // Custom saved EQ preset chips + inline quick-save row
    let mut custom_presets_row = row![].spacing(6).align_y(Vertical::Center);
    for cp in &state.config.equalizer.custom_presets {
        let is_active =
            state.config.equalizer.active_custom_preset_id.as_deref() == Some(cp.id.as_str());
        let select_id = cp.id.clone();
        let del_id = cp.id.clone();
        custom_presets_row = custom_presets_row.push(
            row![
                button(text(cp.name.clone()).size(11).font(if is_active {
                    typo::semibold()
                } else {
                    typo::regular()
                }),)
                .padding([4, 10])
                .style(if is_active {
                    theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
                } else {
                    theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
                })
                .on_press(Message::SelectCustomEqPreset(select_id)),
                button(icons::x(10.0, tk.subtle))
                    .padding([4, 5])
                    .style(theme::ghost_button)
                    .on_press(Message::DeleteCustomEqPreset(del_id)),
            ]
            .spacing(2)
            .align_y(Vertical::Center),
        );
    }

    let save_custom_row = row![
        text_input(
            t(
                lang,
                "Название своего пресета EQ...",
                "Custom EQ preset name..."
            ),
            &state.eq_preset_name_input,
        )
        .on_input(Message::EqPresetNameChanged)
        .on_submit(Message::SaveCustomEqPreset)
        .padding([6, 10])
        .size(11.5)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(t(lang, "Сохранить пресет", "Save preset"))
                .size(11.5)
                .font(typo::medium()),
        )
        .padding([6, 12])
        .style(theme::glass_pill_button)
        .on_press(Message::SaveCustomEqPreset),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let eq_visual_stage: Element<'_, Message> = if state.eq_graph_mode {
        // Sona's signature Catmull-Rom Spline + Real-Time FFT Spectrum / Oscilloscope Graph
        let active_vis_idx = VisualizerMode::ALL
            .iter()
            .position(|&m| m == state.visualizer.mode)
            .unwrap_or(0);
        let mut vis_labels = row![]
            .spacing(2)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Center);
        for mode in VisualizerMode::ALL {
            vis_labels = vis_labels.push(slidebar_label(
                mode.label(lang.is_en()),
                state.visualizer.mode == mode,
                10.0,
            ));
        }
        let vis_switcher = interactive_equal_slidebar(
            VisualizerMode::ALL.len(),
            active_vis_idx,
            state.anim.vis_mode_pill.value,
            2.0,
            Length::Fixed(186.0),
            24.0,
            12.0,
            2.0,
            1.0,
            |idx| Message::SelectVisualizerMode(VisualizerMode::ALL[idx]),
            vis_labels,
        );

        let scale_axis = column![
            text("+12").size(10).font(typo::FONT_MONO).color(tk.subtle),
            space::vertical(),
            text("+6").size(10).font(typo::FONT_MONO).color(tk.subtle),
            space::vertical(),
            text("0").size(10).font(typo::FONT_MONO).color(tk.muted),
            space::vertical(),
            text("-6").size(10).font(typo::FONT_MONO).color(tk.subtle),
            space::vertical(),
            text("-12").size(10).font(typo::FONT_MONO).color(tk.subtle),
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
                tk.subtle
            } else if gain.abs() > 0.05 {
                tk.text
            } else {
                tk.subtle
            };
            band_readouts = band_readouts.push(
                container(
                    column![
                        text(*label).size(10.5).font(typo::medium()).color(tk.muted),
                        text(db_str).size(9.5).font(typo::FONT_MONO).color(db_color),
                    ]
                    .spacing(2)
                    .align_x(Horizontal::Center),
                )
                .width(Length::FillPortion(1))
                .align_x(Horizontal::Center),
            );
        }

        container(
            column![
                row![space::horizontal(), vis_switcher].align_y(Vertical::Center),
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
            top: 10.0,
            right: 14.0,
            bottom: 12.0,
            left: 10.0,
        })
        .width(Length::Fill)
        .style(theme::eq_canvas_well(accent))
        .into()
    } else {
        // Dotify vertical thick capsule sliders (`d3_024.png` / `d3_028.png`)
        let mut capsules_row = row![]
            .spacing(6)
            .width(Length::Fill)
            .align_y(Vertical::Center);
        for (idx, label) in EQ_SHORT_LABELS.iter().enumerate() {
            let gain = state.config.equalizer.bands[idx];
            let db_str = if gain > 0.05 {
                format!("+{:.0}", gain)
            } else if gain < -0.05 {
                format!("{:.0}", gain)
            } else {
                "0".to_owned()
            };
            capsules_row = capsules_row.push(
                column![
                    text(db_str).size(10).font(typo::FONT_MONO).color(
                        if enabled && gain.abs() > 0.05 {
                            tk.text
                        } else {
                            tk.subtle
                        }
                    ),
                    vertical_slider(EQ_MIN_DB..=EQ_MAX_DB, gain, move |v| {
                        Message::EqBandChanged {
                            band: idx,
                            gain_db: v,
                        }
                    })
                    .step(0.5_f32)
                    .height(Length::Fixed(112.0))
                    .width(20.0)
                    .style(theme::capsule_vertical_slider(enabled)),
                    text(*label).size(10.5).font(typo::medium()).color(tk.muted),
                ]
                .spacing(6)
                .align_x(Horizontal::Center)
                .width(Length::FillPortion(1)),
            );
        }

        container(capsules_row)
            .padding([14, 12])
            .width(Length::Fill)
            .style(theme::eq_canvas_well(accent))
            .into()
    };

    // Horizontal "Усиление" (Preamp) capsule pill slider + Reset
    let db_unit = t(lang, "дБ", "dB");
    let preamp_label = if preamp_db > 0.05 {
        format!("+{preamp_db:.0} {db_unit}")
    } else if preamp_db < -0.05 {
        format!("{preamp_db:.0} {db_unit}")
    } else {
        format!("0 {db_unit}")
    };

    let preamp_section = column![
        row![
            text(t(lang, "Усиление", "Boost / Preamp"))
                .size(13)
                .font(typo::semibold())
                .color(tk.text),
            space::horizontal(),
            button(
                text(t(lang, "Сбросить всё", "Reset all"))
                    .size(11)
                    .color(tk.subtle),
            )
            .padding([4, 8])
            .style(theme::ghost_button)
            .on_press(Message::ResetEq),
            container(text(preamp_label).size(11.5).font(typo::FONT_MONO).color(
                if enabled && preamp_db.abs() > 0.05 {
                    tk.text
                } else {
                    tk.muted
                }
            ))
            .padding([3, 10])
            .style(theme::status_badge(tk.fill_subtle, tk.border)),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        slider(
            EQ_PREAMP_MIN_DB..=EQ_PREAMP_MAX_DB,
            state.config.equalizer.preamp_db,
            Message::EqPreampChanged,
        )
        .step(0.5_f32)
        .style(theme::capsule_slider)
        .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);

    // ------------------------------------------------------------------------
    // 3. Пространство: 8D/16D Звук по кругу + Эхо (Freeverb) + Запомнить для трека
    // ------------------------------------------------------------------------
    let mut spatial_row = row![].spacing(6).align_y(Vertical::Center);
    for sm in SpatialMode::ALL {
        let active = fx.spatial == sm;
        spatial_row = spatial_row.push(
            button(text(sm.label(lang.is_en())).size(11).font(if active {
                typo::semibold()
            } else {
                typo::regular()
            }))
            .padding([5, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectSpatialMode(sm)),
        );
    }

    let mut reverb_row = row![].spacing(6).align_y(Vertical::Center);
    for rp in ReverbPreset::ALL {
        let active = fx.reverb == rp;
        reverb_row = reverb_row.push(
            button(text(rp.label(lang.is_en())).size(11).font(if active {
                typo::semibold()
            } else {
                typo::regular()
            }))
            .padding([5, 11])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectReverbPreset(rp)),
        );
    }

    let is_remembered = state
        .queue
        .current
        .as_ref()
        .is_some_and(|tr| state.track_sound_store.contains(&tr.id));

    let remember_btn = button(
        text(if is_remembered {
            t(lang, "Запомнено для трека ✓", "Remembered for track ✓")
        } else {
            t(lang, "Запомнить для трека", "Remember for this track")
        })
        .size(11.5)
        .font(typo::semibold()),
    )
    .padding([7, 16])
    .style(if is_remembered {
        theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
    } else {
        theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
    })
    .on_press(Message::ToggleRememberTrackSound);

    let space_section = column![
        row![
            text(t(lang, "Пространство", "Space"))
                .size(13)
                .font(typo::semibold())
                .color(tk.text),
            space::horizontal(),
            remember_btn,
        ]
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Звук по кругу", "Circular 8D"))
                .size(12)
                .font(typo::medium())
                .color(tk.muted)
                .width(Length::Fill),
            spatial_row,
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Эхо", "Reverb"))
                .size(12)
                .font(typo::medium())
                .color(tk.muted)
                .width(Length::Fill),
            reverb_row,
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    ]
    .spacing(8)
    .width(Length::Fill);

    let mut body_col = column![
        speed_section,
        rule::horizontal(1).style(theme::hairline_rule),
        preset_bar,
    ]
    .spacing(10)
    .width(Length::Fill);

    if !state.config.equalizer.custom_presets.is_empty() {
        body_col = body_col.push(custom_presets_row);
    }

    let body_scroll = smooth_scroll(
        scrollable(
            container(
                body_col
                    .push(eq_visual_stage)
                    .push(save_custom_row)
                    .push(preamp_section)
                    .push(rule::horizontal(1).style(theme::hairline_rule))
                    .push(space_section),
            )
            .padding(Padding {
                top: 2.0,
                right: 16.0,
                bottom: 4.0,
                left: 0.0,
            })
            .width(Length::Fill),
        )
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(6)
                .scroller_width(6)
                .spacing(4),
        ))
        .height(Length::Shrink),
    );

    // Keep the header + close button pinned ABOVE the scroll area so the scrollbar never overlaps `×` or controls.
    let card_body = column![
        header,
        rule::horizontal(1).style(theme::hairline_rule),
        body_scroll,
    ]
    .spacing(10)
    .width(Length::Fill);

    let slide_offset = (1.0 - progress) * 18.0;

    let card = mouse_area(
        container(card_body)
            .padding(20)
            .width(Length::Fixed(664.0))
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

        let tk = theme::active_tokens();

        // Layer 1 (Cached): Static horizontal dB grid & vertical frequency column rails.
        let grid_geo = state.grid_cache.draw(renderer, bounds.size(), |frame| {
            for db in [12.0_f32, 6.0, 0.0, -6.0, -12.0] {
                let y = Self::gain_to_y(h, db);
                let color = if db == 0.0 {
                    tk.graph_zero
                } else {
                    tk.graph_grid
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
                    Stroke::default().with_width(1.0).with_color(tk.graph_rail),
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

        let neon = if self.enabled { self.accent } else { tk.subtle };
        let core = if self.enabled {
            theme::mix(tk.text, self.accent, 0.35)
        } else {
            tk.muted
        };

        frame.fill(
            &area,
            theme::with_alpha(neon, if self.enabled { 0.09 } else { 0.03 }),
        );

        if self.enabled {
            frame.stroke(
                &curve,
                Stroke::default()
                    .with_width(6.0)
                    .with_color(theme::with_alpha(neon, 0.16)),
            );
        }
        frame.stroke(&curve, Stroke::default().with_width(2.0).with_color(core));

        for (idx, p) in pts.iter().enumerate() {
            let is_active = state.dragging_band == Some(idx) || state.hovered_band == Some(idx);

            if self.enabled && is_active {
                frame.fill(&Path::circle(*p, 11.0), theme::with_alpha(neon, 0.20));
            }

            let ring_r = if is_active { 6.0 } else { 4.8 };
            frame.fill(&Path::circle(*p, ring_r), tk.well);
            frame.stroke(
                &Path::circle(*p, ring_r),
                Stroke::default()
                    .with_width(if is_active { 2.2 } else { 1.8 })
                    .with_color(if is_active { tk.text } else { core }),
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
