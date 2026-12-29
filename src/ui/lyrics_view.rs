use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, row, scrollable, slider, space, stack, text, tooltip,
};
use iced::{Background, Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, FullscreenSidePanel};
use crate::app::theme::{self, palette, typo};
use crate::audio::commands::{PlaybackState, RepeatMode};
use crate::storage::image_cache::fnv1a_64;
use crate::ui::animation_presets::{fade_color, lerp};
use crate::ui::components::{
    cover_art, cover_art_playing, loading_dots_indicator, source_dot_color, truncate_text,
};
use crate::ui::{artwork_transition, audio_visualizer, icons, lyrics_renderer, seek_bar};
use crate::ytm::models::format_seconds;

/// Premium Fullscreen `"Сейчас играет"` & Lyrics overlay:
/// - Smooth open/close fade + gentle vertical rise (`anim.fullscreen`)
/// - Crossfaded disk-cached Gaussian-blurred album artwork backdrop (zero black flash, zero particles)
/// - Carefully controlled dark dimming vignette for crisp readability over any album cover
/// - Smoothly animated center stage: large crossfading cover (`None`) <-> cover + Queue / Lyrics
/// - Complete playback controls accessible without leaving fullscreen (including speed, volume, EQ, queue).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let fs_progress = state
        .anim
        .fullscreen
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|t| t.best_thumbnail_url());

    let backdrop = artwork_transition::crossfading_backdrop(
        &state.anim.backdrop_crossfade,
        &state.image_cache,
        cover_url,
        accent,
        fs_progress,
        state.anim.now,
    );

    // Controlled dark dimming scrim so bright album covers never wash out lyric text.
    let vignette_alpha = (0.80 * fs_progress).clamp(0.0, 0.84);
    let vignette = container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(Color::from_rgba(
                8.0 / 255.0,
                8.0 / 255.0,
                10.0 / 255.0,
                vignette_alpha,
            ))),
            ..Default::default()
        });

    let top_header = top_bar(state, accent, fs_progress);
    let center = center_stage(state, accent, fs_progress);
    let bottom = bottom_controls(state, accent, fs_progress);

    let rise_offset = (1.0 - fs_progress) * 20.0;
    let foreground = container(
        column![top_header, center, bottom]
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

fn top_bar(state: &AppState, accent: Color, fs_progress: f32) -> Element<'_, Message> {
    let lang = state.lang();
    let collapse_btn = fs_tooltip(
        button(icons::chevron_down(
            18.0,
            fade_color(palette::TEXT_SECONDARY, fs_progress),
        ))
        .padding(8)
        .style(theme::ghost_button)
        .on_press(Message::ToggleLyrics),
        t(lang, "Свернуть (Esc)", "Minimize (Esc)"),
    );

    let center_badge = row![
        audio_visualizer::mini_bars_canvas(
            state.visualizer.mini_bars,
            fade_color(palette::accent_bright(accent), fs_progress),
            16.0,
            12.0,
        ),
        text(if state.fs_side_panel == FullscreenSidePanel::Lyrics {
            t(lang, "Текст песни", "Lyrics")
        } else {
            t(lang, "Сейчас играет", "Now Playing")
        })
        .size(13)
        .font(typo::FONT_MEDIUM)
        .color(fade_color(palette::TEXT_PRIMARY, fs_progress)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let menu_btn: Element<'_, Message> = match &state.queue.current {
        Some(track) => button(icons::more_horizontal(
            18.0,
            fade_color(palette::TEXT_SECONDARY, fs_progress),
        ))
        .padding(8)
        .style(theme::ghost_button)
        .on_press(Message::OpenTrackMenu(track.clone()))
        .into(),
        None => space::horizontal().width(Length::Fixed(34.0)).into(),
    };

    container(
        row![
            collapse_btn,
            space::horizontal(),
            center_badge,
            space::horizontal(),
            menu_btn,
        ]
        .align_y(Vertical::Center)
        .width(Length::Fill),
    )
    .padding(Padding {
        top: 16.0,
        right: 28.0,
        bottom: 8.0,
        left: 28.0,
    })
    .width(Length::Fill)
    .into()
}

fn center_stage(state: &AppState, accent: Color, fs_progress: f32) -> Element<'_, Message> {
    let split_t = state
        .anim
        .fullscreen_panel
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);
    let base_cover = lerp(332.0, 286.0, split_t);
    let cover_size = (base_cover * lerp(0.95, 1.0, fs_progress)).max(120.0);

    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|t| t.best_thumbnail_url());

    let cover_card = container(artwork_transition::crossfading_cover(
        &state.anim.artwork_crossfade,
        &state.image_cache,
        cover_url,
        cover_size,
        18.0,
        state.anim.now,
        state.anim.time,
    ))
    .padding(1)
    .style(theme::fullscreen_cover_frame(accent));

    if state.fs_side_panel == FullscreenSidePanel::None && split_t < 0.04 {
        return container(cover_card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into();
    }

    let side_panel: Element<'_, Message> = match state.fs_side_panel {
        FullscreenSidePanel::Queue => fullscreen_queue_panel(state, accent),
        FullscreenSidePanel::Lyrics => lyrics_renderer::view(state, accent),
        FullscreenSidePanel::None => space::horizontal().into(),
    };

    let side_max_w = lerp(240.0, 620.0, split_t);

    container(
        row![
            container(cover_card)
                .width(Length::FillPortion(42))
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            container(side_panel)
                .width(Length::FillPortion(58))
                .max_width(side_max_w)
                .height(Length::Fill)
                .align_y(Vertical::Center)
                .clip(true),
        ]
        .spacing(42)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding(Padding {
        top: 8.0,
        right: 48.0,
        bottom: 14.0,
        left: 48.0,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Frosted dark-charcoal `"Очередь N"` card displayed alongside cover art in Fullscreen mode.
fn fullscreen_queue_panel(state: &AppState, accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let total_count = state.queue.up_next.len() + usize::from(state.queue.current.is_some());

    let header = row![
        text(t(lang, "Очередь", "Queue"))
            .size(18)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::WHITE),
        container(
            text(total_count.to_string())
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_PRIMARY),
        )
        .padding([2, 8])
        .style(theme::status_badge(
            Color::from_rgba(1.0, 1.0, 1.0, 0.10),
            palette::BORDER_GLASS,
        )),
        space::horizontal(),
        button(icons::x(15.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::SetFullscreenPanel(FullscreenSidePanel::None)),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut rows_col = column![].spacing(6).width(Length::Fill);

    if let Some(curr) = &state.queue.current {
        let liked = state.is_track_liked(curr);
        let curr_row = container(
            row![
                container(space::horizontal())
                    .width(Length::Fixed(3.0))
                    .height(Length::Fixed(24.0))
                    .style(theme::active_accent_bar(accent)),
                cover_art_playing(
                    &state.image_cache,
                    curr.best_thumbnail_url(),
                    42.0,
                    9.0,
                    true,
                    state.visualizer.mini_bars,
                    accent,
                ),
                column![
                    text(truncate_text(&curr.title, 26))
                        .size(13)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    text(truncate_text(&curr.artist_display(), 26))
                        .size(11)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(2)
                .width(Length::Fill),
                text(curr.format_duration())
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(palette::TEXT_SECONDARY),
                button(if liked {
                    icons::heart_filled(14.0, palette::WHITE)
                } else {
                    icons::heart(14.0, palette::TEXT_MUTED)
                })
                .padding(5)
                .style(theme::ghost_button)
                .on_press(Message::ToggleLikeCurrent),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.08))),
            border: iced::Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                width: 1.0,
                radius: 11.0.into(),
            },
            ..Default::default()
        });
        rows_col = rows_col.push(curr_row);
    }

    let up_next_len = state.queue.up_next.len();
    for (idx, track) in state.queue.up_next.iter().take(25).enumerate() {
        let liked = state.is_track_liked(track);
        let play_part = button(
            row![
                cover_art(&state.image_cache, track.best_thumbnail_url(), 38.0, 8.0),
                column![
                    text(truncate_text(&track.title, 24))
                        .size(13)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_PRIMARY),
                    text(truncate_text(&track.artist_display(), 24))
                        .size(11)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(2)
                .width(Length::Fill),
                text(track.format_duration())
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(palette::TEXT_MUTED),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([6, 8])
        .style(theme::track_row_glass(false, accent))
        .on_press(Message::JumpToQueueIndex(idx));

        let controls = row![
            button(if liked {
                icons::heart_filled(13.0, palette::WHITE)
            } else {
                icons::heart(13.0, palette::TEXT_MUTED)
            })
            .padding(5)
            .style(theme::ghost_button)
            .on_press(Message::ToggleLikeTrack(track.id.clone())),
            button(icons::chevron_up(13.0, palette::TEXT_MUTED))
                .padding(4)
                .style(theme::ghost_button)
                .on_press_maybe((idx > 0).then_some(Message::MoveQueueItem {
                    from: idx,
                    to: idx.saturating_sub(1),
                })),
            button(icons::chevron_down(13.0, palette::TEXT_MUTED))
                .padding(4)
                .style(theme::ghost_button)
                .on_press_maybe((idx + 1 < up_next_len).then_some(Message::MoveQueueItem {
                    from: idx,
                    to: idx + 1,
                })),
            button(icons::trash_2(13.0, palette::TEXT_MUTED))
                .padding(5)
                .style(theme::ghost_button)
                .on_press(Message::RemoveFromQueue(idx)),
        ]
        .spacing(1)
        .align_y(Vertical::Center);

        rows_col = rows_col.push(
            row![play_part, controls]
                .spacing(4)
                .align_y(Vertical::Center)
                .width(Length::Fill),
        );
    }

    if state.queue.current.is_none() && state.queue.up_next.is_empty() {
        rows_col = rows_col.push(
            container(
                text(t(lang, "Очередь пуста", "Queue is empty"))
                    .size(13)
                    .color(palette::TEXT_MUTED),
            )
            .padding(24)
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        );
    }

    let body = column![
        header,
        scrollable(rows_col)
            .height(Length::Fixed(340.0))
            .width(Length::Fill),
    ]
    .spacing(14)
    .width(Length::Fill);

    container(body)
        .padding(18)
        .width(Length::Fill)
        .max_width(470.0)
        .style(theme::fullscreen_queue_card(accent))
        .into()
}

fn bottom_controls(state: &AppState, accent: Color, fs_progress: f32) -> Element<'_, Message> {
    let lang = state.lang();
    let (_art_t, title_t, artist_t) = state.anim.track_stagger();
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
        .map(|t| fnv1a_64(t.id.as_bytes()))
        .unwrap_or(0x504E_415F_3031);

    let seek_section = column![
        row![
            text(elapsed)
                .size(11)
                .font(typo::FONT_MONO)
                .color(fade_color(palette::TEXT_SECONDARY, fs_progress)),
            space::horizontal(),
            text(total)
                .size(11)
                .font(typo::FONT_MONO)
                .color(fade_color(palette::TEXT_SECONDARY, fs_progress)),
        ]
        .width(Length::Fill),
        seek_bar::view(
            state.player.progress_fraction(),
            state.config.appearance.seek_bar_style,
            accent,
            state.anim.wave_phase,
            state.anim.seek_bar_play_blend,
            state.anim.seek_bar_hover,
            state.visualizer.rms_energy,
            track_seed,
            20.0,
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    let (title, artist, liked, dot_color) = match &state.queue.current {
        Some(track) => (
            truncate_text(&track.title, 28),
            truncate_text(&track.artist_display(), 30),
            state.is_track_liked(track),
            Some(source_dot_color(track)),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            t(lang, "Выберите трек", "Select a track").to_owned(),
            false,
            None,
        ),
    };

    let lyrics_active = state.fs_side_panel == FullscreenSidePanel::Lyrics;
    let queue_active = state.fs_side_panel == FullscreenSidePanel::Queue;

    let lyrics_btn = fs_tooltip(
        button(icons::lyrics_badge(
            17.0,
            if lyrics_active {
                palette::WHITE
            } else {
                palette::TEXT_SECONDARY
            },
        ))
        .padding(4)
        .style(theme::icon_toggle_accent(lyrics_active, accent))
        .on_press(Message::SetFullscreenPanel(if lyrics_active {
            FullscreenSidePanel::None
        } else {
            FullscreenSidePanel::Lyrics
        })),
        if lyrics_active {
            t(lang, "Скрыть текст песни", "Hide lyrics")
        } else {
            t(lang, "Показать текст песни", "Show lyrics")
        },
    );

    let mut artist_row = row![].spacing(6).align_y(Vertical::Center);
    if let Some(dot) = dot_color {
        artist_row = artist_row.push(
            container(space::horizontal())
                .width(Length::Fixed(7.0))
                .height(Length::Fixed(7.0))
                .style(theme::live_dot(fade_color(dot, artist_t * fs_progress))),
        );
    }
    artist_row = artist_row.push(
        text(artist)
            .size(13)
            .color(fade_color(palette::TEXT_SECONDARY, artist_t * fs_progress)),
    );

    let left_meta = container(
        column![
            row![
                text(title)
                    .size(16)
                    .font(typo::FONT_BOLD)
                    .color(fade_color(palette::WHITE, title_t * fs_progress)),
                lyrics_btn,
            ]
            .spacing(8)
            .align_y(Vertical::Center),
            artist_row,
        ]
        .spacing(3),
    )
    .padding(Padding {
        top: (1.0 - title_t) * 5.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    });

    // Center transport controls
    let shuffle_color = if state.queue.shuffle {
        palette::WHITE
    } else {
        palette::TEXT_SECONDARY
    };
    let repeat_color = match state.queue.repeat {
        RepeatMode::Off => palette::TEXT_SECONDARY,
        RepeatMode::All | RepeatMode::One => palette::WHITE,
    };
    let repeat_icon: Element<'_, Message> = match state.queue.repeat {
        RepeatMode::One => icons::repeat_one(16.0, repeat_color).into(),
        RepeatMode::Off | RepeatMode::All => icons::repeat(16.0, repeat_color).into(),
    };

    let play_fg = if theme::is_monochrome_color(accent) {
        palette::BG_BASE
    } else {
        theme::accent_contrast_fg(accent)
    };
    let play_icon: Element<'_, Message> = match state.player.playback_state {
        PlaybackState::Loading | PlaybackState::Buffering => {
            loading_dots_indicator(state.anim.time, play_fg, 4.0)
        }
        PlaybackState::Playing => icons::pause(18.0, play_fg).into(),
        PlaybackState::Paused | PlaybackState::Stopped => icons::play(18.0, play_fg).into(),
    };

    let play_btn = button(
        container(play_icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(44.0))
    .height(Length::Fixed(44.0))
    .padding(0)
    .style(theme::play_circle_large_button(accent))
    .on_press(Message::TogglePlayPause);

    let center_transport = row![
        button(icons::shuffle(16.0, shuffle_color))
            .padding(8)
            .style(theme::icon_toggle_accent(state.queue.shuffle, accent))
            .on_press(Message::ToggleShuffle),
        button(icons::skip_back(18.0, palette::WHITE))
            .padding(8)
            .style(theme::ghost_button)
            .on_press(Message::PreviousTrack),
        play_btn,
        button(icons::skip_forward(18.0, palette::WHITE))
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

    // Right: Speed, Heart, EQ, Queue toggle, Volume + percentage
    let display_vol = state.anim.display_volume.clamp(0.0, 1.0);
    let vol_pct = format!("{}%", (display_vol * 100.0).round() as u32);
    let vol_icon: Element<'_, Message> = if state.player.muted || display_vol <= 0.001 {
        icons::volume_x(16.0, palette::TEXT_SECONDARY).into()
    } else if display_vol < 0.5 {
        icons::volume_1(16.0, palette::TEXT_SECONDARY).into()
    } else {
        icons::volume_2(16.0, palette::TEXT_SECONDARY).into()
    };

    let speed_val = state.player.playback_speed;
    let speed_label = if (speed_val - 1.0).abs() < 0.01 {
        "1×".to_owned()
    } else {
        format!("{speed_val:.2}×")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };

    let mut right_row = row![space::horizontal()]
        .spacing(6)
        .align_y(Vertical::Center);

    if let Some(ref fmt) = state.player.format_info {
        let is_lossless = fmt.is_lossless || fmt.is_hi_res;
        let badge_fg = fade_color(
            if is_lossless {
                palette::WHITE
            } else {
                palette::TEXT_SECONDARY
            },
            fs_progress,
        );
        let badge_bg = Color::from_rgba(
            1.0,
            1.0,
            1.0,
            (if fmt.is_hi_res {
                0.14
            } else if is_lossless {
                0.10
            } else {
                0.05
            }) * fs_progress,
        );
        let badge_border = Color::from_rgba(
            1.0,
            1.0,
            1.0,
            (if fmt.is_hi_res {
                0.34
            } else if is_lossless {
                0.22
            } else {
                0.10
            }) * fs_progress,
        );
        let pill = container(
            text(fmt.badge_label())
                .size(10)
                .font(typo::FONT_MONO)
                .color(badge_fg),
        )
        .padding([4, 8])
        .style(theme::status_badge(badge_bg, badge_border));
        right_row = right_row.push(fs_tooltip_owned(
            pill,
            fmt.tooltip_details_localized(lang.is_en()),
        ));
    }

    let right_controls = right_row
        .push(fs_tooltip(
            button(text(speed_label).size(11).font(typo::FONT_MONO).color(
                if (speed_val - 1.0).abs() > 0.01 {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                },
            ))
            .padding([5, 8])
            .style(theme::icon_toggle_accent(
                (speed_val - 1.0).abs() > 0.01,
                accent,
            ))
            .on_press(Message::CyclePlaybackSpeed),
            t(lang, "Скорость воспроизведения", "Playback speed"),
        ))
        .push(
            button(if liked {
                icons::heart_filled(17.0, palette::WHITE)
            } else {
                icons::heart(17.0, palette::TEXT_SECONDARY)
            })
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::ToggleLikeCurrent),
        )
        .push(fs_tooltip(
            button(icons::sliders(
                16.0,
                if state.config.equalizer.enabled {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(
                state.eq_open || state.config.equalizer.enabled,
                accent,
            ))
            .on_press(Message::ToggleEqModal),
            t(lang, "Эквалайзер", "Equalizer"),
        ))
        .push(fs_tooltip(
            button(icons::list_music(
                16.0,
                if queue_active {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(queue_active, accent))
            .on_press(Message::SetFullscreenPanel(if queue_active {
                FullscreenSidePanel::None
            } else {
                FullscreenSidePanel::Queue
            })),
            if queue_active {
                t(lang, "Скрыть очередь", "Hide queue")
            } else {
                t(lang, "Открыть очередь", "Open queue")
            },
        ))
        .push(
            button(vol_icon)
                .padding(7)
                .style(theme::ghost_button)
                .on_press(Message::ToggleMute),
        )
        .push(
            slider(0.0..=1.0, display_vol, Message::VolumeChanged)
                .step(0.01_f32)
                .style(theme::glow_slider(accent))
                .width(Length::Fixed(86.0)),
        )
        .push(
            text(vol_pct)
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_SECONDARY),
        );

    let controls_row = row![
        container(left_meta).width(Length::FillPortion(34)),
        container(center_transport)
            .width(Length::FillPortion(30))
            .align_x(Horizontal::Center),
        container(right_controls)
            .width(Length::FillPortion(36))
            .align_x(Horizontal::Right),
    ]
    .spacing(12)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    container(
        column![seek_section, controls_row]
            .spacing(14)
            .width(Length::Fill),
    )
    .padding(Padding {
        top: 8.0,
        right: 40.0,
        bottom: 26.0,
        left: 40.0,
    })
    .width(Length::Fill)
    .into()
}

fn fs_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
) -> Element<'a, Message> {
    fs_tooltip_owned(content, label.to_owned())
}

fn fs_tooltip_owned<'a>(
    content: impl Into<Element<'a, Message>>,
    label: String,
) -> Element<'a, Message> {
    tooltip(
        content,
        container(
            text(label)
                .size(11)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_PRIMARY),
        )
        .padding([6, 12])
        .style(theme::tooltip_container),
        tooltip::Position::Top,
    )
    .gap(8.0)
    .into()
}
