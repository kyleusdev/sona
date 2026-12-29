use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, image, mouse_area, row, rule, scrollable, slider, space, stack,
};
use iced::{Background, Border, Color, ContentFit, Element, Length, Padding};

use crate::app::i18n::{self, t};
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, radius, typo};
use crate::audio::commands::{PlaybackState, RepeatMode};
use crate::storage::config::{
    CoverShape, PlayerStyle, PlayerTitleAlign, QueuePosition, SeekBarStyle,
};
use crate::storage::image_cache::fnv1a_64;
use crate::ui::animated_controls::animated_collapse;
use crate::ui::animation_presets::fade_color;
use crate::ui::components::{cover_art, cover_art_playing, loading_dots_indicator, truncate_text};
use crate::ui::player_bar::marquee_slice;
use crate::ui::smooth_scroll::{motion_text as text, smooth_scroll};
use crate::ui::{artwork_transition, audio_visualizer, icons, seek_bar};
use crate::ytm::models::format_seconds;

/// Unified Dotify-inspired Player + Queue screen (`Download_6`, `Download_2`, `d0_020.png`):
/// - 3 selectable Player styles (`Классика`, `Минимал`, `Старый`)
/// - 4 cover shapes (`Квадрат`, `Скруглённый`, `Круг`, rotating `Винил`) with corner Like & `+` buttons
/// - Real audio Waveform scrubber with cursor hover timestamp (falls back cleanly to line while decoding)
/// - Drag-and-drop reorderable Queue (`Сейчас играет`, `Далее`, `Недавнее`) with fallback `↑ ↓ 🗑`
/// - Configurable Queue placement (`Снизу`, `Слева`, `Справа`).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let player_stage = build_player_stage(state);
    let queue_panel = build_queue_panel(state);

    match state.config.appearance.queue_position {
        QueuePosition::Bottom => smooth_scroll(
            scrollable(
                container(
                    column![
                        player_stage,
                        rule::horizontal(1).style(theme::hairline_rule),
                        queue_panel,
                    ]
                    .spacing(22)
                    .width(Length::Fill),
                )
                .padding(Padding {
                    top: layout::PAGE_PAD_TOP,
                    right: layout::PAGE_PAD_X,
                    bottom: layout::PAGE_PAD_BOTTOM,
                    left: layout::PAGE_PAD_X,
                })
                .width(Length::Fill),
            )
            .on_scroll(|vp| Message::QueueScrolled {
                relative_y: vp.relative_offset().y,
            })
            .height(Length::Fill)
            .width(Length::Fill),
        ),
        QueuePosition::Left => {
            let left_q = smooth_scroll(
                scrollable(container(queue_panel).padding(Padding {
                    top: layout::PAGE_PAD_TOP,
                    right: 16.0,
                    bottom: layout::PAGE_PAD_BOTTOM,
                    left: layout::PAGE_PAD_X,
                }))
                .on_scroll(|vp| Message::QueueScrolled {
                    relative_y: vp.relative_offset().y,
                })
                .width(Length::FillPortion(42))
                .height(Length::Fill),
            );

            let right_p = smooth_scroll(
                scrollable(container(player_stage).padding(Padding {
                    top: layout::PAGE_PAD_TOP,
                    right: layout::PAGE_PAD_X,
                    bottom: layout::PAGE_PAD_BOTTOM,
                    left: 20.0,
                }))
                .width(Length::FillPortion(58))
                .height(Length::Fill),
            );

            row![
                left_q,
                rule::vertical(1).style(theme::hairline_rule),
                right_p
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        }
        QueuePosition::Right => {
            let left_p = smooth_scroll(
                scrollable(container(player_stage).padding(Padding {
                    top: layout::PAGE_PAD_TOP,
                    right: 20.0,
                    bottom: layout::PAGE_PAD_BOTTOM,
                    left: layout::PAGE_PAD_X,
                }))
                .width(Length::FillPortion(58))
                .height(Length::Fill),
            );

            let right_q = smooth_scroll(
                scrollable(container(queue_panel).padding(Padding {
                    top: layout::PAGE_PAD_TOP,
                    right: layout::PAGE_PAD_X,
                    bottom: layout::PAGE_PAD_BOTTOM,
                    left: 16.0,
                }))
                .on_scroll(|vp| Message::QueueScrolled {
                    relative_y: vp.relative_offset().y,
                })
                .width(Length::FillPortion(42))
                .height(Length::Fill),
            );

            row![
                left_p,
                rule::vertical(1).style(theme::hairline_rule),
                right_q
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        }
    }
}

fn build_player_stage(state: &AppState) -> Element<'_, Message> {
    match state.config.appearance.player_style {
        PlayerStyle::Classic => player_stage_classic(state, None),
        PlayerStyle::Vinyl => player_stage_classic(state, Some(CoverShape::Vinyl)),
        PlayerStyle::Large => player_stage_large(state),
        PlayerStyle::Minimal => player_stage_minimal(state),
        PlayerStyle::Retro => player_stage_retro(state),
    }
}

