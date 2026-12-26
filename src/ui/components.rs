use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, image, row, scrollable, space, text, text_input};
use iced::{ContentFit, Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::{AppState, Toast};
use crate::app::theme::{self, layout, palette, typo};
use crate::storage::image_cache::ImageCache;
use crate::ui::icons;
use crate::ytm::models::{HomeItem, Track};

/// Square album-art placeholder skeleton box rendered while cover art is loading asynchronously.
pub fn cover_skeleton<'a>(size: f32) -> Element<'a, Message> {
    container(icons::music_note(size * 0.36, palette::TEXT_MUTED))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(theme::cover_placeholder)
        .into()
}

/// Renders cached rounded cover art immediately if in L1 RAM, or a clean obsidian skeleton.
pub fn cover_art<'a>(
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    radius: f32,
) -> Element<'a, Message> {
    if let Some(u) = url
        && let Some(handle) = cache.peek(u)
    {
        return image(handle)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .into();
    }
    cover_skeleton(size)
}

/// Truncates display strings gracefully by char count so long titles keep tables crisp.
pub fn truncate_text(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Reusable single-track row with cover art, title, artist, album, duration, and quick queue actions.
pub fn track_row<'a>(
    index: usize,
    track: &'a Track,
    is_current: bool,
    cache: &ImageCache,
    on_play: Message,
) -> Element<'a, Message> {
    let idx_label: Element<'_, Message> = if is_current {
        icons::play(11.0, palette::ACCENT).into()
    } else {
        text(format!("{:>2}", index + 1))
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED)
            .into()
    };

    let title_color = if is_current {
        palette::ACCENT
    } else {
        palette::TEXT_PRIMARY
    };

    let album_str = track
        .album
        .as_ref()
        .map(|a| truncate_text(&a.name, 28))
        .unwrap_or_default();

    let title_col = column![
        text(truncate_text(&track.title, 48))
            .size(13)
            .font(typo::FONT_MEDIUM)
            .color(title_color),
        text(truncate_text(&track.artist_display(), 48))
            .size(12)
            .color(palette::TEXT_SECONDARY),
    ]
    .spacing(2)
    .width(Length::FillPortion(5));

    let main_row = row![
        container(idx_label)
            .width(Length::Fixed(24.0))
            .align_x(Horizontal::Right),
        cover_art(cache, track.best_thumbnail_url(), 40.0, layout::RADIUS_SM),
        title_col,
        container(text(album_str).size(12).color(palette::TEXT_MUTED))
            .width(Length::FillPortion(3)),
        container(
            text(track.format_duration())
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        )
        .width(Length::Fixed(48.0))
        .align_x(Horizontal::Right),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let play_btn = button(main_row)
        .width(Length::Fill)
        .padding([7, 10])
        .style(theme::track_row_button(is_current))
        .on_press(on_play);

    let actions = row![
        button(text("Next").size(11))
            .padding([5, 8])
            .style(theme::ghost_button)
            .on_press(Message::PlayNext(track.clone())),
        button(text("+Q").size(11))
            .padding([5, 8])
            .style(theme::ghost_button)
            .on_press(Message::AddToQueue(track.clone())),
    ]
    .spacing(4)
    .align_y(Vertical::Center);

    row![play_btn, actions]
        .spacing(6)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
}

/// Reusable square media card used for Home shelves, Albums, Artists, and Playlists.
pub fn media_card<'a>(
    title: String,
    subtitle: String,
    cover_url: Option<&str>,
    cache: &ImageCache,
    on_press: Message,
) -> Element<'a, Message> {
    let body = column![
        cover_art(cache, cover_url, 144.0, layout::RADIUS_SM),
        text(truncate_text(&title, 22))
            .size(13)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_PRIMARY),
        text(truncate_text(&subtitle, 24))
            .size(12)
            .color(palette::TEXT_SECONDARY),
    ]
    .spacing(6)
    .width(Length::Fixed(144.0));

    button(body)
        .padding(10)
        .style(theme::card_button)
        .on_press(on_press)
        .into()
}

