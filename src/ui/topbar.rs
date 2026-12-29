use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, container, mouse_area, row, space, text, text_input, tooltip};
use iced::{Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::{Message, Route};
use crate::app::state::{AppState, search_input_id};
use crate::app::theme::{self, layout, typo};
use crate::ui::icons;
use crate::updater::UpdateStatus;

/// Clean frameless `48px` content topbar:
/// - Left: navigation history `<` `>`
/// - Center: quiet search pill (`Ctrl K`)
/// - Right: optional update indicator, Listening Room trigger, and native-style window controls.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let left_group = left_section(state);
    let center_group = center_section(state, accent);
    let right_group = right_section(state, accent);

    let bar = row![
        left_group,
        container(center_group)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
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

fn left_section(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let can_back = !state.nav_back.is_empty();
    let can_forward = !state.nav_forward.is_empty();
    let show_brand = state.config.appearance.nav_position
        != crate::storage::config::NavPosition::Left
        || state.config.appearance.nav_mode == crate::storage::config::NavMode::TopTabs;

    let back_btn = button(icons::chevron_left(
        15.0,
        if can_back { tk.text } else { tk.subtle },
    ))
    .padding(6)
    .style(theme::ghost_button)
    .on_press_maybe(can_back.then_some(Message::NavigateBack));

    let fwd_btn = button(icons::chevron_right(
        15.0,
        if can_forward { tk.text } else { tk.subtle },
    ))
    .padding(6)
    .style(theme::ghost_button)
    .on_press_maybe(can_forward.then_some(Message::NavigateForward));

    let mut left = row![].spacing(4).align_y(Vertical::Center);
    if show_brand {
        left = left
            .push(
                button(
                    row![
                        icons::logo_mark(19.0, tk.text),
                        text("Sona")
                            .size(14)
                            .font(typo::bold())
                            .color(tk.text),
                    ]
                    .spacing(7)
                    .align_y(Vertical::Center),
                )
                .padding([3, 6])
                .style(theme::ghost_button)
                .on_press(Message::Navigate(Route::Home)),
            )
            .push(space::horizontal().width(Length::Fixed(6.0)));
    }
    left.push(back_btn)
        .push(fwd_btn)
        .padding(Padding {
            top: 0.0,
            right: 4.0,
            bottom: 0.0,
            left: 14.0,
        })
        .into()
}

fn center_section(state: &AppState, accent: iced::Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let input = text_input(
        t(lang, "Поиск треков и артистов", "Search tracks & artists"),
        &state.search_query,
    )
    .id(search_input_id())
    .on_input(Message::SearchInputChanged)
    .on_submit(Message::SearchSubmit)
    .padding([6, 4])
    .size(12)
    .font(typo::regular())
    .style(theme::search_pill_input)
    .width(Length::Fill);

    let trailing: Element<'_, Message> = if state.search_query.is_empty() {
        container(
            text("Ctrl K")
                .size(10)
                .font(typo::FONT_MONO)
                .color(tk.subtle),
        )
        .padding([3, 7])
        .style(theme::kbd_hint_container)
        .into()
    } else {
        button(icons::x(12.0, tk.muted))
            .padding([3, 5])
            .style(theme::ghost_button)
            .on_press(Message::ClearSearch)
            .into()
    };

    container(
        row![icons::search(14.0, tk.subtle), input, trailing]
            .spacing(8)
            .align_y(Vertical::Center),
    )
    .padding([0, 12])
    .height(Length::Fixed(32.0))
    .width(Length::Fill)
    .max_width(420.0)
    .align_y(Vertical::Center)
    .style(theme::search_pill_container(accent))
    .into()
}

fn right_section(state: &AppState, accent: iced::Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let connected = state.room_pill_status.is_some();

    let update_pill: Option<Element<'_, Message>> = match &state.update_status {
        UpdateStatus::Available(release) => Some(glass_tooltip(
            button(
                container(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(6.0))
                            .height(Length::Fixed(6.0))
                            .style(theme::live_dot(tk.warning)),
                        text(format!("v{} ↑", release.version))
                            .size(11)
                            .line_height(1.0)
                            .font(typo::FONT_MONO)
                            .color(tk.text),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([0, 10])
            .height(Length::Fixed(28.0))
            .style(theme::glass_pill_button)
            .on_press(Message::Navigate(Route::Settings)),
            t(
                lang,
                "Доступно обновление — открыть Настройки",
                "Update available — open Settings",
            ),
        )),
        _ => None,
    };

    let room_btn: Element<'_, Message> = match &state.room_pill_status {
        Some(room) => glass_tooltip(
            button(
                container(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(6.0))
                            .height(Length::Fixed(6.0))
                            .style(theme::live_dot(tk.success)),
                        icons::headphones(13.0, tk.text),
                        text(room.member_count.to_string())
                            .size(11)
                            .line_height(1.0)
                            .font(typo::FONT_MONO)
                            .color(tk.text),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([0, 12])
            .height(Length::Fixed(28.0))
            .style(theme::room_pill_button(connected, state.rooms_open))
            .on_press(Message::ToggleRoomsModal),
            t(lang, "Комната прослушивания", "Listening room"),
        ),
        None => glass_tooltip(
            button(icons::headphones(
                15.0,
                if state.rooms_open { tk.text } else { tk.muted },
            ))
            .padding(7)
            .style(theme::icon_toggle_accent(state.rooms_open, accent))
            .on_press(Message::ToggleRoomsModal),
            t(lang, "Совместное прослушивание", "Listen together"),
        ),
    };

    let ctrl_icon_color = tk.ink(0.72);

    let min_btn = button(
        container(icons::minus(13.0, ctrl_icon_color))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(34.0))
    .height(Length::Fixed(30.0))
    .padding(0)
    .style(theme::window_control_button)
    .on_press(Message::WindowMinimize);

    let max_icon: Element<'_, Message> = if state.window_maximized {
        icons::restore(12.0, ctrl_icon_color).into()
    } else {
        icons::square(11.5, ctrl_icon_color).into()
    };

    let max_btn = button(
        container(max_icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(34.0))
    .height(Length::Fixed(30.0))
    .padding(0)
    .style(theme::window_control_button)
    .on_press(Message::WindowToggleMaximize);

    let close_btn = button(
        container(icons::x(13.0, ctrl_icon_color))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(34.0))
    .height(Length::Fixed(30.0))
    .padding(0)
    .style(theme::window_close_button)
    .on_press(Message::WindowCloseButtonPressed);

    let mini_open = state.mini_window_id.is_some();
    let mini_btn = glass_tooltip(
        button(icons::picture_in_picture(
            15.0,
            if mini_open { tk.text } else { tk.muted },
        ))
        .padding(7)
        .style(theme::icon_toggle_accent(mini_open, accent))
        .on_press(Message::ToggleMiniPlayer),
        t(lang, "Мини-плеер поверх окон", "Always-on-top mini player"),
    );

    let mut right = row![].spacing(6).align_y(Vertical::Center);
    if let Some(pill) = update_pill {
        right = right.push(pill);
    }
    right
        .push(mini_btn)
        .push(room_btn)
        .push(space::horizontal().width(Length::Fixed(6.0)))
        .push(
            row![min_btn, max_btn, close_btn]
                .spacing(4)
                .align_y(Vertical::Center),
        )
        .padding(Padding {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 0.0,
        })
        .into()
}

fn glass_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    tooltip(
        content,
        container(
            text(label)
                .size(11)
                .font(typo::medium())
                .color(tk.text),
        )
        .padding([6, 10])
        .style(theme::tooltip_container),
        tooltip::Position::Bottom,
    )
    .gap(6.0)
    .into()
}