fn title_align_horizontal(state: &AppState) -> Horizontal {
    match state.config.appearance.player_title_align {
        PlayerTitleAlign::Left => Horizontal::Left,
        PlayerTitleAlign::Center => Horizontal::Center,
        PlayerTitleAlign::Right => Horizontal::Right,
    }
}

fn artist_label_with_avatar<'a>(
    state: &'a AppState,
    artist_text: String,
    artist_id: Option<String>,
    size: f32,
    color: Color,
) -> Element<'a, Message> {
    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|tr| tr.best_thumbnail_url());
    let inner: Element<'_, Message> = if state.config.appearance.show_artist_avatars
        && state.queue.current.is_some()
        && !artist_text.is_empty()
    {
        let avatar_sz = (size + 6.0).clamp(16.0, 22.0);
        row![
            cover_art(&state.image_cache, cover_url, avatar_sz, avatar_sz * 0.5),
            text(artist_text.clone()).size(size).color(color),
        ]
        .spacing(7)
        .align_y(Vertical::Center)
        .into()
    } else {
        text(artist_text.clone()).size(size).color(color).into()
    };

    if let Some(aid) = artist_id {
        button(inner)
            .padding([0, 0])
            .style(theme::ghost_button)
            .on_press(Message::OpenArtist {
                id: aid,
                name: artist_text,
            })
            .into()
    } else {
        inner
    }
}