/// Home / Quick Picks scrollable feed populated from YouTube Music charts and new releases.
pub fn home_view(state: &AppState) -> Element<'_, Message> {
    let header = row![
        column![
            text("Home")
                .size(24)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
            text("Quick Picks, charts, and new releases")
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        space::horizontal(),
        button(text("Refresh").size(12))
            .padding([7, 14])
            .style(theme::secondary_button)
            .on_press(Message::RefreshHome),
    ]
    .align_y(Vertical::Center);

    let mut content = column![header].spacing(24).width(Length::Fill);

    if !state.queue.history.is_empty() {
        let mut recent_cards = row![].spacing(12);
        let mut seen = std::collections::HashSet::new();
        for track in state.queue.history.iter().rev() {
            if seen.insert(track.id.as_str()) {
                recent_cards = recent_cards.push(media_card(
                    track.title.clone(),
                    track.artist_display(),
                    track.best_thumbnail_url(),
                    &state.image_cache,
                    Message::PlayTrack(track.clone()),
                ));
                if seen.len() >= 12 {
                    break;
                }
            }
        }
        content = content.push(
            column![
                text("Recently Played")
                    .size(15)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::TEXT_HEADER),
                scrollable(recent_cards)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(4).scroller_width(4),
                    ))
                    .width(Length::Fill),
            ]
            .spacing(12),
        );
    }

    if state.home_loading && state.home_sections.is_empty() {
        content = content.push(
            text("Loading YouTube Music feed...")
                .size(13)
                .color(palette::TEXT_SECONDARY),
        );
    } else if let Some(err) = &state.home_error {
        content = content.push(
            container(
                column![
                    text("Could not load Home feed")
                        .size(14)
                        .color(palette::DANGER),
                    text(err).size(12).color(palette::TEXT_SECONDARY),
                ]
                .spacing(6),
            )
            .padding(16)
            .width(Length::Fill)
            .style(theme::card_container),
        );
    } else {
        let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());

        for section in &state.home_sections {
            let mut shelf = column![
                text(&section.title)
                    .size(15)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::TEXT_HEADER),
            ]
            .spacing(12);

            // Render track shelves as compact rows and album/playlist shelves as horizontal card rows.
            let is_track_shelf = section
                .items
                .first()
                .is_some_and(|i| matches!(i, HomeItem::Track(_)));

            if is_track_shelf {
                let tracks: Vec<Track> = section
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        HomeItem::Track(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect();

                let mut list = column![].spacing(4);
                for (idx, item) in section.items.iter().enumerate() {
                    if let HomeItem::Track(track) = item {
                        let is_curr = current_id == Some(track.id.as_str());
                        list = list.push(track_row(
                            idx,
                            track,
                            is_curr,
                            &state.image_cache,
                            Message::PlayTrackList {
                                tracks: tracks.clone(),
                                start_index: idx,
                                shuffle: false,
                            },
                        ));
                    }
                }
                shelf = shelf.push(list);
            } else {
                let mut cards = row![].spacing(12);
                for item in &section.items {
                    match item {
                        HomeItem::Album(album) => {
                            let subtitle = match album.year {
                                Some(y) => format!("{} · {y}", album.artist_display()),
                                None => album.artist_display(),
                            };
                            cards = cards.push(media_card(
                                album.title.clone(),
                                subtitle,
                                album.best_thumbnail_url(),
                                &state.image_cache,
                                Message::OpenAlbum {
                                    id: album.id.clone(),
                                    title: album.title.clone(),
                                },
                            ));
                        }
                        HomeItem::Playlist(pl) => {
                            let subtitle =
                                pl.author.clone().unwrap_or_else(|| "Playlist".to_owned());
                            cards = cards.push(media_card(
                                pl.title.clone(),
                                subtitle,
                                pl.best_thumbnail_url(),
                                &state.image_cache,
                                Message::OpenPlaylist {
                                    id: pl.id.clone(),
                                    title: pl.title.clone(),
                                },
                            ));
                        }
                        HomeItem::Track(t) => {
                            cards = cards.push(media_card(
                                t.title.clone(),
                                t.artist_display(),
                                t.best_thumbnail_url(),
                                &state.image_cache,
                                Message::PlayTrack(t.clone()),
                            ));
                        }
                    }
                }
                shelf = shelf.push(
                    scrollable(cards)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(4).scroller_width(4),
                        ))
                        .width(Length::Fill),
                );
            }

            content = content.push(shelf);
        }
    }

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
    .width(Length::Fill)
    .into()
}

