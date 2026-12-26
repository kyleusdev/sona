use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, image, row, scrollable, slider, space, stack, text};
use iced::{ContentFit, Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::{AppState, lyrics_scrollable_id};
use crate::app::theme::{self, palette, typo};
use crate::audio::commands::{PlaybackState, RepeatMode};
use crate::ui::components::cover_art;
use crate::ui::icons;
use crate::ytm::lyrics::LyricsData;
use crate::ytm::models::format_seconds;

/// Immersive Fullscreen Lyrics overlay:
/// - Full-window Gaussian-blurred album cover backdrop + `rgba(9, 9, 11, 0.74)` dark vignette
/// - Split layout: Left (45%) cover + track metadata + minimalist transport & seekbar,
///   Right (55%) clickable synced lyrics with auto-scroll.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|t| t.best_thumbnail_url());

    let backdrop: Element<'_, Message> = if let Some(url) = cover_url
        && let Some(handle) = state.image_cache.peek_blurred(url)
    {
        image(handle)
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Cover)
            .into()
    } else {
        container(space::horizontal())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::base_container)
            .into()
    };

    let split = row![
        container(left_player_column(state))
            .width(Length::FillPortion(45))
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        container(right_lyrics_column(state))
            .width(Length::FillPortion(55))
            .height(Length::Fill)
            .align_y(Vertical::Center),
    ]
    .spacing(36)
    .padding(Padding {
        top: 24.0,
        right: 48.0,
        bottom: 32.0,
        left: 48.0,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let close_bar = container(
        button(
            row![
                icons::x(15.0, palette::TEXT_SECONDARY),
                text("Close").size(12).font(typo::FONT_MEDIUM),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([6, 12])
        .style(theme::ghost_button)
        .on_press(Message::ToggleLyrics),
    )
    .width(Length::Fill)
    .align_x(Horizontal::Right)
    .padding(Padding {
        top: 16.0,
        right: 24.0,
        bottom: 0.0,
        left: 24.0,
    });

    let foreground = container(stack![split, close_bar])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::lyrics_vignette);

    stack![backdrop, foreground]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn left_player_column(state: &AppState) -> Element<'_, Message> {
    let (title, artist, cover_url, liked) = match &state.queue.current {
        Some(track) => (
            track.title.clone(),
            track.artist_display(),
            track.best_thumbnail_url(),
            track.like_status.is_liked(),
        ),
        None => (
            "Nothing playing".to_owned(),
            "Play a song to view synced lyrics".to_owned(),
            None,
            false,
        ),
    };

    let artwork = container(cover_art(&state.image_cache, cover_url, 280.0, 16.0))
        .padding(1)
        .style(theme::lyrics_cover_frame);

    let heart_icon = if liked {
        icons::heart_filled(18.0, palette::ACCENT)
    } else {
        icons::heart(18.0, palette::TEXT_SECONDARY)
    };

    let meta_row = row![
        column![
            text(title)
                .size(21)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
            text(artist).size(14).color(palette::TEXT_SECONDARY),
        ]
        .spacing(4)
        .width(Length::Fill),
        button(heart_icon)
            .padding(8)
            .style(theme::ghost_button)
            .on_press(Message::ToggleLikeCurrent),
    ]
    .spacing(12)
    .align_y(Vertical::Center)
    .width(Length::Fixed(320.0));

    let elapsed = format_seconds(state.player.display_position().as_secs());
    let total = state
        .player
        .duration
        .map(|d| format_seconds(d.as_secs()))
        .unwrap_or_else(|| "0:00".to_owned());

    let seek_block = column![
        slider(
            0.0..=1.0,
            state.player.progress_fraction(),
            Message::SeekPreview
        )
        .step(0.001_f32)
        .on_release(Message::SeekCommit)
        .style(theme::quiet_slider)
        .width(Length::Fill),
        row![
            text(elapsed)
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
            space::horizontal(),
            text(total)
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        ]
        .width(Length::Fill),
    ]
    .spacing(6)
    .width(Length::Fixed(320.0));

    let shuffle_color = if state.queue.shuffle {
        palette::ACCENT
    } else {
        palette::TEXT_SECONDARY
    };
    let repeat_color = match state.queue.repeat {
        RepeatMode::Off => palette::TEXT_SECONDARY,
        RepeatMode::All | RepeatMode::One => palette::ACCENT,
    };
    let repeat_icon: Element<'_, Message> = match state.queue.repeat {
        RepeatMode::One => icons::repeat_one(16.0, repeat_color).into(),
        RepeatMode::Off | RepeatMode::All => icons::repeat(16.0, repeat_color).into(),
    };

    let play_icon: Element<'_, Message> = match state.player.playback_state {
        PlaybackState::Loading | PlaybackState::Buffering => {
            icons::loading(18.0, palette::BG_BASE).into()
        }
        PlaybackState::Playing => icons::pause(18.0, palette::BG_BASE).into(),
        PlaybackState::Paused | PlaybackState::Stopped => {
            icons::play(18.0, palette::BG_BASE).into()
        }
    };

    let play_btn = button(
        container(play_icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(42.0))
    .height(Length::Fixed(42.0))
    .padding(0)
    .style(theme::play_circle_large_button)
    .on_press(Message::TogglePlayPause);

    let transport = row![
        button(icons::shuffle(16.0, shuffle_color))
            .padding(8)
            .style(theme::ghost_button)
            .on_press(Message::ToggleShuffle),
        button(icons::skip_back(18.0, palette::TEXT_PRIMARY))
            .padding(8)
            .style(theme::ghost_button)
            .on_press(Message::PreviousTrack),
        play_btn,
        button(icons::skip_forward(18.0, palette::TEXT_PRIMARY))
            .padding(8)
            .style(theme::ghost_button)
            .on_press(Message::NextTrack),
        button(repeat_icon)
            .padding(8)
            .style(theme::ghost_button)
            .on_press(Message::CycleRepeat),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    column![artwork, meta_row, seek_block, transport]
        .spacing(22)
        .align_x(Horizontal::Center)
        .into()
}

fn right_lyrics_column(state: &AppState) -> Element<'_, Message> {
    let Some(curr) = &state.queue.current else {
        return centered_lyrics_state(
            "No track active",
            "Start playback to view real-time synced lyrics from LRCLIB.",
            false,
        );
    };

    if state.lyrics_loading_for.as_deref() == Some(curr.id.as_str()) {
        return centered_lyrics_state("Fetching synced lyrics...", "Querying LRCLIB", false);
    }

    if let Some(err) = &state.lyrics_error
        && !state.lyrics_cache.contains(&curr.id)
    {
        return centered_lyrics_state("Could not load lyrics", err, true);
    }

    let Some(lyrics) = state.lyrics_cache.peek(&curr.id) else {
        return centered_lyrics_state("Fetching synced lyrics...", "Querying LRCLIB", false);
    };

    match lyrics {
        LyricsData::Synced(lines) => {
            let active_idx = state.active_lyric_index;
            let mut list = column![].spacing(10).width(Length::Fill);

            for (idx, line) in lines.iter().enumerate() {
                let is_active = active_idx == Some(idx);
                let is_passed = active_idx.is_some_and(|a| idx < a);

                let line_text = if is_active {
                    text(&line.text).size(23).font(typo::FONT_BOLD)
                } else {
                    text(&line.text).size(18).font(typo::FONT_MEDIUM)
                };

                list = list.push(
                    button(line_text)
                        .width(Length::Fill)
                        .padding([8, 12])
                        .style(theme::lyric_line_button(is_active, is_passed))
                        .on_press(Message::SeekTo(line.as_duration())),
                );
            }

            let scroll_view = scrollable(
                container(list)
                    .padding(Padding {
                        top: 96.0,
                        right: 16.0,
                        bottom: 160.0,
                        left: 4.0,
                    })
                    .width(Length::Fill),
            )
            .id(lyrics_scrollable_id())
            .on_scroll(|vp| Message::LyricsScrolled(vp.relative_offset().y))
            .height(Length::Fill)
            .width(Length::Fill);

            if !state.lyrics_auto_scroll {
                let resume_pill = container(
                    button(
                        row![
                            icons::refresh_cw(12.0, palette::BG_BASE),
                            text("Resume auto-scroll").size(11).font(typo::FONT_MEDIUM),
                        ]
                        .spacing(6)
                        .align_y(Vertical::Center),
                    )
                    .padding([6, 12])
                    .style(theme::accent_button)
                    .on_press(Message::ResumeLyricsAutoScroll),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Right)
                .align_y(Vertical::Bottom)
                .padding(Padding {
                    top: 0.0,
                    right: 16.0,
                    bottom: 12.0,
                    left: 0.0,
                });

                stack![scroll_view, resume_pill]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            } else {
                scroll_view.into()
            }
        }
        LyricsData::Plain(lines) => {
            let mut list = column![
                container(
                    text("UNSYNCED LYRICS")
                        .size(10)
                        .font(typo::FONT_MONO)
                        .color(palette::TEXT_SECONDARY),
                )
                .padding([4, 10])
                .style(theme::status_badge(
                    palette::GLASS_FILL_SUBTLE,
                    palette::GLASS_BORDER_SUBTLE,
                )),
            ]
            .spacing(12)
            .width(Length::Fill);

            for line in lines {
                if line.is_empty() {
                    list = list.push(space::vertical().height(Length::Fixed(8.0)));
                } else {
                    list = list.push(
                        text(line)
                            .size(17)
                            .font(typo::FONT_MEDIUM)
                            .color(palette::LYRICS_PLAIN_TEXT),
                    );
                }
            }

            scrollable(
                container(list)
                    .padding(Padding {
                        top: 48.0,
                        right: 16.0,
                        bottom: 120.0,
                        left: 8.0,
                    })
                    .width(Length::Fill),
            )
            .id(lyrics_scrollable_id())
            .height(Length::Fill)
            .width(Length::Fill)
            .into()
        }
        LyricsData::Instrumental => centered_lyrics_state(
            "Instrumental",
            "This track has no vocals according to LRCLIB.",
            false,
        ),
        LyricsData::NotFound => centered_lyrics_state(
            "No lyrics found",
            "LRCLIB doesn't have lyrics for this track yet.",
            true,
        ),
    }
}

fn centered_lyrics_state<'a>(
    title: &'a str,
    subtitle: &'a str,
    show_retry: bool,
) -> Element<'a, Message> {
    let mut col = column![
        icons::mic_2(28.0, palette::TEXT_MUTED),
        text(title)
            .size(18)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::TEXT_PRIMARY),
        text(subtitle).size(13).color(palette::TEXT_SECONDARY),
    ]
    .spacing(8)
    .align_x(Horizontal::Center);

    if show_retry {
        col = col.push(
            button(text("Retry Lookup").size(12).font(typo::FONT_MEDIUM))
                .padding([8, 16])
                .style(theme::secondary_button)
                .on_press(Message::RetryLyrics),
        );
    }

    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .into()
}
