use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, rule, scrollable, space, text_input, tooltip};
use iced::{Background, Border, Element, Length, Padding};

use crate::app::i18n::{self, t};
use crate::app::message::{Message, Route};
use crate::app::state::{AppState, LibrarySort, LibraryTab};
use crate::app::theme::{self, layout, radius, typo};
use crate::storage::library::is_local_track_missing;
use crate::ui::animated_controls::{animated_collapse, animated_fade_slide_shrink};
use crate::ui::components::{cover_art, loading_dots_indicator, nover_track_row, truncate_text};
use crate::ui::icons;
use crate::ui::smooth_scroll::{motion_text as text, smooth_scroll};

const CARD_COVER_SIZE: f32 = 164.0;

/// Redesigned Dotify-inspired Library view:
/// - Large borderless text tabs (`Все | Плейлисты | Альбомы | Исполнители`)
/// - Compact right-hand icon toolbar (`+`, local folder, sort, refresh, search)
/// - Responsive wrapping square card grid with `«Любимые»` and `«Скачанные»` pinned first
/// - Full local audio scanner, missing-file pruner, and local track list preserved inline.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();

    // 1. Large borderless text tabs on the left with smoothly expanding underline
    let reduce = state.config.appearance.reduce_animations;
    let mut tabs_row = row![].spacing(22).align_y(Vertical::Center);
    for tab in LibraryTab::ALL {
        let active = state.library_tab == tab;
        let ul_t = if reduce {
            if active { 1.0 } else { 0.0 }
        } else {
            state.anim.library_tab_underline[tab.index()].interpolate(
                0.0_f32,
                1.0_f32,
                state.anim.now,
            )
        };
        let underline_bar = container(space::horizontal())
            .width(Length::Fixed(26.0 * ul_t))
            .height(Length::Fixed(2.0))
            .style(move |_| container::Style {
                background: if ul_t > 0.02 {
                    Some(Background::Color(theme::with_alpha(tk.text, ul_t)))
                } else {
                    None
                },
                border: Border {
                    radius: radius::PILL.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
        tabs_row = tabs_row.push(
            button(
                column![
                    text(tab.label(lang)).size(20).font(if active {
                        typo::bold()
                    } else {
                        typo::semibold()
                    }),
                    container(underline_bar)
                        .width(Length::Fixed(26.0))
                        .height(Length::Fixed(2.0))
                        .align_x(Horizontal::Left),
                ]
                .spacing(5)
                .align_x(Horizontal::Left),
            )
            .padding([4, 2])
            .style(theme::borderless_tab_button(active))
            .on_press(Message::SelectLibraryTab(tab)),
        );
    }

    // 2. Compact icon toolbar on the right: +, Folder, Sort, Refresh, Search
    let sort_tip = state.library_sort.label(lang);
    let toolbar = row![
        lib_tooltip(
            button(icons::plus(16.0, tk.muted))
                .padding(8)
                .style(theme::ghost_button)
                .on_press(Message::OpenPlaylistModal),
            t(
                lang,
                "Создать или импортировать плейлист",
                "Create or import playlist",
            ),
        ),
        lib_tooltip(
            button(icons::folder_plus(
                17.0,
                if state.library_local_open {
                    tk.text
                } else {
                    tk.muted
                },
            ))
            .padding(8)
            .style(theme::icon_toggle_accent(state.library_local_open, accent))
            .on_press(Message::ToggleLibraryLocalPanel),
            t(lang, "Локальные папки и файлы", "Local folders & files"),
        ),
        lib_tooltip(
            button(icons::arrow_up_down(
                16.0,
                if state.library_sort != LibrarySort::Default {
                    tk.text
                } else {
                    tk.muted
                },
            ))
            .padding(8)
            .style(theme::icon_toggle_accent(
                state.library_sort != LibrarySort::Default,
                accent,
            ))
            .on_press(Message::CycleLibrarySort),
            sort_tip,
        ),
        lib_tooltip(
            button(icons::refresh_cw(16.0, tk.muted))
                .padding(8)
                .style(theme::ghost_button)
                .on_press(Message::RefreshLibrary),
            t(lang, "Обновить медиатеку", "Refresh library"),
        ),
        lib_tooltip(
            button(icons::search(
                16.0,
                if state.library_search_open {
                    tk.text
                } else {
                    tk.muted
                },
            ))
            .padding(8)
            .style(theme::icon_toggle_accent(state.library_search_open, accent))
            .on_press(Message::ToggleLibrarySearch),
            t(lang, "Поиск по медиатеке", "Filter library"),
        ),
    ]
    .spacing(4)
    .align_y(Vertical::Center);

    let header = row![tabs_row, space::horizontal(), toolbar]
        .spacing(16)
        .align_y(Vertical::Center)
        .width(Length::Fill);

    let search_t = if reduce {
        if state.library_search_open { 1.0 } else { 0.0 }
    } else {
        state
            .anim
            .library_search
            .interpolate(0.0_f32, 1.0_f32, state.anim.now)
    };
    let search_drawer: Element<'_, Message> = if search_t > 0.01 {
        let search_bar = row![
            icons::search(14.0, tk.subtle),
            text_input(
                t(
                    lang,
                    "Фильтр плейлистов, альбомов, исполнителей...",
                    "Filter playlists, albums, artists...",
                ),
                &state.library_search_query,
            )
            .on_input(Message::LibrarySearchChanged)
            .padding([7, 8])
            .size(13)
            .style(theme::search_pill_input)
            .width(Length::Fill),
            button(icons::x(14.0, tk.muted))
                .padding(5)
                .style(theme::ghost_button)
                .on_press(Message::ToggleLibrarySearch),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        animated_collapse(
            search_t,
            56.0,
            container(
                container(search_bar)
                    .padding([2, 12])
                    .max_width(460.0)
                    .width(Length::Fill)
                    .style(theme::search_pill_container(accent)),
            )
            .padding(Padding {
                top: 14.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Length::Fill),
        )
    } else {
        animated_collapse(0.0, 56.0, space::horizontal())
    };

    let header_block = column![header, search_drawer]
        .spacing(0)
        .width(Length::Fill);
    let mut content = column![header_block].spacing(18).width(Length::Fill);

    let filter = state.library_search_query.trim().to_lowercase();
    let matches_filter = |name: &str, sub: &str| -> bool {
        filter.is_empty()
            || name.to_lowercase().contains(&filter)
            || sub.to_lowercase().contains(&filter)
    };

    // Build unified square card items according to active tab
    let mut grid_cards: Vec<Element<'_, Message>> = Vec::new();

    // Pinned cards ("Любимые" & "Скачанные") always appear first on All & Playlists tabs.
    if matches!(state.library_tab, LibraryTab::All | LibraryTab::Playlists) {
        let liked_count = state.liked_track_ids.len().max(
            state
                .liked_songs
                .as_ref()
                .map(|p| p.tracks.len())
                .unwrap_or(0),
        );
        let liked_title = t(lang, "Любимые", "Liked");
        let liked_sub = i18n::tracks_count(lang, liked_count);
        if matches_filter(liked_title, &liked_sub) {
            grid_cards.push(pinned_icon_card(
                liked_title,
                liked_sub,
                icons::heart_filled(46.0, tk.text).into(),
                Message::Navigate(Route::LikedSongs),
            ));
        }

        let local_count = state.local_library.local_tracks.len();
        let dl_title = t(lang, "Скачанные", "Downloaded");
        let dl_sub = i18n::tracks_count(lang, local_count);
        if matches_filter(dl_title, &dl_sub) {
            grid_cards.push(pinned_icon_card(
                dl_title,
                dl_sub,
                icons::download(42.0, tk.muted).into(),
                Message::ToggleLibraryLocalPanel,
            ));
        }
    }

    // Collect sortable collection items
    struct CollectionCard {
        title: String,
        subtitle: String,
        cover_url: Option<String>,
        track_count: usize,
        is_artist: bool,
        on_press: Message,
    }

    let mut items: Vec<CollectionCard> = Vec::new();

    if matches!(state.library_tab, LibraryTab::All | LibraryTab::Playlists) {
        for pl in &state.playlists.playlists {
            let sub = format!(
                "{} · {}",
                pl.origin.badge(),
                i18n::tracks_count(lang, pl.tracks.len())
            );
            if matches_filter(&pl.name, &sub) {
                let thumb = pl.cover_url.clone().or_else(|| {
                    pl.tracks
                        .first()
                        .and_then(|tr| tr.best_thumbnail_url().map(str::to_owned))
                });
                items.push(CollectionCard {
                    title: pl.name.clone(),
                    subtitle: sub,
                    cover_url: thumb,
                    track_count: pl.tracks.len(),
                    is_artist: false,
                    on_press: Message::OpenSyncedPlaylist(pl.id.clone()),
                });
            }
        }
        for pl in &state.user_playlists {
            let sub = pl
                .author
                .clone()
                .unwrap_or_else(|| t(lang, "Плейлист", "Playlist").to_owned());
            if matches_filter(&pl.title, &sub) {
                items.push(CollectionCard {
                    title: pl.title.clone(),
                    subtitle: sub,
                    cover_url: pl.best_thumbnail_url().map(str::to_owned),
                    track_count: pl.track_count.unwrap_or(pl.tracks.len() as u64) as usize,
                    is_artist: false,
                    on_press: Message::OpenPlaylist {
                        id: pl.id.clone(),
                        title: pl.title.clone(),
                    },
                });
            }
        }
    }

    if matches!(state.library_tab, LibraryTab::All | LibraryTab::Albums) {
        for album in &state.saved_albums {
            let sub = album.artist_display();
            if matches_filter(&album.title, &sub) {
                items.push(CollectionCard {
                    title: album.title.clone(),
                    subtitle: sub,
                    cover_url: album.best_thumbnail_url().map(str::to_owned),
                    track_count: album.tracks.len(),
                    is_artist: false,
                    on_press: Message::OpenAlbum {
                        id: album.id.clone(),
                        title: album.title.clone(),
                    },
                });
            }
        }
        for album in state.local_library.local_albums() {
            let sub = format!(
                "{} · {}",
                album.artist_display(),
                i18n::tracks_count(lang, album.tracks.len())
            );
            if matches_filter(&album.title, &sub) {
                items.push(CollectionCard {
                    title: album.title.clone(),
                    subtitle: sub,
                    cover_url: album.best_thumbnail_url().map(str::to_owned),
                    track_count: album.tracks.len(),
                    is_artist: false,
                    on_press: Message::OpenLocalAlbum(album),
                });
            }
        }
    }

    if matches!(state.library_tab, LibraryTab::All | LibraryTab::Artists) {
        for artist in &state.saved_artists {
            let sub = artist
                .subscribers
                .clone()
                .unwrap_or_else(|| t(lang, "Исполнитель", "Artist").to_owned());
            if matches_filter(&artist.name, &sub) {
                items.push(CollectionCard {
                    title: artist.name.clone(),
                    subtitle: sub,
                    cover_url: artist.best_thumbnail_url().map(str::to_owned),
                    track_count: 0,
                    is_artist: true,
                    on_press: Message::OpenArtist {
                        id: artist.id.clone(),
                        name: artist.name.clone(),
                    },
                });
            }
        }
    }

    match state.library_sort {
        LibrarySort::Default => {}
        LibrarySort::NameAsc => {
            items.sort_by_key(|a| a.title.to_lowercase());
        }
        LibrarySort::TrackCount => {
            items.sort_by(|a, b| {
                b.track_count
                    .cmp(&a.track_count)
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            });
        }
    }

    for card in items {
        let cover_rad = if card.is_artist {
            CARD_COVER_SIZE * 0.5
        } else {
            radius::CARD
        };
        grid_cards.push(square_media_card(
            card.title,
            card.subtitle,
            card.cover_url.as_deref(),
            cover_rad,
            &state.image_cache,
            accent,
            card.on_press,
        ));
    }

    if state.library_loading
        && state.user_playlists.is_empty()
        && state.saved_albums.is_empty()
        && state.saved_artists.is_empty()
    {
        content = content.push(
            container(
                row![
                    loading_dots_indicator(state.anim.time, tk.muted, 4.0),
                    text(t(
                        lang,
                        "Загрузка медиатеки YouTube Music...",
                        "Loading YouTube Music library...",
                    ))
                    .size(13)
                    .color(tk.muted),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .padding([6, 2]),
        );
    }

    let tab_t = if reduce {
        1.0
    } else {
        state.anim.library_tab_transition.progress(state.anim.now)
    };
    let grid_block: Element<'_, Message> = if grid_cards.is_empty() {
        container(
            text(t(
                lang,
                "В этом разделе пока ничего нет.",
                "Nothing in this section yet.",
            ))
            .size(13)
            .color(tk.muted),
        )
        .padding([16, 4])
        .into()
    } else {
        row(grid_cards)
            .spacing(16)
            .wrap()
            .vertical_spacing(20)
            .into()
    };

    // Inline local files & folder scanner panel with smooth unfold/collapse
    let local_t = if reduce {
        if state.library_local_open { 1.0 } else { 0.0 }
    } else {
        state
            .anim
            .library_local
            .interpolate(0.0_f32, 1.0_f32, state.anim.now)
    };
    let local_drawer: Element<'_, Message> = if local_t > 0.01 {
        animated_collapse(
            local_t,
            340.0,
            column![
                space::vertical().height(Length::Fixed(18.0)),
                rule::horizontal(1).style(theme::hairline_rule),
                space::vertical().height(Length::Fixed(14.0)),
                local_files_panel(state, &filter),
            ]
            .spacing(0)
            .width(Length::Fill),
        )
    } else {
        animated_collapse(0.0, 340.0, space::horizontal())
    };

    content = content.push(
        column![
            animated_fade_slide_shrink(tab_t, 8.0, grid_block),
            local_drawer,
        ]
        .spacing(0)
        .width(Length::Fill),
    );

    // Subtle non-blocking YTM sign-in card if signed out
    if !state.auth_status.has_library_cookies() {
        content = content.push(
            container(
                row![
                    column![
                        text(t(
                            lang,
                            "Подключите аккаунт YouTube Music",
                            "Connect your YouTube Music account",
                        ))
                        .size(14)
                        .font(typo::semibold())
                        .color(tk.text),
                        text(t(
                            lang,
                            "Войдите через Google в Настройках, чтобы синхронизировать «Любимые», плейлисты, альбомы и исполнителей.",
                            "Sign in with Google in Settings to sync Liked Songs, playlists, albums, and artists.",
                        ))
                        .size(12)
                        .color(tk.muted),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                    button(
                        text(t(lang, "Открыть настройки", "Open Settings"))
                            .size(12)
                            .font(typo::medium()),
                    )
                    .padding([8, 16])
                    .style(theme::hero_primary_pill)
                    .on_press(Message::OpenAccountSettings),
                ]
                .spacing(16)
                .align_y(Vertical::Center),
            )
            .padding([14, 18])
            .width(Length::Fill)
            .style(theme::subtle_surface_strip),
        );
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

fn pinned_icon_card<'a>(
    title: &'static str,
    subtitle: String,
    icon: Element<'a, Message>,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let tile = container(icon)
        .width(Length::Fixed(CARD_COVER_SIZE))
        .height(Length::Fixed(CARD_COVER_SIZE))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(tk.panel_surface())),
            border: Border {
                color: tk.border,
                width: layout::HAIRLINE,
                radius: radius::CARD.into(),
            },
            ..Default::default()
        });

    button(
        column![
            tile,
            text(title).size(13.5).font(typo::semibold()).color(tk.text),
            text(subtitle).size(11.5).color(tk.muted),
        ]
        .spacing(6)
        .width(Length::Fixed(CARD_COVER_SIZE)),
    )
    .padding(6)
    .style(theme::quick_pick_card_button(tk.accent))
    .on_press(on_press)
    .into()
}

fn square_media_card<'a>(
    title: String,
    subtitle: String,
    cover_url: Option<&str>,
    cover_radius: f32,
    cache: &crate::storage::image_cache::ImageCache,
    accent: iced::Color,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    button(
        column![
            cover_art(cache, cover_url, CARD_COVER_SIZE, cover_radius),
            text(truncate_text(&title, 22))
                .size(13.5)
                .font(typo::semibold())
                .color(tk.text),
            text(truncate_text(&subtitle, 24))
                .size(11.5)
                .color(tk.muted),
        ]
        .spacing(6)
        .width(Length::Fixed(CARD_COVER_SIZE)),
    )
    .padding(6)
    .style(theme::quick_pick_card_button(accent))
    .on_press(on_press)
    .into()
}

fn local_files_panel<'a>(state: &'a AppState, filter: &str) -> Element<'a, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let local_tracks = &state.local_library.local_tracks;
    let missing_count = state.local_library.count_missing_local_files();

    let scan_row = row![
        text_input(
            t(
                lang,
                "Путь к папке с музыкой или файлу (например, D:\\Music) — или перетащите в окно",
                "Path to a music folder or file (e.g., D:\\Music) — or drag & drop into the window",
            ),
            &state.local_path_input,
        )
        .on_input(Message::LocalPathInputChanged)
        .on_submit(Message::ScanLocalPathSubmit)
        .padding([8, 12])
        .size(12.5)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(if state.local_scanning {
                t(lang, "Сканирование...", "Scanning...")
            } else {
                t(lang, "Сканировать", "Scan")
            })
            .size(12)
            .font(typo::medium()),
        )
        .padding([8, 16])
        .style(theme::hero_primary_pill)
        .on_press_maybe((!state.local_scanning).then_some(Message::ScanLocalPathSubmit)),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut local_header = row![
        text(t(
            lang,
            "Скачанные и локальные файлы",
            "Downloaded & local audio"
        ))
        .size(17)
        .font(typo::bold())
        .color(tk.text_header),
        space::horizontal(),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if missing_count > 0 {
        let label = if lang.is_en() {
            format!("Remove unavailable ({missing_count})")
        } else {
            format!("Убрать недоступные ({missing_count})")
        };
        local_header = local_header.push(
            button(text(label).size(11).font(typo::medium()))
                .padding([5, 11])
                .style(theme::danger_glass_button)
                .on_press(Message::PruneMissingLocalFiles),
        );
    }

    local_header = local_header.push(
        text(i18n::tracks_count(lang, local_tracks.len()))
            .size(12)
            .font(typo::FONT_MONO)
            .color(tk.subtle),
    );

    let mut local_section = column![local_header, scan_row]
        .spacing(12)
        .width(Length::Fill);

    if local_tracks.is_empty() {
        local_section = local_section.push(
            container(
                text(t(
                    lang,
                    "Добавьте папку с MP3, FLAC, WAV, OGG, M4A или Opus — или просто перетащите файлы в окно Sona.",
                    "Add a folder containing MP3, FLAC, WAV, OGG, M4A, or Opus — or drag & drop files into Sona.",
                ))
                .size(12.5)
                .color(tk.muted),
            )
            .padding([12, 16])
            .width(Length::Fill)
            .style(theme::subtle_surface_strip),
        );
    } else {
        let mut list = column![].spacing(4).width(Length::Fill);
        for (idx, track) in local_tracks.iter().enumerate() {
            if !filter.is_empty()
                && !track.title.to_lowercase().contains(filter)
                && !track.artist_display().to_lowercase().contains(filter)
            {
                continue;
            }
            let is_current = state
                .queue
                .current
                .as_ref()
                .is_some_and(|c| c.id == track.id);
            let missing = is_local_track_missing(track);
            let mut row_line = row![nover_track_row(
                state,
                track,
                is_current,
                true,
                Message::PlayLocalTrack { start_index: idx },
            )]
            .spacing(6)
            .align_y(Vertical::Center);

            if missing {
                row_line = row_line.push(
                    container(
                        text(t(lang, "Нет файла", "Missing"))
                            .size(10)
                            .font(typo::FONT_MONO)
                            .color(tk.danger),
                    )
                    .padding([3, 8])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(tk.danger_bg)),
                        border: Border {
                            color: theme::with_alpha(tk.danger, 0.35),
                            width: layout::HAIRLINE,
                            radius: radius::PILL.into(),
                        },
                        ..Default::default()
                    }),
                );
            }

            row_line = row_line.push(
                button(icons::x(14.0, tk.subtle))
                    .padding(6)
                    .style(theme::ghost_button)
                    .on_press(Message::RemoveLocalTrack(track.id.clone())),
            );
            list = list.push(row_line);
        }
        local_section = local_section.push(list);
    }

    local_section.into()
}

fn lib_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    tooltip(
        content,
        container(text(label).size(11).font(typo::medium()).color(tk.text))
            .padding([6, 10])
            .style(theme::tooltip_container),
        tooltip::Position::Bottom,
    )
    .gap(6.0)
    .into()
}
