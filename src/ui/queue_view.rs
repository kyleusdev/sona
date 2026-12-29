use iced::alignment::Vertical;
use iced::widget::{button, column, container, row, rule, scrollable, space, text};
use iced::{Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::audio::commands::RepeatMode;
use crate::ui::components::{cover_art, cover_art_playing, truncate_text};
use crate::ui::icons;

/// Queue view (`Очередь`): Now Playing card with dancing spectrum bars, reorderable Up Next list,
/// and Recently Played history.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let lang = state.lang();

    let repeat_label = match state.queue.repeat {
        RepeatMode::Off => t(lang, "Повтор: выкл", "Repeat: off"),
        RepeatMode::All => t(lang, "Повтор: все", "Repeat: all"),
        RepeatMode::One => t(lang, "Повтор: один", "Repeat: one"),
    };

    let header = row![
        column![
            text(t(lang, "Очередь", "Queue"))
                .size(24)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
            text(format!(
                "{} · {repeat_label}",
                if state.queue.shuffle {
                    t(lang, "Перемешивание: вкл", "Shuffle: on")
                } else {
                    t(lang, "Перемешивание: выкл", "Shuffle: off")
                },
            ))
            .size(12)
            .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        space::horizontal(),
        button(
            text(t(lang, "Очистить очередь", "Clear queue"))
                .size(12)
                .font(typo::FONT_MEDIUM)
        )
        .padding([8, 16])
        .style(theme::glass_pill_button)
        .on_press_maybe((!state.queue.up_next.is_empty()).then_some(Message::ClearQueue)),
    ]
    .align_y(Vertical::Center);

    let mut sections = column![header].spacing(20).width(Length::Fill);

    // Now Playing strip
    if let Some(curr) = &state.queue.current {
        let now_card = container(
            row![
                cover_art_playing(
                    &state.image_cache,
                    curr.best_thumbnail_url(),
                    54.0,
                    10.0,
                    true,
                    state.visualizer.mini_bars,
                    accent,
                ),
                column![
                    text(t(lang, "Сейчас играет", "Now playing"))
                        .size(11)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_MUTED),
                    text(truncate_text(&curr.title, 56))
                        .size(15)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    text(truncate_text(&curr.artist_display(), 56))
                        .size(12)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(2),
                space::horizontal(),
                text(curr.format_duration())
                    .size(12)
                    .font(typo::FONT_MONO)
                    .color(palette::TEXT_MUTED),
            ]
            .spacing(14)
            .align_y(Vertical::Center),
        )
        .padding([14, 16])
        .width(Length::Fill)
        .style(theme::subtle_surface_strip);

        sections = sections.push(now_card);

        let local_playlists: Vec<_> = state
            .playlists
            .playlists
            .iter()
            .filter(|p| !p.origin.is_remote())
            .take(6)
            .collect();
        if !local_playlists.is_empty() {
            let mut chips = row![
                text(t(lang, "Сохранить в плейлист:", "Save to playlist:"))
                    .size(11)
                    .color(palette::TEXT_MUTED)
            ]
            .spacing(6)
            .align_y(Vertical::Center);
            for pl in local_playlists {
                chips = chips.push(
                    button(text(truncate_text(&pl.name, 16)).size(11))
                        .padding([5, 12])
                        .style(theme::glass_pill_button)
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
        text(format!(
            "{} · {}",
            t(lang, "Далее в очереди", "Up next"),
            state.queue.up_next.len()
        ))
        .size(14)
        .font(typo::FONT_SEMIBOLD)
        .color(palette::TEXT_HEADER),
    ]
    .spacing(8)
    .width(Length::Fill);

    if state.queue.up_next.is_empty() {
        up_next_col = up_next_col.push(
            container(
                text(t(
                    lang,
                    "Очередь пуста. Добавьте треки через кнопку + или запустите «Мою волну».",
                    "Queue is empty. Add tracks with + or start My Wave.",
                ))
                .size(13)
                .color(palette::TEXT_SECONDARY),
            )
            .padding([12, 4])
            .width(Length::Fill),
        );
    } else {
        let total = state.queue.up_next.len();
        for (idx, track) in state.queue.up_next.iter().enumerate() {
            let main_btn = button(
                row![
                    text(format!("{:>2}", idx + 1))
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(palette::TEXT_MUTED),
                    cover_art(&state.image_cache, track.best_thumbnail_url(), 40.0, 9.0),
                    column![
                        text(truncate_text(&track.title, 48))
                            .size(13)
                            .font(typo::FONT_MEDIUM)
                            .color(palette::WHITE),
                        text(truncate_text(&track.artist_display(), 48))
                            .size(11)
                            .color(palette::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    text(track.format_duration())
                        .size(12)
                        .font(typo::FONT_MONO)
                        .color(palette::TEXT_MUTED),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([7, 10])
            .style(theme::track_row_glass(false, accent))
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
                button(icons::trash_2(14.0, palette::TEXT_SECONDARY))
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
            text(format!(
                "{} · {}",
                t(lang, "Недавно прослушанные", "Recently played"),
                state.queue.history.len()
            ))
            .size(14)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::TEXT_HEADER),
        ]
        .spacing(6)
        .width(Length::Fill);

        for track in state.queue.history.iter().rev().take(15) {
            hist_col = hist_col.push(
                button(
                    row![
                        cover_art(&state.image_cache, track.best_thumbnail_url(), 34.0, 8.0),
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
                            .font(typo::FONT_MONO)
                            .color(palette::TEXT_MUTED),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([6, 10])
                .style(theme::track_row_glass(false, accent))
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
    .on_scroll(|vp| Message::QueueScrolled {
        relative_y: vp.relative_offset().y,
    })
    .height(Length::Fill)
    .width(Length::Fill)
    .into()
}