fn player_cover_with_corners<'a>(
    state: &'a AppState,
    size: f32,
    shape_override: Option<CoverShape>,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let is_playing = state.player.playback_state.is_playing();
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
    let shape = shape_override.unwrap_or(state.config.appearance.cover_shape);

    let base_art = artwork_transition::cover_with_shape_or_override(
        &state.anim.artwork_crossfade,
        &state.image_cache,
        cover_url,
        state.active_media_handle(crate::storage::media_library::MediaSlot::Cover),
        size,
        shape,
        14.0,
        state.anim.now,
        state.anim.time,
        is_playing,
        state.config.appearance.reduce_animations,
    );
    let art: Element<'_, Message> = if let Some(vis_layer) =
        audio_visualizer::cover_visualizer_overlay(state, size, shape.radius_for(size, 14.0))
    {
        stack![base_art, vis_layer]
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .into()
    } else {
        base_art
    };

    if state.queue.current.is_none() {
        return art;
    }

    let add_btn = button(
        container(icons::plus(16.0, Color::WHITE))
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .style(move |_theme, status| {
        let a = match status {
            button::Status::Hovered => 0.78,
            button::Status::Pressed => 0.90,
            _ => 0.58,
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
    })
    .on_press_maybe(state.queue.current.clone().map(Message::OpenTrackMenu));

    let pop_t = if state.config.appearance.reduce_animations {
        1.0
    } else {
        state.anim.like_pop.progress(state.anim.now)
    };
    let heart_size = 15.0 + (pop_t * std::f32::consts::PI).sin().max(0.0) * 3.6;
    let like_icon = if liked {
        icons::heart_filled(heart_size, tk.accent)
    } else {
        icons::heart(heart_size, Color::WHITE)
    };
    let like_btn = button(
        container(like_icon)
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .style(move |_theme, status| {
        let a = match status {
            button::Status::Hovered => 0.78,
            button::Status::Pressed => 0.90,
            _ => 0.58,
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
    })
    .on_press(Message::ToggleLikeCurrent);

    let corner_overlay = container(
        row![add_btn, space::horizontal(), like_btn]
            .width(Length::Fill)
            .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(10)
    .align_y(Vertical::Bottom);

    stack![art, corner_overlay]
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

fn tracks_listened_caption<'a>(state: &'a AppState) -> Option<Element<'a, Message>> {
    if !state.config.appearance.show_tracks_listened {
        return None;
    }
    let tk = state.tokens;
    let lang = state.lang();
    let count = state
        .taste_profile
        .listens
        .len()
        .max(state.queue.history.len());
    let label = if lang.is_en() {
        format!("Listened to {} tracks", count)
    } else {
        format!("Прослушано {}", i18n::tracks_count(lang, count))
    };
    Some(
        text(label)
            .size(11.5)
            .font(typo::FONT_MONO)
            .color(tk.subtle)
            .into(),
    )
}

fn waveform_scrubber_block(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = state.accent_color();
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
        .unwrap_or(0x504E_415F_3031);

    column![
        seek_bar::view_with_waveform(
            state.player.progress_fraction(),
            SeekBarStyle::Waveform,
            accent,
            state.anim.wave_phase,
            state.anim.seek_bar_play_blend,
            state.anim.seek_bar_hover,
            state.visualizer.rms_energy,
            track_seed,
            52.0,
            state.current_waveform_peaks(),
            state.player.duration.map(|d| d.as_secs_f32()),
        ),
        row![
            text(elapsed)
                .size(11)
                .font(typo::FONT_MONO)
                .color(tk.subtle),
            space::horizontal(),
            text(total).size(11).font(typo::FONT_MONO).color(tk.subtle),
        ]
        .width(Length::Fill),
    ]
    .spacing(2)
    .width(Length::Fill)
    .into()
}

fn transport_controls_row(state: &AppState, play_size: f32) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = state.accent_color();
    let is_playing = state.player.playback_state.is_playing();
    let is_loading = matches!(
        state.player.playback_state,
        PlaybackState::Loading | PlaybackState::Buffering
    );
    let play_fg = tk.on_accent;
    let play_icon: Element<'_, Message> = if is_loading {
        loading_dots_indicator(state.anim.time, play_fg, 4.0)
    } else if is_playing {
        icons::pause(play_size * 0.40, play_fg).into()
    } else {
        icons::play(play_size * 0.40, play_fg).into()
    };

    let play_btn = button(
        container(play_icon)
            .width(Length::Fixed(play_size))
            .height(Length::Fixed(play_size))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .style(theme::play_circle_accent(accent))
    .on_press(Message::TogglePlayPause);

    let repeat_icon: Element<'_, Message> = match state.queue.repeat {
        RepeatMode::One => icons::repeat_one(16.0, tk.accent).into(),
        RepeatMode::All => icons::repeat(16.0, tk.accent).into(),
        RepeatMode::Off => icons::repeat(16.0, tk.muted).into(),
    };

    row![
        button(icons::shuffle(
            16.0,
            if state.queue.shuffle {
                tk.accent
            } else {
                tk.muted
            }
        ))
        .padding(8)
        .style(theme::icon_toggle_accent(state.queue.shuffle, accent))
        .on_press(Message::ToggleShuffle),
        button(icons::skip_back(18.0, tk.text))
            .padding(8)
            .style(theme::ghost_button)
            .on_press(Message::PreviousTrack),
        play_btn,
        button(icons::skip_forward(18.0, tk.text))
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
    .spacing(10)
    .align_y(Vertical::Center)
    .into()
}

fn volume_and_utilities_row(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = state.accent_color();
    let vol_val = if state.player.muted {
        0.0
    } else {
        state.player.volume
    };
    let vol_icon = if state.player.muted || vol_val < 0.01 {
        icons::volume_x(16.0, tk.muted)
    } else if vol_val < 0.5 {
        icons::volume_1(16.0, tk.muted)
    } else {
        icons::volume_2(16.0, tk.muted)
    };

    row![
        button(vol_icon)
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleMute),
        slider(0.0..=1.0, vol_val, Message::VolumeChanged)
            .step(0.01_f32)
            .width(Length::Fill)
            .style(theme::glow_slider(accent)),
        text(format!("{}%", (vol_val * 100.0).round() as u32))
            .size(11)
            .font(typo::FONT_MONO)
            .color(tk.subtle),
        space::horizontal().width(Length::Fixed(8.0)),
        button(icons::mic_2(15.0, tk.muted))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::OpenFullscreenLyrics),
        button(icons::sliders(
            15.0,
            if state.eq_open || state.config.equalizer.enabled {
                tk.text
            } else {
                tk.muted
            }
        ))
        .padding(6)
        .style(theme::icon_toggle_accent(
            state.eq_open || state.config.equalizer.enabled,
            accent
        ))
        .on_press(Message::ToggleEqModal),
        button(icons::maximize_2(15.0, tk.muted))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::OpenFullscreenNowPlaying),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .width(Length::Fill)
    .into()
}

