use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::{AppState, SourceFilter};
use crate::app::theme::{self, layout, palette, typo};
use crate::app::update::search_local_library;
use crate::ui::animated_controls::equal_sliding_segmented_bar;
use crate::ui::components::{loading_dots_indicator, media_card, nover_track_row};
use crate::ui::icons;
use crate::ytm::models::SearchTab;

/// Search results view driven by the global glass search pill in the topbar (`Ctrl+K` / `Ctrl+F`).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let subtitle = if state.search_query.trim().is_empty() {
        "Введите запрос в строке поиска сверху или нажмите Ctrl+K".to_owned()
    } else {
        format!("Результаты по запросу «{}»", state.search_query.trim())
    };

    let header = column![
        text("Поиск")
            .size(24)
            .font(typo::FONT_BOLD)
            .color(palette::WHITE),
        text(subtitle).size(12).color(palette::TEXT_SECONDARY),
    ]
    .spacing(4);

    let _ = accent;
    let mut tabs = row![]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Vertical::Center);
    for tab in SearchTab::ALL {
        let active = state.search_tab == tab;
        let ru_label = match tab {
            SearchTab::Songs => "Треки",
            SearchTab::Albums => "Альбомы",
            SearchTab::Artists => "Артисты",
            SearchTab::Playlists => "Плейлисты",
        };
        tabs = tabs.push(
            button(
                container(text(ru_label).size(12).font(if active {
                    typo::FONT_SEMIBOLD
                } else {
                    typo::FONT_REGULAR
                }))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding(0)
            .style(theme::sliding_pill_button(active, 8.0))
            .on_press(Message::SearchTabSelected(tab)),
        );
    }

    let tabs_bar = equal_sliding_segmented_bar(
        state.anim.search_tab_pill.value,
        SearchTab::ALL.len(),
        4.0,
        Length::Fixed(392.0),
        32.0,
        8.0,
        4,
        1.0,
        tabs,
    );

    let results_area = render_results(state);

    let header_block = container(column![header, tabs_bar].spacing(14).width(Length::Fill))
        .padding(Padding {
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
    let accent = state.accent_color();

    if state.search_query.trim().is_empty() {
        return empty_search_card(
            accent,
            "Поиск по библиотеке и каталогу",
            "Начните вводить название трека, альбома или исполнителя в строке поиска сверху (Ctrl+K). Поиск мгновенно находит совпадения в ваших локальных файлах, избранном и плейлистах.",
        );
    }

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let local_matches = search_local_library(state);
    let local_only = state.source_filter == SourceFilter::Local;

    // For `Локальные` filter, serve instant offline library results directly without online wait.
    if local_only {
        return render_local_only_results(state, local_matches, current_id, accent);
    }

    let local_any = !local_matches.is_empty();
    let has_local_tracks = !local_matches.tracks.is_empty();
    let has_local_albums = !local_matches.albums.is_empty();
    let has_local_playlists =
        !local_matches.synced_playlists.is_empty() || !local_matches.user_playlists.is_empty();

    let mut page = column![].spacing(18).width(Length::Fill);

    // Instant offline matches in the user's own library (local files, favorites, playlists, albums)
    match state.search_tab {
        SearchTab::Songs if has_local_tracks => {
            let mut lib_list = column![
                text(format!(
                    "В ВАШЕЙ БИБЛИОТЕКЕ ({})",
                    local_matches.tracks.len()
                ))
                .size(11)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_MUTED),
            ]
            .spacing(6)
            .width(Length::Fill);
            for (idx, track) in local_matches.tracks.iter().take(12).enumerate() {
                let is_curr = current_id == Some(track.id.as_str());
                lib_list = lib_list.push(nover_track_row(
                    state,
                    track,
                    is_curr,
                    true,
                    Message::PlayLibrarySearchTrack { start_index: idx },
                ));
            }
            page = page.push(lib_list);
        }
        SearchTab::Albums if has_local_albums => {
            let cards: Vec<Element<'_, Message>> = local_matches
                .albums
                .into_iter()
                .map(|album| {
                    let sub = format!("{} · {} треков", album.artist_display(), album.tracks.len());
                    let title = album.title.clone();
                    let thumb = album.best_thumbnail_url().map(str::to_owned);
                    let on_press = if album.id.starts_with("local_album:") {
                        Message::OpenLocalAlbum(album)
                    } else {
                        Message::OpenAlbum {
                            id: album.id,
                            title: title.clone(),
                        }
                    };
                    media_card(
                        title,
                        sub,
                        thumb.as_deref(),
                        &state.image_cache,
                        accent,
                        on_press,
                    )
                })
                .collect();
            page = page.push(
                column![
                    text("В ВАШЕЙ БИБЛИОТЕКЕ")
                        .size(11)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_MUTED),
                    inline_card_grid(cards),
                ]
                .spacing(8)
                .width(Length::Fill),
            );
        }
        SearchTab::Playlists if has_local_playlists => {
            let mut cards: Vec<Element<'_, Message>> = Vec::new();
            for pl in local_matches.synced_playlists {
                let sub = format!("{} · {} треков", pl.origin.badge(), pl.tracks.len());
                cards.push(media_card(
                    pl.name,
                    sub,
                    pl.cover_url.as_deref(),
                    &state.image_cache,
                    accent,
                    Message::OpenSyncedPlaylist(pl.id),
                ));
            }
            for pl in local_matches.user_playlists {
                let sub = pl.author.clone().unwrap_or_else(|| "Плейлист".to_owned());
                let thumb = pl.best_thumbnail_url().map(str::to_owned);
                let title = pl.title;
                cards.push(media_card(
                    title.clone(),
                    sub,
                    thumb.as_deref(),
                    &state.image_cache,
                    accent,
                    Message::OpenPlaylist { id: pl.id, title },
                ));
            }
            page = page.push(
                column![
                    text("ВАШИ ПЛЕЙЛИСТЫ")
                        .size(11)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_MUTED),
                    inline_card_grid(cards),
                ]
                .spacing(8)
                .width(Length::Fill),
            );
        }
        _ => {}
    }

    if state.search_loading {
        page = page.push(
            container(
                row![
                    loading_dots_indicator(state.anim.time, palette::TEXT_SECONDARY, 4.0),
                    text("Ищем в каталоге YouTube Music...")
                        .size(13)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .padding(18)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        );
        return scroll_page(page);
    }

    let Some(results) = &state.search_results else {
        if !local_any {
            return empty_search_card(
                accent,
                "Ожидание поиска",
                "Нажмите Enter или подождите мгновение для загрузки результатов.",
            );
        }
        return scroll_page(page);
    };

    match state.search_tab {
        SearchTab::Songs => {
            if results.songs.is_empty() && !has_local_tracks {
                return empty_search_card(
                    accent,
                    "Треки не найдены",
                    "Попробуйте изменить запрос или проверить написание исполнителя.",
                );
            }
            if !results.songs.is_empty() {
                let mut list = column![].spacing(4).width(Length::Fill);
                if has_local_tracks {
                    list = list.push(
                        text("ВСЕ РЕЗУЛЬТАТЫ")
                            .size(11)
                            .font(typo::FONT_SEMIBOLD)
                            .color(palette::TEXT_MUTED),
                    );
                }
                for (idx, track) in results.songs.iter().enumerate() {
                    let is_curr = current_id == Some(track.id.as_str());
                    list = list.push(nover_track_row(
                        state,
                        track,
                        is_curr,
                        true,
                        Message::PlaySearchSong { start_index: idx },
                    ));
                }
                page = page.push(list);
            }
            scroll_page(page)
        }
        SearchTab::Albums => {
            if results.albums.is_empty() && !has_local_albums {
                return empty_search_card(
                    accent,
                    "Альбомы не найдены",
                    "По этому запросу альбомов не нашлось.",
                );
            }
            if !results.albums.is_empty() {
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
                            accent,
                            Message::OpenAlbum {
                                id: album.id.clone(),
                                title: album.title.clone(),
                            },
                        )
                    })
                    .collect();
                page = page.push(inline_card_grid(cards));
            }
            scroll_page(page)
        }
        SearchTab::Artists => {
            if results.artists.is_empty() {
                return empty_search_card(
                    accent,
                    "Артисты не найдены",
                    "Попробуйте ввести имя исполнителя иначе.",
                );
            }
            let cards: Vec<Element<'_, Message>> = results
                .artists
                .iter()
                .map(|artist| {
                    let sub = artist
                        .subscribers
                        .clone()
                        .unwrap_or_else(|| "Исполнитель".to_owned());
                    media_card(
                        artist.name.clone(),
                        sub,
                        artist.best_thumbnail_url(),
                        &state.image_cache,
                        accent,
                        Message::OpenArtist {
                            id: artist.id.clone(),
                            name: artist.name.clone(),
                        },
                    )
                })
                .collect();
            page = page.push(inline_card_grid(cards));
            scroll_page(page)
        }
        SearchTab::Playlists => {
            if results.playlists.is_empty() && !has_local_playlists {
                return empty_search_card(
                    accent,
                    "Плейлисты не найдены",
                    "Попробуйте другой запрос или импортируйте плейлист по ссылке.",
                );
            }
            if !results.playlists.is_empty() {
                let cards: Vec<Element<'_, Message>> = results
                    .playlists
                    .iter()
                    .map(|pl| {
                        let sub = pl.author.clone().unwrap_or_else(|| "Плейлист".to_owned());
                        media_card(
                            pl.title.clone(),
                            sub,
                            pl.best_thumbnail_url(),
                            &state.image_cache,
                            accent,
                            Message::OpenPlaylist {
                                id: pl.id.clone(),
                                title: pl.title.clone(),
                            },
                        )
                    })
                    .collect();
                page = page.push(inline_card_grid(cards));
            }
            scroll_page(page)
        }
    }
}

