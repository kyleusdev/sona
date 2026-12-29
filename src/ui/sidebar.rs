use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, row, rule, scrollable, space, stack, text,
};
use iced::{Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::{Message, Route};
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::ui::animated_controls::animated_chevron;
use crate::ui::components::{cover_art, truncate_text};
use crate::ui::icons;

const NAV_ITEM_HEIGHT: f32 = 38.0;
const NAV_ITEM_SPACING: f32 = 4.0;

/// Left navigation sidebar with smoothly animated collapse width (`224px <-> 66px`),
/// spring-gliding active route indicator, and collapsible Playlists section.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let lang = state.lang();
    let width = state.sidebar_width();
    let compact = width < 135.0;

    let nav_items: &[(&str, Route)] = &[
        (t(lang, "Главная", "Home"), Route::Home),
        (t(lang, "Поиск", "Search"), Route::Search),
        (t(lang, "Избранное", "Liked"), Route::LikedSongs),
        (t(lang, "Медиатека", "Library"), Route::Library),
        (t(lang, "Очередь", "Queue"), Route::Queue),
    ];

    let mut primary_nav = column![].spacing(NAV_ITEM_SPACING);
    let mut active_primary_idx: Option<usize> = None;

    for (idx, (label, route)) in nav_items.iter().enumerate() {
        let is_active = state.route == *route;
        if is_active {
            active_primary_idx = Some(idx);
        }
        let icon_color = if is_active {
            palette::WHITE
        } else {
            palette::TEXT_SECONDARY
        };
        let icon_el: Element<'_, Message> = match route {
            Route::Home => icons::home(18.0, icon_color).into(),
            Route::Search => icons::search(18.0, icon_color).into(),
            Route::LikedSongs => {
                if is_active {
                    icons::heart_filled(18.0, palette::WHITE).into()
                } else {
                    icons::heart(18.0, icon_color).into()
                }
            }
            Route::Library => icons::library(18.0, icon_color).into(),
            Route::Queue => icons::list_music(18.0, icon_color).into(),
            _ => icons::music_note(18.0, icon_color).into(),
        };

        let btn_content: Element<'_, Message> = if compact {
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
            .spacing(12)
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
        .height(Length::Fixed(NAV_ITEM_HEIGHT))
        .padding([0, 12])
        .style(theme::nav_button_accent(is_active, accent))
        .on_press(Message::Navigate(route.clone()));

        primary_nav = primary_nav.push(nav_btn);
    }

    // Spring-animated vertical active indicator pill sliding smoothly between primary nav sections.
    let primary_nav_block: Element<'_, Message> = if active_primary_idx.is_some() {
        let spring_y = state.anim.nav_indicator_spring.value.clamp(0.0, 4.0);
        let indicator_top = spring_y * (NAV_ITEM_HEIGHT + NAV_ITEM_SPACING) + 10.0;
        let indicator = container(
            container(space::horizontal())
                .width(Length::Fixed(3.0))
                .height(Length::Fixed(18.0))
                .style(theme::active_accent_bar(accent)),
        )
        .padding(Padding {
            top: indicator_top,
            right: 0.0,
            bottom: 0.0,
            left: 1.0,
        });

        stack![primary_nav, indicator].width(Length::Fill).into()
    } else {
        primary_nav.into()
    };

    // Collapsible Playlists section with smooth expand/collapse animation & cover art thumbnails.
    let playlists_section: Element<'_, Message> = if compact {
        space::vertical().into()
    } else {
        let expand_t = state
            .anim
            .playlists_expanded
            .interpolate(0.0_f32, 1.0_f32, state.anim.now);
        let chevron = animated_chevron(expand_t, 13.0, palette::TEXT_MUTED);
        let total_playlists = state.playlists.playlists.len() + state.user_playlists.len();

        let header = row![
            button(
                row![
                    chevron,
                    text(t(lang, "Плейлисты", "Playlists"))
                        .size(12)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_MUTED),
                    if total_playlists > 0 {
                        text(total_playlists.to_string())
                            .size(10)
                            .font(typo::FONT_MONO)
                            .color(palette::TEXT_MUTED)
                    } else {
                        text("").size(10)
                    },
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([3, 4])
            .style(theme::ghost_button)
            .on_press(Message::ToggleSidebarPlaylists),
            space::horizontal(),
            button(icons::plus(15.0, palette::TEXT_SECONDARY))
                .padding(4)
                .style(theme::ghost_button)
                .on_press(Message::OpenPlaylistModal),
        ]
        .padding([2, 2])
        .align_y(Vertical::Center);

        let mut list_section = column![header].spacing(4).height(Length::Fill);

        if expand_t > 0.04 {
            let mut list = column![].spacing(4);
            for pl in &state.playlists.playlists {
                let active = matches!(&state.route, Route::SyncedPlaylist { id } if *id == pl.id);
                let thumb_url = pl
                    .cover_url
                    .as_deref()
                    .or_else(|| pl.tracks.first().and_then(|t| t.best_thumbnail_url()));
                list = list.push(playlist_sidebar_row(
                    &pl.name,
                    thumb_url,
                    active,
                    accent,
                    &state.image_cache,
                    Message::OpenSyncedPlaylist(pl.id.clone()),
                ));
            }

            if state.user_playlists.is_empty() && state.playlists.playlists.is_empty() {
                let hint = if state.auth_status.has_library_cookies() {
                    if state.library_loading {
                        t(lang, "Загрузка плейлистов...", "Loading playlists...")
                    } else {
                        t(lang, "Нет плейлистов", "No playlists")
                    }
                } else {
                    t(lang, "Нажмите +, чтобы добавить", "Click + to add")
                };
                list = list.push(
                    container(text(hint).size(12).color(palette::TEXT_MUTED)).padding([6, 6]),
                );
            } else {
                for pl in &state.user_playlists {
                    let active = matches!(&state.route, Route::Playlist { id, .. } if id == &pl.id);
                    list = list.push(playlist_sidebar_row(
                        &pl.title,
                        pl.best_thumbnail_url(),
                        active,
                        accent,
                        &state.image_cache,
                        Message::OpenPlaylist {
                            id: pl.id.clone(),
                            title: pl.title.clone(),
                        },
                    ));
                }
            }

            let list_scroll = scrollable(container(list).padding(Padding {
                top: (1.0 - expand_t) * 6.0,
                right: 2.0,
                bottom: 12.0,
                left: 0.0,
            }));

            let scroll_widget: Element<'_, Message> = if expand_t < 0.99 {
                list_scroll
                    .height(Length::Fixed((260.0 * expand_t).max(1.0)))
                    .into()
            } else {
                list_scroll.height(Length::Fill).into()
            };

            list_section = list_section.push(scroll_widget);
        } else {
            list_section = list_section.push(space::vertical());
        }

        list_section.into()
    };

    // Bottom utility items: История, Эквалайзер, Настройки
    let history_active = matches!(state.route, Route::History);
    let eq_active = state.eq_open || state.config.equalizer.enabled;
    let settings_active = matches!(state.route, Route::Settings);

    let bottom_nav = column![
        utility_row(
            t(lang, "История", "History"),
            icons::history(
                17.0,
                if history_active {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                }
            )
            .into(),
            history_active,
            compact,
            accent,
            None,
            Message::Navigate(Route::History),
        ),
        utility_row(
            t(lang, "Эквалайзер", "Equalizer"),
            icons::sliders(
                17.0,
                if eq_active {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                }
            )
            .into(),
            state.eq_open,
            compact,
            accent,
            state.config.equalizer.enabled.then_some(palette::SUCCESS),
            Message::ToggleEqModal,
        ),
        utility_row(
            t(lang, "Настройки", "Settings"),
            icons::settings(
                17.0,
                if settings_active {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                }
            )
            .into(),
            settings_active,
            compact,
            accent,
            None,
            Message::Navigate(Route::Settings),
        ),
    ]
    .spacing(3);

    let sidebar_header: Element<'_, Message> = if compact {
        mouse_area(
            container(
                button(icons::panel_left(16.0, palette::TEXT_SECONDARY))
                    .padding(7)
                    .style(theme::ghost_button)
                    .on_press(Message::ToggleSidebar),
            )
            .width(Length::Fill)
            .height(Length::Fixed(layout::TOPBAR_HEIGHT))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .on_press(Message::WindowDragOrMaximize)
        .into()
    } else {
        mouse_area(
            container(
                row![
                    button(
                        row![
                            icons::logo_mark(22.0, palette::WHITE),
                            text("Sona")
                                .size(15)
                                .font(typo::FONT_BOLD)
                                .color(palette::WHITE),
                        ]
                        .spacing(9)
                        .align_y(Vertical::Center),
                    )
                    .padding([2, 4])
                    .style(theme::ghost_button)
                    .on_press(Message::Navigate(Route::Home)),
                    space::horizontal(),
                    button(icons::panel_left(15.0, palette::TEXT_MUTED))
                        .padding(6)
                        .style(theme::ghost_button)
                        .on_press(Message::ToggleSidebar),
                ]
                .align_y(Vertical::Center)
                .width(Length::Fill),
            )
            .padding([0, 12])
            .width(Length::Fill)
            .height(Length::Fixed(layout::TOPBAR_HEIGHT))
            .align_y(Vertical::Center),
        )
        .on_press(Message::WindowDragOrMaximize)
        .into()
    };

    let content = column![
        sidebar_header,
        container(primary_nav_block).padding(Padding {
            top: 6.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        }),
        container(rule::horizontal(1).style(theme::hairline_rule)).padding([12, 14]),
        container(playlists_section)
            .padding([0, 10])
            .height(Length::Fill),
        container(rule::horizontal(1).style(theme::hairline_rule)).padding([10, 14]),
        container(bottom_nav).padding([0, 10]),
        space::vertical().height(Length::Fixed(10.0)),
    ]
    .width(Length::Fixed(width))
    .height(Length::Fill);

    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .style(theme::sidebar_container(accent))
        .into()
}

