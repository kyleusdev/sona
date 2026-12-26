use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, rule, scrollable, space, text};
use iced::{Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::ui::components::truncate_text;
use crate::ui::icons;

/// Left navigation sidebar (`220px` expanded, `64px` collapsed icon-only rail).
/// Brand logo and collapse toggle live cleanly in the integrated `42px` frameless topbar.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let width = if state.sidebar_collapsed {
        layout::SIDEBAR_COLLAPSED_WIDTH
    } else {
        layout::SIDEBAR_WIDTH
    };

    let nav_items: &[(&str, Route)] = &[
        ("Home", Route::Home),
        ("Search", Route::Search),
        ("Library", Route::Library),
        ("Liked Songs", Route::LikedSongs),
        ("Queue", Route::Queue),
    ];

    let mut primary_nav = column![].spacing(4);
    for (label, route) in nav_items {
        let is_active = state.route == *route;
        let icon_color = if is_active {
            palette::WHITE
        } else {
            palette::TEXT_SECONDARY
        };
        let icon_el: Element<'_, Message> = match route {
            Route::Home => icons::home(18.0, icon_color).into(),
            Route::Search => icons::search(18.0, icon_color).into(),
            Route::Library => icons::library(18.0, icon_color).into(),
            Route::LikedSongs => {
                if is_active {
                    icons::heart_filled(18.0, palette::ACCENT).into()
                } else {
                    icons::heart(18.0, icon_color).into()
                }
            }
            Route::Queue => icons::list_music(18.0, icon_color).into(),
            _ => icons::music_note(18.0, icon_color).into(),
        };

        let btn_content: Element<'_, Message> = if state.sidebar_collapsed {
            container(icon_el)
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .into()
        } else {
            let mut inner = row![
                icon_el,
                text(*label)
                    .size(13)
                    .font(if is_active {
                        typo::FONT_MEDIUM
                    } else {
                        typo::FONT_REGULAR
                    })
                    .color(if is_active {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }),
            ]
            .spacing(10)
            .align_y(Vertical::Center);

            if matches!(route, Route::Queue) && !state.queue.up_next.is_empty() {
                inner = inner.push(space::horizontal());
                inner = inner.push(
                    text(state.queue.up_next.len().to_string())
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(palette::TEXT_MUTED),
                );
            }
            inner.into()
        };

        let nav_btn = button(
            container(btn_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(36.0))
        .padding([0, 10])
        .style(theme::nav_button(is_active))
        .on_press(Message::Navigate(route.clone()));

        if is_active && !state.sidebar_collapsed {
            let indicator = container(space::horizontal())
                .width(Length::Fixed(2.0))
                .height(Length::Fixed(18.0))
                .style(theme::active_accent_bar);
            primary_nav = primary_nav.push(
                row![indicator, nav_btn]
                    .spacing(4)
                    .align_y(Vertical::Center),
            );
        } else {
            primary_nav = primary_nav.push(nav_btn);
        }
    }

    // Dedicated Listen Together entry in the primary navigation rail.
    let rooms_active = state.rooms_open || state.room_pill_status.is_some();
    let rooms_icon_color = if rooms_active {
        palette::WHITE
    } else {
        palette::TEXT_SECONDARY
    };
    let rooms_content: Element<'_, Message> = if state.sidebar_collapsed {
        container(icons::users(18.0, rooms_icon_color))
            .width(Length::Fill)
            .align_x(Horizontal::Center)
            .into()
    } else {
        let mut r = row![
            icons::users(18.0, rooms_icon_color),
            text("Listen Together")
                .size(13)
                .font(if rooms_active {
                    typo::FONT_MEDIUM
                } else {
                    typo::FONT_REGULAR
                })
                .color(rooms_icon_color),
        ]
        .spacing(10)
        .align_y(Vertical::Center);

        if let Some(pill) = &state.room_pill_status {
            r = r.push(space::horizontal());
            r = r.push(
                text(pill.member_count.to_string())
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(palette::SUCCESS),
            );
        }
        r.into()
    };

    let rooms_btn = button(
        container(rooms_content)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(36.0))
    .padding([0, 10])
    .style(theme::nav_button(rooms_active))
    .on_press(Message::ToggleRoomsModal);

    if rooms_active && !state.sidebar_collapsed {
        let indicator = container(space::horizontal())
            .width(Length::Fixed(2.0))
            .height(Length::Fixed(18.0))
            .style(theme::active_accent_bar);
        primary_nav = primary_nav.push(
            row![indicator, rooms_btn]
                .spacing(4)
                .align_y(Vertical::Center),
        );
    } else {
        primary_nav = primary_nav.push(rooms_btn);
    }

    let playlists_section: Element<'_, Message> = if state.sidebar_collapsed {
        space::vertical().into()
    } else {
        let mut list = column![
            row![
                text("PLAYLISTS")
                    .size(11)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::TEXT_MUTED),
                space::horizontal(),
                button(icons::plus(14.0, palette::TEXT_SECONDARY))
                    .padding(4)
                    .style(theme::ghost_button)
                    .on_press(Message::OpenPlaylistModal),
            ]
            .align_y(Vertical::Center),
        ]
        .spacing(4);

        for pl in &state.playlists.playlists {
            let active = matches!(&state.route, Route::SyncedPlaylist { id } if *id == pl.id);
            list = list.push(
                button(
                    container(
                        row![
                            text(truncate_text(&pl.name, 18))
                                .size(12)
                                .font(if active {
                                    typo::FONT_MEDIUM
                                } else {
                                    typo::FONT_REGULAR
                                })
                                .color(if active {
                                    palette::WHITE
                                } else {
                                    palette::TEXT_SECONDARY
                                }),
                            space::horizontal(),
                            text(pl.origin.badge())
                                .size(9)
                                .font(typo::FONT_MONO)
                                .color(palette::TEXT_MUTED),
                        ]
                        .align_y(Vertical::Center),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .height(Length::Fixed(32.0))
                .padding([0, 10])
                .style(theme::nav_button(active))
                .on_press(Message::OpenSyncedPlaylist(pl.id.clone())),
            );
        }

        if state.user_playlists.is_empty() && state.playlists.playlists.is_empty() {
            let hint = if state.auth_status.has_library_cookies() {
                if state.library_loading {
                    "Loading playlists..."
                } else {
                    "No saved playlists"
                }
            } else {
                "Sign in to load playlists"
            };
            list = list.push(text(hint).size(12).color(palette::TEXT_MUTED));
        } else {
            for pl in &state.user_playlists {
                let active = matches!(&state.route, Route::Playlist { id, .. } if id == &pl.id);
                list = list.push(
                    button(
                        container(
                            text(truncate_text(&pl.title, 22))
                                .size(12)
                                .font(if active {
                                    typo::FONT_MEDIUM
                                } else {
                                    typo::FONT_REGULAR
                                })
                                .color(if active {
                                    palette::WHITE
                                } else {
                                    palette::TEXT_SECONDARY
                                }),
                        )
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .align_y(Vertical::Center),
                    )
                    .width(Length::Fill)
                    .height(Length::Fixed(32.0))
                    .padding([0, 10])
                    .style(theme::nav_button(active))
                    .on_press(Message::OpenPlaylist {
                        id: pl.id.clone(),
                        title: pl.title.clone(),
                    }),
                );
            }
        }

        scrollable(container(list).padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 16.0,
            left: 0.0,
        }))
        .height(Length::Fill)
        .into()
    };

    let settings_active = matches!(state.route, Route::Settings);
    let settings_icon_color = if settings_active {
        palette::WHITE
    } else {
        palette::TEXT_SECONDARY
    };
    let settings_content: Element<'_, Message> = if state.sidebar_collapsed {
        container(icons::settings(18.0, settings_icon_color))
            .width(Length::Fill)
            .align_x(Horizontal::Center)
            .into()
    } else {
        row![
            icons::settings(18.0, settings_icon_color),
            text("Settings")
                .size(13)
                .font(if settings_active {
                    typo::FONT_MEDIUM
                } else {
                    typo::FONT_REGULAR
                })
                .color(settings_icon_color),
        ]
        .spacing(10)
        .align_y(Vertical::Center)
        .into()
    };

    let settings_btn = button(
        container(settings_content)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(36.0))
    .padding([0, 10])
    .style(theme::nav_button(settings_active))
    .on_press(Message::Navigate(Route::Settings));

    let settings_row: Element<'_, Message> = if settings_active && !state.sidebar_collapsed {
        let indicator = container(space::horizontal())
            .width(Length::Fixed(2.0))
            .height(Length::Fixed(18.0))
            .style(theme::active_accent_bar);
        row![indicator, settings_btn]
            .spacing(4)
            .align_y(Vertical::Center)
            .into()
    } else {
        settings_btn.into()
    };

    let content = column![
        container(primary_nav).padding(Padding {
            top: 12.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        }),
        container(rule::horizontal(1).style(theme::hairline_rule)).padding([14, 14]),
        container(playlists_section)
            .padding([0, 14])
            .height(Length::Fill),
        container(rule::horizontal(1).style(theme::hairline_rule)).padding([10, 14]),
        container(settings_row).padding([0, 10]),
        space::vertical().height(Length::Fixed(10.0)),
    ]
    .width(Length::Fixed(width))
    .height(Length::Fill);

    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .style(theme::sidebar_container)
        .into()
}
