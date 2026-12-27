use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, rule, slider, space, text, tooltip};
use iced::{Color, Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::audio::commands::{PlaybackState, RepeatMode};
use crate::storage::config::PlayerDockStyle;
use crate::storage::image_cache::fnv1a_64;
use crate::ui::animation_presets::fade_color;
use crate::ui::components::{loading_dots_indicator, source_dot_color, truncate_text};
use crate::ui::{artwork_transition, icons, seek_bar};
use crate::ytm::models::format_seconds;

/// Floating matte-charcoal bottom player dock with coordinated Quiet Precision transitions:
/// - Left: GPU-crossfading album cover (click -> Fullscreen), staggered Title + `[T]` lyrics badge,
///   Source dot + Artist, Heart, Room badge, and `•••` track menu
/// - Center: Shuffle, Prev, crisp `38px` Play/Pause circle (with smooth animated loading dots),
///   Next, Repeat + real-clock 60 Hz seek bar
/// - Right: Playback speed pill, EQ, Queue, Mute + smooth Volume slider, and Fullscreen toggle.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let left_section = now_playing_section(state, accent);
    let center_section = transport_and_seek_section(state, accent);
    let right_section = utility_controls_section(state, accent);

    let bar = row![
        container(left_section).width(Length::FillPortion(32)),
        container(center_section)
            .width(Length::FillPortion(36))
            .align_x(Horizontal::Center),
        container(right_section)
            .width(Length::FillPortion(32))
            .align_x(Horizontal::Right),
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .padding([0, 18])
    .width(Length::Fill)
    .height(Length::Fixed(layout::PLAYER_BAR_HEIGHT));

    match state.config.appearance.player_dock_style {
        PlayerDockStyle::Floating => {
            let dock_radius = state.config.appearance.corner_style.dock_radius();
            let dock = container(bar)
                .width(Length::Fill)
                .height(Length::Fixed(layout::PLAYER_BAR_HEIGHT))
                .style(theme::floating_player_dock_rounded(dock_radius));

            container(dock)
                .padding(Padding {
                    top: 4.0,
                    right: 12.0,
                    bottom: 10.0,
                    left: 12.0,
                })
                .width(Length::Fill)
                .into()
        }
        PlayerDockStyle::EdgeToEdge => column![
            rule::horizontal(1).style(theme::hairline_rule),
            container(bar)
                .width(Length::Fill)
                .height(Length::Fixed(layout::PLAYER_BAR_HEIGHT))
                .style(theme::edge_player_dock),
        ]
        .width(Length::Fill)
        .into(),
    }
}

fn now_playing_section(state: &AppState, accent: Color) -> Element<'_, Message> {
    let (_art_t, title_t, artist_t) = state.anim.track_stagger();
    let (title, artist, cover_url, liked, dot_color) = match &state.queue.current {
        Some(track) => (
            truncate_text(&track.title, 22),
            truncate_text(&track.artist_display(), 24),
            track.best_thumbnail_url(),
            state.is_track_liked(track),
            Some(source_dot_color(track)),
        ),
        None => (
            "Ничего не играет".to_owned(),
            "Выберите трек или включите волну".to_owned(),
            None,
            false,
            None,
        ),
    };

    let cover_radius = state.config.appearance.corner_style.cover_radius();
    let cover_btn = dock_tooltip(
        button(artwork_transition::crossfading_cover(
            &state.anim.artwork_crossfade,
            &state.image_cache,
            cover_url,
            48.0,
            cover_radius,
            state.anim.now,
            state.anim.time,
        ))
        .padding(0)
        .style(theme::cover_art_button)
        .on_press(Message::OpenFullscreenNowPlaying),
        "Открыть «Сейчас играет»",
    );

    let lyrics_badge_btn = dock_tooltip(
        button(icons::lyrics_badge(
            15.0,
            if state.lyrics_open {
                palette::WHITE
            } else {
                palette::TEXT_SECONDARY
            },
        ))
        .padding(3)
        .style(theme::icon_toggle_accent(state.lyrics_open, accent))
        .on_press(Message::OpenFullscreenLyrics),
        "Показать текст песни",
    );

    let title_row = row![
        text(title)
            .size(13)
            .font(typo::FONT_SEMIBOLD)
            .color(fade_color(palette::WHITE, title_t)),
        lyrics_badge_btn,
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    let mut artist_row = row![].spacing(6).align_y(Vertical::Center);
    if let Some(dot) = dot_color {
        artist_row = artist_row.push(
            container(space::horizontal())
                .width(Length::Fixed(6.0))
                .height(Length::Fixed(6.0))
                .style(theme::live_dot(fade_color(dot, artist_t))),
        );
    }
    let artist_el: Element<'_, Message> = if let Some(track) = &state.queue.current
        && let Some(artist_id) = track.primary_artist_id()
    {
        let primary_name = track
            .artists
            .first()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| artist.clone());
        button(
            text(artist)
                .size(12)
                .color(fade_color(palette::TEXT_SECONDARY, artist_t)),
        )
        .padding([0, 2])
        .style(theme::ghost_button)
        .on_press(Message::OpenArtist {
            id: artist_id.to_owned(),
            name: primary_name,
        })
        .into()
    } else {
        text(artist)
            .size(12)
            .color(fade_color(palette::TEXT_SECONDARY, artist_t))
            .into()
    };
    artist_row = artist_row.push(artist_el);

    let meta = container(column![title_row, artist_row].spacing(3)).padding(Padding {
        top: (1.0 - title_t) * 4.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    });

    let heart_icon = if liked {
        icons::heart_filled(16.0, palette::WHITE)
    } else {
        icons::heart(16.0, palette::TEXT_SECONDARY)
    };
    let like_btn = dock_tooltip(
        button(heart_icon)
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::ToggleLikeCurrent),
        if liked {
            "Убрать из избранного"
        } else {
            "В избранное"
        },
    );

    let room_btn: Element<'_, Message> = match &state.room_pill_status {
        Some(room) => dock_tooltip(
            button(
                container(
                    row![
                        icons::headphones(14.0, palette::accent_bright(accent)),
                        text(room.member_count.to_string())
                            .size(11)
                            .line_height(1.0)
                            .font(typo::FONT_MONO)
                            .color(palette::WHITE),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([0, 9])
            .height(Length::Fixed(28.0))
            .style(theme::icon_toggle_accent(true, accent))
            .on_press(Message::ToggleRoomsModal),
            "Открыть комнату",
        ),
        None => dock_tooltip(
            button(icons::headphones(16.0, palette::TEXT_SECONDARY))
                .padding(7)
                .style(theme::ghost_button)
                .on_press(Message::ToggleRoomsModal),
            "Слушать вместе",
        ),
    };

    let mut row_items = row![cover_btn, meta, like_btn, room_btn]
        .spacing(8)
        .align_y(Vertical::Center);

    if let Some(track) = &state.queue.current {
        let more_btn = dock_tooltip(
            button(icons::more_horizontal(16.0, palette::TEXT_SECONDARY))
                .padding(7)
                .style(theme::ghost_button)
                .on_press(Message::OpenTrackMenu(track.clone())),
            "Действия с треком",
        );
        row_items = row_items.push(more_btn);
    }

    row_items.into()
}

fn transport_and_seek_section(state: &AppState, accent: Color) -> Element<'_, Message> {
    let shuffle_active = state.queue.shuffle;
    let repeat_active = state.queue.repeat != RepeatMode::Off;

    let shuffle_color = if shuffle_active {
        palette::WHITE
    } else {
        palette::TEXT_SECONDARY
    };
    let repeat_color = if repeat_active {
        palette::WHITE
    } else {
        palette::TEXT_SECONDARY
    };
    let repeat_icon: Element<'_, Message> = match state.queue.repeat {
        RepeatMode::One => icons::repeat_one(15.0, repeat_color).into(),
        RepeatMode::Off | RepeatMode::All => icons::repeat(15.0, repeat_color).into(),
    };

    let play_fg = if theme::is_monochrome_color(accent) {
        palette::BG_BASE
    } else {
        theme::accent_contrast_fg(accent)
    };
    let play_icon: Element<'_, Message> = match state.player.playback_state {
        PlaybackState::Loading | PlaybackState::Buffering => {
            loading_dots_indicator(state.anim.time, play_fg, 3.6)
        }
        PlaybackState::Playing => icons::pause(16.0, play_fg).into(),
        PlaybackState::Paused | PlaybackState::Stopped => icons::play(16.0, play_fg).into(),
    };

    let play_btn = button(
        container(play_icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(38.0))
    .height(Length::Fixed(38.0))
    .padding(0)
    .style(theme::play_circle_accent(accent))
    .on_press(Message::TogglePlayPause);

    let shuffle_btn = dock_tooltip(
        button(icons::shuffle(15.0, shuffle_color))
            .padding(7)
            .style(theme::icon_toggle_accent(shuffle_active, accent))
            .on_press(Message::ToggleShuffle),
        if shuffle_active {
            "Перемешивание: вкл"
        } else {
            "Перемешивание: выкл"
        },
    );

    let repeat_btn = dock_tooltip(
        button(repeat_icon)
            .padding(7)
            .style(theme::icon_toggle_accent(repeat_active, accent))
            .on_press(Message::CycleRepeat),
        match state.queue.repeat {
            RepeatMode::Off => "Повтор: выкл",
            RepeatMode::All => "Повтор: все",
            RepeatMode::One => "Повтор: один трек",
        },
    );

    let controls = row![
        shuffle_btn,
        button(icons::skip_back(16.0, palette::TEXT_PRIMARY))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::PreviousTrack),
        play_btn,
        button(icons::skip_forward(16.0, palette::TEXT_PRIMARY))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::NextTrack),
        repeat_btn,
    ]
    .spacing(8)
    .align_y(Vertical::Center);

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

    let seek_row = row![
        text(elapsed)
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        seek_bar::view(
            state.player.progress_fraction(),
            state.config.appearance.seek_bar_style,
            accent,
            state.anim.wave_phase,
            state.player.playback_state.is_playing(),
            state.visualizer.rms_energy,
            track_seed,
            18.0,
        ),
        text(total)
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    column![controls, seek_row]
        .spacing(4)
        .align_x(Horizontal::Center)
        .width(Length::Fill)
        .into()
}

