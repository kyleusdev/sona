use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, mouse_area, row, rule, space, text};
use iced::{Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, TrackContextMenu};
use crate::app::theme::{self, typo};
use crate::ui::animated_controls::{animated_chevron, animated_collapse};
use crate::ui::components::{cover_art, source_dot_color, truncate_text};
use crate::ui::icons;

/// Floating frosted-glass Track Context Menu matching NoverPlay Reborn:
/// - Header: rounded cover art, Title, source dot + Artist, Heart toggle
/// - Actions: `Запустить`, `Играть следующим`, `В очередь` / `В очередь комнаты`,
///   `Открыть комнату`, `В плейлист ›` (expands local playlists inline!).
pub fn view<'a>(state: &'a AppState, menu: &'a TrackContextMenu) -> Element<'a, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();
    let track = &menu.track;
    let liked = state.is_track_liked(track);
    let in_room = state.room.state.is_some();
    let progress = state
        .anim
        .context_menu
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    let header = row![
        cover_art(&state.image_cache, track.best_thumbnail_url(), 46.0, 10.0),
        column![
            text(truncate_text(&track.title, 22))
                .size(14)
                .font(typo::FONT_SEMIBOLD)
                .color(tk.text),
            row![
                container(space::horizontal())
                    .width(Length::Fixed(6.0))
                    .height(Length::Fixed(6.0))
                    .style(theme::live_dot(source_dot_color(track))),
                text(truncate_text(&track.artist_display(), 22))
                    .size(12)
                    .color(tk.muted),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        ]
        .spacing(3)
        .width(Length::Fill),
        button(if liked {
            icons::heart_filled(17.0, accent)
        } else {
            icons::heart(17.0, tk.muted)
        })
        .padding(7)
        .style(theme::ghost_button)
        .on_press(Message::ToggleLikeTrack(track.id.clone())),
    ]
    .spacing(12)
    .align_y(Vertical::Center)
    .padding([4, 4]);

    let queue_label = if in_room {
        t(lang, "В очередь комнаты", "Add to room queue")
    } else {
        t(lang, "В очередь", "Add to queue")
    };
    let queue_msg = if in_room {
        Message::RoomAddTrackToQueue(track.clone())
    } else {
        Message::AddToQueue(track.clone())
    };

    let speed = state.player.playback_speed;
    let speed_badge = if (speed - speed.round()).abs() < 0.01 {
        format!("{:.0}×", speed)
    } else if ((speed * 10.0) - (speed * 10.0).round()).abs() < 0.01 {
        format!("{:.1}×", speed)
    } else {
        format!("{:.2}×", speed)
    };

    let pl_t = state
        .anim
        .context_menu_playlists
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    let mut actions = column![
        menu_item(
            icons::play(14.0, tk.text).into(),
            t(lang, "Запустить", "Play"),
            None,
            Message::PlayTrack(track.clone()),
        ),
        menu_item(
            icons::skip_forward(14.0, tk.text).into(),
            t(lang, "Играть следующим", "Play next"),
            None,
            Message::PlayNext(track.clone()),
        ),
        menu_item(
            icons::list_plus(15.0, tk.text).into(),
            queue_label,
            None,
            queue_msg,
        ),
        menu_item(
            icons::headphones(15.0, tk.text).into(),
            if in_room {
                t(lang, "Открыть комнату", "Open room")
            } else {
                t(lang, "Слушать вместе", "Listen together")
            },
            None,
            Message::ToggleRoomsModal,
        ),
        menu_item(
            icons::list_music(15.0, tk.text).into(),
            t(lang, "В плейлист", "Add to playlist"),
            Some(animated_chevron(pl_t, 14.0, tk.subtle)),
            Message::ToggleContextMenuPlaylists,
        ),
        menu_item(
            icons::sliders_h(14.0, tk.text).into(),
            t(lang, "Скорость", "Playback speed"),
            Some(
                text(speed_badge)
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(tk.muted)
                    .into(),
            ),
            Message::CyclePlaybackSpeed,
        ),
        menu_item(
            icons::x(14.0, tk.subtle).into(),
            t(lang, "Меньше такого", "Less like this"),
            None,
            Message::DislikeTrack(track.clone()),
        ),
    ]
    .spacing(3)
    .width(Length::Fill);

    if pl_t > 0.01 {
        let local_playlists: Vec<_> = state
            .playlists
            .playlists
            .iter()
            .filter(|p| !p.origin.is_remote())
            .take(6)
            .collect();

        let est_height = local_playlists.len().max(1) as f32 * 34.0 + 10.0;
        let mut pl_list = column![].spacing(3).padding(Padding {
            top: 4.0,
            right: 0.0,
            bottom: 2.0,
            left: 16.0,
        });

        if local_playlists.is_empty() {
            pl_list = pl_list.push(
                button(
                    row![
                        icons::plus(13.0, accent),
                        text(t(lang, "Создать новый плейлист", "Create new playlist"))
                            .size(12)
                            .color(accent),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([8, 10])
                .style(theme::context_menu_item)
                .on_press(Message::OpenPlaylistModal),
            );
        } else {
            for pl in local_playlists {
                pl_list = pl_list.push(
                    button(
                        row![
                            icons::music_note(13.0, tk.muted),
                            text(truncate_text(&pl.name, 22))
                                .size(12)
                                .color(tk.text),
                        ]
                        .spacing(8)
                        .align_y(Vertical::Center),
                    )
                    .width(Length::Fill)
                    .padding([7, 10])
                    .style(theme::context_menu_item)
                    .on_press(Message::AddTrackToPlaylist {
                        playlist_id: pl.id.clone(),
                        track: track.clone(),
                    }),
                );
            }
        }
        actions = actions.push(animated_collapse(pl_t, est_height, pl_list));
    }

    let slide_y = (1.0 - progress) * 12.0;
    let card = mouse_area(
        container(
            column![
                header,
                rule::horizontal(1).style(theme::hairline_rule),
                actions
            ]
            .spacing(10)
            .width(Length::Fill),
        )
        .padding(14)
        .width(Length::Fixed(300.0))
        .style(theme::glass_modal_tinted(accent, 0.20 + 0.80 * progress)),
    )
    .on_press(Message::Noop);

    mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(Padding {
                top: 24.0 + slide_y,
                right: 24.0,
                bottom: 24.0,
                left: 24.0,
            })
            .style(theme::modal_backdrop_animated(0.55 * progress)),
    )
    .on_press(Message::CloseTrackMenu)
    .into()
}

fn menu_item<'a>(
    icon: Element<'a, Message>,
    label: &'static str,
    trailing: Option<Element<'a, Message>>,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let mut r = row![
        container(icon)
            .width(Length::Fixed(20.0))
            .align_x(Horizontal::Center),
        text(label)
            .size(13)
            .font(typo::FONT_MEDIUM)
            .color(tk.text),
        space::horizontal(),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if let Some(tr) = trailing {
        r = r.push(tr);
    }

    button(r)
        .width(Length::Fill)
        .padding([10, 10])
        .style(theme::context_menu_item)
        .on_press(on_press)
        .into()
}
