use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, container, mouse_area, row, space, text, text_input, tooltip};
use iced::{Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::{AppState, SourceFilter, search_input_id};
use crate::app::theme::{self, layout, palette, typo};
use crate::ui::animated_controls::{
    SOURCE_PILL_HEIGHT, SOURCE_PILL_SPACING, SOURCE_PILL_WIDTHS, interactive_variable_slidebar,
};
use crate::ui::icons;

/// Frameless `50px` glass topbar inspired by NoverPlay Reborn:
/// - Left: glowing Sona Reborn badge + sidebar collapse toggle + `<` `>` navigation history arrows
/// - Center-Left: glass search pill (`Поиск треков и артистов` + `Ctrl K`)
/// - Center-Right: source filter pills (`Все`, `YouTube Music`, `SoundCloud`, `Локальные`)
/// - Right: Room/Chat icon button + Profile button + crisp window controls (`—`, `□`, `×`)
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let left_group = left_section(state, accent);
    let center_group = center_section(state, accent);
    let right_group = right_section(state, accent);

    let bar = row![
        left_group,
        container(center_group)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Center),
        right_group,
    ]
    .spacing(12)
    .align_y(Vertical::Center)
    .width(Length::Fill)
    .height(Length::Fixed(layout::TOPBAR_HEIGHT));

    mouse_area(
        container(bar)
            .width(Length::Fill)
            .height(Length::Fixed(layout::TOPBAR_HEIGHT))
            .style(theme::topbar_container(accent)),
    )
    .on_press(Message::WindowDragOrMaximize)
    .into()
}

fn left_section(state: &AppState, _accent: iced::Color) -> Element<'_, Message> {
    let sidebar_icon_color = if state.sidebar_collapsed {
        palette::WHITE
    } else {
        palette::TEXT_SECONDARY
    };

    let brand = button(
        row![
            icons::logo_mark(24.0, palette::WHITE),
            text("Sona")
                .size(16)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
        ]
        .spacing(9)
        .align_y(Vertical::Center),
    )
    .padding([2, 6])
    .style(theme::ghost_button)
    .on_press(Message::Navigate(Route::Home));

    let collapse_btn = glass_tooltip(
        button(icons::panel_left(16.0, sidebar_icon_color))
            .padding(7)
            .style(theme::ghost_button)
            .on_press(Message::ToggleSidebar),
        if state.sidebar_collapsed {
            "Развернуть меню"
        } else {
            "Свернуть меню"
        },
    );

    let can_back = !state.nav_back.is_empty();
    let can_forward = !state.nav_forward.is_empty();

    let back_btn = button(icons::chevron_left(
        15.0,
        if can_back {
            palette::TEXT_PRIMARY
        } else {
            palette::TEXT_MUTED
        },
    ))
    .padding(6)
    .style(theme::ghost_button)
    .on_press_maybe(can_back.then_some(Message::NavigateBack));

    let fwd_btn = button(icons::chevron_right(
        15.0,
        if can_forward {
            palette::TEXT_PRIMARY
        } else {
            palette::TEXT_MUTED
        },
    ))
    .padding(6)
    .style(theme::ghost_button)
    .on_press_maybe(can_forward.then_some(Message::NavigateForward));

    row![
        brand,
        space::horizontal().width(Length::Fixed(10.0)),
        collapse_btn,
        row![back_btn, fwd_btn].spacing(2).align_y(Vertical::Center),
    ]
    .spacing(6)
    .align_y(Vertical::Center)
    .padding(Padding {
        top: 0.0,
        right: 4.0,
        bottom: 0.0,
        left: 14.0,
    })
    .into()
}