/// Dotify-inspired Classic & Vinyl Player (`Обычный` / `Пластинка`):
/// Cover top-left (rounded square or spinning vinyl record) with corner Like/+ buttons;
/// title + artist (aligned per `player_title_align` with optional artist avatar) + waveform + transport right.
fn player_stage_classic(
    state: &AppState,
    shape_override: Option<CoverShape>,
) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let is_playing = state.player.playback_state.is_playing();
    let marquee_on = is_playing && !state.config.appearance.reduce_animations;
    let align_x = title_align_horizontal(state);

    let (title_text, artist_text, artist_id) = match &state.queue.current {
        Some(tr) => (
            marquee_slice(&tr.title, 34, state.anim.time, marquee_on),
            tr.artist_display(),
            tr.primary_artist_id().map(str::to_owned),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            t(
                lang,
                "Запустите волну или выберите трек",
                "Start My Wave or pick a track",
            )
            .to_owned(),
            None,
        ),
    };

    let (_art_t, title_t, artist_t) = if state.config.appearance.reduce_animations {
        (1.0, 1.0, 1.0)
    } else {
        state.anim.track_stagger()
    };
    let artist_el = artist_label_with_avatar(
        state,
        artist_text,
        artist_id,
        14.0,
        fade_color(tk.muted, artist_t),
    );

    let cover_sz = if shape_override == Some(CoverShape::Vinyl) {
        214.0
    } else {
        208.0
    };
    let mut cover_col = column![player_cover_with_corners(state, cover_sz, shape_override)]
        .spacing(8)
        .align_x(Horizontal::Center);
    if let Some(cap) = tracks_listened_caption(state) {
        cover_col = cover_col.push(cap);
    }

    let right_col = {
        let mut rc = column![
            container(
                column![
                    text(title_text)
                        .size(24)
                        .font(typo::bold())
                        .color(fade_color(tk.text, title_t)),
                    artist_el,
                ]
                .spacing(5)
                .align_x(align_x)
                .width(Length::Fill),
            )
            .padding(Padding {
                top: (1.0 - title_t) * 5.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Length::Fill),
            waveform_scrubber_block(state),
        ]
        .spacing(12)
        .width(Length::Fill);

        if state.config.appearance.visualizer_style != crate::storage::config::VisualizerStyle::Off
            && let Some(vis) = audio_visualizer::styled_visualizer(state, 34.0)
        {
            rc = rc.push(vis);
        }

        rc.push(
            container(transport_controls_row(state, 44.0))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
        )
        .push(volume_and_utilities_row(state))
    };

    row![cover_col, right_col]
        .spacing(28)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
}

