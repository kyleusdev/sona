use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, scrollable, space, stack};
use iced::{Color, Element, Length, Padding};

use crate::app::i18n::{self, t};
use crate::app::message::Message;
use crate::app::state::{AppState, Toast};
use crate::app::theme::{self, layout, typo};
use crate::audio::visualizer::MINI_BAR_COUNT;
use crate::storage::config::Language;
use crate::storage::image_cache::ImageCache;
use crate::ui::animation_presets::fade_color;
use crate::ui::smooth_scroll::{motion_text as text, smooth_scroll};
use crate::ui::{artwork_transition, audio_visualizer, icons};
use crate::ytm::models::{Track, TrackSource};

/// Quiet three-dot pulsing loading indicator (used in transport buttons and loading cards).
pub fn loading_dots_indicator<'a>(
    anim_time: f32,
    color: Color,
    dot_size: f32,
) -> Element<'a, Message> {
    let mut dots = row![]
        .spacing((dot_size * 0.7).max(2.0))
        .align_y(Vertical::Center);
    for i in 0..3usize {
        let phase = (anim_time * 4.2 - i as f32 * 0.9).sin() * 0.5 + 0.5;
        let alpha = 0.30 + phase * 0.70;
        dots = dots.push(
            container(space::horizontal())
                .width(Length::Fixed(dot_size))
                .height(Length::Fixed(dot_size))
                .style(move |_theme| container::Style {
                    background: Some(iced::Background::Color(fade_color(color, alpha))),
                    border: iced::Border {
                        radius: (dot_size * 0.5).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        );
    }
    dots.into()
}

/// Colored indicator dot representing a track's audio source (YTM / SoundCloud / Local).
pub fn source_dot_color(track: &Track) -> Color {
    let tk = theme::active_tokens();
    match track.resolved_source() {
        TrackSource::YouTubeMusic { .. } => tk.source_ytm,
        TrackSource::SoundCloud { .. } => tk.source_soundcloud,
        TrackSource::LocalFile { .. } => tk.source_local,
    }
}

/// Square album-art placeholder skeleton box rendered while cover art is loading asynchronously.
pub fn cover_skeleton<'a>(size: f32) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    container(icons::music_note(size * 0.36, tk.subtle))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(theme::cover_placeholder)
        .into()
}

/// Renders cached rounded cover art immediately if in L1 RAM, or a clean obsidian skeleton
/// (distinguishing loading vs fallback cleanly via `artwork_transition`).
pub fn cover_art<'a>(
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    radius: f32,
) -> Element<'a, Message> {
    artwork_transition::cover_art_stateful(cache, url, size, radius, 0.0)
}

/// Cover art thumbnail with a sleek dark scrim + real-audio 4-bar equalizer overlay when active.
#[allow(clippy::too_many_arguments)]
pub fn cover_art_playing<'a>(
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    radius: f32,
    is_current: bool,
    mini_bars: [f32; MINI_BAR_COUNT],
    _accent: Color,
) -> Element<'a, Message> {
    let base = cover_art(cache, url, size, radius);
    if !is_current {
        return base;
    }

    let overlay = container(audio_visualizer::mini_bars_canvas(
        mini_bars,
        Color::WHITE,
        size * 0.44,
        size * 0.36,
    ))
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .style(move |_theme| container::Style {
        background: Some(iced::Background::Color(Color::from_rgba(
            0.0, 0.0, 0.0, 0.56,
        ))),
        border: iced::Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    });

    stack![base, overlay]
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