fn center_section(state: &AppState, accent: iced::Color) -> Element<'_, Message> {
    let input = text_input("Поиск треков и артистов", &state.search_query)
        .id(search_input_id())
        .on_input(Message::SearchInputChanged)
        .on_submit(Message::SearchSubmit)
        .padding([6, 4])
        .size(12)
        .font(typo::FONT_REGULAR)
        .style(theme::search_pill_input)
        .width(Length::Fill);

    let trailing: Element<'_, Message> = if state.search_query.is_empty() {
        container(
            text("Ctrl K")
                .size(10)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        )
        .padding([3, 7])
        .style(theme::kbd_hint_container)
        .into()
    } else {
        button(icons::x(12.0, palette::TEXT_SECONDARY))
            .padding([3, 5])
            .style(theme::ghost_button)
            .on_press(Message::ClearSearch)
            .into()
    };

    let search_pill = container(
        row![icons::search(14.0, palette::TEXT_MUTED), input, trailing]
            .spacing(8)
            .align_y(Vertical::Center),
    )
    .padding([0, 11])
    .height(Length::Fixed(34.0))
    .width(Length::Fill)
    .max_width(layout::SEARCH_PILL_MAX_WIDTH)
    .align_y(Vertical::Center)
    .style(theme::search_pill_container(accent));

    // Interactive segmented source slidebar: click, grab-and-drag, or scroll-wheel across sources
    let active_source_idx = SourceFilter::ALL
        .iter()
        .position(|&f| f == state.source_filter)
        .unwrap_or(0);
    let mut source_labels = row![]
        .spacing(SOURCE_PILL_SPACING)
        .align_y(Vertical::Center);
    for (idx, filter) in SourceFilter::ALL.into_iter().enumerate() {
        let active = state.source_filter == filter;
        let pill_w = SOURCE_PILL_WIDTHS[idx];
        let mut inner = row![].spacing(6).align_y(Vertical::Center);
        if let Some(dot_color) = filter.dot_color() {
            inner = inner.push(
                container(space::horizontal())
                    .width(Length::Fixed(7.0))
                    .height(Length::Fixed(7.0))
                    .style(theme::live_dot(dot_color)),
            );
        }
        inner = inner.push(
            text(filter.label())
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
        );

        source_labels = source_labels.push(
            container(inner)
                .width(Length::Fixed(pill_w))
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
        |idx| {
            let filter = SourceFilter::ALL
                .get(idx)
                .copied()
                .unwrap_or(SourceFilter::All);
            Message::SourceFilterSelected(filter)
        },
        Message::SourceSlideDrag,
        |idx| {
            let filter = SourceFilter::ALL
                .get(idx)
                .copied()
                .unwrap_or(SourceFilter::All);
            Message::SourceSlideRelease(filter)
        },
        source_labels,
    );

    row![search_pill, space::horizontal(), source_bar]
        .spacing(12)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
}

fn right_section(state: &AppState, accent: iced::Color) -> Element<'_, Message> {
    let connected = state.room_pill_status.is_some();

    let room_btn: Element<'_, Message> = match &state.room_pill_status {
        Some(room) => glass_tooltip(
            button(
                container(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(6.0))
                            .height(Length::Fixed(6.0))
                            .style(theme::live_dot(palette::SUCCESS)),
                        icons::headphones(13.0, palette::WHITE),
                        text(room.member_count.to_string())
                            .size(11)
                            .line_height(1.0)
                            .font(typo::FONT_MONO)
                            .color(palette::WHITE),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([0, 12])
            .height(Length::Fixed(30.0))
            .style(theme::room_pill_button(connected, state.rooms_open))
            .on_press(Message::ToggleRoomsModal),
            "Комната прослушивания",
        ),
        None => glass_tooltip(
            button(
                container(icons::message_circle(
                    16.0,
                    if state.rooms_open {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    },
                ))
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::circle_glass_button(state.rooms_open, accent))
            .on_press(Message::ToggleRoomsModal),
            "Совместное прослушивание и чат",
        ),
    };

    let signed_in = state.auth_status.is_authenticated();
    let profile_active = matches!(state.route, Route::Settings);
    let profile_btn = glass_tooltip(
        button(
            container(icons::user(
                16.0,
                if signed_in || profile_active {
                    palette::WHITE
                } else {
                    palette::TEXT_SECONDARY
                },
            ))
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(profile_active, accent))
        .on_press(Message::Navigate(Route::Settings)),
        if signed_in {
            "Аккаунт подключён · Настройки"
        } else {
            "Профиль и настройки"
        },
    );

    let min_btn = button(
        container(icons::minus(14.0, palette::TEXT_SECONDARY))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(42.0))
    .height(Length::Fixed(layout::TOPBAR_HEIGHT))
    .padding(0)
    .style(theme::window_control_button)
    .on_press(Message::WindowMinimize);

    let max_icon: Element<'_, Message> = if state.window_maximized {
        icons::restore(13.0, palette::TEXT_SECONDARY).into()
    } else {
        icons::square(12.0, palette::TEXT_SECONDARY).into()
    };

    let max_btn = button(
        container(max_icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(42.0))
    .height(Length::Fixed(layout::TOPBAR_HEIGHT))
    .padding(0)
    .style(theme::window_control_button)
    .on_press(Message::WindowToggleMaximize);

    let close_btn = button(
        container(icons::x(14.0, palette::TEXT_PRIMARY))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(44.0))
    .height(Length::Fixed(layout::TOPBAR_HEIGHT))
    .padding(0)
    .style(theme::window_close_button)
    .on_press(Message::WindowCloseButtonPressed);

    row![
        room_btn,
        profile_btn,
        space::horizontal().width(Length::Fixed(4.0)),
        row![min_btn, max_btn, close_btn].spacing(0),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .into()
}

fn glass_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
) -> Element<'a, Message> {
    tooltip(
        content,
        container(
            text(label)
                .size(11)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_PRIMARY),
        )
        .padding([6, 10])
        .style(theme::tooltip_container),
        tooltip::Position::Bottom,
    )
    .gap(6.0)
    .into()
}
