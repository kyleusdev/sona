use iced::alignment::{Horizontal, Vertical};
use iced::widget::{column, container, row, scrollable, space, text};
use iced::{Element, Length, Padding};

use crate::app::i18n::{self, t};
use crate::app::message::Message;
use crate::app::state::{AppState, SourceFilter};
use crate::app::theme::{layout, palette, typo};
use crate::app::update::search_local_library;
use crate::storage::config::Language;
use crate::ui::animated_controls::{
    SOURCE_PILL_HEIGHT, SOURCE_PILL_SPACING, SOURCE_PILL_WIDTHS, animated_fade_slide,
    interactive_equal_slidebar, interactive_variable_slidebar, slidebar_label,
};
use crate::ui::components::{loading_dots_indicator, media_card, nover_track_row};
use crate::ui::icons;
use crate::ytm::models::SearchTab;

/// Search results view driven by the global glass search pill in the topbar (`Ctrl+K` / `Ctrl+F`).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let lang = state.lang();
    let subtitle = if state.search_query.trim().is_empty() {
        t(
            lang,
            "Введите запрос в строке поиска сверху или нажмите Ctrl+K",
            "Type a query in the search bar above or press Ctrl+K",
        )
        .to_owned()
    } else {
        match lang {
            Language::Ru => format!("Результаты по запросу «{}»", state.search_query.trim()),
            Language::En => format!("Results for \"{}\"", state.search_query.trim()),
        }
    };

    let header = column![
        text(t(lang, "Поиск", "Search"))
            .size(24)
            .font(typo::FONT_BOLD)
            .color(palette::WHITE),
        text(subtitle).size(12).color(palette::TEXT_SECONDARY),
    ]
    .spacing(4);

    let _ = accent;
    let active_tab_idx = SearchTab::ALL
        .iter()
        .position(|&t| t == state.search_tab)
        .unwrap_or(0);
    let mut tab_labels = row![]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Vertical::Center);
    for tab in SearchTab::ALL {
        let tab_label = match tab {
            SearchTab::Songs => t(lang, "Треки", "Tracks"),
            SearchTab::Albums => t(lang, "Альбомы", "Albums"),
            SearchTab::Artists => t(lang, "Артисты", "Artists"),
            SearchTab::Playlists => t(lang, "Плейлисты", "Playlists"),
        };
        tab_labels = tab_labels.push(slidebar_label(tab_label, state.search_tab == tab, 12.0));
    }

    let tabs_bar = interactive_equal_slidebar(
        SearchTab::ALL.len(),
        active_tab_idx,
        state.anim.search_tab_pill.value,
        4.0,
        Length::Fixed(356.0),
        32.0,
        8.0,
        4.0,
        1.0,
        |idx| Message::SearchTabSelected(SearchTab::ALL[idx]),
        tab_labels,
    );

    let active_source_idx = SourceFilter::ALL
        .iter()
        .position(|&f| f == state.source_filter)
        .unwrap_or(0);
    let mut source_labels = row![]
        .spacing(SOURCE_PILL_SPACING)
        .align_y(Vertical::Center);
    for (idx, filter) in SourceFilter::ALL.into_iter().enumerate() {
        let active = state.source_filter == filter;
        source_labels = source_labels.push(
            container(
                text(filter.label_localized(lang))
                    .size(12)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    })
                    .color(if active {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }),
            )
            .width(Length::Fixed(SOURCE_PILL_WIDTHS[idx]))
            .height(Length::Fixed(SOURCE_PILL_HEIGHT))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        );
    }

    let source_bar = interactive_variable_slidebar(
        &SOURCE_PILL_WIDTHS,
        SOURCE_PILL_SPACING,
        active_source_idx,
        state.anim.source_pill_x.value,
        state.anim.source_pill_w.value,
        SOURCE_PILL_HEIGHT,
        3.0,
        |idx| Message::SourceFilterSelected(SourceFilter::ALL[idx]),
        Message::SourceSlideDrag,
        |idx| Message::SourceSlideRelease(SourceFilter::ALL[idx]),
        source_labels,
    );

    let controls_row = row![tabs_bar, space::horizontal(), source_bar]
        .spacing(12)
        .align_y(Vertical::Center)
        .width(Length::Fill);

    let search_tab_t = state.anim.search_tab_transition.progress(state.anim.now);
    let results_area = animated_fade_slide(search_tab_t, 8.0, render_results(state));

    let header_block = container(
        column![header, controls_row]
            .spacing(14)
            .width(Length::Fill),
    )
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
    let lang = state.lang();

    if state.search_query.trim().is_empty() {
        return empty_search_card(
            t(
                lang,
                "Поиск по библиотеке и каталогу",
                "Search your library and catalog",
            ),
            t(
                lang,
                "Начните вводить название трека, альбома или исполнителя в строке поиска сверху (Ctrl+K). Поиск мгновенно находит совпадения в ваших локальных файлах, избранном и плейлистах.",
                "Start typing a track, album, or artist in the search bar above (Ctrl+K). Matches in your local files, liked tracks, and playlists appear instantly.",
            ),
        );
    }

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let local_matches = search_local_library(state);
    let local_only = state.source_filter == SourceFilter::Local;

    // For `Локальные` / `Local` filter, serve instant offline library results directly without online wait.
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
                    "{} · {}",
                    t(lang, "В вашей библиотеке", "In your library"),
                    local_matches.tracks.len()
                ))
                .size(14)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_HEADER),
            ]
            .spacing(8)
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
                    let sub = format!(
                        "{} · {}",
                        album.artist_display(),
                        i18n::tracks_count(lang, album.tracks.len())
                    );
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
                    text(t(lang, "В вашей библиотеке", "In your library"))
                        .size(14)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_HEADER),
                    inline_card_grid(cards),
                ]
                .spacing(10)
                .width(Length::Fill),
            );
        }
        SearchTab::Playlists if has_local_playlists => {
            let mut cards: Vec<Element<'_, Message>> = Vec::new();
            for pl in local_matches.synced_playlists {
                let sub = format!(
                    "{} · {}",
                    pl.origin.badge(),
                    i18n::tracks_count(lang, pl.tracks.len())
                );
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
                let sub = pl
                    .author
                    .clone()
                    .unwrap_or_else(|| t(lang, "Плейлист", "Playlist").to_owned());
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
                    text(t(lang, "Ваши плейлисты", "Your playlists"))
                        .size(14)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_HEADER),
                    inline_card_grid(cards),
                ]
                .spacing(10)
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
                    text(t(
                        lang,
                        "Ищем в каталоге YouTube Music...",
                        "Searching YouTube Music catalog...",
                    ))
                    .size(13)
                    .color(palette::TEXT_SECONDARY),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .padding([14, 4])
            .width(Length::Fill),
        );
        return scroll_page(page);
    }

    let Some(results) = &state.search_results else {
        if !local_any {
            return empty_search_card(
                t(lang, "Ожидание поиска", "Waiting to search"),
                t(
                    lang,
                    "Нажмите Enter или подождите мгновение для загрузки результатов.",
                    "Press Enter or wait a moment for results to load.",
                ),
            );
        }
        return scroll_page(page);
    };

    match state.search_tab {
        SearchTab::Songs => {
            if results.songs.is_empty() && !has_local_tracks {
                return empty_search_card(
                    t(lang, "Треки не найдены", "No tracks found"),
                    t(
                        lang,
                        "Попробуйте изменить запрос или проверить написание исполнителя.",
                        "Try adjusting your query or checking the artist spelling.",
                    ),
                );
            }
            if !results.songs.is_empty() {
                let mut list = column![].spacing(4).width(Length::Fill);
                if has_local_tracks {
                    list = list.push(
                        text(t(lang, "Все результаты", "All results"))
                            .size(14)
                            .font(typo::FONT_SEMIBOLD)
                            .color(palette::TEXT_HEADER),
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
                    t(lang, "Альбомы не найдены", "No albums found"),
                    t(
                        lang,
                        "По этому запросу альбомов не нашлось.",
                        "No albums matched this search.",
                    ),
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
                    t(lang, "Артисты не найдены", "No artists found"),
                    t(
                        lang,
                        "Попробуйте ввести имя исполнителя иначе.",
                        "Try searching with a different spelling.",
                    ),
                );
            }
            let cards: Vec<Element<'_, Message>> = results
                .artists
                .iter()
                .map(|artist| {
                    let sub = artist
                        .subscribers
                        .clone()
                        .unwrap_or_else(|| t(lang, "Исполнитель", "Artist").to_owned());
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
                    t(lang, "Плейлисты не найдены", "No playlists found"),
                    t(
                        lang,
                        "Попробуйте другой запрос или импортируйте плейлист по ссылке.",
                        "Try another query or import a playlist by link.",
                    ),
                );
            }
            if !results.playlists.is_empty() {
                let cards: Vec<Element<'_, Message>> = results
                    .playlists
                    .iter()
                    .map(|pl| {
                        let sub = pl
                            .author
                            .clone()
                            .unwrap_or_else(|| t(lang, "Плейлист", "Playlist").to_owned());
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
    let lang = state.lang();
    match state.search_tab {
        SearchTab::Songs => {
            if matches.tracks.is_empty() {
                return empty_search_card(
                    t(lang, "Локальные треки не найдены", "No local tracks found"),
                    t(
                        lang,
                        "Добавьте папки с музыкой в Медиатеке или переключите фильтр на «Все».",
                        "Add music folders in Library or switch the filter to All.",
                    ),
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
                    t(
                        lang,
                        "Локальные альбомы не найдены",
                        "No local albums found",
                    ),
                    t(
                        lang,
                        "По вашему запросу среди локальных альбомов совпадений нет.",
                        "No local albums match your query.",
                    ),
                );
            }
            let cards: Vec<Element<'_, Message>> = matches
                .albums
                .into_iter()
                .map(|album| {
                    let sub = format!(
                        "{} · {}",
                        album.artist_display(),
                        i18n::tracks_count(lang, album.tracks.len())
                    );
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
                    t(
                        lang,
                        "Локальные плейлисты не найдены",
                        "No local playlists found",
                    ),
                    t(
                        lang,
                        "Создайте плейлист или переключите фильтр на «Все».",
                        "Create a playlist or switch the filter to All.",
                    ),
                );
            }
            let cards: Vec<Element<'_, Message>> = matches
                .synced_playlists
                .into_iter()
                .map(|pl| {
                    let sub = format!(
                        "{} · {}",
                        pl.origin.badge(),
                        i18n::tracks_count(lang, pl.tracks.len())
                    );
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
            t(lang, "Фильтр «Локальные»", "Local filter"),
            t(
                lang,
                "Поиск локальных треков по исполнителю доступен во вкладке «Треки».",
                "Searching local tracks by artist is available in the Tracks tab.",
            ),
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

fn empty_search_card<'a>(title: &'a str, subtitle: &'a str) -> Element<'a, Message> {
    container(
        column![
            icons::search(24.0, palette::TEXT_MUTED),
            text(title)
                .size(15)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::WHITE),
            text(subtitle).size(12).color(palette::TEXT_SECONDARY),
        ]
        .spacing(8)
        .align_x(Horizontal::Center)
        .max_width(480.0),
    )
    .padding(Padding {
        top: 44.0,
        right: layout::PAGE_PAD_X,
        bottom: layout::PAGE_PAD_BOTTOM,
        left: layout::PAGE_PAD_X,
    })
    .width(Length::Fill)
    .align_x(Horizontal::Center)
    .into()
}
