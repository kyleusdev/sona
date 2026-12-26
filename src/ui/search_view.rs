use iced::alignment::Vertical;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::ui::components::{media_card, track_row};
use crate::ytm::models::SearchTab;

/// Search results view driven by the global pill search bar in the topbar (`Ctrl+F`).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let subtitle = if state.search_query.trim().is_empty() {
        "Use the search bar above or press Ctrl+F".to_owned()
    } else {
        format!("Results for \"{}\"", state.search_query.trim())
    };

    let header = column![
        text("Search")
            .size(24)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::TEXT_PRIMARY),
        text(subtitle).size(12).color(palette::TEXT_SECONDARY),
    ]
    .spacing(4);

    let mut tabs = row![].spacing(6).align_y(Vertical::Center);
    for tab in SearchTab::ALL {
        let active = state.search_tab == tab;
        tabs = tabs.push(
            button(text(tab.label()).size(12).font(if active {
                typo::FONT_MEDIUM
            } else {
                typo::FONT_REGULAR
            }))
            .padding([6, 12])
            .style(theme::nav_button(active))
            .on_press(Message::SearchTabSelected(tab)),
        );
    }

    let results_area = render_results(state);

    let header_block =
        container(column![header, tabs].spacing(14).width(Length::Fill)).padding(Padding {
            top: layout::PAGE_PAD_TOP,
            right: layout::PAGE_PAD_X,
            bottom: 12.0,
            left: layout::PAGE_PAD_X,
        });

    column![header_block, results_area]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn render_results(state: &AppState) -> Element<'_, Message> {
    if state.search_query.trim().is_empty() {
        return padded_message("Start typing in the top search bar to search YouTube Music.");
    }

    if state.search_loading {
        return padded_message(format!(
            "Searching {}...",
            state.search_tab.label().to_lowercase()
        ));
    }

    let Some(results) = &state.search_results else {
        return padded_message("Press Enter or pause typing to view results.");
    };

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());

    match state.search_tab {
        SearchTab::Songs => {
            if results.songs.is_empty() {
                return padded_message("No songs matched your query.");
            }
            let mut list = column![].spacing(4).width(Length::Fill);
            for (idx, track) in results.songs.iter().enumerate() {
                let is_curr = current_id == Some(track.id.as_str());
                list = list.push(track_row(
                    idx,
                    track,
                    is_curr,
                    &state.image_cache,
                    Message::PlayTrackList {
                        tracks: results.songs.clone(),
                        start_index: idx,
                        shuffle: false,
                    },
                ));
            }
            scrollable(
                container(list)
                    .padding(Padding {
                        top: 4.0,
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
        SearchTab::Albums => {
            if results.albums.is_empty() {
                return padded_message("No albums matched your query.");
            }
            let cards: Vec<Element<'_, Message>> = results
                .albums
                .iter()
                .map(|album| {
                    let sub = match album.year {
                        Some(y) => format!("{} · {y}", album.artist_display()),
                        None => album.artist_display(),
                    };
                    media_card(
                        album.title.clone(),
                        sub,
                        album.best_thumbnail_url(),
                        &state.image_cache,
                        Message::OpenAlbum {
                            id: album.id.clone(),
                            title: album.title.clone(),
                        },
                    )
                })
                .collect();
            card_grid(cards)
        }
        SearchTab::Artists => {
            if results.artists.is_empty() {
                return padded_message("No artists matched your query.");
            }
            let cards: Vec<Element<'_, Message>> = results
                .artists
                .iter()
                .map(|artist| {
                    let sub = artist
                        .subscribers
                        .clone()
                        .unwrap_or_else(|| "Artist".to_owned());
                    media_card(
                        artist.name.clone(),
                        sub,
                        artist.best_thumbnail_url(),
                        &state.image_cache,
                        Message::OpenArtist {
                            id: artist.id.clone(),
                            name: artist.name.clone(),
                        },
                    )
                })
                .collect();
            card_grid(cards)
        }
        SearchTab::Playlists => {
            if results.playlists.is_empty() {
                return padded_message("No playlists matched your query.");
            }
            let cards: Vec<Element<'_, Message>> = results
                .playlists
                .iter()
                .map(|pl| {
                    let sub = pl.author.clone().unwrap_or_else(|| "Playlist".to_owned());
                    media_card(
                        pl.title.clone(),
                        sub,
                        pl.best_thumbnail_url(),
                        &state.image_cache,
                        Message::OpenPlaylist {
                            id: pl.id.clone(),
                            title: pl.title.clone(),
                        },
                    )
                })
                .collect();
            card_grid(cards)
        }
    }
}

fn card_grid<'a>(cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut rows = column![].spacing(12).width(Length::Fill);
    let mut iter = cards.into_iter();
    loop {
        let mut r = row![].spacing(12);
        let mut count = 0;
        for _ in 0..5 {
            if let Some(card) = iter.next() {
                r = r.push(card);
                count += 1;
            }
        }
        if count == 0 {
            break;
        }
        rows = rows.push(r);
    }

    scrollable(
        container(rows)
            .padding(Padding {
                top: 4.0,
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

fn padded_message<'a>(msg: impl Into<String>) -> Element<'a, Message> {
    container(text(msg.into()).size(13).color(palette::TEXT_MUTED))
        .padding(Padding {
            top: 8.0,
            right: layout::PAGE_PAD_X,
            bottom: layout::PAGE_PAD_BOTTOM,
            left: layout::PAGE_PAD_X,
        })
        .into()
}