fn render_local_only_results<'a>(
    state: &'a AppState,
    matches: crate::storage::library::LibrarySearchMatches,
    current_id: Option<&str>,
    accent: iced::Color,
) -> Element<'a, Message> {
    match state.search_tab {
        SearchTab::Songs => {
            if matches.tracks.is_empty() {
                return empty_search_card(
                    accent,
                    "Локальные треки не найдены",
                    "Добавьте папки с музыкой в Медиатеке или выберите фильтр «Все» сверху.",
                );
            }
            let mut list = column![].spacing(4).width(Length::Fill);
            for (idx, track) in matches.tracks.iter().enumerate() {
                let is_curr = current_id == Some(track.id.as_str());
                list = list.push(nover_track_row(
                    state,
                    track,
                    is_curr,
                    true,
                    Message::PlayLibrarySearchTrack { start_index: idx },
                ));
            }
            scroll_page(list)
        }
        SearchTab::Albums => {
            if matches.albums.is_empty() {
                return empty_search_card(
                    accent,
                    "Локальные альбомы не найдены",
                    "По вашему запросу среди локальных альбомов совпадений нет.",
                );
            }
            let cards: Vec<Element<'_, Message>> = matches
                .albums
                .into_iter()
                .map(|album| {
                    let sub = format!("{} · {} треков", album.artist_display(), album.tracks.len());
                    let title = album.title.clone();
                    let thumb = album.best_thumbnail_url().map(str::to_owned);
                    media_card(
                        title,
                        sub,
                        thumb.as_deref(),
                        &state.image_cache,
                        accent,
                        Message::OpenLocalAlbum(album),
                    )
                })
                .collect();
            scroll_page(inline_card_grid(cards))
        }
        SearchTab::Playlists => {
            if matches.synced_playlists.is_empty() {
                return empty_search_card(
                    accent,
                    "Локальные плейлисты не найдены",
                    "Создайте плейлист или выберите фильтр «Все» сверху.",
                );
            }
            let cards: Vec<Element<'_, Message>> = matches
                .synced_playlists
                .into_iter()
                .map(|pl| {
                    let sub = format!("{} · {} треков", pl.origin.badge(), pl.tracks.len());
                    media_card(
                        pl.name,
                        sub,
                        pl.cover_url.as_deref(),
                        &state.image_cache,
                        accent,
                        Message::OpenSyncedPlaylist(pl.id),
                    )
                })
                .collect();
            scroll_page(inline_card_grid(cards))
        }
        SearchTab::Artists => empty_search_card(
            accent,
            "Фильтр «Локальные»",
            "Поиск локальных треков по исполнителю доступен во вкладке «Треки».",
        ),
    }
}

fn inline_card_grid<'a>(cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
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
    rows.into()
}

fn scroll_page<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(
        container(content)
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

fn empty_search_card<'a>(
    accent: iced::Color,
    title: &'a str,
    subtitle: &'a str,
) -> Element<'a, Message> {
    container(
        container(
            column![
                icons::search(22.0, palette::TEXT_MUTED),
                text(title)
                    .size(15)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::WHITE),
                text(subtitle).size(12).color(palette::TEXT_SECONDARY),
            ]
            .spacing(8)
            .align_x(Horizontal::Center),
        )
        .padding(28)
        .width(Length::Fill)
        .align_x(Horizontal::Center)
        .style(theme::glass_card_container(accent)),
    )
    .padding(Padding {
        top: 6.0,
        right: layout::PAGE_PAD_X,
        bottom: layout::PAGE_PAD_BOTTOM,
        left: layout::PAGE_PAD_X,
    })
    .width(Length::Fill)
    .into()
}
