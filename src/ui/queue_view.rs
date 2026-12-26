use iced::alignment::Vertical;
use iced::widget::{button, column, container, row, rule, scrollable, space, text};
use iced::{Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::ui::components::{cover_art, truncate_text};
use crate::ui::icons;

/// Up Next queue management view: Now Playing, reorderable Up Next list, and Recently Played history.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let header = row![
        column![
            text("Queue")
                .size(24)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
            text(format!(
                "{} · {}",
                if state.queue.shuffle {
                    "Shuffle: On"
                } else {
                    "Shuffle: Off"
                },
                state.queue.repeat.label()
            ))
            .size(12)
            .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        space::horizontal(),
        button(text("Clear Up Next").size(12))
            .padding([7, 14])
            .style(theme::secondary_button)
            .on_press_maybe((!state.queue.up_next.is_empty()).then_some(Message::ClearQueue)),
    ]
    .align_y(Vertical::Center);

    let mut sections = column![header].spacing(20).width(Length::Fill);

    // Now Playing card
    if let Some(curr) = &state.queue.current {
        let now_card = container(
            row![
                cover_art(
                    &state.image_cache,
                    curr.best_thumbnail_url(),
                    52.0,
                    layout::RADIUS_SM
                ),
                column![
                    text("NOW PLAYING").size(10).color(palette::ACCENT),
                    text(truncate_text(&curr.title, 56))
                        .size(14)
                        .color(palette::TEXT_PRIMARY),
                    text(truncate_text(&curr.artist_display(), 56))
                        .size(12)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(2),
                space::horizontal(),
                text(curr.format_duration())
                    .size(12)
                    .color(palette::TEXT_MUTED),
            ]
            .spacing(14)
            .align_y(Vertical::Center),
        )
        .padding(14)
        .width(Length::Fill)
        .style(theme::card_container);

        sections = sections.push(now_card);

        let local_playlists: Vec<_> = state
            .playlists
            .playlists
            .iter()
            .filter(|p| !p.origin.is_remote())
            .take(6)
            .collect();
        if !local_playlists.is_empty() {
            let mut chips = row![text("Save to playlist").size(11).color(palette::TEXT_MUTED),]
                .spacing(6)
                .align_y(Vertical::Center);
            for pl in local_playlists {
                chips = chips.push(
                    button(text(truncate_text(&pl.name, 16)).size(11))
                        .padding([4, 10])
                        .style(theme::secondary_button)
                        .on_press(Message::AddTrackToPlaylist {
                            playlist_id: pl.id.clone(),
                            track: curr.clone(),
                        }),
                );
            }
            sections = sections.push(chips);
        }
    }

    // Up Next list
    let mut up_next_col = column![
        text(format!("UP NEXT ({})", state.queue.up_next.len()))
            .size(11)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(6)
    .width(Length::Fill);

    if state.queue.up_next.is_empty() {
        up_next_col = up_next_col.push(
            text("No upcoming tracks queued. Use +Q or play a playlist.")
                .size(13)
                .color(palette::TEXT_SECONDARY),
        );
    } else {
        let total = state.queue.up_next.len();
        for (idx, track) in state.queue.up_next.iter().enumerate() {
            let main_btn = button(
                row![
                    text(format!("{:>2}", idx + 1))
                        .size(11)
                        .color(palette::TEXT_MUTED),
                    cover_art(
                        &state.image_cache,
                        track.best_thumbnail_url(),
                        36.0,
                        layout::RADIUS_SM
                    ),
                    column![
                        text(truncate_text(&track.title, 48))
                            .size(13)
                            .color(palette::TEXT_PRIMARY),
                        text(truncate_text(&track.artist_display(), 48))
                            .size(11)
                            .color(palette::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    text(track.format_duration())
                        .size(12)
                        .color(palette::TEXT_MUTED),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([6, 10])
            .style(theme::track_row_button(false))
            .on_press(Message::JumpToQueueIndex(idx));

            let controls = row![
                button(icons::chevron_up(14.0, palette::TEXT_SECONDARY))
                    .padding(6)
                    .style(theme::ghost_button)
                    .on_press_maybe((idx > 0).then_some(Message::MoveQueueItem {
                        from: idx,
                        to: idx.saturating_sub(1),
                    })),
                button(icons::chevron_down(14.0, palette::TEXT_SECONDARY))
                    .padding(6)
                    .style(theme::ghost_button)
                    .on_press_maybe((idx + 1 < total).then_some(Message::MoveQueueItem {
                        from: idx,
                        to: idx + 1,
                    })),
                button(icons::x(14.0, palette::TEXT_SECONDARY))
                    .padding(6)
                    .style(theme::ghost_button)
                    .on_press(Message::RemoveFromQueue(idx)),
            ]
            .spacing(2)
            .align_y(Vertical::Center);

            up_next_col = up_next_col.push(
                row![main_btn, controls]
                    .spacing(6)
                    .align_y(Vertical::Center)
                    .width(Length::Fill),
            );
        }
    }

    sections = sections.push(up_next_col);

    // Recent History
    if !state.queue.history.is_empty() {
        sections = sections.push(rule::horizontal(1).style(theme::hairline_rule));
        let mut hist_col = column![
            text(format!("RECENTLY PLAYED ({})", state.queue.history.len()))
                .size(11)
                .color(palette::TEXT_MUTED),
        ]
        .spacing(4)
        .width(Length::Fill);

        for track in state.queue.history.iter().rev().take(15) {
            hist_col = hist_col.push(
                button(
                    row![
                        cover_art(
                            &state.image_cache,
                            track.best_thumbnail_url(),
                            32.0,
                            layout::RADIUS_SM
                        ),
                        column![
                            text(truncate_text(&track.title, 52))
                                .size(12)
                                .color(palette::TEXT_SECONDARY),
                            text(truncate_text(&track.artist_display(), 52))
                                .size(11)
                                .color(palette::TEXT_MUTED),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                        text(track.format_duration())
                            .size(11)
                            .color(palette::TEXT_MUTED),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([5, 10])
                .style(theme::track_row_button(false))
                .on_press(Message::PlayTrack(track.clone())),
            );
        }
        sections = sections.push(hist_col);
    }

    scrollable(
        container(sections)
            .padding(Padding {
                top: layout::PAGE_PAD_TOP,
                right: layout::PAGE_PAD_X,
                bottom: layout::PAGE_PAD_BOTTOM,
                left: layout::PAGE_PAD_X,
            })
            .width(Length::Fill),
    )
    .height(Length::Fill)
    .width(Length::Fill)
    .into()
}
