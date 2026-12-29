use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, mouse_area, progress_bar, row, space, text};
use iced::{Background, Border, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, radius, typo};
use crate::audio::commands::PlaybackState;
use crate::ui::components::truncate_text;
use crate::ui::{artwork_transition, icons};

/// Default logical dimensions for the AlwaysOnTop floating Mini-Player window.
pub const MINI_PLAYER_WIDTH: f32 = 356.0;
pub const MINI_PLAYER_HEIGHT: f32 = 114.0;

/// Compact frameless AlwaysOnTop Mini-Player view (`Section 5: Мини-плеер`):
/// - Drag anywhere on the title/background to move the floating window
/// - Cover art (click to restore/focus main Sona window)
/// - Title + artist, thin live progress bar, Prev / Play-Pause / Next / Like controls
/// - Top-right Restore Main Window and Close Mini-Player buttons.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let accent = state.accent_color();
    let is_playing = state.player.playback_state.is_playing();
    let is_loading = matches!(
        state.player.playback_state,
        PlaybackState::Loading | PlaybackState::Buffering
    );

    let (title, artist, cover_url, liked) = match &state.queue.current {
        Some(tr) => (
            truncate_text(&tr.title, 26),
            truncate_text(&tr.artist_display(), 28),
            tr.best_thumbnail_url(),
            state.is_track_liked(tr),
        ),
        None => (
            t(lang, "Ничего не играет", "Nothing playing").to_owned(),
            "Sona".to_owned(),
            None,
            false,
        ),
    };

    let app = &state.config.appearance;
    let compact = app.mini_player_compact;
    let outer_radius = if app.mini_player_rounded { 14.0 } else { 2.0 };
    let bg_alpha = app.mini_player_opacity.clamp(0.50, 1.0);
    let cover_size = if compact { 40.0 } else { 74.0 };

    let cover_el = button(artwork_transition::cover_with_shape_or_override(
        &state.anim.artwork_crossfade,
        &state.image_cache,
        cover_url,
        state.active_media_handle(crate::storage::media_library::MediaSlot::Cover),
        cover_size,
        app.cover_shape,
        if compact { 8.0 } else { 10.0 },
        state.anim.now,
        state.anim.time,
        is_playing,
        app.reduce_animations,
    ))
    .padding(0)
    .style(theme::cover_art_button)
    .on_press(Message::FocusMainWindow);

    let play_icon: Element<'_, Message> = if is_loading {
        icons::loading(14.0, tk.on_accent).into()
    } else if is_playing {
        icons::pause(14.0, tk.on_accent).into()
    } else {
        icons::play(14.0, tk.on_accent).into()
    };

    let body: Element<'_, Message> = if compact {
        mouse_area(
            row![
                cover_el,
                column![
                    text(title).size(12.5).font(typo::bold()).color(tk.text),
                    text(artist).size(11.0).color(tk.muted),
                ]
                .spacing(1)
                .width(Length::Fill),
                button(icons::skip_back(13.0, tk.text))
                    .padding(4)
                    .style(theme::ghost_button)
                    .on_press(Message::PreviousTrack),
                button(
                    container(play_icon)
                        .width(Length::Fixed(28.0))
                        .height(Length::Fixed(28.0))
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                )
                .padding(0)
                .style(theme::hero_primary_pill)
                .on_press(Message::TogglePlayPause),
                button(icons::skip_forward(13.0, tk.text))
                    .padding(4)
                    .style(theme::ghost_button)
                    .on_press(Message::NextTrack),
                button(icons::x(12.0, tk.muted))
                    .padding(4)
                    .style(theme::window_close_button)
                    .on_press(Message::CloseMiniPlayer),
            ]
            .spacing(8)
            .align_y(Vertical::Center)
            .padding([8, 10])
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .on_press(Message::MiniWindowDrag)
        .into()
    } else {
        let header_drag = mouse_area(
            row![
                column![
                    text(title).size(13.5).font(typo::bold()).color(tk.text),
                    text(artist).size(11.5).color(tk.muted),
                ]
                .spacing(1)
                .width(Length::Fill),
                button(icons::maximize_2(12.0, tk.muted))
                    .padding([4, 5])
                    .style(theme::ghost_button)
                    .on_press(Message::FocusMainWindow),
                button(icons::x(12.0, tk.muted))
                    .padding([4, 5])
                    .style(theme::window_close_button)
                    .on_press(Message::CloseMiniPlayer),
            ]
            .spacing(4)
            .align_y(Vertical::Top),
        )
        .on_press(Message::MiniWindowDrag);

        let heart_icon: Element<'_, Message> = if liked {
            icons::heart_filled(13.5, accent).into()
        } else {
            icons::heart(13.5, tk.muted).into()
        };

        let controls = row![
            button(heart_icon)
                .padding(5)
                .style(theme::ghost_button)
                .on_press(Message::ToggleLikeCurrent),
            space::horizontal(),
            button(icons::skip_back(14.0, tk.text))
                .padding(5)
                .style(theme::ghost_button)
                .on_press(Message::PreviousTrack),
            button(
                container(play_icon)
                    .width(Length::Fixed(30.0))
                    .height(Length::Fixed(30.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::hero_primary_pill)
            .on_press(Message::TogglePlayPause),
            button(icons::skip_forward(14.0, tk.text))
                .padding(5)
                .style(theme::ghost_button)
                .on_press(Message::NextTrack),
            space::horizontal(),
        ]
        .spacing(8)
        .align_y(Vertical::Center)
        .width(Length::Fill);

        let progress = progress_bar(0.0..=1.0, state.player.progress_fraction())
            .length(Length::Fill)
            .girth(Length::Fixed(3.0))
            .style(move |_| progress_bar::Style {
                background: Background::Color(tk.slider_track),
                bar: Background::Color(accent),
                border: Border {
                    radius: radius::PILL.into(),
                    ..Default::default()
                },
            });

        let right_col = column![header_drag, controls, progress]
            .spacing(6)
            .width(Length::Fill);

        mouse_area(
            row![cover_el, right_col]
                .spacing(12)
                .align_y(Vertical::Center)
                .padding(Padding {
                    top: 12.0,
                    right: 12.0,
                    bottom: 12.0,
                    left: 12.0,
                })
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::MiniWindowDrag)
        .into()
    };

    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(theme::with_alpha(tk.surface, bg_alpha))),
            text_color: Some(tk.text),
            border: Border {
                color: tk.border_hover,
                width: 1.0,
                radius: outer_radius.into(),
            },
            ..Default::default()
        })
        .into()
}
