use iced::alignment::Vertical;
use iced::widget::{button, column, container, row, rule, scrollable, space, text};
use iced::{Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::{AppState, DetailContent};
use crate::app::theme::{self, layout, palette, typo};
use crate::app::update::merged_liked_tracks;
use crate::playlists::store::relative_time_ru;
use crate::ui::components::{cover_art, loading_dots_indicator, media_card, nover_track_row};
use crate::ui::icons;
use crate::ytm::models::Track;

/// Detail view for linked (YTM / SoundCloud / Spotify) and local playlists with a Sync button.
pub fn synced_view<'a>(state: &'a AppState, id: &str) -> Element<'a, Message> {
    let accent = state.accent_color();
    let Some(pl) = state.playlists.get(id) else {
        return container(
            text("Этот плейлист больше не существует.")
                .size(13)
                .color(palette::TEXT_SECONDARY),
        )
        .padding(Padding::new(layout::PAGE_PAD_X))
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    let is_local = !pl.origin.is_remote();
    let syncing = state.playlist_ui.syncing_id.as_deref() == Some(pl.id.as_str());
    let tracks: &[Track] = &pl.tracks;

    let badge = container(
        text(pl.origin.badge())
            .size(10)
            .font(typo::FONT_MONO)
            .color(palette::accent_bright(accent)),
    )
    .padding([3, 10])
    .style(theme::status_badge(
        palette::with_alpha(accent, 0.16),
        palette::with_alpha(accent, 0.35),
    ));

    let sync_status: Element<'_, Message> = if syncing {
        text(if state.playlist_ui.stage.is_empty() {
            "Синхронизация...".to_owned()
        } else {
            state.playlist_ui.stage.clone()
        })
        .size(11)
        .font(typo::FONT_MONO)
        .color(palette::accent_bright(accent))
        .into()
    } else if let Some(ts) = pl.last_synced_at {
        text(format!(
            "Обновлено {}",
            relative_time_ru(ts, crate::playlists::store::now_unix_secs())
        ))
        .size(11)
        .font(typo::FONT_MONO)
        .color(palette::TEXT_MUTED)
        .into()
    } else {
        space::horizontal().width(Length::Shrink).into()
    };

    let meta = column![
        row![
            badge,
            text(format!("{} треков", tracks.len()))
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        text(&pl.name)
            .size(28)
            .font(typo::FONT_BOLD)
            .color(palette::WHITE),
        sync_status,
    ]
    .spacing(6);

    let mut actions = row![
        button(
            row![
                icons::play(13.0, palette::BG_BASE),
                text("Слушать").size(13).font(typo::FONT_SEMIBOLD),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([9, 20])
        .style(theme::hero_primary_pill)
        .on_press_maybe(
            (!tracks.is_empty()).then_some(Message::PlayActiveCollection {
                start_index: 0,
                shuffle: false,
            })
        ),
        button(
            row![
                icons::shuffle(13.0, palette::TEXT_PRIMARY),
                text("Перемешать").size(12).font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([9, 16])
        .style(theme::glass_pill_button)
        .on_press_maybe(
            (!tracks.is_empty()).then_some(Message::PlayActiveCollection {
                start_index: 0,
                shuffle: true,
            })
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if !is_local {
        if syncing {
            actions = actions.push(
                button(text("Отменить").size(12).font(typo::FONT_MEDIUM))
                    .padding([9, 14])
                    .style(theme::glass_pill_button)
                    .on_press(Message::CancelPlaylistImport),
            );
        } else {
            let sync_enabled = !state.playlist_ui.importing;
            actions = actions.push(
                button(icons::refresh_cw(
                    15.0,
                    if sync_enabled {
                        palette::TEXT_PRIMARY
                    } else {
                        palette::TEXT_MUTED
                    },
                ))
                .padding(9)
                .style(theme::glass_pill_button)
                .on_press_maybe(sync_enabled.then(|| Message::SyncPlaylist(pl.id.clone()))),
            );
        }
    }
    actions = actions.push(
        button(icons::trash_2(15.0, palette::TEXT_SECONDARY))
            .padding(9)
            .style(theme::ghost_button)
            .on_press(Message::DeletePlaylist(pl.id.clone())),
    );

    let header = container(
        row![
            cover_art(&state.image_cache, pl.cover_url.as_deref(), 148.0, 14.0),
            column![meta, actions].spacing(16),
        ]
        .spacing(22)
        .align_y(Vertical::Center),
    )
    .padding(20)
    .width(Length::Fill)
    .style(theme::glass_card_container(accent));

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let mut list = column![].spacing(4).width(Length::Fill);
    if tracks.is_empty() {
        list = list.push(
            text(if is_local {
                "Плейлист пока пуст. Добавьте треки через кнопку ••• на любом треке."
            } else {
                "Доступные треки не найдены."
            })
            .size(13)
            .color(palette::TEXT_MUTED),
        );
    } else {
        for (idx, track) in tracks.iter().take(state.visible_track_limit).enumerate() {
            let is_curr = current_id == Some(track.id.as_str());
            let play_row = nover_track_row(
                state,
                track,
                is_curr,
                true,
                Message::PlayActiveCollection {
                    start_index: idx,
                    shuffle: false,
                },
            );
            list = list.push(
                row![
                    play_row,
                    button(icons::x(13.0, palette::TEXT_MUTED))
                        .padding(6)
                        .style(theme::ghost_button)
                        .on_press(Message::RemoveTrackFromPlaylist {
                            playlist_id: pl.id.clone(),
                            index: idx,
                        }),
                ]
                .spacing(4)
                .align_y(Vertical::Center),
            );
        }
        if tracks.len() > state.visible_track_limit {
            list = list.push(
                container(
                    button(
                        text(format!(
                            "Показать ещё ({} из {})",
                            state.visible_track_limit,
                            tracks.len()
                        ))
                        .size(12)
                        .font(typo::FONT_MEDIUM),
                    )
                    .padding([9, 18])
                    .style(theme::glass_pill_button)
                    .on_press(Message::ShowMoreTracks),
                )
                .padding([12, 0]),
            );
        }
    }

    let mut page = column![header, list].spacing(20).width(Length::Fill);

    if !pl.unresolved_tracks.is_empty() {
        let mut unresolved_col = column![
            row![
                icons::alert(13.0, palette::WARNING),
                text(format!(
                    "Не удалось сопоставить треков: {}",
                    pl.unresolved_tracks.len()
                ))
                .size(12)
                .font(typo::FONT_MEDIUM)
                .color(palette::WARNING),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        ]
        .spacing(4);

        for item in pl.unresolved_tracks.iter().take(20) {
            unresolved_col = unresolved_col.push(text(item).size(11).color(palette::TEXT_MUTED));
        }
        page = page.push(
            container(unresolved_col)
                .padding(14)
                .width(Length::Fill)
                .style(theme::glass_card_container(accent)),
        );
    }

    scrollable(
        container(page)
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

/// Unified detail view for Playlists, Albums, Artist pages, and Liked Songs (`Избранное`).
pub fn view(state: &AppState) -> Element<'_, Message> {
    if matches!(state.route, Route::LikedSongs) {
        return liked_songs_view(state);
    }

    if state.detail_loading {
        let heading = match &state.route {
            Route::Playlist { title, .. } | Route::Album { title, .. } => title.as_str(),
            Route::Artist { name, .. } => name.as_str(),
            _ => "Загрузка",
        };
        let accent = state.accent_color();
        return container(
            container(
                column![
                    text(heading)
                        .size(24)
                        .font(typo::FONT_BOLD)
                        .color(palette::WHITE),
                    row![
                        loading_dots_indicator(state.anim.time, palette::TEXT_SECONDARY, 4.0),
                        text("Загружаем треки...")
                            .size(13)
                            .color(palette::TEXT_SECONDARY),
                    ]
                    .spacing(12)
                    .align_y(Vertical::Center),
                ]
                .spacing(12),
            )
            .padding(24)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        )
        .padding([24, 28])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    let Some(detail) = &state.detail_content else {
        return container(
            text("Выберите плейлист, альбом или артиста.")
                .size(13)
                .color(palette::TEXT_SECONDARY),
        )
        .padding([28, 34])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    let accent = state.accent_color();

    match detail {
        DetailContent::Playlist(pl) => {
            let subtitle = match (&pl.author, pl.track_count) {
                (Some(author), Some(count)) => format!("{author} · {count} треков"),
                (Some(author), None) => author.clone(),
                (None, Some(count)) => format!("{count} треков"),
                (None, None) => format!("{} треков", pl.tracks.len()),
            };
            render_track_collection(
                state,
                "ПЛЕЙЛИСТ",
                &pl.title,
                subtitle,
                pl.description.as_deref(),
                pl.best_thumbnail_url(),
                &pl.tracks,
                None,
            )
        }
        DetailContent::Album(album) => {
            let subtitle = match album.year {
                Some(year) => format!(
                    "{} · {year} · {} треков",
                    album.artist_display(),
                    album.tracks.len()
                ),
                None => format!("{} · {} треков", album.artist_display(), album.tracks.len()),
            };
            render_track_collection(
                state,
                "АЛЬБОМ",
                &album.title,
                subtitle,
                None,
                album.best_thumbnail_url(),
                &album.tracks,
                None,
            )
        }
        DetailContent::Artist(detail) => {
            let subtitle = detail
                .artist
                .subscribers
                .clone()
                .unwrap_or_else(|| "Исполнитель".to_owned());

            let extra_albums: Option<Element<'_, Message>> = if detail.albums.is_empty() {
                None
            } else {
                let mut cards = row![].spacing(12);
                for album in &detail.albums {
                    let sub = album
                        .year
                        .map(|y| y.to_string())
                        .unwrap_or_else(|| "Альбом".to_owned());
                    cards = cards.push(media_card(
                        album.title.clone(),
                        sub,
                        album.best_thumbnail_url(),
                        &state.image_cache,
                        accent,
                        Message::OpenAlbum {
                            id: album.id.clone(),
                            title: album.title.clone(),
                        },
                    ));
                }
                Some(
                    column![
                        text("Дискография")
                            .size(17)
                            .font(typo::FONT_SEMIBOLD)
                            .color(palette::WHITE),
                        scrollable(cards)
                            .direction(scrollable::Direction::Horizontal(
                                scrollable::Scrollbar::new().width(4).scroller_width(4),
                            ))
                            .width(Length::Fill),
                    ]
                    .spacing(12)
                    .into(),
                )
            };

            render_track_collection(
                state,
                "ИСПОЛНИТЕЛЬ",
                &detail.artist.name,
                subtitle,
                detail.description.as_deref(),
                detail.artist.best_thumbnail_url(),
                &detail.top_tracks,
                extra_albums,
            )
        }
    }
}

fn liked_songs_view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let merged = merged_liked_tracks(state);

    if state.liked_loading && merged.is_empty() {
        return container(
            container(
                column![
                    text("Избранное")
                        .size(24)
                        .font(typo::FONT_BOLD)
                        .color(palette::WHITE),
                    row![
                        loading_dots_indicator(state.anim.time, palette::TEXT_SECONDARY, 4.0),
                        text("Загружаем любимые треки...")
                            .size(13)
                            .color(palette::TEXT_SECONDARY),
                    ]
                    .spacing(12)
                    .align_y(Vertical::Center),
                ]
                .spacing(12),
            )
            .padding(24)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        )
        .padding([24, 28])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    if merged.is_empty() {
        let mut card_col = column![
            icons::heart(26.0, palette::TEXT_MUTED),
            text("Избранное пока пусто")
                .size(20)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
            text("Нажмите на сердце у любого трека — он сохранится здесь навсегда, даже без аккаунта. Также вы можете подключить YouTube Music в Настройках.")
                .size(13)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(10);

        if !state.auth_status.has_library_cookies() {
            card_col = card_col.push(
                button(
                    text("Подключить YouTube Music")
                        .size(12)
                        .font(typo::FONT_SEMIBOLD),
                )
                .padding([9, 18])
                .style(theme::hero_primary_pill)
                .on_press(Message::Navigate(Route::Settings)),
            );
        } else {
            card_col = card_col.push(
                button(text("Обновить избранное").size(12).font(typo::FONT_MEDIUM))
                    .padding([8, 16])
                    .style(theme::glass_pill_button)
                    .on_press(Message::RefreshLibrary),
            );
        }

        return container(
            container(card_col)
                .padding(24)
                .width(Length::Fill)
                .style(theme::glass_card_container(accent)),
        )
        .padding([24, 28])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    let subtitle = if state.auth_status.has_library_cookies() {
        format!("{} треков · локальные и YouTube Music", merged.len())
    } else {
        format!("{} треков · сохранено локально", merged.len())
    };
    let cover_url = state
        .liked_songs
        .as_ref()
        .and_then(|p| p.best_thumbnail_url())
        .or_else(|| merged.first().and_then(|t| t.best_thumbnail_url()))
        .map(str::to_owned);

    render_owned_track_collection(
        state,
        "ИЗБРАННОЕ",
        "Любимые треки",
        subtitle,
        cover_url.as_deref(),
        &merged,
    )
}

fn render_owned_track_collection<'a>(
    state: &'a AppState,
    eyebrow: &'a str,
    title: &'a str,
    subtitle: String,
    cover_url: Option<&str>,
    tracks: &[Track],
) -> Element<'a, Message> {
    let accent = state.accent_color();
    let meta = column![
        text(eyebrow)
            .size(10)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::accent_bright(accent)),
        text(title)
            .size(28)
            .font(typo::FONT_BOLD)
            .color(palette::WHITE),
        text(subtitle).size(12).color(palette::TEXT_SECONDARY),
        row![
            button(
                row![
                    icons::play(13.0, palette::BG_BASE),
                    text("Слушать").size(13).font(typo::FONT_SEMIBOLD),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .padding([9, 20])
            .style(theme::hero_primary_pill)
            .on_press_maybe((!tracks.is_empty()).then_some(
                Message::PlayActiveCollection {
                    start_index: 0,
                    shuffle: false,
                }
            )),
            button(
                row![
                    icons::shuffle(13.0, palette::TEXT_PRIMARY),
                    text("Перемешать").size(12).font(typo::FONT_MEDIUM),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .padding([9, 16])
            .style(theme::glass_pill_button)
            .on_press_maybe((!tracks.is_empty()).then_some(
                Message::PlayActiveCollection {
                    start_index: 0,
                    shuffle: true,
                }
            )),
            button(
                row![
                    icons::list_plus(14.0, palette::TEXT_SECONDARY),
                    text("В очередь").size(12),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([9, 14])
            .style(theme::ghost_button)
            .on_press_maybe((!tracks.is_empty()).then_some(Message::AddActiveCollectionToQueue)),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
    ]
    .spacing(8);

    let header = container(
        row![cover_art(&state.image_cache, cover_url, 148.0, 14.0), meta,]
            .spacing(22)
            .align_y(Vertical::Center),
    )
    .padding(20)
    .width(Length::Fill)
    .style(theme::glass_card_container(accent));

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let mut track_list = column![].spacing(4).width(Length::Fill);
    for (idx, track) in tracks.iter().take(state.visible_track_limit).enumerate() {
        let is_curr = current_id == Some(track.id.as_str());
        track_list = track_list.push(nover_track_row(
            state,
            track,
            is_curr,
            true,
            Message::PlayActiveCollection {
                start_index: idx,
                shuffle: false,
            },
        ));
    }
    if tracks.len() > state.visible_track_limit {
        track_list = track_list.push(
            container(
                button(
                    text(format!(
                        "Показать ещё ({} из {})",
                        state.visible_track_limit,
                        tracks.len()
                    ))
                    .size(12)
                    .font(typo::FONT_MEDIUM),
                )
                .padding([9, 18])
                .style(theme::glass_pill_button)
                .on_press(Message::ShowMoreTracks),
            )
            .padding([12, 0]),
        );
    }

    scrollable(
        container(column![header, track_list].spacing(20).width(Length::Fill))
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

#[allow(clippy::too_many_arguments)]
fn render_track_collection<'a>(
    state: &'a AppState,
    eyebrow: &'a str,
    title: &'a str,
    subtitle: String,
    description: Option<&'a str>,
    cover_url: Option<&'a str>,
    tracks: &'a [Track],
    extra_section: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let accent = state.accent_color();
    let mut meta = column![
        text(eyebrow)
            .size(10)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::accent_bright(accent)),
        text(title)
            .size(28)
            .font(typo::FONT_BOLD)
            .color(palette::WHITE),
        text(subtitle).size(12).color(palette::TEXT_SECONDARY),
    ]
    .spacing(6);

    if let Some(desc) = description
        && !desc.trim().is_empty()
    {
        let short = if desc.chars().count() > 160 {
            let cut: String = desc.chars().take(159).collect();
            format!("{}…", cut.trim_end())
        } else {
            desc.to_owned()
        };
        meta = meta.push(text(short).size(12).color(palette::TEXT_MUTED));
    }

    let action_bar = row![
        button(
            row![
                icons::play(13.0, palette::BG_BASE),
                text("Слушать").size(13).font(typo::FONT_SEMIBOLD),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([9, 20])
        .style(theme::hero_primary_pill)
        .on_press_maybe(
            (!tracks.is_empty()).then_some(Message::PlayActiveCollection {
                start_index: 0,
                shuffle: false,
            })
        ),
        button(
            row![
                icons::shuffle(13.0, palette::TEXT_PRIMARY),
                text("Перемешать").size(12).font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([9, 16])
        .style(theme::glass_pill_button)
        .on_press_maybe(
            (!tracks.is_empty()).then_some(Message::PlayActiveCollection {
                start_index: 0,
                shuffle: true,
            })
        ),
        button(
            row![
                icons::list_plus(14.0, palette::TEXT_SECONDARY),
                text("В очередь").size(12),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([9, 14])
        .style(theme::ghost_button)
        .on_press_maybe((!tracks.is_empty()).then_some(Message::AddActiveCollectionToQueue)),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    meta = meta.push(action_bar);

    let header = container(
        row![cover_art(&state.image_cache, cover_url, 148.0, 14.0), meta,]
            .spacing(22)
            .align_y(Vertical::Center),
    )
    .padding(20)
    .width(Length::Fill)
    .style(theme::glass_card_container(accent));

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let mut track_list = column![].spacing(4).width(Length::Fill);

    if tracks.is_empty() {
        track_list = track_list.push(
            text("Треки не найдены.")
                .size(13)
                .color(palette::TEXT_MUTED),
        );
    } else {
        for (idx, track) in tracks.iter().take(state.visible_track_limit).enumerate() {
            let is_curr = current_id == Some(track.id.as_str());
            track_list = track_list.push(nover_track_row(
                state,
                track,
                is_curr,
                true,
                Message::PlayActiveCollection {
                    start_index: idx,
                    shuffle: false,
                },
            ));
        }
        if tracks.len() > state.visible_track_limit {
            track_list = track_list.push(
                container(
                    button(
                        text(format!(
                            "Показать ещё ({} из {})",
                            state.visible_track_limit,
                            tracks.len()
                        ))
                        .size(12)
                        .font(typo::FONT_MEDIUM),
                    )
                    .padding([9, 18])
                    .style(theme::glass_pill_button)
                    .on_press(Message::ShowMoreTracks),
                )
                .padding([12, 0]),
            );
        }
    }

    let mut page = column![header, track_list].spacing(20).width(Length::Fill);

    if let Some(extra) = extra_section {
        page = page.push(rule::horizontal(1).style(theme::hairline_rule));
        page = page.push(extra);
    }

    scrollable(
        container(page)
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