fn utility_controls_section(state: &AppState, accent: Color) -> Element<'_, Message> {
    let eq_active = state.eq_open || state.config.equalizer.enabled;
    let queue_active = state.queue_open || matches!(state.route, Route::Queue);

    let display_vol = state.anim.display_volume.clamp(0.0, 1.0);
    let vol_icon: Element<'_, Message> = if state.player.muted || display_vol <= 0.001 {
        icons::volume_x(16.0, palette::TEXT_SECONDARY).into()
    } else if display_vol < 0.5 {
        icons::volume_1(16.0, palette::TEXT_SECONDARY).into()
    } else {
        icons::volume_2(16.0, palette::TEXT_SECONDARY).into()
    };

    let speed_val = state.player.playback_speed;
    let speed_modified = (speed_val - 1.0).abs() > 0.01;
    let speed_label = if !speed_modified {
        "1×".to_owned()
    } else {
        format!("{speed_val:.2}×")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };

    let mut controls = row![space::horizontal()]
        .spacing(4)
        .align_y(Vertical::Center);

    if let Some(ref fmt) = state.player.format_info {
        let is_lossless = fmt.is_lossless || fmt.is_hi_res;
        let badge_fg = if is_lossless {
            palette::WHITE
        } else {
            palette::TEXT_SECONDARY
        };
        let badge_bg = if fmt.is_hi_res {
            Color::from_rgba(1.0, 1.0, 1.0, 0.14)
        } else if is_lossless {
            Color::from_rgba(1.0, 1.0, 1.0, 0.09)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.04)
        };
        let badge_border = if fmt.is_hi_res {
            Color::from_rgba(1.0, 1.0, 1.0, 0.36)
        } else if is_lossless {
            Color::from_rgba(1.0, 1.0, 1.0, 0.22)
        } else {
            palette::BORDER_SUBTLE
        };
        let badge_pill = button(
            container(
                text(fmt.badge_label())
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(badge_fg),
            )
            .padding([3, 7])
            .style(theme::status_badge(badge_bg, badge_border)),
        )
        .padding(0)
        .style(theme::ghost_button)
        .on_press(Message::Navigate(Route::Settings));

        controls = controls.push(dock_tooltip_owned(badge_pill, fmt.tooltip_details()));
    }

    controls
        .push(dock_tooltip(
            button(
                text(speed_label)
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(if speed_modified {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }),
            )
            .padding([5, 7])
            .style(theme::icon_toggle_accent(speed_modified, accent))
            .on_press(Message::CyclePlaybackSpeed),
            "Скорость воспроизведения",
        ))
        .push(dock_tooltip(
            button(icons::sliders(
                16.0,
                if eq_active {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(eq_active, accent))
            .on_press(Message::ToggleEqModal),
            "Эквалайзер",
        ))
        .push(dock_tooltip(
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
            .on_press(Message::ToggleQueueDrawer),
            "Открыть очередь",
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
        .push(dock_tooltip(
            button(icons::maximize_2(
                15.0,
                if state.lyrics_open {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(state.lyrics_open, accent))
            .on_press(Message::OpenFullscreenNowPlaying),
            "Полноэкранный плеер",
        ))
        .into()
}

fn dock_tooltip_owned<'a>(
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
        .padding([6, 10])
        .style(theme::tooltip_container),
        tooltip::Position::Top,
    )
    .gap(8.0)
    .into()
}

fn dock_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
) -> Element<'a, Message> {
    tooltip(
        content,
        container(
            text(label)
                .size(11)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_PRIMARY),
        )
        .padding([6, 10])
        .style(theme::tooltip_container),
        tooltip::Position::Top,
    )
    .gap(8.0)
    .into()
}
