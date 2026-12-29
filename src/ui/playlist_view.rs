use iced::alignment::Vertical;
use iced::widget::{button, column, container, row, rule, scrollable, space, text_input};
use iced::{Element, Length, Padding};

use crate::app::i18n::{self, t};
use crate::app::message::{Message, Route};
use crate::app::state::{AppState, DetailContent};
use crate::app::theme::{self, layout, typo};
use crate::app::update::{filter_collection_tracks, merged_liked_tracks};
use crate::storage::config::Language;
use crate::ui::animated_controls::animated_fade_slide_shrink;
use crate::ui::components::{cover_art, loading_dots_indicator, media_card, nover_track_row};
use crate::ui::icons;
use crate::ui::smooth_scroll::{
    ScrollAxis, motion_text as text, smooth_scroll, smooth_scroll_axis,
};
use crate::ytm::models::Track;

/// Inline live filter bar rendered above playlist / album / Liked Songs track lists.
fn playlist_filter_bar<'a>(
    state: &'a AppState,
    total_count: usize,
    matched_count: usize,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let has_query = !state.playlist_search_query.trim().is_empty();

    let input = text_input(
        t(lang, "Найти трек в списке…", "Filter tracks…"),
        &state.playlist_search_query,
    )
    .on_input(Message::PlaylistSearchChanged)
    .padding([6, 4])
    .size(12)
    .style(theme::search_pill_input)
    .width(Length::Fill);

    let mut inner = row![icons::search(13.0, tk.subtle), input]
        .spacing(8)
        .align_y(Vertical::Center);

    if has_query {
        let count_str = match lang {
            Language::Ru => format!("{matched_count} из {total_count}"),
            Language::En => format!("{matched_count} of {total_count}"),
        };
        inner = inner
            .push(
                text(count_str)
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(tk.subtle),
            )
            .push(
                button(icons::x(12.0, tk.muted))
                    .padding([3, 5])
                    .style(theme::ghost_button)
                    .on_press(Message::ClearPlaylistSearch),
            );
    }

    container(inner)
        .padding([0, 12])
        .height(Length::Fixed(34.0))
        .width(Length::Fill)
        .max_width(340.0)
        .align_y(Vertical::Center)
        .style(theme::subtle_surface_strip)
        .into()
}