/// Truncates display strings gracefully by char count so long titles keep layouts crisp.
pub fn truncate_text(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Clean editorial track row with rounded cover art (+ animated playing bars),
/// artist (with a quiet monospace source badge only for non-YTM sources), album,
/// monospace duration, Heart, Queue/Room button, and `•••` menu.
pub fn nover_track_row<'a>(
    state: &'a AppState,
    track: &Track,
    is_current: bool,
    show_album: bool,
    on_play: Message,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();
    let liked = state.is_track_liked(track);

    let title_color = if is_current { tk.accent } else { tk.text };

    let mut artist_row = row![
        text(truncate_text(
            &track.artist_display(),
            if show_album { 36 } else { 46 }
        ))
        .size(12)
        .color(tk.muted),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    match track.resolved_source() {
        TrackSource::YouTubeMusic { .. } => {}
        TrackSource::SoundCloud { .. } => {
            artist_row =
                artist_row.push(text("SC").size(10).font(typo::FONT_MONO).color(tk.subtle));
        }
        TrackSource::LocalFile { .. } => {
            artist_row = artist_row.push(
                text(t(lang, "Лок.", "Local"))
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(tk.subtle),
            );
        }
    }

    let title_col = column![
        text(truncate_text(
            &track.title,
            if show_album { 42 } else { 52 }
        ))
        .size(13)
        .font(typo::medium())
        .color(title_color),
        artist_row,
    ]
    .spacing(2)
    .width(Length::FillPortion(5));

    let cover_r = state.config.appearance.corner_style.cover_radius();
    let mut main_row = row![
        cover_art_playing(
            &state.image_cache,
            track.best_thumbnail_url(),
            42.0,
            cover_r,
            is_current,
            state.visualizer.mini_bars,
            accent,
        ),
        title_col,
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    if show_album {
        let album_str = track
            .album
            .as_ref()
            .map(|a| truncate_text(&a.name, 28))
            .unwrap_or_default();
        main_row = main_row.push(
            container(text(album_str).size(12).color(tk.subtle)).width(Length::FillPortion(3)),
        );
    }

    main_row = main_row.push(
        container(
            text(track.format_duration())
                .size(11)
                .font(typo::FONT_MONO)
                .color(tk.subtle),
        )
        .width(Length::Fixed(42.0))
        .align_x(Horizontal::Right),
    );

    let play_btn = button(main_row)
        .width(Length::Fill)
        .padding([7, 10])
        .style(theme::track_row_glass(is_current, accent))
        .on_press(on_play);

    let heart_icon = if liked {
        icons::heart_filled(15.0, tk.accent)
    } else {
        icons::heart(15.0, tk.subtle)
    };

    let queue_action = if state.room.state.is_some() {
        button(icons::headphones(15.0, tk.muted))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::RoomAddTrackToQueue(track.clone()))
    } else {
        button(icons::list_plus(15.0, tk.muted))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::AddToQueue(track.clone()))
    };

    let actions = row![
        button(heart_icon)
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleLikeTrack(track.id.clone())),
        queue_action,
        button(icons::more_horizontal(15.0, tk.muted))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::OpenTrackMenu(track.clone())),
    ]
    .spacing(2)
    .align_y(Vertical::Center);

    row![play_btn, actions]
        .spacing(4)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
}

/// Compatibility wrapper used across playlists/search/library views.
pub fn track_row<'a>(
    state: &'a AppState,
    _index: usize,
    track: &Track,
    is_current: bool,
    on_play: Message,
) -> Element<'a, Message> {
    nover_track_row(state, track, is_current, true, on_play)
}

/// Reusable square media card used for Home shelves, Albums, Artists, and Playlists.
pub fn media_card<'a>(
    title: String,
    subtitle: String,
    cover_url: Option<&str>,
    cache: &ImageCache,
    accent: Color,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let body = column![
        cover_art(cache, cover_url, 156.0, 10.0),
        text(truncate_text(&title, 22))
            .size(13)
            .font(typo::medium())
            .color(tk.text),
        text(truncate_text(&subtitle, 24)).size(11).color(tk.muted),
    ]
    .spacing(6)
    .width(Length::Fixed(156.0));

    button(body)
        .padding(8)
        .style(theme::quick_pick_card_button(accent))
        .on_press(on_press)
        .into()
}

