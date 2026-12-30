use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, row, rule, scrollable, space, stack, tooltip,
};
use iced::{Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::{Message, Route};
use crate::app::state::AppState;
use crate::app::theme::{self, layout, typo};
use crate::storage::config::{CornerStyle, NavMode, NavPosition, PlayerDockStyle};
use crate::ui::animated_controls::animated_chevron;
use crate::ui::components::{cover_art, truncate_text};
use crate::ui::icons;
use crate::ui::smooth_scroll::{motion_text as text, smooth_scroll};

const NAV_ITEM_HEIGHT: f32 = 38.0;
const NAV_ITEM_SPACING: f32 = 4.0;

/// Renders vertical navigation for `NavPosition::Left` or `NavPosition::Right`.
pub fn view(state: &AppState) -> Element<'_, Message> {
    view_vertical(state)
}

/// Renders vertical navigation (`Left` or `Right`) matching the selected [`NavMode`].
pub fn view_vertical(state: &AppState) -> Element<'_, Message> {
    match state.config.appearance.nav_mode {
        NavMode::FullSidebar => full_sidebar_vertical(state),
        NavMode::IconRail => icon_rail_vertical(state),
        NavMode::TopTabs => top_tabs_vertical(state),
    }
}

/// Renders horizontal navigation (`Top` or `Bottom`) matching the selected [`NavMode`].
pub fn view_horizontal(state: &AppState) -> Element<'_, Message> {
    match state.config.appearance.nav_mode {
        NavMode::TopTabs => top_tabs_horizontal(state),
        NavMode::IconRail => icon_rail_horizontal(state),
        NavMode::FullSidebar => full_nav_horizontal(state),
    }
}

