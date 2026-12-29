use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, row, scrollable, slider, space, stack, text, tooltip,
};
use iced::{Background, Border, Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, FullscreenSidePanel};
use crate::app::theme::{self, radius, typo};
use crate::audio::commands::{PlaybackState, RepeatMode};
use crate::storage::image_cache::fnv1a_64;
use crate::ui::animation_presets::{fade_color, lerp};
use crate::ui::components::{cover_art, cover_art_playing, loading_dots_indicator, truncate_text};
use crate::ui::player_bar::marquee_slice;
use crate::ui::{artwork_transition, icons, lyrics_renderer, seek_bar};
use crate::ytm::models::format_seconds;

/// Dotify-inspired two-column Fullscreen Player & Lyrics overlay (`Download_1`, `d1_017.png`):
/// - Drifting heavily-blurred cover artwork backdrop + controlled dark vignette
/// - Top center: only the collapse chevron `v` (+ quiet window controls on top-right when hovered)
/// - Left (~40%): large rounded cover with bottom-corner `+` and `♥` circle buttons, centered title,
///   artist, seek bar, transport controls, and auto-hiding utility strip
/// - Right (~60%): large bold lyrics (or Queue drawer) with top/bottom fade masks.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let fs_progress = state
        .anim
        .fullscreen
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);
    let is_playing = state.player.playback_state.is_playing();
    let drift_active = is_playing && !state.config.appearance.reduce_animations;
    let controls_alpha = (state.fullscreen_controls_opacity() * fs_progress).clamp(0.0, 1.0);

    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|t| t.best_thumbnail_url());

    let backdrop = artwork_transition::crossfading_backdrop_drifting(
        &state.anim.backdrop_crossfade,
        &state.image_cache,
        cover_url,
        accent,
        fs_progress,
        state.anim.now,
        state.anim.time,
        drift_active,
    );

    let tk = state.tokens;
    let vignette_alpha = (0.72 * fs_progress).clamp(0.0, 0.78);
    let vignette = container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(theme::with_alpha(
                tk.fullscreen_scrim,
                vignette_alpha,
            ))),
            ..Default::default()
        });

    let top_header = top_bar(state, fs_progress, controls_alpha);
    let main_stage = two_column_stage(state, accent, fs_progress, controls_alpha);

    let rise_offset = (1.0 - fs_progress) * 18.0;
    let foreground = container(
        column![top_header, main_stage]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .padding(Padding {
        top: rise_offset,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    stack![backdrop, vignette, foreground]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Top header: ONLY the centered collapse chevron `v` (window controls appear quietly on hover).
fn top_bar(state: &AppState, fs_progress: f32, controls_alpha: f32) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let chevron_alpha = lerp(0.42, 0.92, controls_alpha) * fs_progress;

    let center_chevron = fs_tooltip(
        button(icons::chevron_down(
            20.0,
            fade_color(tk.fullscreen_text, chevron_alpha),
        ))
        .padding([6, 18])
        .style(theme::ghost_button)
        .on_press(Message::ToggleLyrics),
        t(lang, "Свернуть (Esc)", "Minimize (Esc)"),
    );

    let right_controls: Element<'_, Message> = if controls_alpha > 0.03 {
        let icon_c = fade_color(tk.fullscreen_muted, controls_alpha);
        row![
            button(icons::minus(12.0, icon_c))
                .padding([6, 8])
                .style(theme::ghost_button)
                .on_press(Message::WindowMinimize),
            button(if state.window_maximized {
                icons::restore(12.0, icon_c)
            } else {
                icons::square(12.0, icon_c)
            })
            .padding([6, 8])
            .style(theme::ghost_button)
            .on_press(Message::WindowToggleMaximize),
            button(icons::x(12.0, icon_c))
                .padding([6, 8])
                .style(theme::window_close_button)
                .on_press(Message::WindowCloseButtonPressed),
        ]
        .spacing(2)
        .align_y(Vertical::Center)
        .into()
    } else {
        space::horizontal().width(Length::Fixed(84.0)).into()
    };

    mouse_area(
        container(
            row![
                space::horizontal().width(Length::Fixed(84.0)),
                space::horizontal(),
                center_chevron,
                space::horizontal(),
                right_controls,
            ]
            .align_y(Vertical::Center)
            .width(Length::Fill),
        )
        .padding(Padding {
            top: 10.0,
            right: 16.0,
            bottom: 4.0,
            left: 16.0,
        })
        .width(Length::Fill),
    )
    .on_press(Message::WindowDragOrMaximize)
    .into()
}

/// Two-column main stage (`d1_017.png`):
/// Left (~42%): Cover (with corner `+` / `♥` buttons) + Title + Artist + Seek + Transport + Auto-hide utilities.
/// Right (~58%): Large bold Lyrics or Queue panel.
fn two_column_stage(
    state: &AppState,
    accent: Color,
    fs_progress: f32,
    controls_alpha: f32,
) -> Element<'_, Message> {
    let split_t = state
        .anim
        .fullscreen_panel
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);
    let has_side_panel = state.fs_side_panel != FullscreenSidePanel::None || split_t >= 0.04;

    let cover_size = (lerp(360.0, 326.0, split_t) * lerp(0.95, 1.0, fs_progress)).max(160.0);
    let player_column = left_player_column(state, accent, cover_size, fs_progress, controls_alpha);

    if !has_side_panel {
        return container(player_column)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding([0, 36])
            .into();
    }

    let side_panel: Element<'_, Message> = match state.fs_side_panel {
        FullscreenSidePanel::Queue => fullscreen_queue_panel(state, accent),
        FullscreenSidePanel::Lyrics => lyrics_renderer::view(state, accent),
        FullscreenSidePanel::None => space::horizontal().into(),
    };

    let side_max_w = lerp(260.0, 740.0, split_t);

    container(
        row![
            container(player_column)
                .width(Length::FillPortion(42))
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            container(side_panel)
                .width(Length::FillPortion(58))
                .max_width(side_max_w)
                .height(Length::Fill)
                .clip(true)
                .align_y(Vertical::Center),
        ]
        .spacing(44)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding(Padding {
        top: 6.0,
        right: 48.0,
        bottom: 24.0,
        left: 48.0,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn left_player_column(
    state: &AppState,
    accent: Color,
    cover_size: f32,
    fs_progress: f32,
    controls_alpha: f32,
) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let is_playing = state.player.playback_state.is_playing();
    let is_loading = matches!(
        state.player.playback_state,
        PlaybackState::Loading | PlaybackState::Buffering
    );
    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|tr| tr.best_thumbnail_url());
    let liked = state
        .queue
        .current
        .as_ref()
        .is_some_and(|tr| state.is_track_liked(tr));

    let base_art = artwork_transition::cover_with_shape_or_override(
        &state.anim.artwork_crossfade,
        &state.image_cache,
        cover_url,
        state.active_media_handle(crate::storage::media_library::MediaSlot::Cover),
        cover_size,
        state.config.appearance.cover_shape,
        18.0,
        state.anim.now,
        state.anim.time,
        is_playing,
        state.config.appearance.reduce_animations,
    );
    let art: Element<'_, Message> = if let Some(vis_layer) =
        crate::ui::audio_visualizer::cover_visualizer_overlay(
            state,
            cover_size,
            state
                .config
                .appearance
                .cover_shape
                .radius_for(cover_size, 18.0),
        ) {
        stack![base_art, vis_layer]
            .width(Length::Fixed(cover_size))
            .height(Length::Fixed(cover_size))
            .into()
    } else {
        base_art
    };

    let cover_box: Element<'_, Message> = if let Some(track) = state.queue.current.clone() {
        let add_btn = button(
            container(icons::plus(16.0, Color::WHITE))
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .padding(0)
        .style(corner_circle_btn_style)
        .on_press(Message::OpenTrackMenu(track));

        let heart_icon = if liked {
            icons::heart_filled(16.0, tk.accent)
        } else {
            icons::heart(16.0, Color::WHITE)
        };
        let like_btn = button(
            container(heart_icon)
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .padding(0)
        .style(corner_circle_btn_style)
        .on_press(Message::ToggleLikeCurrent);

        let overlay = container(
            row![add_btn, space::horizontal(), like_btn]
                .width(Length::Fill)
                .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(12)
        .align_y(Vertical::Bottom);

        container(stack![art, overlay])
            .width(Length::Fixed(cover_size))
            .height(Length::Fixed(cover_size))
            .padding(1)
            .style(theme::fullscreen_cover_frame(accent))
            .into()
    } else {
        container(art)
            .width(Length::Fixed(cover_size))
            .height(Length::Fixed(cover_size))
            .padding(1)
            .style(theme::fullscreen_cover_frame(accent))
            .into()
    };

    let marquee_on = is_playing && !state.config.appearance.reduce_animations;
    let (title, artist) = match &state.queue.current {
        Some(tr) => (
            marquee_slice(&tr.title, 34, state.anim.time, marquee_on),
            truncate_text(&tr.artist_display(), 36),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            String::new(),
        ),
    };

    let elapsed = format_seconds(state.player.display_position().as_secs());
    let total = state
        .player
        .duration
        .map(|d| format_seconds(d.as_secs()))
        .unwrap_or_else(|| "0:00".to_owned());
    let track_seed = state
        .queue
        .current
        .as_ref()
        .map(|tr| fnv1a_64(tr.id.as_bytes()))
        .unwrap_or(0x504E_415F_4653);

    let seek_row = row![
        text(elapsed)
            .size(11)
            .font(typo::FONT_MONO)
            .color(fade_color(tk.fullscreen_subtle, fs_progress)),
        seek_bar::view_with_waveform(
            state.player.progress_fraction(),
            state.config.appearance.seek_bar_style,
            accent,
            state.anim.wave_phase,
            state.anim.seek_bar_play_blend,
            state.anim.seek_bar_hover,
            state.visualizer.rms_energy,
            track_seed,
            18.0,
            state.current_waveform_peaks(),
            state.player.duration.map(|d| d.as_secs_f32()),
        ),
        text(total)
            .size(11)
            .font(typo::FONT_MONO)
            .color(fade_color(tk.fullscreen_subtle, fs_progress)),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    let play_fg = tk.on_accent;
    let play_icon: Element<'_, Message> = if is_loading {
        loading_dots_indicator(state.anim.time, play_fg, 4.0)
    } else if is_playing {
        icons::pause(17.0, play_fg).into()
    } else {
        icons::play(17.0, play_fg).into()
    };

    let play_btn = button(
        container(play_icon)
            .width(Length::Fixed(44.0))
            .height(Length::Fixed(44.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .style(theme::play_circle_large_button(accent))
    .on_press(Message::TogglePlayPause);

    let repeat_icon: Element<'_, Message> = match state.queue.repeat {
        RepeatMode::One => icons::repeat_one(16.0, tk.fullscreen_text).into(),
        RepeatMode::All => icons::repeat(16.0, tk.fullscreen_text).into(),
        RepeatMode::Off => icons::repeat(16.0, fade_color(tk.fullscreen_muted, fs_progress)).into(),
    };

    let transport = row![
        button(icons::shuffle(
            16.0,
            if state.queue.shuffle {
                tk.fullscreen_text
            } else {
                fade_color(tk.fullscreen_muted, fs_progress)
            }
        ))
        .padding(8)
        .style(theme::icon_toggle_accent(state.queue.shuffle, accent))
        .on_press(Message::ToggleShuffle),
        button(icons::skip_back(
            19.0,
            fade_color(tk.fullscreen_text, fs_progress)
        ))
        .padding(8)
        .style(theme::ghost_button)
        .on_press(Message::PreviousTrack),
        play_btn,
        button(icons::skip_forward(
            19.0,
            fade_color(tk.fullscreen_text, fs_progress)
        ))
        .padding(8)
        .style(theme::ghost_button)
        .on_press(Message::NextTrack),
        button(repeat_icon)
            .padding(8)
            .style(theme::icon_toggle_accent(
                state.queue.repeat != RepeatMode::Off,
                accent,
            ))
            .on_press(Message::CycleRepeat),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    // Auto-hiding utility controls row (Lyrics / Queue / EQ / Speed / Volume)
    let utility_strip: Element<'_, Message> = if controls_alpha > 0.03 {
        let icon_c = fade_color(tk.fullscreen_muted, controls_alpha);
        let active_c = fade_color(tk.fullscreen_text, controls_alpha);
        let lyrics_active = state.fs_side_panel == FullscreenSidePanel::Lyrics;
        let queue_active = state.fs_side_panel == FullscreenSidePanel::Queue;
        let eq_active = state.eq_open || state.config.equalizer.enabled;
        let vol_val = if state.player.muted {
            0.0
        } else {
            state.player.volume
        };
        let vol_icon = if state.player.muted || vol_val < 0.01 {
            icons::volume_x(14.0, icon_c)
        } else if vol_val < 0.5 {
            icons::volume_1(14.0, icon_c)
        } else {
            icons::volume_2(14.0, icon_c)
        };
        let speed_str = if (state.player.playback_speed - 1.0).abs() <= 0.01 {
            "1×".to_owned()
        } else {
            format!("{:.2}×", state.player.playback_speed)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };

        row![
            fs_tooltip(
                button(icons::mic_2(
                    14.0,
                    if lyrics_active { active_c } else { icon_c }
                ))
                .padding(6)
                .style(theme::icon_toggle_accent(lyrics_active, accent))
                .on_press(Message::SetFullscreenPanel(if lyrics_active {
                    FullscreenSidePanel::None
                } else {
                    FullscreenSidePanel::Lyrics
                })),
                t(lang, "Текст песни", "Lyrics"),
            ),
            fs_tooltip(
                button(icons::list_music(
                    14.0,
                    if queue_active { active_c } else { icon_c }
                ))
                .padding(6)
                .style(theme::icon_toggle_accent(queue_active, accent))
                .on_press(Message::SetFullscreenPanel(if queue_active {
                    FullscreenSidePanel::None
                } else {
                    FullscreenSidePanel::Queue
                })),
                t(lang, "Очередь", "Queue"),
            ),
            fs_tooltip(
                button(icons::sliders(
                    14.0,
                    if eq_active { active_c } else { icon_c }
                ))
                .padding(6)
                .style(theme::icon_toggle_accent(eq_active, accent))
                .on_press(Message::ToggleEqModal),
                t(lang, "Звук и эквалайзер", "Sound & EQ"),
            ),
            fs_tooltip(
                button(
                    text(speed_str)
                        .size(10.5)
                        .font(typo::FONT_MONO)
                        .color(icon_c),
                )
                .padding([4, 6])
                .style(theme::ghost_button)
                .on_press(Message::CyclePlaybackSpeed),
                t(lang, "Скорость воспроизведения", "Playback speed"),
            ),
            space::horizontal(),
            button(vol_icon)
                .padding(5)
                .style(theme::ghost_button)
                .on_press(Message::ToggleMute),
            slider(0.0..=1.0, vol_val, Message::VolumeChanged)
                .step(0.01_f32)
                .width(Length::Fixed(78.0))
                .style(theme::glow_slider(accent)),
        ]
        .spacing(6)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
    } else {
        space::vertical().height(Length::Fixed(28.0)).into()
    };

    column![
        cover_box,
        column![
            text(title)
                .size(19)
                .font(typo::bold())
                .color(fade_color(tk.fullscreen_text, fs_progress)),
            text(artist)
                .size(13)
                .color(fade_color(tk.fullscreen_muted, fs_progress)),
        ]
        .spacing(3)
        .align_x(Horizontal::Center)
        .width(Length::Fill),
        seek_row,
        transport,
        utility_strip,
    ]
    .spacing(12)
    .align_x(Horizontal::Center)
    .width(Length::Fixed(cover_size.max(300.0)))
    .into()
}

fn corner_circle_btn_style(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let a = match status {
        button::Status::Hovered => 0.78,
        button::Status::Pressed => 0.90,
        _ => 0.56,
    };
    button::Style {
        background: Some(Background::Color(Color::from_rgba(0.05, 0.05, 0.06, a))),
        text_color: Color::WHITE,
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.16),
            width: 1.0,
            radius: radius::PILL.into(),
        },
        ..Default::default()
    }
}

fn fullscreen_queue_panel(state: &AppState, accent: Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let total = state.queue.up_next.len();

    let header = row![
        text(t(lang, "Очередь", "Queue"))
            .size(16)
            .font(typo::bold())
            .color(tk.fullscreen_text),
        container(
            text(total.to_string())
                .size(10)
                .font(typo::FONT_MONO)
                .color(tk.fullscreen_muted),
        )
        .padding([2, 8])
        .style(theme::status_badge(
            theme::with_alpha(tk.fullscreen_text, 0.07),
            theme::with_alpha(tk.fullscreen_text, 0.12),
        )),
        space::horizontal(),
        button(icons::x(14.0, tk.fullscreen_muted))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::SetFullscreenPanel(FullscreenSidePanel::None)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut list = column![].spacing(4).width(Length::Fill);

    if let Some(curr) = &state.queue.current {
        list = list.push(
            text(t(lang, "Сейчас играет", "Now playing"))
                .size(11)
                .font(typo::medium())
                .color(tk.fullscreen_subtle),
        );
        let liked = state.is_track_liked(curr);
        list = list.push(
            container(
                row![
                    cover_art_playing(
                        &state.image_cache,
                        curr.best_thumbnail_url(),
                        40.0,
                        8.0,
                        true,
                        state.visualizer.mini_bars,
                        accent,
                    ),
                    column![
                        text(truncate_text(&curr.title, 34))
                            .size(13)
                            .font(typo::semibold())
                            .color(tk.fullscreen_text),
                        text(truncate_text(&curr.artist_display(), 34))
                            .size(11)
                            .color(tk.fullscreen_muted),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    button(if liked {
                        icons::heart_filled(14.0, tk.accent)
                    } else {
                        icons::heart(14.0, tk.fullscreen_muted)
                    })
                    .padding(6)
                    .style(theme::ghost_button)
                    .on_press(Message::ToggleLikeCurrent),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::subtle_surface_strip),
        );
    }

    list = list.push(
        container(
            text(t(lang, "Далее", "Up next"))
                .size(11)
                .font(typo::medium())
                .color(tk.fullscreen_subtle),
        )
        .padding(Padding {
            top: 8.0,
            right: 0.0,
            bottom: 2.0,
            left: 0.0,
        }),
    );

    if state.queue.up_next.is_empty() {
        list = list.push(
            container(
                text(t(lang, "Очередь пуста", "Queue is empty"))
                    .size(12)
                    .color(tk.fullscreen_muted),
            )
            .padding([12, 6]),
        );
    } else {
        for (idx, track) in state.queue.up_next.iter().take(25).enumerate() {
            let liked = state.is_track_liked(track);
            let main_btn = button(
                row![
                    cover_art(&state.image_cache, track.best_thumbnail_url(), 36.0, 6.0),
                    column![
                        text(truncate_text(&track.title, 30))
                            .size(12.5)
                            .font(typo::medium())
                            .color(tk.fullscreen_text),
                        text(truncate_text(&track.artist_display(), 30))
                            .size(11)
                            .color(tk.fullscreen_muted),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([5, 6])
            .style(theme::track_row_glass(false, accent))
            .on_press(Message::JumpToQueueIndex(idx));

            let controls = row![
                button(if liked {
                    icons::heart_filled(12.0, tk.accent)
                } else {
                    icons::heart(12.0, tk.fullscreen_subtle)
                })
                .padding(4)
                .style(theme::ghost_button)
                .on_press(Message::ToggleLikeTrack(track.id.clone())),
                button(icons::chevron_up(
                    12.0,
                    if idx > 0 {
                        tk.fullscreen_muted
                    } else {
                        tk.fullscreen_subtle
                    }
                ))
                .padding(4)
                .style(theme::ghost_button)
                .on_press_maybe((idx > 0).then_some(Message::MoveQueueItem {
                    from: idx,
                    to: idx.saturating_sub(1),
                })),
                button(icons::trash_2(12.0, tk.danger))
                    .padding(4)
                    .style(theme::ghost_button)
                    .on_press(Message::RemoveFromQueue(idx)),
            ]
            .spacing(2)
            .align_y(Vertical::Center);

            list = list.push(
                row![main_btn, controls]
                    .spacing(4)
                    .align_y(Vertical::Center),
            );
        }
    }

    container(
        column![
            header,
            scrollable(list).height(Length::Fill).width(Length::Fill),
        ]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding(18)
    .max_width(480.0)
    .max_height(520.0)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::fullscreen_queue_card(accent))
    .into()
}

fn fs_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    tooltip(
        content,
        container(text(label).size(11).font(typo::medium()).color(tk.text))
            .padding([6, 10])
            .style(theme::tooltip_container),
        tooltip::Position::Bottom,
    )
    .gap(6.0)
    .into()
}
