use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, container, mouse_area, row, rule, space, text, text_input};
use iced::{Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::{AppState, search_input_id};
use crate::app::theme::{self, layout, palette, typo};
use crate::ui::icons;

/// Custom `42px` frameless integrated topbar:
/// - Left: minimalist app logo mark + title + sidebar collapse toggle
/// - Center: pill-shaped global search bar (`max-width: 420px`, `#16161B`, `1px` `#26262E`)
/// - Right: Room status pill + monochrome SVG window controls (Minimize, Maximize/Restore, Close)
/// - Empty topbar area supports `window::drag` and double-click to maximize/restore.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let left_group = left_section(state);
    let center_group = center_search_section(state);
    let right_group = right_section(state);

    let bar = row![
        container(left_group)
            .width(Length::FillPortion(3))
            .height(Length::Fill)
            .align_y(Vertical::Center),
        container(center_group)
            .width(Length::FillPortion(4))
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        container(right_group)
            .width(Length::FillPortion(3))
            .height(Length::Fill)
            .align_x(Horizontal::Right)
            .align_y(Vertical::Center),
    ]
    .spacing(12)
    .align_y(Vertical::Center)
    .width(Length::Fill)
    .height(Length::Fixed(layout::TOPBAR_HEIGHT));

    let draggable_bar = mouse_area(
        container(bar)
            .width(Length::Fill)
            .height(Length::Fixed(layout::TOPBAR_HEIGHT))
            .style(theme::topbar_container),
    )
    .on_press(Message::WindowDragOrMaximize);

    draggable_bar.into()
}

fn left_section(state: &AppState) -> Element<'_, Message> {
    let sidebar_icon_color = if state.sidebar_collapsed {
        palette::TEXT_PRIMARY
    } else {
        palette::TEXT_SECONDARY
    };

    let collapse_btn = button(icons::panel_left(16.0, sidebar_icon_color))
        .padding([6, 7])
        .style(theme::ghost_button)
        .on_press(Message::ToggleSidebar);

    row![
        row![
            icons::logo_mark(18.0, palette::PLAY_WHITE),
            text("Sona")
                .size(13)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        collapse_btn,
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .padding(Padding {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 14.0,
    })
    .into()
}

fn center_search_section(state: &AppState) -> Element<'_, Message> {
    let input = text_input("Search songs, albums, artists...", &state.search_query)
        .id(search_input_id())
        .on_input(Message::SearchInputChanged)
        .on_submit(Message::SearchSubmit)
        .padding([5, 4])
        .size(12)
        .font(typo::FONT_REGULAR)
        .style(theme::search_pill_input)
        .width(Length::Fill);

    let trailing: Element<'_, Message> = if state.search_query.is_empty() {
        container(
            text("Ctrl+F")
                .size(10)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        )
        .padding([2, 6])
        .style(theme::kbd_hint_container)
        .into()
    } else {
        button(icons::x(12.0, palette::TEXT_SECONDARY))
            .padding([3, 4])
            .style(theme::ghost_button)
            .on_press(Message::ClearSearch)
            .into()
    };

    let pill = container(
        row![icons::search(14.0, palette::TEXT_MUTED), input, trailing,]
            .spacing(8)
            .align_y(Vertical::Center),
    )
    .padding([0, 10])
    .height(Length::Fixed(30.0))
    .width(Length::Fill)
    .max_width(layout::SEARCH_PILL_MAX_WIDTH)
    .align_y(Vertical::Center)
    .style(theme::search_pill_container);

    pill.into()
}

fn right_section(state: &AppState) -> Element<'_, Message> {
    let connected = state.room_pill_status.is_some();

    let room_pill_inner: Element<'_, Message> = match &state.room_pill_status {
        Some(room) => row![
            container(space::horizontal())
                .width(Length::Fixed(6.0))
                .height(Length::Fixed(6.0))
                .style(theme::live_dot(palette::SUCCESS)),
            text(&room.code)
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_PRIMARY),
            icons::users(12.0, palette::TEXT_SECONDARY),
            text(room.member_count.to_string())
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(6)
        .align_y(Vertical::Center)
        .into(),
        None => row![
            icons::users(
                13.0,
                if state.rooms_open {
                    palette::ACCENT
                } else {
                    palette::TEXT_SECONDARY
                }
            ),
            text("Room")
                .size(11)
                .font(typo::FONT_MEDIUM)
                .color(if state.rooms_open {
                    palette::TEXT_PRIMARY
                } else {
                    palette::TEXT_SECONDARY
                }),
        ]
        .spacing(6)
        .align_y(Vertical::Center)
        .into(),
    };

    let room_pill = button(room_pill_inner)
        .padding([4, 10])
        .height(Length::Fixed(26.0))
        .style(theme::room_pill_button(connected, state.rooms_open))
        .on_press(Message::ToggleRoomsModal);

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

    let win_controls = row![min_btn, max_btn, close_btn].spacing(0);

    row![
        room_pill,
        container(rule::vertical(1).style(theme::hairline_rule)).height(Length::Fixed(16.0)),
        win_controls,
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .into()
}