fn playlist_sidebar_row<'a>(
    name: &str,
    thumb_url: Option<&str>,
    active: bool,
    accent: Color,
    cache: &crate::storage::image_cache::ImageCache,
    on_press: Message,
) -> Element<'a, Message> {
    button(
        row![
            cover_art(cache, thumb_url, 28.0, 7.0),
            text(truncate_text(name, 20))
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
        ]
        .spacing(10)
        .align_y(Vertical::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fixed(38.0))
    .padding([4, 8])
    .style(theme::nav_button_accent(active, accent))
    .on_press(on_press)
    .into()
}

fn utility_row<'a>(
    label: &'static str,
    icon: Element<'a, Message>,
    active: bool,
    compact: bool,
    accent: Color,
    status_dot: Option<Color>,
    on_press: Message,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = if compact {
        container(icon)
            .width(Length::Fill)
            .align_x(Horizontal::Center)
            .into()
    } else {
        let mut r = row![
            icon,
            text(label)
                .size(13)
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
        ]
        .spacing(12)
        .align_y(Vertical::Center);

        if let Some(dot) = status_dot {
            r = r.push(space::horizontal());
            r = r.push(
                container(space::horizontal())
                    .width(Length::Fixed(6.0))
                    .height(Length::Fixed(6.0))
                    .style(theme::live_dot(dot)),
            );
        }
        r.into()
    };

    button(
        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(36.0))
    .padding([0, 12])
    .style(theme::nav_button_accent(active, accent))
    .on_press(on_press)
    .into()
}