/// Dotify-inspired Large Banner Player (`Большой`):
/// Full-width edge-to-edge cover art banner with rich bottom gradient scrim and controls floating on top.
fn player_stage_large(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let is_playing = state.player.playback_state.is_playing();
    let marquee_on = is_playing && !state.config.appearance.reduce_animations;
    let align_x = title_align_horizontal(state);
    let banner_h = 312.0;
    let banner_rad = theme::active_card_radius().clamp(12.0, 20.0);

    let (title_text, artist_text, artist_id) = match &state.queue.current {
        Some(tr) => (
            marquee_slice(&tr.title, 44, state.anim.time, marquee_on),
            tr.artist_display(),
            tr.primary_artist_id().map(str::to_owned),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            t(
                lang,
                "Запустите волну или выберите трек",
                "Start My Wave or pick a track",
            )
            .to_owned(),
            None,
        ),
    };

    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|tr| tr.best_thumbnail_url());
    let cover_handle = state
        .active_media_handle(crate::storage::media_library::MediaSlot::Cover)
        .or_else(|| cover_url.and_then(|u| state.image_cache.peek(u)));

    let bg_art: Element<'_, Message> = if let Some(handle) = cover_handle {
        image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(banner_h))
            .content_fit(ContentFit::Cover)
            .border_radius(banner_rad)
            .into()
    } else {
        container(icons::music_note(54.0, tk.ink(0.18)))
            .width(Length::Fill)
            .height(Length::Fixed(banner_h))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .style(move |_| container::Style {
                background: Some(Background::Color(tk.raised)),
                border: Border {
                    radius: banner_rad.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
    };

    let scrim = container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fixed(banner_h))
        .style(move |_| {
            let grad = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                .add_stop(0.0, Color::from_rgba(0.02, 0.02, 0.03, 0.14))
                .add_stop(0.42, Color::from_rgba(0.03, 0.03, 0.04, 0.56))
                .add_stop(1.0, Color::from_rgba(0.03, 0.03, 0.04, 0.92));
            container::Style {
                background: Some(Background::Gradient(iced::Gradient::Linear(grad))),
                border: Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                    width: layout::HAIRLINE,
                    radius: banner_rad.into(),
                },
                ..Default::default()
            }
        });

    let liked = state
        .queue
        .current
        .as_ref()
        .is_some_and(|tr| state.is_track_liked(tr));
    let top_actions: Element<'_, Message> = if let Some(track) = state.queue.current.clone() {
        fn round_btn<'a>(icon: Element<'a, Message>, msg: Message) -> Element<'a, Message> {
            button(
                container(icon)
                    .width(Length::Fixed(34.0))
                    .height(Length::Fixed(34.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(move |_theme, status| {
                let a = match status {
                    button::Status::Hovered => 0.78,
                    button::Status::Pressed => 0.90,
                    _ => 0.54,
                };
                button::Style {
                    background: Some(Background::Color(Color::from_rgba(0.04, 0.04, 0.05, a))),
                    text_color: Color::WHITE,
                    border: Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.16),
                        width: 1.0,
                        radius: radius::PILL.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .into()
        }
        let mut r = row![].spacing(8).align_y(Vertical::Center);
        if let Some(cap) = tracks_listened_caption(state) {
            r = r.push(
                container(cap)
                    .padding([4, 10])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(Color::from_rgba(
                            0.04, 0.04, 0.05, 0.56,
                        ))),
                        border: Border {
                            radius: radius::PILL.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }
        let pop_t = if state.config.appearance.reduce_animations {
            1.0
        } else {
            state.anim.like_pop.progress(state.anim.now)
        };
        let heart_size = 15.0 + (pop_t * std::f32::consts::PI).sin().max(0.0) * 3.6;
        r = r
            .push(space::horizontal())
            .push(round_btn(
                icons::plus(16.0, Color::WHITE).into(),
                Message::OpenTrackMenu(track),
            ))
            .push(round_btn(
                if liked {
                    icons::heart_filled(heart_size, tk.accent).into()
                } else {
                    icons::heart(heart_size, Color::WHITE).into()
                },
                Message::ToggleLikeCurrent,
            ));
        r.width(Length::Fill).into()
    } else {
        space::vertical().height(Length::Fixed(34.0)).into()
    };

    let (_art_t, title_t, artist_t) = if state.config.appearance.reduce_animations {
        (1.0, 1.0, 1.0)
    } else {
        state.anim.track_stagger()
    };
    let artist_el = artist_label_with_avatar(
        state,
        artist_text,
        artist_id,
        14.0,
        Color::from_rgba(1.0, 1.0, 1.0, 0.72 * artist_t),
    );

    let foreground = container(
        column![
            top_actions,
            space::vertical(),
            container(
                column![
                    text(title_text)
                        .size(26)
                        .font(typo::bold())
                        .color(fade_color(Color::WHITE, title_t)),
                    artist_el,
                ]
                .spacing(4)
                .align_x(align_x)
                .width(Length::Fill),
            )
            .padding(Padding {
                top: (1.0 - title_t) * 5.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Length::Fill),
            waveform_scrubber_block(state),
            container(transport_controls_row(state, 44.0))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
        ]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding([16, 22])
    .width(Length::Fill)
    .height(Length::Fixed(banner_h));

    let hero = container(stack![bg_art, scrim, foreground])
        .width(Length::Fill)
        .height(Length::Fixed(banner_h))
        .clip(true);

    column![hero, volume_and_utilities_row(state)]
        .spacing(12)
        .width(Length::Fill)
        .into()
}

/// Minimal Player style: only cover, title, artist, and waveform scrubber.
fn player_stage_minimal(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let is_playing = state.player.playback_state.is_playing();
    let marquee_on = is_playing && !state.config.appearance.reduce_animations;
    let align_x = title_align_horizontal(state);
    let (title_text, artist_text, artist_id) = match &state.queue.current {
        Some(tr) => (
            marquee_slice(&tr.title, 42, state.anim.time, marquee_on),
            tr.artist_display(),
            tr.primary_artist_id().map(str::to_owned),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            String::new(),
            None,
        ),
    };

    let mut col = column![
        button(player_cover_with_corners(state, 224.0, None))
            .padding(0)
            .style(theme::ghost_button)
            .on_press(Message::TogglePlayPause),
    ]
    .spacing(10)
    .align_x(Horizontal::Center)
    .width(Length::Fill)
    .max_width(560.0);

    if let Some(cap) = tracks_listened_caption(state) {
        col = col.push(cap);
    }

    let (_art_t, title_t, artist_t) = if state.config.appearance.reduce_animations {
        (1.0, 1.0, 1.0)
    } else {
        state.anim.track_stagger()
    };
    col = col
        .push(
            container(
                column![
                    text(title_text)
                        .size(22)
                        .font(typo::bold())
                        .color(fade_color(tk.text, title_t)),
                    artist_label_with_avatar(
                        state,
                        artist_text,
                        artist_id,
                        13.5,
                        fade_color(tk.muted, artist_t),
                    ),
                ]
                .spacing(4)
                .align_x(align_x)
                .width(Length::Fill),
            )
            .padding(Padding {
                top: (1.0 - title_t) * 5.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Length::Fill),
        )
        .push(waveform_scrubber_block(state));

    container(col)
        .width(Length::Fill)
        .align_x(Horizontal::Center)
        .into()
}

/// Old-Dotify Retro Player style (`d0_020.png`):
/// Large title + artist, live spectrum visualizer strip, transport inside a pill bar, listened counter.
fn player_stage_retro(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let accent = state.accent_color();
    let is_playing = state.player.playback_state.is_playing();
    let marquee_on = is_playing && !state.config.appearance.reduce_animations;
    let align_x = title_align_horizontal(state);
    let (title_text, artist_text, artist_id) = match &state.queue.current {
        Some(tr) => (
            marquee_slice(&tr.title, 38, state.anim.time, marquee_on),
            tr.artist_display(),
            tr.primary_artist_id().map(str::to_owned),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            t(lang, "Выберите трек", "Pick a track").to_owned(),
            None,
        ),
    };

    let transport_pill = container(transport_controls_row(state, 40.0))
        .padding([6, 18])
        .style(theme::top_tabs_shell);

    let vis_strip: Element<'_, Message> =
        if let Some(vis) = audio_visualizer::styled_visualizer(state, 44.0) {
            container(vis)
                .width(Length::Fill)
                .height(Length::Fixed(48.0))
                .into()
        } else {
            container(audio_visualizer::spectrum_canvas(
                state.visualizer.spectrum,
                accent,
                state.visualizer.rms_energy,
                44.0,
            ))
            .width(Length::Fill)
            .height(Length::Fixed(48.0))
            .into()
        };

    let mut col = column![player_cover_with_corners(state, 180.0, None)]
        .spacing(10)
        .align_x(Horizontal::Center)
        .width(Length::Fill)
        .max_width(620.0);

    if let Some(cap) = tracks_listened_caption(state) {
        col = col.push(cap);
    }

    let (_art_t, title_t, artist_t) = if state.config.appearance.reduce_animations {
        (1.0, 1.0, 1.0)
    } else {
        state.anim.track_stagger()
    };
    col = col
        .push(
            container(
                column![
                    text(title_text)
                        .size(28)
                        .font(typo::bold())
                        .color(fade_color(tk.text, title_t)),
                    artist_label_with_avatar(
                        state,
                        artist_text,
                        artist_id,
                        14.0,
                        fade_color(tk.muted, artist_t),
                    ),
                ]
                .spacing(4)
                .align_x(align_x)
                .width(Length::Fill),
            )
            .padding(Padding {
                top: (1.0 - title_t) * 5.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Length::Fill),
        )
        .push(vis_strip)
        .push(waveform_scrubber_block(state))
        .push(transport_pill)
        .push(volume_and_utilities_row(state));

    container(col)
        .width(Length::Fill)
        .align_x(Horizontal::Center)
        .into()
}

/// Queue section (`Сейчас играет`, drag-and-drop `Далее`, and `Недавнее`).
fn build_queue_panel(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = state.accent_color();
    let lang = state.lang();

    let repeat_label = match state.queue.repeat {
        RepeatMode::Off => t(lang, "Повтор выкл.", "Repeat off"),
        RepeatMode::All => t(lang, "Повтор всех", "Repeat all"),
        RepeatMode::One => t(lang, "Повтор одного", "Repeat one"),
    };
    let shuffle_label = if state.queue.shuffle {
        t(lang, "Перемешивание вкл.", "Shuffle on")
    } else {
        t(lang, "По порядку", "In order")
    };

    let carousel_active = state.config.appearance.queue_carousel_mode;
    let header = row![
        column![
            text(t(lang, "Очередь", "Queue"))
                .size(typo::SIZE_SECTION)
                .font(typo::bold())
                .color(tk.text_header),
            text(format!("{shuffle_label} · {repeat_label}"))
                .size(11.5)
                .color(tk.muted),
        ]
        .spacing(2),
        space::horizontal(),
        button(
            text(if carousel_active {
                t(lang, "Карусель ✓", "Carousel ✓")
            } else {
                t(lang, "Карусель обложек", "Cover carousel")
            })
            .size(11.5)
            .font(typo::medium()),
        )
        .padding([7, 13])
        .style(if carousel_active {
            theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
        } else {
            theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
        })
        .on_press(Message::ToggleQueueCarouselMode),
        button(
            text(t(lang, "Очистить очередь", "Clear queue"))
                .size(11.5)
                .font(typo::medium()),
        )
        .padding([7, 13])
        .style(theme::glass_pill_button)
        .on_press_maybe((!state.queue.up_next.is_empty()).then_some(Message::ClearQueue)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let carousel_t = if state.config.appearance.reduce_animations {
        if carousel_active { 1.0 } else { 0.0 }
    } else {
        state
            .anim
            .queue_carousel
            .interpolate(0.0_f32, 1.0_f32, state.anim.now)
    };
    let carousel_drawer: Element<'_, Message> = if carousel_t > 0.01 {
        animated_collapse(
            carousel_t,
            306.0,
            container(crate::ui::carousel_queue::view(state))
                .padding(Padding {
                    top: 18.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                })
                .width(Length::Fill),
        )
    } else {
        animated_collapse(0.0, 306.0, space::horizontal())
    };
    let header_and_carousel = column![header, carousel_drawer]
        .spacing(0)
        .width(Length::Fill);

    let mut sections = column![header_and_carousel].spacing(18).width(Length::Fill);

    // 1. Now Playing strip + quick local playlist save chips
    if let Some(curr) = &state.queue.current {
        let now_card = container(
            row![
                cover_art_playing(
                    &state.image_cache,
                    curr.best_thumbnail_url(),
                    46.0,
                    8.0,
                    true,
                    state.visualizer.mini_bars,
                    accent,
                ),
                column![
                    text(t(lang, "Сейчас играет", "Now playing"))
                        .size(10.5)
                        .font(typo::medium())
                        .color(tk.muted),
                    text(truncate_text(&curr.title, 48))
                        .size(13.5)
                        .font(typo::semibold())
                        .color(tk.text),
                    text(truncate_text(&curr.artist_display(), 48))
                        .size(11.5)
                        .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                text(curr.format_duration())
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(tk.subtle),
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        )
        .padding([10, 14])
        .width(Length::Fill)
        .style(theme::subtle_surface_strip);

        let local_playlists: Vec<_> = state
            .playlists
            .playlists
            .iter()
            .filter(|p| !p.origin.is_remote())
            .collect();

        if local_playlists.is_empty() {
            sections = sections.push(now_card);
        } else {
            let mut pl_row = row![
                text(t(lang, "В плейлист:", "Save to playlist:"))
                    .size(11)
                    .color(tk.subtle),
            ]
            .spacing(6)
            .align_y(Vertical::Center);
            for pl in local_playlists.iter().take(6) {
                pl_row = pl_row.push(
                    button(
                        text(format!("+ {}", truncate_text(&pl.name, 16)))
                            .size(11)
                            .font(typo::medium()),
                    )
                    .padding([4, 10])
                    .style(theme::glass_pill_button)
                    .on_press(Message::AddTrackToPlaylist {
                        playlist_id: pl.id.clone(),
                        track: curr.clone(),
                    }),
                );
            }
            sections = sections.push(column![now_card, pl_row].spacing(8));
        }
    }

    // 2. Up Next with drag-and-drop + keyboard/click reorder & delete
    let up_next_header = row![
        text(format!(
            "{} · {}",
            t(lang, "Далее", "Up next"),
            state.queue.up_next.len()
        ))
        .size(15)
        .font(typo::semibold())
        .color(tk.text_header),
        space::horizontal(),
        text(t(
            lang,
            "Перетащите за ⋮⋮ для сортировки",
            "Drag ⋮⋮ to reorder",
        ))
        .size(11)
        .color(tk.subtle),
    ]
    .align_y(Vertical::Center)
    .width(Length::Fill);

    let mut up_next_list = column![up_next_header].spacing(6).width(Length::Fill);

    if state.queue.up_next.is_empty() {
        up_next_list = up_next_list.push(
            container(
                text(t(
                    lang,
                    "Очередь пуста. Запустите плейлист или «Мою волну».",
                    "Queue is empty. Play a playlist or start My Wave.",
                ))
                .size(12.5)
                .color(tk.muted),
            )
            .padding([12, 4]),
        );
    } else {
        let total = state.queue.up_next.len();
        let drag_from = state.queue_drag_from;
        let drag_hover = state.queue_drag_hover;

        for (idx, track) in state.queue.up_next.iter().enumerate() {
            let is_dragged = drag_from == Some(idx);
            let is_drop_target = drag_from.is_some() && drag_hover == Some(idx) && !is_dragged;

            let drag_handle = mouse_area(
                container(
                    text("⋮⋮")
                        .size(13)
                        .font(typo::FONT_MONO)
                        .color(if is_dragged { tk.accent } else { tk.subtle }),
                )
                .padding([6, 6]),
            )
            .interaction(iced::mouse::Interaction::Grab)
            .on_press(Message::StartQueueDrag(idx));

            let main_btn = button(
                row![
                    text(format!("{:>2}", idx + 1))
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(tk.subtle),
                    cover_art(&state.image_cache, track.best_thumbnail_url(), 38.0, 6.0),
                    column![
                        text(truncate_text(&track.title, 44))
                            .size(13)
                            .font(typo::medium())
                            .color(tk.text),
                        text(truncate_text(&track.artist_display(), 44))
                            .size(11.5)
                            .color(tk.muted),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    text(track.format_duration())
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(tk.subtle),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([6, 8])
            .style(theme::track_row_glass(is_dragged, accent))
            .on_press(Message::JumpToQueueIndex(idx));

            let controls = row![
                button(icons::chevron_up(
                    13.0,
                    if idx > 0 { tk.muted } else { tk.subtle }
                ))
                .padding(5)
                .style(theme::ghost_button)
                .on_press_maybe((idx > 0).then_some(Message::MoveQueueItem {
                    from: idx,
                    to: idx.saturating_sub(1),
                })),
                button(icons::chevron_down(
                    13.0,
                    if idx + 1 < total { tk.muted } else { tk.subtle }
                ))
                .padding(5)
                .style(theme::ghost_button)
                .on_press_maybe((idx + 1 < total).then_some(Message::MoveQueueItem {
                    from: idx,
                    to: idx + 1,
                })),
                button(icons::trash_2(13.0, tk.danger))
                    .padding(5)
                    .style(theme::ghost_button)
                    .on_press(Message::RemoveFromQueue(idx)),
            ]
            .spacing(2)
            .align_y(Vertical::Center);

            let row_body = container(
                row![drag_handle, main_btn, controls]
                    .spacing(4)
                    .align_y(Vertical::Center)
                    .width(Length::Fill),
            )
            .style(move |_| container::Style {
                background: if is_drop_target {
                    Some(Background::Color(tk.fill_active))
                } else {
                    None
                },
                border: Border {
                    color: if is_drop_target {
                        tk.accent
                    } else {
                        Color::TRANSPARENT
                    },
                    width: if is_drop_target { 1.2 } else { 0.0 },
                    radius: 9.0.into(),
                },
                ..Default::default()
            });

            let interactive_row = mouse_area(row_body).on_enter(Message::HoverQueueDrag(idx));
            up_next_list = up_next_list.push(interactive_row);
        }
    }

    sections = sections.push(up_next_list);

    // 3. Recently Played history
    if !state.queue.history.is_empty() {
        sections = sections.push(rule::horizontal(1).style(theme::hairline_rule));
        let mut hist_col = column![
            text(format!(
                "{} · {}",
                t(lang, "Недавно прослушанные", "Recently played"),
                state.queue.history.len()
            ))
            .size(15)
            .font(typo::semibold())
            .color(tk.text_header),
        ]
        .spacing(6);

        for track in state.queue.history.iter().rev().take(15) {
            hist_col = hist_col.push(
                button(
                    row![
                        cover_art(&state.image_cache, track.best_thumbnail_url(), 34.0, 6.0),
                        column![
                            text(truncate_text(&track.title, 46))
                                .size(12.5)
                                .font(typo::medium())
                                .color(tk.text),
                            text(truncate_text(&track.artist_display(), 46))
                                .size(11)
                                .color(tk.muted),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                        text(track.format_duration())
                            .size(11)
                            .font(typo::FONT_MONO)
                            .color(tk.subtle),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([6, 8])
                .style(theme::track_row_glass(false, accent))
                .on_press(Message::PlayTrack(track.clone())),
            );
        }
        sections = sections.push(hist_col);
    }

    sections.into()
}
