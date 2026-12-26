use iced::alignment::Vertical;
use iced::widget::{button, column, container, row, rule, scrollable, space, text};
use iced::{Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::{AppState, DetailContent};
use crate::app::theme::{self, layout, palette, typo};
use crate::playlists::store::relative_time;
use crate::ui::components::{cover_art, media_card, track_row};
use crate::ui::icons;
use crate::ytm::models::Track;

/// Detail view for linked (YTM / SoundCloud / Spotify) and local playlists with a Sync button.
pub fn synced_view<'a>(state: &'a AppState, id: &str) -> Element<'a, Message> {
    let Some(pl) = state.playlists.get(id) else {
        return container(
            text("This playlist no longer exists.")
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
            .color(palette::TEXT_SECONDARY),
    )
    .padding([2, 8])
    .style(theme::status_badge(
        palette::BG_ELEVATED,
        palette::BORDER_SUBTLE,
    ));

    let sync_status: Element<'_, Message> = if syncing {
        text(if state.playlist_ui.stage.is_empty() {
            "Syncing...".to_owned()
        } else {
            state.playlist_ui.stage.clone()
        })
        .size(11)
        .font(typo::FONT_MONO)
        .color(palette::ACCENT)
        .into()
    } else if let Some(ts) = pl.last_synced_at {
        text(format!(
            "Synced {}",
            relative_time(ts, crate::playlists::store::now_unix_secs())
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
            text(format!("{} tracks", tracks.len()))
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        text(&pl.name)
            .size(24)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::TEXT_PRIMARY),
        sync_status,
    ]
    .spacing(6);

    let mut actions = row![
        button(
            row![
                icons::play(13.0, palette::BG_BASE),
                text("Play All").size(13).font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([8, 18])
        .style(theme::accent_button)
        .on_press_maybe(
            (!tracks.is_empty()).then_some(Message::PlayActiveCollection {
                start_index: 0,
                shuffle: false,
            })
        ),
        button(
            row![
                icons::shuffle(13.0, palette::TEXT_PRIMARY),
                text("Shuffle").size(12).font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([8, 14])
        .style(theme::secondary_button)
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
                button(text("Cancel Sync").size(12).font(typo::FONT_MEDIUM))
                    .padding([8, 12])
                    .style(theme::secondary_button)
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
                .style(theme::secondary_button)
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

    let header = row![
        cover_art(
            &state.image_cache,
            pl.cover_url.as_deref(),
            140.0,
            layout::RADIUS_MD
        ),
        column![meta, actions].spacing(16),
    ]
    .spacing(22)
    .align_y(Vertical::Center);

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let mut list = column![].spacing(4).width(Length::Fill);
    if tracks.is_empty() {
        list = list.push(
            text(if is_local {
                "Empty playlist. Use \"Save to playlist\" in the Queue view to add tracks."
            } else {
                "No playable tracks found."
            })
            .size(13)
            .color(palette::TEXT_MUTED),
        );
    } else {
        for (idx, track) in tracks.iter().take(state.visible_track_limit).enumerate() {
            let is_curr = current_id == Some(track.id.as_str());
            let play_row = track_row(
                idx,
                track,
                is_curr,
                &state.image_cache,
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
                            "Show more tracks (showing {} of {})",
                            state.visible_track_limit,
                            tracks.len()
                        ))
                        .size(12)
                        .font(typo::FONT_MEDIUM),
                    )
                    .padding([9, 16])
                    .style(theme::secondary_button)
                    .on_press(Message::ShowMoreTracks),
                )
                .padding([12, 0]),
            );
        }
    }

    let mut page = column![
        header,
        rule::horizontal(1).style(theme::hairline_rule),
        list
    ]
    .spacing(20)
    .width(Length::Fill);

    if !pl.unresolved_tracks.is_empty() {
        let mut unresolved_col = column![
            row![
                icons::alert(13.0, palette::WARNING),
                text(format!(
                    "{} unresolved track{} (below match confidence threshold)",
                    pl.unresolved_tracks.len(),
                    if pl.unresolved_tracks.len() == 1 {
                        ""
                    } else {
                        "s"
                    }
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
                .style(theme::card_container),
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

/// Unified detail view for Playlists, Albums, Artist pages, and Liked Songs.
pub fn view(state: &AppState) -> Element<'_, Message> {
    if matches!(state.route, Route::LikedSongs) {
        return liked_songs_view(state);
    }

    if state.detail_loading {
        let heading = match &state.route {
            Route::Playlist { title, .. } | Route::Album { title, .. } => title.as_str(),
            Route::Artist { name, .. } => name.as_str(),
            _ => "Loading",
        };
        return container(
            column![
                text(heading).size(24).color(palette::TEXT_PRIMARY),
                text("Loading tracks...")
                    .size(13)
                    .color(palette::TEXT_SECONDARY),
            ]
            .spacing(8),
        )
        .padding([28, 34])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    let Some(detail) = &state.detail_content else {
        return container(
            text("Select a playlist, album, or artist to view tracks.")
                .size(13)
                .color(palette::TEXT_SECONDARY),
        )
        .padding([28, 34])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    match detail {
        DetailContent::Playlist(pl) => {
            let subtitle = match (&pl.author, pl.track_count) {
                (Some(author), Some(count)) => format!("{author} · {count} tracks"),
                (Some(author), None) => author.clone(),
                (None, Some(count)) => format!("{count} tracks"),
                (None, None) => format!("{} tracks", pl.tracks.len()),
            };
            render_track_collection(
                state,
                "PLAYLIST",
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
                    "{} · {year} · {} tracks",
                    album.artist_display(),
                    album.tracks.len()
                ),
                None => format!("{} · {} tracks", album.artist_display(), album.tracks.len()),
            };
            render_track_collection(
                state,
                "ALBUM",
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
                .unwrap_or_else(|| "Artist".to_owned());

            let extra_albums: Option<Element<'_, Message>> = if detail.albums.is_empty() {
                None
            } else {
                let mut cards = row![].spacing(12);
                for album in &detail.albums {
                    let sub = album
                        .year
                        .map(|y| y.to_string())
                        .unwrap_or_else(|| "Album".to_owned());
                    cards = cards.push(media_card(
                        album.title.clone(),
                        sub,
                        album.best_thumbnail_url(),
                        &state.image_cache,
                        Message::OpenAlbum {
                            id: album.id.clone(),
                            title: album.title.clone(),
                        },
                    ));
                }
                Some(
                    column![
                        text("Discography").size(16).color(palette::TEXT_PRIMARY),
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
                "ARTIST",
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
    if !state.auth_status.has_library_cookies() {
        return container(
            column![
                text("Liked Songs").size(24).color(palette::TEXT_PRIMARY),
                text("Import your YouTube Music browser cookies in Settings to load your Liked Songs.")
                    .size(13)
                    .color(palette::TEXT_SECONDARY),
                button(text("Open Settings").size(12))
                    .padding([8, 14])
                    .style(theme::secondary_button)
                    .on_press(Message::Navigate(Route::Settings)),
            ]
            .spacing(12),
        )
        .padding([28, 34])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    if state.liked_loading && state.liked_songs.is_none() {
        return container(
            column![
                text("Liked Songs").size(24).color(palette::TEXT_PRIMARY),
                text("Loading Liked Songs...")
                    .size(13)
                    .color(palette::TEXT_SECONDARY),
            ]
            .spacing(8),
        )
        .padding([28, 34])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }

    let Some(pl) = &state.liked_songs else {
        return container(
            column![
                text("Liked Songs").size(24).color(palette::TEXT_PRIMARY),
                button(text("Reload Liked Songs").size(12))
                    .padding([8, 14])
                    .style(theme::secondary_button)
                    .on_press(Message::RefreshLibrary),
            ]
            .spacing(12),
        )
        .padding([28, 34])
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    let subtitle = format!("{} tracks", pl.tracks.len());
    render_track_collection(
        state,
        "LIKED SONGS",
        &pl.title,
        subtitle,
        None,
        pl.best_thumbnail_url(),
        &pl.tracks,
        None,
    )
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
    let mut meta = column![
        text(eyebrow)
            .size(11)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_MUTED),
        text(title)
            .size(24)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::TEXT_PRIMARY),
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
                text("Play All").size(13).font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([8, 18])
        .style(theme::accent_button)
        .on_press_maybe(
            (!tracks.is_empty()).then_some(Message::PlayActiveCollection {
                start_index: 0,
                shuffle: false,
            })
        ),
        button(
            row![
                icons::shuffle(13.0, palette::TEXT_PRIMARY),
                text("Shuffle").size(12).font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([8, 14])
        .style(theme::secondary_button)
        .on_press_maybe(
            (!tracks.is_empty()).then_some(Message::PlayActiveCollection {
                start_index: 0,
                shuffle: true,
            })
        ),
        button(
            row![
                icons::plus(13.0, palette::TEXT_SECONDARY),
                text("Add to Queue").size(12),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([8, 14])
        .style(theme::ghost_button)
        .on_press_maybe((!tracks.is_empty()).then_some(Message::AddActiveCollectionToQueue)),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    meta = meta.push(action_bar);

    let header = row![
        cover_art(&state.image_cache, cover_url, 140.0, layout::RADIUS_MD),
        meta,
    ]
    .spacing(22)
    .align_y(Vertical::Center);

    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
    let mut track_list = column![].spacing(4).width(Length::Fill);

    if tracks.is_empty() {
        track_list = track_list.push(
            text("No playable tracks found.")
                .size(13)
                .color(palette::TEXT_MUTED),
        );
    } else {
        for (idx, track) in tracks.iter().take(state.visible_track_limit).enumerate() {
            let is_curr = current_id == Some(track.id.as_str());
            track_list = track_list.push(track_row(
                idx,
                track,
                is_curr,
                &state.image_cache,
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
                            "Show more tracks (showing {} of {})",
                            state.visible_track_limit,
                            tracks.len()
                        ))
                        .size(12)
                        .font(typo::FONT_MEDIUM),
                    )
                    .padding([9, 16])
                    .style(theme::secondary_button)
                    .on_press(Message::ShowMoreTracks),
                )
                .padding([12, 0]),
            );
        }
    }

    let mut page = column![
        header,
        rule::horizontal(1).style(theme::hairline_rule),
        track_list,
    ]
    .spacing(20)
    .width(Length::Fill);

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