/// Authenticated Library view showing saved playlists and saved albums.
pub fn library_view(state: &AppState) -> Element<'_, Message> {
    let header = row![
        column![
            text("Library")
                .size(24)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
            text(state.auth_status.summary())
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        space::horizontal(),
        button(text("Refresh").size(12))
            .padding([7, 14])
            .style(theme::secondary_button)
            .on_press(Message::RefreshLibrary),
    ]
    .align_y(Vertical::Center);

    let mut content = column![header].spacing(22).width(Length::Fill);

    if !state.auth_status.has_library_cookies() {
        content = content.push(
            container(
                column![
                    text("Connect your YouTube Music library")
                        .size(15)
                        .color(palette::TEXT_PRIMARY),
                    text("Import browser cookies in Settings to load your Liked Songs, saved playlists, and saved albums.")
                        .size(13)
                        .color(palette::TEXT_SECONDARY),
                    button(text("Open Settings").size(12))
                        .padding([8, 14])
                        .style(theme::secondary_button)
                        .on_press(Message::Navigate(Route::Settings)),
                ]
                .spacing(12),
            )
            .padding(20)
            .width(Length::Fill)
            .style(theme::card_container),
        );
    } else if state.library_loading
        && state.user_playlists.is_empty()
        && state.saved_albums.is_empty()
    {
        content = content.push(
            text("Loading your library...")
                .size(13)
                .color(palette::TEXT_SECONDARY),
        );
    } else {
        if !state.user_playlists.is_empty() {
            let mut cards = row![].spacing(12);
            for pl in &state.user_playlists {
                let sub = pl.author.clone().unwrap_or_else(|| "Playlist".to_owned());
                cards = cards.push(media_card(
                    pl.title.clone(),
                    sub,
                    pl.best_thumbnail_url(),
                    &state.image_cache,
                    Message::OpenPlaylist {
                        id: pl.id.clone(),
                        title: pl.title.clone(),
                    },
                ));
            }
            content = content.push(
                column![
                    text("Saved Playlists")
                        .size(15)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_HEADER),
                    scrollable(cards)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(4).scroller_width(4),
                        ))
                        .width(Length::Fill),
                ]
                .spacing(12),
            );
        }

        if !state.saved_albums.is_empty() {
            let mut cards = row![].spacing(12);
            for album in &state.saved_albums {
                cards = cards.push(media_card(
                    album.title.clone(),
                    album.artist_display(),
                    album.best_thumbnail_url(),
                    &state.image_cache,
                    Message::OpenAlbum {
                        id: album.id.clone(),
                        title: album.title.clone(),
                    },
                ));
            }
            content = content.push(
                column![
                    text("Saved Albums")
                        .size(15)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_HEADER),
                    scrollable(cards)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(4).scroller_width(4),
                        ))
                        .width(Length::Fill),
                ]
                .spacing(12),
            );
        }
    }

    // Local Audio Files section (Phase 6)
    let local_input_row = row![
        text_input(
            "Add local audio file or folder path (MP3, FLAC, WAV, OGG, M4A, Opus)...",
            &state.local_path_input
        )
        .on_input(Message::LocalPathInputChanged)
        .on_submit(Message::ScanLocalPathSubmit)
        .padding([9, 12])
        .size(13)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(if state.local_scanning {
                "Scanning..."
            } else {
                "Scan Path"
            })
            .size(12)
            .font(typo::FONT_MEDIUM),
        )
        .padding([9, 14])
        .style(theme::secondary_button)
        .on_press_maybe((!state.local_scanning).then_some(Message::ScanLocalPathSubmit)),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut local_body = column![
        row![
            text("Local Audio Files")
                .size(15)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_HEADER),
            space::horizontal(),
            text(format!("{} tracks", state.local_tracks.len()))
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        ]
        .align_y(Vertical::Center),
        local_input_row,
    ]
    .spacing(12)
    .width(Length::Fill);

    if !state.local_tracks.is_empty() {
        let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
        let mut local_list = column![].spacing(4).width(Length::Fill);
        for (idx, track) in state.local_tracks.iter().enumerate() {
            let is_curr = current_id == Some(track.id.as_str());
            local_list = local_list.push(track_row(
                idx,
                track,
                is_curr,
                &state.image_cache,
                Message::PlayTrackList {
                    tracks: state.local_tracks.clone(),
                    start_index: idx,
                    shuffle: false,
                },
            ));
        }
        local_body = local_body.push(local_list);
    }

    content = content.push(
        container(local_body)
            .padding(18)
            .width(Length::Fill)
            .style(theme::card_container),
    );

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
    .width(Length::Fill)
    .into()
}

/// Subtle non-blocking toast notification anchored near the bottom-right above the player bar.
pub fn toast_overlay<'a>(toast: &'a Toast) -> Element<'a, Message> {
    let text_color = if toast.is_error {
        palette::DANGER
    } else {
        palette::TEXT_PRIMARY
    };

    let banner = container(
        row![
            text(&toast.message).size(13).color(text_color),
            button(text("Dismiss").size(12))
                .padding([4, 10])
                .style(theme::ghost_button)
                .on_press(Message::DismissToast),
        ]
        .spacing(16)
        .align_y(Vertical::Center),
    )
    .padding([10, 14])
    .style(theme::toast_container);

    container(banner)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Right)
        .align_y(Vertical::Bottom)
        .padding(iced::Padding {
            top: 0.0,
            right: 20.0,
            bottom: theme::layout::PLAYER_BAR_HEIGHT + 16.0,
            left: 20.0,
        })
        .into()
}