/// Detail view for linked (YTM / SoundCloud / Spotify) and local playlists with live search.
pub fn synced_view<'a>(state: &'a AppState, id: &str) -> Element<'a, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();
    let Some(pl) = state.playlists.get(id) else {
        return container(
            text(t(
                lang,
                "Этот плейлист больше не существует.",
                "This playlist no longer exists.",
            ))
            .size(13)
            .color(tk.muted),
        )
        .padding(Padding::new(layout::PAGE_PAD_X))
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    let is_local = !pl.origin.is_remote();
    let syncing = state.playlist_ui.syncing_id.as_deref() == Some(pl.id.as_str());
    let tracks: &[Track] = &pl.tracks;

    let mut subtitle_parts = vec![
        pl.origin.badge().to_owned(),
        i18n::tracks_count(lang, tracks.len()),
    ];
    if syncing {
        subtitle_parts.push(if state.playlist_ui.stage.is_empty() {
            t(lang, "Синхронизация…", "Syncing…").to_owned()
        } else {
            state.playlist_ui.stage.clone()
        });
    } else if let Some(ts) = pl.last_synced_at {
        subtitle_parts.push(format!(
            "{} {}",
            t(lang, "обновлён", "updated"),
            i18n::relative_time(lang, ts, crate::playlists::store::now_unix_secs())
        ));
    }

    let meta = column![
        text(&pl.name).size(28).font(typo::bold()).color(tk.text),
        text(subtitle_parts.join(" · ")).size(12).color(tk.muted),
    ]
    .spacing(6);

    let mut actions = row![
        button(
            row![
                icons::play(13.0, tk.on_accent),
                text(t(lang, "Слушать", "Listen"))
                    .size(13)
                    .font(typo::semibold()),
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
                icons::shuffle(13.0, tk.text),
                text(t(lang, "Перемешать", "Shuffle"))
                    .size(12)
                    .font(typo::medium()),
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
                button(
                    text(t(lang, "Отменить", "Cancel"))
                        .size(12)
                        .font(typo::medium()),
                )
                .padding([9, 14])
                .style(theme::glass_pill_button)
                .on_press(Message::CancelPlaylistImport),
            );
        } else {
            let sync_enabled = !state.playlist_ui.importing;
            actions = actions.push(
                button(icons::refresh_cw(
                    15.0,
                    if sync_enabled { tk.text } else { tk.subtle },
                ))
                .padding(9)
                .style(theme::ghost_button)
                .on_press_maybe(sync_enabled.then(|| Message::SyncPlaylist(pl.id.clone()))),
            );
        }
    }
    actions = actions.push(
        button(icons::trash_2(15.0, tk.subtle))
            .padding(9)
            .style(theme::ghost_button)
            .on_press(Message::DeletePlaylist(pl.id.clone())),
    );

    let header = container(
        row![
            cover_art(&state.image_cache, pl.cover_url.as_deref(), 164.0, 12.0),
            column![meta, actions].spacing(18),
        ]
        .spacing(24)
        .align_y(Vertical::Center),
    )
    .padding(Padding {
        top: 24.0,
        right: layout::PAGE_PAD_X,
        bottom: 20.0,
        left: layout::PAGE_PAD_X,
    })
    .width(Length::Fill)
    .style(theme::collection_header_wash(accent));

    let filtered = filter_collection_tracks(tracks, &state.playlist_search_query);
    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let mut list = column![].spacing(3).width(Length::Fill);

    if tracks.is_empty() {
        list = list.push(
            container(
                text(if is_local {
                    t(
                        lang,
                        "Плейлист пока пуст. Добавьте треки через ••• на любом треке.",
                        "This playlist is empty. Add tracks via the ••• menu on any track.",
                    )
                } else {
                    t(
                        lang,
                        "Доступные треки не найдены.",
                        "No playable tracks found.",
                    )
                })
                .size(13)
                .color(tk.subtle),
            )
            .padding([12, 4]),
        );
    } else {
        list = list.push(
            container(playlist_filter_bar(state, tracks.len(), filtered.len())).padding(Padding {
                top: 0.0,
                right: 0.0,
                bottom: 8.0,
                left: 0.0,
            }),
        );

        if filtered.is_empty() {
            list = list.push(empty_filter_notice(lang, &state.playlist_search_query));
        } else {
            for track in filtered.iter().take(state.visible_track_limit) {
                let is_curr = current_id == Some(track.id.as_str());
                let orig_idx = tracks.iter().position(|t| t.id == track.id);
                let play_row = nover_track_row(
                    state,
                    track,
                    is_curr,
                    true,
                    Message::PlayFilteredCollectionTrack {
                        track_id: track.id.clone(),
                    },
                );
                if let Some(rm_idx) = orig_idx {
                    list = list.push(
                        row![
                            play_row,
                            button(icons::x(14.0, tk.subtle))
                                .padding(6)
                                .style(theme::ghost_button)
                                .on_press(Message::RemoveTrackFromPlaylist {
                                    playlist_id: pl.id.clone(),
                                    index: rm_idx,
                                }),
                        ]
                        .spacing(4)
                        .align_y(Vertical::Center),
                    );
                } else {
                    list = list.push(play_row);
                }
            }

            if filtered.len() > state.visible_track_limit {
                list = list.push(show_more_button(
                    lang,
                    state.visible_track_limit,
                    filtered.len(),
                ));
            }
        }
    }

    let mut body = column![list].spacing(20).width(Length::Fill);

    if !pl.unresolved_tracks.is_empty() {
        let unresolved_heading = match lang {
            Language::Ru => format!("Не найдено треков: {}", pl.unresolved_tracks.len()),
            Language::En => format!("Unmatched tracks: {}", pl.unresolved_tracks.len()),
        };
        let mut unresolved_col = column![
            row![
                icons::alert(13.0, tk.warning),
                text(unresolved_heading)
                    .size(12)
                    .font(typo::medium())
                    .color(tk.warning),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        ]
        .spacing(4);

        for item in pl.unresolved_tracks.iter().take(20) {
            unresolved_col = unresolved_col.push(text(item).size(11).color(tk.subtle));
        }
        body = body.push(
            container(unresolved_col)
                .padding(14)
                .width(Length::Fill)
                .style(theme::subtle_surface_strip),
        );
    }

    let reveal_t = if state.config.appearance.reduce_animations {
        1.0
    } else {
        state.anim.detail_reveal.progress(state.anim.now)
    };
    let page = column![
        header,
        container(animated_fade_slide_shrink(reveal_t, 10.0, body))
            .padding(Padding {
                top: 4.0,
                right: layout::PAGE_PAD_X,
                bottom: layout::PAGE_PAD_BOTTOM,
                left: layout::PAGE_PAD_X,
            })
            .width(Length::Fill),
    ]
    .width(Length::Fill);

    smooth_scroll(scrollable(page).height(Length::Fill).width(Length::Fill))
}

/// Unified detail view for Playlists, Albums, Artist pages, and Liked Songs.
pub fn view(state: &AppState) -> Element<'_, Message> {
    if matches!(state.route, Route::LikedSongs) {
        return liked_songs_view(state);
    }

    let tk = state.tokens;
    let lang = state.lang();

    if state.detail_loading {
        let heading = match &state.route {
            Route::Playlist { title, .. } | Route::Album { title, .. } => title.as_str(),
            Route::Artist { name, .. } => name.as_str(),
            _ => t(lang, "Загрузка", "Loading"),
        };
        return container(
            column![
                text(heading).size(26).font(typo::bold()).color(tk.text),
                row![
                    loading_dots_indicator(state.anim.time, tk.muted, 4.0),
                    text(t(lang, "Загружаем треки…", "Loading tracks…"))
                        .size(13)
                        .color(tk.muted),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            ]
            .spacing(12),
        )
        .padding([28, 32])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    let Some(detail) = &state.detail_content else {
        return container(
            text(t(
                lang,
                "Выберите плейлист, альбом или артиста.",
                "Select a playlist, album, or artist.",
            ))
            .size(13)
            .color(tk.muted),
        )
        .padding([28, 34])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    let accent = tk.accent;

    match detail {
        DetailContent::Playlist(pl) => {
            let subtitle = match (&pl.author, pl.track_count) {
                (Some(author), Some(count)) => {
                    format!("{author} · {}", i18n::tracks_count(lang, count as usize))
                }
                (Some(author), None) => author.clone(),
                (None, Some(count)) => i18n::tracks_count(lang, count as usize),
                (None, None) => i18n::tracks_count(lang, pl.tracks.len()),
            };
            render_track_collection(
                state,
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
                    "{} · {year} · {}",
                    album.artist_display(),
                    i18n::tracks_count(lang, album.tracks.len())
                ),
                None => format!(
                    "{} · {}",
                    album.artist_display(),
                    i18n::tracks_count(lang, album.tracks.len())
                ),
            };
            render_track_collection(
                state,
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
                .unwrap_or_else(|| t(lang, "Исполнитель", "Artist").to_owned());

            let extra_albums: Option<Element<'_, Message>> = if detail.albums.is_empty() {
                None
            } else {
                let mut cards = row![].spacing(14);
                for album in &detail.albums {
                    let sub = album
                        .year
                        .map(|y| y.to_string())
                        .unwrap_or_else(|| t(lang, "Альбом", "Album").to_owned());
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
                        text(t(lang, "Дискография", "Discography"))
                            .size(17)
                            .font(typo::semibold())
                            .color(tk.text),
                        smooth_scroll_axis(
                            scrollable(cards)
                                .direction(scrollable::Direction::Horizontal(
                                    scrollable::Scrollbar::new().width(4).scroller_width(4),
                                ))
                                .width(Length::Fill),
                            ScrollAxis::Horizontal,
                        ),
                    ]
                    .spacing(12)
                    .into(),
                )
            };

            render_track_collection(
                state,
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
    let tk = state.tokens;
    let lang = state.lang();
    let merged = merged_liked_tracks(state);

    if state.liked_loading && merged.is_empty() {
        return container(
            column![
                text(t(lang, "Избранное", "Liked Songs"))
                    .size(26)
                    .font(typo::bold())
                    .color(tk.text),
                row![
                    loading_dots_indicator(state.anim.time, tk.muted, 4.0),
                    text(t(lang, "Загружаем любимые треки…", "Loading liked songs…",))
                        .size(13)
                        .color(tk.muted),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            ]
            .spacing(12),
        )
        .padding([28, 32])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    if merged.is_empty() {
        let mut empty_col = column![
            icons::heart(26.0, tk.subtle),
            text(t(lang, "Избранное пока пусто", "No liked songs yet"))
                .size(20)
                .font(typo::bold())
                .color(tk.text),
            text(t(
                lang,
                "Нажмите на сердце у любого трека — при входе в Google он сразу добавится в YouTube Music.",
                "Like any track — when signed in with Google, it syncs directly to YouTube Music.",
            ))
            .size(13)
            .color(tk.muted),
        ]
        .spacing(10);

        if !state.auth_status.has_library_cookies() {
            empty_col = empty_col.push(
                button(
                    text(t(lang, "Подключить YouTube Music", "Connect YouTube Music"))
                        .size(12)
                        .font(typo::semibold()),
                )
                .padding([9, 18])
                .style(theme::hero_primary_pill)
                .on_press(Message::Navigate(Route::Settings)),
            );
        } else {
            empty_col = empty_col.push(
                button(
                    text(t(lang, "Обновить", "Refresh"))
                        .size(12)
                        .font(typo::medium()),
                )
                .padding([8, 16])
                .style(theme::glass_pill_button)
                .on_press(Message::RefreshLibrary),
            );
        }

        return container(empty_col)
            .padding([36, 36])
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }

    let subtitle = if state.auth_status.is_authenticated() {
        format!(
            "{} · {}",
            i18n::tracks_count(lang, merged.len()),
            t(
                lang,
                "синхронизировано с YouTube Music",
                "synced with YouTube Music",
            )
        )
    } else {
        format!(
            "{} · {}",
            i18n::tracks_count(lang, merged.len()),
            t(lang, "сохранено локально", "saved locally")
        )
    };
    let cover_url = state
        .liked_songs
        .as_ref()
        .and_then(|p| p.best_thumbnail_url())
        .or_else(|| merged.first().and_then(|t| t.best_thumbnail_url()))
        .map(str::to_owned);

    render_track_collection(
        state,
        t(lang, "Избранное", "Liked Songs"),
        subtitle,
        None,
        cover_url.as_deref(),
        &merged,
        None,
    )
}

fn render_track_collection<'a>(
    state: &'a AppState,
    title: &'a str,
    subtitle: String,
    description: Option<&'a str>,
    cover_url: Option<&str>,
    tracks: &[Track],
    extra_section: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();
    let mut meta = column![
        text(title).size(28).font(typo::bold()).color(tk.text),
        text(subtitle).size(12).color(tk.muted),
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
        meta = meta.push(text(short).size(12).color(tk.subtle));
    }

    let action_bar = row![
        button(
            row![
                icons::play(13.0, tk.on_accent),
                text(t(lang, "Слушать", "Listen"))
                    .size(13)
                    .font(typo::semibold()),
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
                icons::shuffle(13.0, tk.text),
                text(t(lang, "Перемешать", "Shuffle"))
                    .size(12)
                    .font(typo::medium()),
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
                icons::list_plus(14.0, tk.muted),
                text(t(lang, "В очередь", "Add to queue")).size(12),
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

    meta = meta.push(space::vertical().height(Length::Fixed(6.0)));
    meta = meta.push(action_bar);

    let header = container(
        row![cover_art(&state.image_cache, cover_url, 164.0, 12.0), meta,]
            .spacing(24)
            .align_y(Vertical::Center),
    )
    .padding(Padding {
        top: 24.0,
        right: layout::PAGE_PAD_X,
        bottom: 20.0,
        left: layout::PAGE_PAD_X,
    })
    .width(Length::Fill)
    .style(theme::collection_header_wash(accent));

    let filtered = filter_collection_tracks(tracks, &state.playlist_search_query);
    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let mut track_list = column![].spacing(3).width(Length::Fill);

    if tracks.is_empty() {
        track_list = track_list.push(
            text(t(lang, "Треки не найдены.", "No tracks found."))
                .size(13)
                .color(tk.subtle),
        );
    } else {
        track_list = track_list.push(
            container(playlist_filter_bar(state, tracks.len(), filtered.len())).padding(Padding {
                top: 0.0,
                right: 0.0,
                bottom: 8.0,
                left: 0.0,
            }),
        );

        if filtered.is_empty() {
            track_list = track_list.push(empty_filter_notice(lang, &state.playlist_search_query));
        } else {
            for track in filtered.iter().take(state.visible_track_limit) {
                let is_curr = current_id == Some(track.id.as_str());
                track_list = track_list.push(nover_track_row(
                    state,
                    track,
                    is_curr,
                    true,
                    Message::PlayFilteredCollectionTrack {
                        track_id: track.id.clone(),
                    },
                ));
            }
            if filtered.len() > state.visible_track_limit {
                track_list = track_list.push(show_more_button(
                    lang,
                    state.visible_track_limit,
                    filtered.len(),
                ));
            }
        }
    }

    let mut body = column![track_list].spacing(20).width(Length::Fill);

    if let Some(extra) = extra_section {
        body = body.push(rule::horizontal(1).style(theme::hairline_rule));
        body = body.push(extra);
    }

    let reveal_t = if state.config.appearance.reduce_animations {
        1.0
    } else {
        state.anim.detail_reveal.progress(state.anim.now)
    };
    let page = column![
        header,
        container(animated_fade_slide_shrink(reveal_t, 10.0, body))
            .padding(Padding {
                top: 4.0,
                right: layout::PAGE_PAD_X,
                bottom: layout::PAGE_PAD_BOTTOM,
                left: layout::PAGE_PAD_X,
            })
            .width(Length::Fill),
    ]
    .width(Length::Fill);

    smooth_scroll(scrollable(page).height(Length::Fill).width(Length::Fill))
}

fn empty_filter_notice<'a>(lang: Language, query: &str) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let msg = match lang {
        Language::Ru => format!("По запросу «{}» ничего не найдено", query.trim()),
        Language::En => format!("No tracks match \"{}\"", query.trim()),
    };
    row![
        text(msg).size(13).color(tk.muted),
        space::horizontal(),
        button(
            text(t(lang, "Сбросить", "Clear"))
                .size(12)
                .font(typo::medium())
        )
        .padding([5, 12])
        .style(theme::ghost_button)
        .on_press(Message::ClearPlaylistSearch),
    ]
    .padding([12, 4])
    .align_y(Vertical::Center)
    .into()
}

fn show_more_button<'a>(lang: Language, shown: usize, total: usize) -> Element<'a, Message> {
    let label = match lang {
        Language::Ru => format!("Показать ещё ({shown} из {total})"),
        Language::En => format!("Show more ({shown} of {total})"),
    };
    container(
        button(text(label).size(12).font(typo::medium()))
            .padding([8, 16])
            .style(theme::glass_pill_button)
            .on_press(Message::ShowMoreTracks),
    )
    .padding([12, 0])
    .into()
}
