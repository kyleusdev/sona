use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, slider, space, text};
use iced::{Element, Length};

use crate::app::message::{Message, Route};
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::audio::commands::{PlaybackState, RepeatMode};
use crate::ui::components::{cover_art, truncate_text};
use crate::ui::icons;
use crate::ytm::models::format_seconds;

/// Fixed-height (`78px`) bottom player bar:
/// - Left (30%): clickable `48x48` rounded album cover (toggles Fullscreen Lyrics), title/artist, Heart SVG
/// - Center (40%): crisp SVG transport controls + `36px` circular white Play/Pause + `4px` seekbar
/// - Right (30%): Lyrics, EQ, Room, Queue icon toggles + Volume SVG (click to mute) + `96px` slider
pub fn view(state: &AppState) -> Element<'_, Message> {
    let left_section = now_playing_section(state);
    let center_section = transport_and_seek_section(state);
    let right_section = utility_controls_section(state);

    let bar = row![
        container(left_section).width(Length::FillPortion(3)),
        container(center_section)
            .width(Length::FillPortion(4))
            .align_x(Horizontal::Center),
        container(right_section)
            .width(Length::FillPortion(3))
            .align_x(Horizontal::Right),
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .padding([0, 20])
    .width(Length::Fill)
    .height(Length::Fixed(layout::PLAYER_BAR_HEIGHT));

    container(bar)
        .width(Length::Fill)
        .height(Length::Fixed(layout::PLAYER_BAR_HEIGHT))
        .style(theme::player_bar_container)
        .into()
}

fn now_playing_section(state: &AppState) -> Element<'_, Message> {
    let (title, artist, cover_url, liked) = match &state.queue.current {
        Some(track) => (
            truncate_text(&track.title, 26),
            truncate_text(&track.artist_display(), 28),
            track.best_thumbnail_url(),
            track.like_status.is_liked(),
        ),
        None => (
            "Nothing playing".to_owned(),
            "Select a track to begin".to_owned(),
            None,
            false,
        ),
    };

    let cover_btn = button(cover_art(
        &state.image_cache,
        cover_url,
        48.0,
        layout::RADIUS_SM,
    ))
    .padding(0)
    .style(theme::cover_art_button)
    .on_press(Message::ToggleLyrics);

    let meta = column![
        text(title)
            .size(13)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_PRIMARY),
        text(artist).size(12).color(palette::TEXT_SECONDARY),
    ]
    .spacing(2);

    let heart_icon = if liked {
        icons::heart_filled(16.0, palette::ACCENT)
    } else {
        icons::heart(16.0, palette::TEXT_SECONDARY)
    };
    let like_btn = button(heart_icon)
        .padding(7)
        .style(theme::ghost_button)
        .on_press(Message::ToggleLikeCurrent);

    row![cover_btn, meta, like_btn]
        .spacing(12)
        .align_y(Vertical::Center)
        .into()
}

fn transport_and_seek_section(state: &AppState) -> Element<'_, Message> {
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
            icons::loading(16.0, palette::BG_BASE).into()
        }
        PlaybackState::Playing => icons::pause(16.0, palette::BG_BASE).into(),
        PlaybackState::Paused | PlaybackState::Stopped => {
            icons::play(16.0, palette::BG_BASE).into()
        }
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
    .style(theme::play_circle_button)
    .on_press(Message::TogglePlayPause);

    let controls = row![
        button(icons::shuffle(15.0, shuffle_color))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::ToggleShuffle),
        button(icons::skip_back(16.0, palette::TEXT_PRIMARY))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::PreviousTrack),
        play_btn,
        button(icons::skip_forward(16.0, palette::TEXT_PRIMARY))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::NextTrack),
        button(repeat_icon)
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::CycleRepeat),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let elapsed = format_seconds(state.player.display_position().as_secs());
    let total = state
        .player
        .duration
        .map(|d| format_seconds(d.as_secs()))
        .unwrap_or_else(|| "0:00".to_owned());

    let seek_row = row![
        text(elapsed)
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        slider(
            0.0..=1.0,
            state.player.progress_fraction(),
            Message::SeekPreview
        )
        .step(0.001_f32)
        .on_release(Message::SeekCommit)
        .style(theme::quiet_slider)
        .width(Length::Fill),
        text(total)
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    column![controls, seek_row]
        .spacing(6)
        .align_x(Horizontal::Center)
        .width(Length::Fill)
        .into()
}

fn utility_controls_section(state: &AppState) -> Element<'_, Message> {
    let lyrics_active = state.lyrics_open;
    let eq_active = state.eq_open || state.config.equalizer.enabled;
    let queue_active = state.queue_open || matches!(state.route, Route::Queue);

    let effective_volume = if state.player.muted {
        0.0
    } else {
        state.player.volume
    };
    let vol_icon: Element<'_, Message> = if state.player.muted || effective_volume <= 0.001 {
        icons::volume_x(16.0, palette::TEXT_SECONDARY).into()
    } else if effective_volume < 0.5 {
        icons::volume_1(16.0, palette::TEXT_SECONDARY).into()
    } else {
        icons::volume_2(16.0, palette::TEXT_SECONDARY).into()
    };

    row![
        space::horizontal(),
        button(icons::mic_2(
            16.0,
            if lyrics_active {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SECONDARY
            }
        ))
        .padding(7)
        .style(theme::icon_toggle_button(lyrics_active))
        .on_press(Message::ToggleLyrics),
        button(icons::sliders(
            16.0,
            if eq_active {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SECONDARY
            }
        ))
        .padding(7)
        .style(theme::icon_toggle_button(eq_active))
        .on_press(Message::ToggleEqModal),
        button(icons::list_music(
            16.0,
            if queue_active {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SECONDARY
            }
        ))
        .padding(7)
        .style(theme::icon_toggle_button(queue_active))
        .on_press(Message::ToggleQueueDrawer),
        button(vol_icon)
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::ToggleMute),
        slider(0.0..=1.0, effective_volume, Message::VolumeChanged)
            .step(0.01_f32)
            .style(theme::quiet_slider)
            .width(Length::Fixed(96.0)),
        button(icons::maximize_2(
            15.0,
            if lyrics_active {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SECONDARY
            }
        ))
        .padding(7)
        .style(theme::icon_toggle_button(lyrics_active))
        .on_press(Message::ToggleLyrics),
    ]
    .spacing(4)
    .align_y(Vertical::Center)
    .into()
}