/// Delegates to the redesigned Home screen in `src/ui/home_view.rs`.
pub fn home_view(state: &AppState) -> Element<'_, Message> {
    crate::ui::home_view::view(state)
}

/// Delegates to the redesigned Library screen in `src/ui/library_view.rs`.
pub fn library_view(state: &AppState) -> Element<'_, Message> {
    crate::ui::library_view::view(state)
}

/// Dedicated Listening History screen (`История` / `History` in the sidebar bottom rail).
pub fn history_view(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());

    let session_count_label = match lang {
        Language::Ru => format!(
            "{} в этой сессии",
            i18n::tracks_count(lang, state.queue.history.len())
        ),
        Language::En => format!(
            "{} in this session",
            i18n::tracks_count(lang, state.queue.history.len())
        ),
    };

    let header = row![
        column![
            text(t(lang, "История прослушивания", "Listening History"))
                .size(24)
                .font(typo::bold())
                .color(tk.text),
            text(session_count_label).size(12).color(tk.muted),
        ]
        .spacing(4),
        space::horizontal(),
    ]
    .align_y(Vertical::Center);

    let mut content = column![header].spacing(20).width(Length::Fill);

    if state.queue.history.is_empty() {
        content = content.push(
            container(
                column![
                    icons::history(26.0, tk.subtle),
                    text(t(lang, "История пока пуста", "No listening history yet"))
                        .size(15)
                        .font(typo::semibold())
                        .color(tk.text),
                    text(t(
                        lang,
                        "Включите любой трек или запустите «Мою волну», чтобы здесь появилась история.",
                        "Play any track or start My Wave to build your history here.",
                    ))
                    .size(12)
                    .color(tk.muted),
                ]
                .spacing(8)
                .align_x(Horizontal::Center),
            )
            .padding(44)
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        );
    } else {
        let mut list = column![].spacing(4).width(Length::Fill);
        for track in state.queue.history.iter().rev() {
            let is_curr = current_id == Some(track.id.as_str());
            list = list.push(nover_track_row(
                state,
                track,
                is_curr,
                true,
                Message::PlayTrack(track.clone()),
            ));
        }
        content = content.push(list);
    }

    smooth_scroll(
        scrollable(
            container(content)
                .padding(Padding {
                    top: layout::PAGE_PAD_TOP,
                    right: layout::PAGE_PAD_X,
                    bottom: layout::PAGE_PAD_BOTTOM,
                    left: layout::PAGE_PAD_X,
                })
                .width(Length::Fill),
        )
        .height(Length::Fill)
        .width(Length::Fill),
    )
}

/// Sleek matte-charcoal pill toast with smooth fade + vertical slide entrance/exit animation.
pub fn toast_overlay<'a>(toast: &'a Toast, accent: Color, progress: f32) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let p = progress.clamp(0.0, 1.0);
    let text_color = fade_color(if toast.is_error { tk.danger } else { tk.text }, p);

    let banner = container(
        row![
            text(&toast.message)
                .size(13)
                .font(typo::medium())
                .color(text_color),
            button(icons::x(14.0, fade_color(tk.muted, p)))
                .padding(4)
                .style(theme::ghost_button)
                .on_press(Message::DismissToast),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    )
    .padding([10, 18])
    .style(move |_theme| {
        let base = theme::toast_container(accent, toast.is_error)(_theme);
        container::Style {
            background: base.background.map(|bg| match bg {
                iced::Background::Color(c) => iced::Background::Color(fade_color(c, p)),
                other => other,
            }),
            border: iced::Border {
                color: fade_color(base.border.color, p),
                ..base.border
            },
            ..base
        }
    });

    let slide_offset = (1.0 - p) * 14.0;

    container(banner)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Bottom)
        .padding(Padding {
            top: 0.0,
            right: 20.0,
            bottom: (layout::PLAYER_DOCK_TOTAL_HEIGHT + 16.0 - slide_offset).max(8.0),
            left: 20.0,
        })
        .into()
}