/// Classic collapsible Sona sidebar (`224px <-> 64px`), keeping every Sona section & playlist.
fn full_sidebar_vertical(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();
    let width = state.sidebar_width();
    let compact = width < 135.0;
    let on_left = state.config.appearance.nav_position == NavPosition::Left;
    let tip_pos = if on_left {
        tooltip::Position::Right
    } else {
        tooltip::Position::Left
    };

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
        let icon_color = if is_active { tk.text } else { tk.muted };
        let icon_el: Element<'_, Message> = match route {
            Route::Home => icons::home(18.0, icon_color).into(),
            Route::Search => icons::search(18.0, icon_color).into(),
            Route::LikedSongs => {
                if is_active {
                    icons::heart_filled(18.0, tk.accent).into()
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
                        typo::medium()
                    } else {
                        typo::regular()
                    })
                    .color(if is_active { tk.text } else { tk.muted }),
            ]
            .spacing(12)
            .align_y(Vertical::Center);

            if matches!(route, Route::Queue) && !state.queue.up_next.is_empty() {
                inner = inner.push(space::horizontal());
                inner = inner.push(
                    text(state.queue.up_next.len().to_string())
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(tk.subtle),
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

        let item: Element<'_, Message> = if compact {
            nav_tooltip(nav_btn, label, tip_pos)
        } else {
            nav_btn.into()
        };
        primary_nav = primary_nav.push(item);
    }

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

    let playlists_section: Element<'_, Message> = if compact {
        space::vertical().into()
    } else {
        let expand_t = state
            .anim
            .playlists_expanded
            .interpolate(0.0_f32, 1.0_f32, state.anim.now);
        let chevron = animated_chevron(expand_t, 13.0, tk.subtle);
        let total_playlists = state.playlists.playlists.len() + state.user_playlists.len();

        let header = row![
            button(
                row![
                    chevron,
                    text(t(lang, "Плейлисты", "Playlists"))
                        .size(12)
                        .font(typo::medium())
                        .color(tk.subtle),
                    if total_playlists > 0 {
                        text(total_playlists.to_string())
                            .size(10)
                            .font(typo::FONT_MONO)
                            .color(tk.subtle)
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
            button(icons::plus(14.0, tk.muted))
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
                    .or_else(|| pl.tracks.first().and_then(|tr| tr.best_thumbnail_url()));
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
                list = list.push(container(text(hint).size(12).color(tk.subtle)).padding([6, 6]));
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
                smooth_scroll(list_scroll.height(Length::Fixed((260.0 * expand_t).max(1.0))))
            } else {
                smooth_scroll(list_scroll.height(Length::Fill))
            };

            list_section = list_section.push(scroll_widget);
        } else {
            list_section = list_section.push(space::vertical());
        }

        list_section.into()
    };

    let history_active = matches!(state.route, Route::History);
    let eq_active = state.eq_open || state.config.equalizer.enabled;
    let settings_active = matches!(state.route, Route::Settings);

    let bottom_nav = column![
        utility_row(
            t(lang, "История", "History"),
            icons::history(17.0, if history_active { tk.text } else { tk.muted }).into(),
            history_active,
            compact,
            tip_pos,
            accent,
            None,
            Message::Navigate(Route::History),
        ),
        utility_row(
            t(lang, "Эквалайзер", "Equalizer"),
            icons::sliders(17.0, if eq_active { tk.text } else { tk.muted }).into(),
            state.eq_open,
            compact,
            tip_pos,
            accent,
            state.config.equalizer.enabled.then_some(tk.success),
            Message::ToggleEqModal,
        ),
        utility_row(
            t(lang, "Настройки", "Settings"),
            icons::settings(17.0, if settings_active { tk.text } else { tk.muted }).into(),
            settings_active,
            compact,
            tip_pos,
            accent,
            None,
            Message::Navigate(Route::Settings),
        ),
    ]
    .spacing(3);

    let sidebar_header: Element<'_, Message> = if !on_left {
        // When docked on the right, the full-width topbar sits above us; keep a compact collapse bar.
        container(
            row![
                button(icons::panel_left(15.0, tk.subtle))
                    .padding(6)
                    .style(theme::ghost_button)
                    .on_press(Message::ToggleSidebar),
                space::horizontal(),
            ]
            .align_y(Vertical::Center),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .into()
    } else if compact {
        mouse_area(
            container(
                button(icons::panel_left(16.0, tk.muted))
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
                            icons::logo_mark(22.0, tk.text),
                            text("Sona").size(15).font(typo::bold()).color(tk.text),
                        ]
                        .spacing(9)
                        .align_y(Vertical::Center),
                    )
                    .padding([2, 4])
                    .style(theme::ghost_button)
                    .on_press(Message::Navigate(Route::Home)),
                    space::horizontal(),
                    button(icons::panel_left(15.0, tk.subtle))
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

    if state.config.appearance.player_dock_style == PlayerDockStyle::Floating {
        let dock_rad = state
            .config
            .appearance
            .corner_style
            .dock_radius()
            .clamp(0.0, 20.0);
        let card = container(content)
            .width(Length::Fixed(width))
            .height(Length::Fill)
            .style(theme::floating_sidebar_card(dock_rad));

        container(card)
            .padding(Padding {
                top: 10.0,
                right: if on_left { 4.0 } else { 12.0 },
                bottom: 6.0,
                left: if on_left { 12.0 } else { 4.0 },
            })
            .height(Length::Fill)
            .into()
    } else {
        container(content)
            .width(Length::Fixed(width))
            .height(Length::Fill)
            .style(theme::sidebar_container(accent))
            .into()
    }
}

/// Sleek floating/docked icon rail (`56px` capsule inside a `72px` floating gutter, aligned
/// pixel-for-pixel with the bottom floating player capsule):
/// - Top: Sona logo + hairline divider
/// - Primary nav: Home, Search, Library, Liked, Queue (`list_music`), History
/// - Footer: hairline divider + EQ (soft active highlight), Settings, monochrome Account pill
fn icon_rail_vertical(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = state.accent_color();
    let lang = state.lang();
    let on_left = state.config.appearance.nav_position == NavPosition::Left;
    let floating = state.config.appearance.player_dock_style == PlayerDockStyle::Floating;
    let tip_pos = if on_left {
        tooltip::Position::Right
    } else {
        tooltip::Position::Left
    };
    let item_radius = match state.config.appearance.corner_style {
        CornerStyle::None => 0.0,
        CornerStyle::Sharp => 7.0,
        CornerStyle::Rounded => 11.0,
        CornerStyle::Pill => 13.0,
    };

    let home_active = matches!(state.route, Route::Home);
    let search_active = matches!(state.route, Route::Search);
    let library_active = matches!(
        state.route,
        Route::Library
            | Route::Playlist { .. }
            | Route::SyncedPlaylist { .. }
            | Route::Album { .. }
    );
    let liked_active = matches!(state.route, Route::LikedSongs);
    let queue_active = matches!(state.route, Route::Queue);
    let history_active = matches!(state.route, Route::History);
    let settings_active = matches!(state.route, Route::Settings);
    let account_active = matches!(state.route, Route::Settings)
        && state.settings_tab == crate::app::state::SettingsTab::Account;
    let eq_active = state.eq_open || state.config.equalizer.enabled;

    let divider = || {
        container(space::horizontal())
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(1.0))
            .style(theme::rail_divider)
    };

    let top_brand: Element<'_, Message> = if on_left {
        column![
            mouse_area(
                container(
                    button(icons::logo_mark(22.0, tk.text))
                        .padding(6)
                        .style(theme::ghost_button)
                        .on_press(Message::Navigate(Route::Home)),
                )
                .width(Length::Fill)
                .height(Length::Fixed(42.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .on_press(Message::WindowDragOrMaximize),
            container(divider())
                .width(Length::Fill)
                .padding([4, 0])
                .align_x(Horizontal::Center),
        ]
        .spacing(2)
        .align_x(Horizontal::Center)
        .into()
    } else {
        space::vertical().height(Length::Fixed(4.0)).into()
    };

    let primary_group = column![
        vertical_rail_btn(
            icons::home(18.0, if home_active { tk.text } else { tk.muted }).into(),
            t(lang, "Главная", "Home"),
            home_active,
            accent,
            on_left,
            item_radius,
            tip_pos,
            Message::Navigate(Route::Home),
        ),
        vertical_rail_btn(
            icons::search(18.0, if search_active { tk.text } else { tk.muted }).into(),
            t(lang, "Поиск (Ctrl+K)", "Search (Ctrl+K)"),
            search_active,
            accent,
            on_left,
            item_radius,
            tip_pos,
            Message::FocusSearch,
        ),
        vertical_rail_btn(
            icons::library(18.0, if library_active { tk.text } else { tk.muted }).into(),
            t(lang, "Медиатека", "Library"),
            library_active,
            accent,
            on_left,
            item_radius,
            tip_pos,
            Message::Navigate(Route::Library),
        ),
        vertical_rail_btn(
            if liked_active {
                icons::heart_filled(17.5, tk.accent).into()
            } else {
                icons::heart(17.5, tk.muted).into()
            },
            t(lang, "Избранное", "Liked"),
            liked_active,
            accent,
            on_left,
            item_radius,
            tip_pos,
            Message::Navigate(Route::LikedSongs),
        ),
        vertical_rail_btn(
            icons::list_music(18.0, if queue_active { tk.text } else { tk.muted }).into(),
            t(lang, "Очередь и плеер", "Queue & Player"),
            queue_active,
            accent,
            on_left,
            item_radius,
            tip_pos,
            Message::Navigate(Route::Queue),
        ),
        vertical_rail_btn(
            icons::history(17.5, if history_active { tk.text } else { tk.muted }).into(),
            t(lang, "История", "History"),
            history_active,
            accent,
            on_left,
            item_radius,
            tip_pos,
            Message::Navigate(Route::History),
        ),
    ]
    .spacing(4)
    .width(Length::Fill)
    .align_x(Horizontal::Center);

    let eq_btn = nav_tooltip(
        container(
            button(
                container(icons::sliders(
                    17.5,
                    if eq_active { tk.text } else { tk.muted },
                ))
                .width(Length::Fixed(40.0))
                .height(Length::Fixed(40.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::rail_eq_button(
                state.eq_open,
                state.config.equalizer.enabled,
                item_radius,
            ))
            .on_press(Message::ToggleEqModal),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
        t(lang, "Звук и эквалайзер", "Sound & Equalizer"),
        tip_pos,
    );

    let signed_in = state.auth_status.has_library_cookies();
    let avatar_btn = nav_tooltip(
        container(
            button(
                container(icons::user(
                    16.0,
                    if signed_in || account_active {
                        tk.text
                    } else {
                        tk.muted
                    },
                ))
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::rail_avatar_button(account_active))
            .on_press(Message::OpenAccountSettings),
        )
        .width(Length::Fill)
        .height(Length::Fixed(40.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
        t(lang, "Аккаунт", "Account"),
        tip_pos,
    );

    let footer_group = column![
        container(divider())
            .width(Length::Fill)
            .padding([4, 0])
            .align_x(Horizontal::Center),
        eq_btn,
        vertical_rail_btn(
            icons::settings(
                18.0,
                if settings_active && !account_active {
                    tk.text
                } else {
                    tk.muted
                },
            )
            .into(),
            t(lang, "Настройки", "Settings"),
            settings_active && !account_active,
            accent,
            on_left,
            item_radius,
            tip_pos,
            Message::Navigate(Route::Settings),
        ),
        avatar_btn,
    ]
    .spacing(4)
    .width(Length::Fill)
    .align_x(Horizontal::Center);

    let capsule_width = if floating { 56.0 } else { 58.0 };
    let rail = column![top_brand, primary_group, space::vertical(), footer_group]
        .spacing(4)
        .padding(Padding {
            top: 8.0,
            right: 0.0,
            bottom: 8.0,
            left: 0.0,
        })
        .width(Length::Fixed(capsule_width))
        .height(Length::Fill)
        .align_x(Horizontal::Center);

    if floating {
        let dock_rad = state
            .config
            .appearance
            .corner_style
            .dock_radius()
            .clamp(0.0, 20.0);
        let capsule = container(rail)
            .width(Length::Fixed(capsule_width))
            .height(Length::Fill)
            .style(theme::floating_sidebar_card(dock_rad));

        container(capsule)
            .padding(Padding {
                top: 10.0,
                right: if on_left { 4.0 } else { 12.0 },
                bottom: 6.0,
                left: if on_left { 12.0 } else { 4.0 },
            })
            .height(Length::Fill)
            .into()
    } else {
        container(rail)
            .width(Length::Fixed(capsule_width))
            .height(Length::Fill)
            .style(theme::sidebar_container(tk.accent))
            .into()
    }
}

/// Compact vertical pill-dock when `NavMode::TopTabs` is anchored Left or Right.
fn top_tabs_vertical(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let on_left = state.config.appearance.nav_position == NavPosition::Left;
    let tip_pos = if on_left {
        tooltip::Position::Right
    } else {
        tooltip::Position::Left
    };
    let home_active = matches!(state.route, Route::Home);
    let eq_active = state.eq_open || state.config.equalizer.enabled;

    let home_tile = nav_tooltip(
        button(
            container(icons::home(
                18.0,
                if home_active { tk.text } else { tk.muted },
            ))
            .width(Length::Fixed(38.0))
            .height(Length::Fixed(38.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::nav_home_square(home_active))
        .on_press(Message::Navigate(Route::Home)),
        t(lang, "Главная", "Home"),
        tip_pos,
    );

    let pill_items = container(
        column![
            rail_icon_btn(
                icons::list_music(
                    17.0,
                    if matches!(state.route, Route::Queue) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "Очередь и плеер", "Queue & Player"),
                matches!(state.route, Route::Queue),
                None,
                tip_pos,
                Message::Navigate(Route::Queue),
            ),
            rail_icon_btn(
                icons::search(
                    17.0,
                    if matches!(state.route, Route::Search) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "Поиск", "Search"),
                matches!(state.route, Route::Search),
                None,
                tip_pos,
                Message::FocusSearch,
            ),
            rail_icon_btn(
                icons::library(
                    17.0,
                    if matches!(state.route, Route::Library) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "Медиатека", "Library"),
                matches!(state.route, Route::Library),
                None,
                tip_pos,
                Message::Navigate(Route::Library),
            ),
            rail_icon_btn(
                if matches!(state.route, Route::LikedSongs) {
                    icons::heart_filled(17.0, tk.accent).into()
                } else {
                    icons::heart(17.0, tk.muted).into()
                },
                t(lang, "Избранное", "Liked"),
                matches!(state.route, Route::LikedSongs),
                None,
                tip_pos,
                Message::Navigate(Route::LikedSongs),
            ),
            rail_icon_btn(
                icons::history(
                    17.0,
                    if matches!(state.route, Route::History) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "История", "History"),
                matches!(state.route, Route::History),
                None,
                tip_pos,
                Message::Navigate(Route::History),
            ),
            rail_icon_btn(
                icons::settings(
                    17.0,
                    if matches!(state.route, Route::Settings) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "Настройки", "Settings"),
                matches!(state.route, Route::Settings),
                None,
                tip_pos,
                Message::Navigate(Route::Settings),
            ),
        ]
        .spacing(4)
        .align_x(Horizontal::Center),
    )
    .padding(4)
    .style(theme::top_tabs_shell);

    let eq_tile = nav_tooltip(
        button(
            container(icons::sliders(
                17.0,
                if eq_active { tk.text } else { tk.muted },
            ))
            .width(Length::Fixed(38.0))
            .height(Length::Fixed(38.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::nav_home_square(state.eq_open))
        .on_press(Message::ToggleEqModal),
        t(lang, "Эквалайзер", "Equalizer"),
        tip_pos,
    );

    let col = column![
        space::vertical().height(Length::Fixed(10.0)),
        home_tile,
        space::vertical().height(Length::Fixed(8.0)),
        pill_items,
        space::vertical(),
        eq_tile,
        space::vertical().height(Length::Fixed(10.0)),
    ]
    .width(Length::Fixed(58.0))
    .height(Length::Fill)
    .align_x(Horizontal::Center);

    let outer_pad = if state.config.appearance.player_dock_style == PlayerDockStyle::Floating {
        Padding {
            top: 0.0,
            right: if on_left { 0.0 } else { 8.0 },
            bottom: 0.0,
            left: if on_left { 8.0 } else { 0.0 },
        }
    } else {
        Padding::ZERO
    };

    container(col)
        .padding(outer_pad)
        .height(Length::Fill)
        .style(theme::base_container)
        .into()
}

/// Old-Dotify signature horizontal Top Tabs bar (`[Home] [Player | Search | Library | Liked | History | Settings] [EQ]`).
fn top_tabs_horizontal(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let home_active = matches!(state.route, Route::Home);
    let eq_active = state.eq_open || state.config.equalizer.enabled;

    let home_btn = button(
        container(icons::home(
            17.0,
            if home_active { tk.text } else { tk.muted },
        ))
        .width(Length::Fixed(38.0))
        .height(Length::Fixed(36.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .padding(0)
    .style(theme::nav_home_square(home_active))
    .on_press(Message::Navigate(Route::Home));

    let queue_label = if state.queue.up_next.is_empty() {
        t(lang, "Плеер", "Player").to_owned()
    } else {
        format!(
            "{} ({})",
            t(lang, "Плеер", "Player"),
            state.queue.up_next.len()
        )
    };

    let tabs_pill = container(
        row![
            top_tab_btn(
                icons::list_music(
                    15.0,
                    if matches!(state.route, Route::Queue) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                queue_label,
                matches!(state.route, Route::Queue),
                Message::Navigate(Route::Queue),
            ),
            top_tab_btn(
                icons::search(
                    15.0,
                    if matches!(state.route, Route::Search) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "Поиск", "Search").to_owned(),
                matches!(state.route, Route::Search),
                Message::FocusSearch,
            ),
            top_tab_btn(
                icons::library(
                    15.0,
                    if matches!(state.route, Route::Library) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "Медиатека", "Library").to_owned(),
                matches!(state.route, Route::Library),
                Message::Navigate(Route::Library),
            ),
            top_tab_btn(
                if matches!(state.route, Route::LikedSongs) {
                    icons::heart_filled(15.0, tk.accent).into()
                } else {
                    icons::heart(15.0, tk.muted).into()
                },
                t(lang, "Избранное", "Liked").to_owned(),
                matches!(state.route, Route::LikedSongs),
                Message::Navigate(Route::LikedSongs),
            ),
            top_tab_btn(
                icons::history(
                    15.0,
                    if matches!(state.route, Route::History) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "История", "History").to_owned(),
                matches!(state.route, Route::History),
                Message::Navigate(Route::History),
            ),
            top_tab_btn(
                icons::settings(
                    15.0,
                    if matches!(state.route, Route::Settings) {
                        tk.text
                    } else {
                        tk.muted
                    }
                )
                .into(),
                t(lang, "Настройки", "Settings").to_owned(),
                matches!(state.route, Route::Settings),
                Message::Navigate(Route::Settings),
            ),
        ]
        .spacing(4)
        .align_y(Vertical::Center),
    )
    .padding([3, 5])
    .style(theme::top_tabs_shell);

    let eq_btn = button(
        container(
            row![
                icons::sliders(15.0, if eq_active { tk.text } else { tk.muted }),
                if state.config.equalizer.enabled {
                    container(space::horizontal())
                        .width(Length::Fixed(5.0))
                        .height(Length::Fixed(5.0))
                        .style(theme::live_dot(tk.success))
                } else {
                    container(space::horizontal())
                },
            ]
            .spacing(4)
            .align_y(Vertical::Center),
        )
        .height(Length::Fixed(36.0))
        .padding([0, 11])
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .padding(0)
    .style(theme::nav_home_square(state.eq_open))
    .on_press(Message::ToggleEqModal);

    container(
        row![home_btn, tabs_pill, eq_btn]
            .spacing(8)
            .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(layout::NAV_TOP_TABS_HEIGHT))
    .padding([4, 16])
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .style(theme::base_container)
    .into()
}

/// Horizontal icon rail when `NavMode::IconRail` is positioned at `Top` or `Bottom`.
fn icon_rail_horizontal(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let tip_pos = if state.config.appearance.nav_position == NavPosition::Top {
        tooltip::Position::Bottom
    } else {
        tooltip::Position::Top
    };
    let eq_active = state.eq_open || state.config.equalizer.enabled;

    let strip = row![
        rail_icon_btn(
            icons::home(
                17.0,
                if matches!(state.route, Route::Home) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Главная", "Home"),
            matches!(state.route, Route::Home),
            None,
            tip_pos,
            Message::Navigate(Route::Home),
        ),
        rail_icon_btn(
            icons::list_music(
                17.0,
                if matches!(state.route, Route::Queue) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Очередь и плеер", "Queue & Player"),
            matches!(state.route, Route::Queue),
            None,
            tip_pos,
            Message::Navigate(Route::Queue),
        ),
        rail_icon_btn(
            icons::search(
                17.0,
                if matches!(state.route, Route::Search) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Поиск", "Search"),
            matches!(state.route, Route::Search),
            None,
            tip_pos,
            Message::FocusSearch,
        ),
        rail_icon_btn(
            icons::library(
                17.0,
                if matches!(state.route, Route::Library) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Медиатека", "Library"),
            matches!(state.route, Route::Library),
            None,
            tip_pos,
            Message::Navigate(Route::Library),
        ),
        rail_icon_btn(
            if matches!(state.route, Route::LikedSongs) {
                icons::heart_filled(16.0, tk.accent).into()
            } else {
                icons::heart(16.0, tk.muted).into()
            },
            t(lang, "Избранное", "Liked"),
            matches!(state.route, Route::LikedSongs),
            None,
            tip_pos,
            Message::Navigate(Route::LikedSongs),
        ),
        rail_icon_btn(
            icons::history(
                16.0,
                if matches!(state.route, Route::History) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "История", "History"),
            matches!(state.route, Route::History),
            None,
            tip_pos,
            Message::Navigate(Route::History),
        ),
        rail_icon_btn(
            icons::sliders(16.0, if eq_active { tk.text } else { tk.muted }).into(),
            t(lang, "Эквалайзер", "Equalizer"),
            state.eq_open || state.config.equalizer.enabled,
            None,
            tip_pos,
            Message::ToggleEqModal,
        ),
        rail_icon_btn(
            icons::settings(
                16.0,
                if matches!(state.route, Route::Settings) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Настройки", "Settings"),
            matches!(state.route, Route::Settings),
            None,
            tip_pos,
            Message::Navigate(Route::Settings),
        ),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    container(strip)
        .width(Length::Fill)
        .height(Length::Fixed(46.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(theme::sidebar_container(tk.accent))
        .into()
}

/// Full labeled horizontal bar when `NavMode::FullSidebar` is positioned at `Top` or `Bottom`.
fn full_nav_horizontal(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let queue_label = if state.queue.up_next.is_empty() {
        t(lang, "Очередь", "Queue").to_owned()
    } else {
        format!(
            "{} ({})",
            t(lang, "Очередь", "Queue"),
            state.queue.up_next.len()
        )
    };
    let eq_active = state.eq_open || state.config.equalizer.enabled;

    let bar = row![
        top_tab_btn(
            icons::home(
                15.0,
                if matches!(state.route, Route::Home) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Главная", "Home").to_owned(),
            matches!(state.route, Route::Home),
            Message::Navigate(Route::Home),
        ),
        top_tab_btn(
            icons::search(
                15.0,
                if matches!(state.route, Route::Search) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Поиск", "Search").to_owned(),
            matches!(state.route, Route::Search),
            Message::FocusSearch,
        ),
        top_tab_btn(
            if matches!(state.route, Route::LikedSongs) {
                icons::heart_filled(15.0, tk.accent).into()
            } else {
                icons::heart(15.0, tk.muted).into()
            },
            t(lang, "Избранное", "Liked").to_owned(),
            matches!(state.route, Route::LikedSongs),
            Message::Navigate(Route::LikedSongs),
        ),
        top_tab_btn(
            icons::library(
                15.0,
                if matches!(state.route, Route::Library) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Медиатека", "Library").to_owned(),
            matches!(state.route, Route::Library),
            Message::Navigate(Route::Library),
        ),
        top_tab_btn(
            icons::list_music(
                15.0,
                if matches!(state.route, Route::Queue) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            queue_label,
            matches!(state.route, Route::Queue),
            Message::Navigate(Route::Queue),
        ),
        space::horizontal(),
        button(icons::plus(14.0, tk.muted))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::OpenPlaylistModal),
        top_tab_btn(
            icons::history(
                15.0,
                if matches!(state.route, Route::History) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "История", "History").to_owned(),
            matches!(state.route, Route::History),
            Message::Navigate(Route::History),
        ),
        top_tab_btn(
            icons::sliders(15.0, if eq_active { tk.text } else { tk.muted }).into(),
            t(lang, "Эквалайзер", "EQ").to_owned(),
            state.eq_open,
            Message::ToggleEqModal,
        ),
        top_tab_btn(
            icons::settings(
                15.0,
                if matches!(state.route, Route::Settings) {
                    tk.text
                } else {
                    tk.muted
                }
            )
            .into(),
            t(lang, "Настройки", "Settings").to_owned(),
            matches!(state.route, Route::Settings),
            Message::Navigate(Route::Settings),
        ),
    ]
    .spacing(4)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    container(bar)
        .width(Length::Fill)
        .height(Length::Fixed(44.0))
        .padding([0, 14])
        .align_y(Vertical::Center)
        .style(theme::sidebar_container(tk.accent))
        .into()
}

fn top_tab_btn<'a>(
    icon: Element<'a, Message>,
    label: String,
    active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    button(
        row![
            icon,
            text(label)
                .size(12)
                .font(if active {
                    typo::semibold()
                } else {
                    typo::regular()
                })
                .color(if active { tk.text } else { tk.muted }),
        ]
        .spacing(7)
        .align_y(Vertical::Center),
    )
    .padding([7, 13])
    .style(theme::top_tab_pill(active))
    .on_press(on_press)
    .into()
}

#[allow(clippy::too_many_arguments)]
fn vertical_rail_btn<'a>(
    icon: Element<'a, Message>,
    label: &'static str,
    active: bool,
    accent: Color,
    on_left: bool,
    item_radius: f32,
    tip_pos: tooltip::Position,
    on_press: Message,
) -> Element<'a, Message> {
    let btn = button(
        container(icon)
            .width(Length::Fixed(40.0))
            .height(Length::Fixed(40.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .style(theme::nav_rail_button_rounded(active, item_radius))
    .on_press(on_press);

    let indicator: Element<'a, Message> = if active {
        let bar = container(space::horizontal())
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(16.0))
            .style(theme::active_accent_bar(accent));
        container(bar)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top: 0.0,
                right: if on_left { 0.0 } else { 3.0 },
                bottom: 0.0,
                left: if on_left { 3.0 } else { 0.0 },
            })
            .align_x(if on_left {
                Horizontal::Left
            } else {
                Horizontal::Right
            })
            .align_y(Vertical::Center)
            .into()
    } else {
        space::horizontal()
            .width(Length::Fixed(0.0))
            .height(Length::Fixed(0.0))
            .into()
    };

    let row_item = stack![
        container(btn)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        indicator,
    ]
    .width(Length::Fill)
    .height(Length::Fixed(40.0));

    nav_tooltip(row_item, label, tip_pos)
}

fn rail_icon_btn<'a>(
    icon: Element<'a, Message>,
    label: &'static str,
    active: bool,
    status_dot: Option<Color>,
    tip_pos: tooltip::Position,
    on_press: Message,
) -> Element<'a, Message> {
    let inner: Element<'a, Message> = if let Some(dot) = status_dot {
        stack![
            container(icon)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            container(
                container(space::horizontal())
                    .width(Length::Fixed(5.0))
                    .height(Length::Fixed(5.0))
                    .style(theme::live_dot(dot)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(5)
            .align_x(Horizontal::Right)
            .align_y(Vertical::Top),
        ]
        .width(Length::Fixed(38.0))
        .height(Length::Fixed(38.0))
        .into()
    } else {
        container(icon)
            .width(Length::Fixed(38.0))
            .height(Length::Fixed(38.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into()
    };

    let btn = button(inner)
        .padding(0)
        .style(theme::nav_rail_button(active))
        .on_press(on_press);

    nav_tooltip(btn, label, tip_pos)
}

fn nav_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
    pos: tooltip::Position,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    tooltip(
        content,
        container(text(label).size(11).font(typo::medium()).color(tk.text))
            .padding([6, 10])
            .style(theme::tooltip_container),
        pos,
    )
    .gap(8.0)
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
    let tk = theme::active_tokens();
    button(
        row![
            cover_art(cache, thumb_url, 28.0, 7.0),
            text(truncate_text(name, 20))
                .size(12)
                .font(if active {
                    typo::medium()
                } else {
                    typo::regular()
                })
                .color(if active { tk.text } else { tk.muted }),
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

#[allow(clippy::too_many_arguments)]
fn utility_row<'a>(
    label: &'static str,
    icon: Element<'a, Message>,
    active: bool,
    compact: bool,
    tip_pos: tooltip::Position,
    accent: Color,
    status_dot: Option<Color>,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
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
                    typo::medium()
                } else {
                    typo::regular()
                })
                .color(if active { tk.text } else { tk.muted }),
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

    let btn = button(
        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(36.0))
    .padding([0, 12])
    .style(theme::nav_button_accent(active, accent))
    .on_press(on_press);

    if compact {
        nav_tooltip(btn, label, tip_pos)
    } else {
        btn.into()
    }
}
