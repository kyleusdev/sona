use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, row, rule, scrollable, space, text, text_input, toggler,
};
use iced::{Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, palette, typo};
use crate::ui::icons;

/// Floating glassmorphic Real-Time Listening Rooms drawer/modal (`#121216`, `1px` `#26262E`, `14px` radius).
/// Accessible from the topbar Room pill or bottom player bar `users` icon.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let body: Element<'_, Message> = if state.room.state.is_some() {
        connected_view(state)
    } else {
        disconnected_view(state)
    };

    let card = mouse_area(
        container(body)
            .padding(20)
            .width(Length::Fixed(390.0))
            .max_height(560.0)
            .style(theme::glass_modal_container),
    )
    .on_press(Message::Noop);

    let backdrop = mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Right)
            .align_y(Vertical::Top)
            .padding(Padding {
                top: layout::TOPBAR_HEIGHT + 12.0,
                right: 16.0,
                bottom: layout::PLAYER_BAR_HEIGHT + 16.0,
                left: 16.0,
            })
            .style(theme::modal_backdrop),
    )
    .on_press(Message::ToggleRoomsModal);

    backdrop.into()
}

fn disconnected_view(state: &AppState) -> Element<'_, Message> {
    let header = row![
        row![
            icons::users(16.0, palette::TEXT_PRIMARY),
            text("Listening Room")
                .size(15)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        space::horizontal(),
        button(icons::x(14.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleRoomsModal),
    ]
    .align_y(Vertical::Center);

    let name_block = column![
        text("DISPLAY NAME")
            .size(10)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_SECONDARY),
        text_input("Your name", &state.room.display_name_input)
            .on_input(Message::RoomDisplayNameChanged)
            .padding([9, 12])
            .size(13)
            .style(theme::quiet_input)
            .width(Length::Fill),
    ]
    .spacing(5);

    let server_block = column![
        text("ROOM SERVER URL")
            .size(10)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_SECONDARY),
        text_input(
            "https://your-worker.workers.dev",
            &state.room.server_url_input
        )
        .on_input(Message::RoomServerUrlChanged)
        .padding([9, 12])
        .size(12)
        .font(typo::FONT_MONO)
        .style(theme::quiet_input)
        .width(Length::Fill),
    ]
    .spacing(5);

    let create_btn = button(
        row![
            icons::plus(14.0, palette::BG_BASE),
            text(if state.room.connecting {
                "Connecting..."
            } else {
                "Create Room"
            })
            .size(13)
            .font(typo::FONT_MEDIUM),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding([10, 14])
    .style(theme::accent_button)
    .on_press_maybe((!state.room.connecting).then_some(Message::RoomCreateClicked));

    let join_row = row![
        text_input("Room code (e.g. RYK-492)", &state.room.join_code_input)
            .on_input(Message::RoomJoinCodeChanged)
            .on_submit(Message::RoomJoinClicked)
            .padding([9, 12])
            .size(13)
            .font(typo::FONT_MONO)
            .style(theme::quiet_input)
            .width(Length::Fill),
        button(text("Join").size(12).font(typo::FONT_MEDIUM))
            .padding([9, 16])
            .style(theme::secondary_button)
            .on_press_maybe(
                (!state.room.connecting && state.room.join_code_input.trim().len() >= 3)
                    .then_some(Message::RoomJoinClicked),
            ),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut content = column![
        header,
        text("Listen together in real time with synchronized playback and chat via Cloudflare Durable Objects.")
            .size(12)
            .color(palette::TEXT_SECONDARY),
        name_block,
        server_block,
        create_btn,
        rule::horizontal(1).style(theme::hairline_rule),
        column![
            text("JOIN WITH CODE")
                .size(10)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_MUTED),
            join_row,
        ]
        .spacing(6),
    ]
    .spacing(12)
    .width(Length::Fill);

    if let Some(err) = &state.room.error {
        content = content.push(
            container(
                row![
                    icons::alert(13.0, palette::WARNING),
                    text(err).size(11).color(palette::WARNING),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::status_badge(palette::WARNING_BG, palette::WARNING)),
        );
    }

    content.into()
}

fn connected_view(state: &AppState) -> Element<'_, Message> {
    let Some(room_state) = &state.room.state else {
        return disconnected_view(state);
    };

    let is_host = state.room.is_local_host();

    let copy_icon: Element<'_, Message> = if state.room.copied_feedback {
        icons::check(13.0, palette::SUCCESS).into()
    } else {
        icons::copy(13.0, palette::TEXT_SECONDARY).into()
    };

    let code_pill = row![
        container(space::horizontal())
            .width(Length::Fixed(6.0))
            .height(Length::Fixed(6.0))
            .style(theme::live_dot(palette::SUCCESS)),
        text(&room_state.room_code)
            .size(13)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_PRIMARY),
        button(copy_icon)
            .padding(4)
            .style(theme::ghost_button)
            .on_press(Message::RoomCopyCode),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    let header = row![
        code_pill,
        space::horizontal(),
        button(icons::refresh_cw(13.0, palette::TEXT_SECONDARY))
            .padding(5)
            .style(theme::ghost_button)
            .on_press(Message::RoomSyncRequest),
        button(
            row![
                icons::log_out(13.0, palette::DANGER),
                text("Leave")
                    .size(11)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::DANGER),
            ]
            .spacing(5)
            .align_y(Vertical::Center),
        )
        .padding([5, 10])
        .style(theme::ghost_button)
        .on_press(Message::RoomLeaveClicked),
        button(icons::x(14.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleRoomsModal),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    // Sync status & RTT indicator
    let sync_label = match state.room.rtt_ms {
        Some(rtt) => format!("Synced · {rtt} ms RTT"),
        None => "Syncing clock...".to_owned(),
    };

    let sync_row = row![
        container(
            row![
                icons::check(11.0, palette::SUCCESS),
                text(sync_label)
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(palette::SUCCESS),
            ]
            .spacing(5)
            .align_y(Vertical::Center),
        )
        .padding([3, 8])
        .style(theme::status_badge(palette::SUCCESS_BG, palette::SUCCESS)),
        space::horizontal(),
        text(if room_state.settings.collaborative {
            "Everyone can control"
        } else {
            "Host only"
        })
        .size(11)
        .color(palette::TEXT_MUTED),
    ]
    .align_y(Vertical::Center);

    // Members list
    let mut members_col = column![
        text(format!("LISTENERS ({})", room_state.members.len()))
            .size(10)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(5)
    .width(Length::Fill);

    for member in &room_state.members {
        let is_self = state.room.member_id.as_deref() == Some(member.id.as_str());
        let name_label = if is_self {
            format!("{} (You)", member.name)
        } else {
            member.name.clone()
        };

        let mut member_row = row![
            text(name_label)
                .size(12)
                .font(if is_self {
                    typo::FONT_MEDIUM
                } else {
                    typo::FONT_REGULAR
                })
                .color(palette::TEXT_PRIMARY),
            space::horizontal(),
        ]
        .align_y(Vertical::Center);

        if member.is_host {
            member_row = member_row.push(
                container(
                    text("HOST")
                        .size(9)
                        .font(typo::FONT_MONO)
                        .color(palette::ACCENT),
                )
                .padding([2, 6])
                .style(theme::status_badge(palette::ACCENT_SOFT, palette::ACCENT)),
            );
        }

        members_col = members_col.push(
            container(member_row)
                .padding([6, 10])
                .width(Length::Fill)
                .style(theme::elevated_container),
        );
    }

    // Minimalist Room Chat panel
    let mut chat_list = column![].spacing(6).width(Length::Fill);
    if state.room.chat_messages.is_empty() {
        chat_list = chat_list.push(
            text("No messages yet. Say hello to the room.")
                .size(12)
                .color(palette::TEXT_MUTED),
        );
    } else {
        for msg in &state.room.chat_messages {
            chat_list = chat_list.push(
                column![
                    row![
                        text(&msg.sender)
                            .size(11)
                            .font(typo::FONT_MEDIUM)
                            .color(palette::TEXT_HEADER),
                        space::horizontal(),
                        text(format_chat_time(msg.ts))
                            .size(10)
                            .font(typo::FONT_MONO)
                            .color(palette::TEXT_MUTED),
                    ]
                    .align_y(Vertical::Center),
                    text(&msg.text).size(12).color(palette::TEXT_SECONDARY),
                ]
                .spacing(2)
                .width(Length::Fill),
            );
        }
    }

    let chat_scroll = container(
        scrollable(container(chat_list).padding([6, 8]).width(Length::Fill))
            .height(Length::Fixed(160.0))
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .style(theme::card_container);

    let chat_input_row = row![
        text_input("Send a message...", &state.room.chat_input)
            .on_input(Message::RoomChatInputChanged)
            .on_submit(Message::RoomChatSubmit)
            .padding([8, 10])
            .size(12)
            .style(theme::quiet_input)
            .width(Length::Fill),
        button(icons::send(14.0, palette::BG_BASE))
            .padding([8, 10])
            .style(theme::accent_button)
            .on_press_maybe(
                (!state.room.chat_input.trim().is_empty()).then_some(Message::RoomChatSubmit),
            ),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    let mut content = column![header, sync_row].spacing(10).width(Length::Fill);

    if is_host {
        content = content.push(
            column![
                row![
                    text("Collaborative controls")
                        .size(12)
                        .color(palette::TEXT_SECONDARY),
                    space::horizontal(),
                    toggler(room_state.settings.collaborative)
                        .on_toggle(Message::RoomToggleCollaborative)
                        .size(15)
                        .style(theme::quiet_toggler),
                ]
                .align_y(Vertical::Center),
                row![
                    text("Allow guests to queue")
                        .size(12)
                        .color(palette::TEXT_SECONDARY),
                    space::horizontal(),
                    toggler(room_state.settings.allow_guest_queue)
                        .on_toggle(Message::RoomToggleGuestQueue)
                        .size(15)
                        .style(theme::quiet_toggler),
                ]
                .align_y(Vertical::Center),
                button(
                    text("Close Room for Everyone")
                        .size(11)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::DANGER),
                )
                .padding([5, 10])
                .style(theme::ghost_button)
                .on_press(Message::RoomCloseClicked),
            ]
            .spacing(6),
        );
    }

    content = content
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(
            scrollable(members_col)
                .height(Length::Shrink)
                .width(Length::Fill),
        )
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(
            column![
                text("ROOM CHAT")
                    .size(10)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::TEXT_MUTED),
                chat_scroll,
                chat_input_row,
            ]
            .spacing(6)
            .width(Length::Fill),
        );

    content.into()
}

fn format_chat_time(ts_ms: i64) -> String {
    let total_secs = (ts_ms / 1000).rem_euclid(86_400);
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    format!("{hours:02}:{mins:02}")
}
