use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, rule, slider, space, text, tooltip};
use iced::{Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::{Message, Route};
use crate::app::state::AppState;
use crate::app::theme::{self, layout, typo};
use crate::audio::commands::{PlaybackState, RepeatMode};
use crate::storage::config::PlayerDockStyle;
use crate::storage::image_cache::fnv1a_64;
use crate::ui::animation_presets::fade_color;
use crate::ui::components::{loading_dots_indicator, truncate_text};
use crate::ui::{artwork_transition, icons, seek_bar};
use crate::ytm::models::format_seconds;

/// Clean, uncluttered bottom player bar:
/// - Left: 50px crossfading artwork, generous track title + clickable artist, Heart (syncs to YTM)
/// - Center: Shuffle, Prev, 38px Play/Pause, Next, Repeat + 60 Hz seek bar
/// - Right: Lossless/Hi-Res badge (only when lossless), modified speed indicator (only when != 1×),
///   Lyrics, Queue, EQ, Mute + Volume slider, Fullscreen.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let left_section = now_playing_section(state);
    let center_section = transport_and_seek_section(state, accent);
    let right_section = utility_controls_section(state, accent);

    let bar = row![
        container(left_section).width(Length::FillPortion(33)),
        container(center_section)
            .width(Length::FillPortion(36))
            .align_x(Horizontal::Center),
        container(right_section)
            .width(Length::FillPortion(31))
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

fn now_playing_section(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let (_art_t, title_t, artist_t) = state.anim.track_stagger();
    let is_playing = state.player.playback_state.is_playing();
    let marquee_enabled = is_playing && !state.config.appearance.reduce_animations;
    let (title, artist, cover_url, liked) = match &state.queue.current {
        Some(track) => (
            marquee_slice(&track.title, 30, state.anim.time, marquee_enabled),
            truncate_text(&track.artist_display(), 32),
            track.best_thumbnail_url(),
            state.is_track_liked(track),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            t(
                lang,
                "Выберите трек или включите волну",
                "Pick a track or start My Wave",
            )
            .to_owned(),
            None,
            false,
        ),
    };

    let cover_shape = match state.config.appearance.cover_shape {
        // Default bottom bar uses Dotify's sleek circular thumbnail when user hasn't picked Square.
        crate::storage::config::CoverShape::Rounded => crate::storage::config::CoverShape::Circle,
        other => other,
    };
    let cover_radius = state.config.appearance.corner_style.cover_radius();
    let cover_btn = dock_tooltip(
        button(artwork_transition::cover_with_shape_or_override(
            &state.anim.artwork_crossfade,
            &state.image_cache,
            cover_url,
            state.active_media_handle(crate::storage::media_library::MediaSlot::Cover),
            46.0,
            cover_shape,
            cover_radius,
            state.anim.now,
            state.anim.time,
            is_playing,
            state.config.appearance.reduce_animations,
        ))
        .padding(0)
        .style(theme::cover_art_button)
        .on_press(Message::OpenFullscreenNowPlaying),
        t(lang, "Открыть «Сейчас играет»", "Open Now Playing"),
    );

    let artist_el: Element<'_, Message> = if let Some(track) = &state.queue.current
        && let Some(artist_id) = track.primary_artist_id()
    {
        let primary_name = track
            .artists
            .first()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| artist.clone());
        button(text(artist).size(12).color(fade_color(tk.muted, artist_t)))
            .padding([0, 0])
            .style(theme::ghost_button)
            .on_press(Message::OpenArtist {
                id: artist_id.to_owned(),
                name: primary_name,
            })
            .into()
    } else {
        text(artist)
            .size(12)
            .color(fade_color(tk.muted, artist_t))
            .into()
    };

    let meta = container(
        column![
            text(title)
                .size(13)
                .font(typo::semibold())
                .color(fade_color(tk.text, title_t)),
            artist_el,
        ]
        .spacing(2),
    )
    .padding(Padding {
        top: (1.0 - title_t) * 4.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    });

    let pop_t = state.anim.like_pop.progress(state.anim.now);
    let heart_size = 16.0 + (pop_t * std::f32::consts::PI).sin().max(0.0) * 3.8;
    let heart_icon = if liked {
        icons::heart_filled(heart_size, tk.accent)
    } else {
        icons::heart(heart_size, tk.muted)
    };
    let like_btn = dock_tooltip(
        button(
            container(heart_icon)
                .width(Length::Fixed(22.0))
                .height(Length::Fixed(22.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .padding(4)
        .style(theme::ghost_button)
        .on_press(Message::ToggleLikeCurrent),
        if liked {
            t(lang, "Убрать из избранного", "Remove from Liked")
        } else {
            t(lang, "В избранное", "Like track")
        },
    );

    let mut row_items = row![cover_btn, meta, like_btn]
        .spacing(10)
        .align_y(Vertical::Center);

    if let Some(track) = &state.queue.current {
        row_items = row_items.push(dock_tooltip(
            button(icons::more_horizontal(15.0, tk.subtle))
                .padding(6)
                .style(theme::ghost_button)
                .on_press(Message::OpenTrackMenu(track.clone())),
            t(lang, "Действия с треком", "Track actions"),
        ));
    }

    row_items.into()
}

fn transport_and_seek_section(state: &AppState, accent: Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let shuffle_active = state.queue.shuffle;
    let repeat_active = state.queue.repeat != RepeatMode::Off;

    let shuffle_color = if shuffle_active { tk.text } else { tk.muted };
    let repeat_color = if repeat_active { tk.text } else { tk.muted };
    let repeat_icon: Element<'_, Message> = match state.queue.repeat {
        RepeatMode::One => icons::repeat_one(15.0, repeat_color).into(),
        RepeatMode::Off | RepeatMode::All => icons::repeat(15.0, repeat_color).into(),
    };

    let play_fg = tk.on_accent;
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
    .width(Length::Fixed(36.0))
    .height(Length::Fixed(36.0))
    .padding(0)
    .style(theme::play_circle_accent(accent))
    .on_press(Message::TogglePlayPause);

    let shuffle_btn = dock_tooltip(
        button(icons::shuffle(15.0, shuffle_color))
            .padding(7)
            .style(theme::icon_toggle_accent(shuffle_active, accent))
            .on_press(Message::ToggleShuffle),
        if shuffle_active {
            t(lang, "Перемешивание: вкл", "Shuffle: on")
        } else {
            t(lang, "Перемешивание: выкл", "Shuffle: off")
        },
    );

    let repeat_btn = dock_tooltip(
        button(repeat_icon)
            .padding(7)
            .style(theme::icon_toggle_accent(repeat_active, accent))
            .on_press(Message::CycleRepeat),
        match state.queue.repeat {
            RepeatMode::Off => t(lang, "Повтор: выкл", "Repeat: off"),
            RepeatMode::All => t(lang, "Повтор: все", "Repeat: all"),
            RepeatMode::One => t(lang, "Повтор: один трек", "Repeat: one"),
        },
    );

    let controls = row![
        shuffle_btn,
        button(icons::skip_back(16.0, tk.text))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::PreviousTrack),
        play_btn,
        button(icons::skip_forward(16.0, tk.text))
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
            .color(tk.subtle),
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
        text(total).size(11).font(typo::FONT_MONO).color(tk.subtle),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    column![controls, seek_row]
        .spacing(3)
        .align_x(Horizontal::Center)
        .width(Length::Fill)
        .into()
}

fn utility_controls_section(state: &AppState, accent: Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let eq_active = state.eq_open || state.config.equalizer.enabled;
    let queue_active = state.queue_open || matches!(state.route, Route::Queue);

    let display_vol = state.anim.display_volume.clamp(0.0, 1.0);
    let vol_icon: Element<'_, Message> = if state.player.muted || display_vol <= 0.001 {
        icons::volume_x(16.0, tk.muted).into()
    } else if display_vol < 0.5 {
        icons::volume_1(16.0, tk.muted).into()
    } else {
        icons::volume_2(16.0, tk.muted).into()
    };

    let speed_val = state.player.playback_speed;
    let speed_modified = (speed_val - 1.0).abs() > 0.01;

    let mut controls = row![space::horizontal()]
        .spacing(4)
        .align_y(Vertical::Center);

    // Show audio format pill only when playing Lossless / Hi-Res so regular streams stay uncluttered.
    if let Some(ref fmt) = state.player.format_info
        && (fmt.is_lossless || fmt.is_hi_res)
    {
        let badge_bg = if fmt.is_hi_res {
            tk.fill_pressed
        } else {
            tk.fill_hover
        };
        let badge_border = if fmt.is_hi_res {
            tk.border_strong
        } else {
            tk.border_hover
        };
        let badge_pill = button(
            container(
                text(fmt.badge_label())
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(tk.text),
            )
            .padding([3, 7])
            .style(theme::status_badge(badge_bg, badge_border)),
        )
        .padding(0)
        .style(theme::ghost_button)
        .on_press(Message::Navigate(Route::Settings));

        controls = controls.push(dock_tooltip_owned(
            badge_pill,
            fmt.tooltip_details_localized(lang.is_en()),
        ));
    }

    // Show speed badge only when non-default (`!= 1×`); user can still cycle it in fullscreen or menu.
    if speed_modified {
        let speed_label = if (speed_val - speed_val.round()).abs() < 0.01 {
            format!("{speed_val:.0}×")
        } else if ((speed_val * 10.0) - (speed_val * 10.0).round()).abs() < 0.01 {
            format!("{speed_val:.1}×")
        } else {
            format!("{speed_val:.2}×")
        };
        controls = controls.push(dock_tooltip(
            button(
                text(speed_label)
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(tk.text),
            )
            .padding([5, 7])
            .style(theme::icon_toggle_accent(true, accent))
            .on_press(Message::CyclePlaybackSpeed),
            t(lang, "Скорость воспроизведения", "Playback speed"),
        ));
    }

    controls
        .push(dock_tooltip(
            button(icons::mic_2(
                15.0,
                if state.lyrics_open { tk.text } else { tk.muted },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(state.lyrics_open, accent))
            .on_press(Message::OpenFullscreenLyrics),
            t(lang, "Текст песни", "Lyrics"),
        ))
        .push(dock_tooltip(
            button(icons::sliders(
                15.0,
                if eq_active { tk.text } else { tk.muted },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(eq_active, accent))
            .on_press(Message::ToggleEqModal),
            t(lang, "Эквалайзер", "Equalizer"),
        ))
        .push(dock_tooltip(
            button(icons::list_music(
                15.0,
                if queue_active { tk.text } else { tk.muted },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(queue_active, accent))
            .on_press(Message::ToggleQueueDrawer),
            t(lang, "Очередь", "Queue"),
        ))
        .push(dock_tooltip(
            button(icons::devices(
                15.0,
                if state.connect_open || state.connect.connected {
                    if state.connect.connected {
                        accent
                    } else {
                        tk.text
                    }
                } else {
                    tk.muted
                },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(
                state.connect_open || state.connect.connected,
                accent,
            ))
            .on_press(Message::ToggleConnectModal),
            "Sona Connect",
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
            button(icons::picture_in_picture(
                14.0,
                if state.mini_window_id.is_some() {
                    tk.text
                } else {
                    tk.muted
                },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(
                state.mini_window_id.is_some(),
                accent,
            ))
            .on_press(Message::ToggleMiniPlayer),
            t(lang, "Мини-плеер", "Mini player"),
        ))
        .push(dock_tooltip(
            button(icons::maximize_2(
                14.0,
                if state.lyrics_open { tk.text } else { tk.muted },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(state.lyrics_open, accent))
            .on_press(Message::OpenFullscreenNowPlaying),
            t(lang, "Полноэкранный плеер", "Fullscreen player"),
        ))
        .into()
}

fn dock_tooltip_owned<'a>(
    content: impl Into<Element<'a, Message>>,
    label: String,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    tooltip(
        content,
        container(text(label).size(11).font(typo::medium()).color(tk.text))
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
    let tk = theme::active_tokens();
    tooltip(
        content,
        container(text(label).size(11).font(typo::medium()).color(tk.text))
            .padding([6, 10])
            .style(theme::tooltip_container),
        tooltip::Position::Top,
    )
    .gap(8.0)
    .into()
}

/// Smooth cyclic text marquee window for long track titles while playing.
pub(crate) fn marquee_slice(s: &str, max_chars: usize, anim_time: f32, active: bool) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || !active {
        return truncate_text(s, max_chars);
    }
    let sep: Vec<char> = "   ·   ".chars().collect();
    let mut ring = Vec::with_capacity(chars.len() + sep.len());
    ring.extend_from_slice(&chars);
    ring.extend_from_slice(&sep);
    let len = ring.len();
    // Pause gently for ~2s at start before scrolling at ~4.5 chars/sec.
    let cycle = (anim_time * 4.5) as usize;
    let offset = cycle % len;
    (0..max_chars).map(|i| ring[(offset + i) % len]).collect()
}
