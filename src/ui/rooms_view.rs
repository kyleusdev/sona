use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, row, rule, scrollable, space, text, text_input,
};
use iced::{Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, RoomTab};
use crate::app::theme::{self, layout, palette, typo};
use crate::audio::commands::PlaybackState;
use crate::rooms::MemberStatus;
use crate::storage::config::Language;
use crate::ui::animated_controls::{
    animated_collapse, animated_toggle, interactive_equal_slidebar, slidebar_label,
};
use crate::ui::components::{
    cover_art, cover_art_playing, loading_dots_indicator, source_dot_color, truncate_text,
};
use crate::ui::icons;
use crate::ytm::models::format_seconds;

/// Floating frosted-glass Listening Room popover matching Video 1 (`Новая комната` & active room card):
/// - Disconnected: `"Новая комната"` (`По приглашению`), current track preview card, room name input,
///   `"Что могут гости"` toggles card, `"Создать комнату"` CTA, plus quick Join by Code & server settings
/// - Connected: room title/code + `"Вы ведущий"`, playing track card with circular Play/Pause,
///   members count + `"Пригласить"` + `"Завершить"`, segmented 3-tab switcher (`Очередь | Чат | Участники`).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let progress = state
        .anim
        .rooms_modal
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    let body: Element<'_, Message> = if state.room.state.is_some() {
        connected_view(state, accent)
    } else {
        disconnected_view(state, accent)
    };

    let slide_y = (1.0 - progress) * 14.0;

    let card = mouse_area(
        container(body)
            .padding(20)
            .width(Length::Fixed(415.0))
            .max_height(610.0)
            .style(theme::glass_modal_tinted(accent, 0.25 + 0.75 * progress)),
    )
    .on_press(Message::Noop);

    mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Right)
            .align_y(Vertical::Top)
            .padding(Padding {
                top: layout::TOPBAR_HEIGHT + 10.0 + slide_y,
                right: 16.0,
                bottom: layout::PLAYER_DOCK_TOTAL_HEIGHT + 12.0,
                left: 16.0,
            })
            .style(theme::modal_backdrop_animated(progress * 0.65)),
    )
    .on_press(Message::ToggleRoomsModal)
    .into()
}

fn disconnected_view(state: &AppState, accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let header = row![
        column![
            text(t(lang, "Новая комната", "New Room"))
                .size(18)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
            text(t(lang, "По приглашению", "Invite only"))
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(2),
        space::horizontal(),
        button(icons::settings(
            15.0,
            if state.room.server_expanded {
                palette::accent_bright(accent)
            } else {
                palette::TEXT_SECONDARY
            }
        ))
        .padding(6)
        .style(theme::ghost_button)
        .on_press(Message::ToggleRoomServerConfig),
        button(icons::x(15.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleRoomsModal),
    ]
    .spacing(4)
    .align_y(Vertical::Center);

    let mut content = column![header].spacing(14).width(Length::Fill);

    // Current track preview card ("Первый трек") matching Video 1 00:08
    if let Some(curr) = &state.queue.current {
        let preview = container(
            row![
                cover_art(&state.image_cache, curr.best_thumbnail_url(), 52.0, 10.0),
                column![
                    text(t(lang, "Первый трек", "Starting track"))
                        .size(11)
                        .color(palette::TEXT_MUTED),
                    text(truncate_text(&curr.title, 26))
                        .size(14)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(6.0))
                            .height(Length::Fixed(6.0))
                            .style(theme::live_dot(source_dot_color(curr))),
                        text(truncate_text(&curr.artist_display(), 26))
                            .size(12)
                            .color(palette::TEXT_SECONDARY),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::glass_card_container(accent));

        content = content.push(preview);
    }

    // Room name input
    let room_name_block = column![
        text(t(lang, "Название комнаты", "Room name"))
            .size(12)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_PRIMARY),
        text_input(
            t(
                lang,
                "Введите название (например, для двоих)",
                "Enter a name (e.g. Chill Night)",
            ),
            &state.room.room_name_input
        )
        .on_input(Message::RoomNameChanged)
        .padding([10, 12])
        .size(13)
        .style(theme::quiet_input)
        .width(Length::Fill),
    ]
    .spacing(6);
    content = content.push(room_name_block);

    // Guest permissions card
    let perms_card = container(
        column![
            row![
                icons::list_plus(15.0, palette::TEXT_SECONDARY),
                text(t(lang, "Добавлять треки", "Add tracks"))
                    .size(13)
                    .color(palette::TEXT_PRIMARY),
                space::horizontal(),
                animated_toggle(
                    state.anim.toggles.room_guest_queue,
                    state.room.allow_guest_queue,
                    18.0,
                    Message::RoomToggleGuestQueue,
                ),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                icons::play(13.0, palette::TEXT_SECONDARY),
                text(t(lang, "Управлять плеером", "Control playback"))
                    .size(13)
                    .color(palette::TEXT_PRIMARY),
                space::horizontal(),
                animated_toggle(
                    state.anim.toggles.room_collaborative,
                    state.config.rooms.collaborative,
                    18.0,
                    Message::RoomToggleCollaborative,
                ),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        ]
        .spacing(10),
    )
    .padding(14)
    .width(Length::Fill)
    .style(theme::glass_card_container(accent));

    content = content.push(
        column![
            text(t(lang, "Что могут гости", "Guest permissions"))
                .size(12)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_PRIMARY),
            perms_card,
        ]
        .spacing(6),
    );

    let srv_t = state
        .anim
        .room_server_config
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);
    if srv_t > 0.01 {
        let srv_box = container(
            column![
                text(t(lang, "Ваше имя", "Your name"))
                    .size(11)
                    .color(palette::TEXT_SECONDARY),
                text_input(
                    t(lang, "Имя слушателя", "Display name"),
                    &state.room.display_name_input
                )
                .on_input(Message::RoomDisplayNameChanged)
                .padding([8, 10])
                .size(12)
                .style(theme::quiet_input)
                .width(Length::Fill),
            ]
            .spacing(6),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::elevated_container);

        content = content.push(animated_collapse(srv_t, 82.0, srv_box));
    }

    let create_row: Element<'_, Message> = if state.room.connecting {
        row![
            container(
                row![
                    loading_dots_indicator(state.anim.time, palette::TEXT_PRIMARY, 3.4),
                    text(t(lang, "Подключение к комнате...", "Connecting to room...",))
                        .size(12)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_PRIMARY),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([10, 12])
            .style(theme::glass_card_container(accent)),
            button(
                text(t(lang, "Отмена", "Cancel"))
                    .size(12)
                    .font(typo::FONT_MEDIUM)
            )
            .padding([10, 14])
            .style(theme::danger_glass_button)
            .on_press(Message::RoomCancelConnect),
        ]
        .spacing(8)
        .align_y(Vertical::Center)
        .into()
    } else {
        button(
            container(
                text(t(lang, "Создать комнату", "Create room"))
                    .size(13)
                    .font(typo::FONT_SEMIBOLD),
            )
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding([11, 16])
        .style(theme::accent_button_tinted(accent))
        .on_press(Message::RoomCreateClicked)
        .into()
    };

    let join_row = row![
        text_input(
            t(
                lang,
                "Код комнаты (например, RYK-492)",
                "Room code (e.g. RYK-492)",
            ),
            &state.room.join_code_input
        )
        .on_input(Message::RoomJoinCodeChanged)
        .on_submit(Message::RoomJoinClicked)
        .padding([9, 12])
        .size(12)
        .font(typo::FONT_MONO)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(t(lang, "Войти", "Join"))
                .size(12)
                .font(typo::FONT_MEDIUM)
        )
        .padding([9, 16])
        .style(theme::glass_pill_button)
        .on_press_maybe(
            (state.room.join_code_input.trim().len() >= 3).then_some(Message::RoomJoinClicked),
        ),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    content = content
        .push(create_row)
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(
            column![
                text(t(lang, "Присоединиться по коду", "Join by code"))
                    .size(11)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::TEXT_MUTED),
                join_row,
            ]
            .spacing(6),
        );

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

    scrollable(content).height(Length::Shrink).into()
}

fn connected_view(state: &AppState, accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let Some(room_state) = &state.room.state else {
        return disconnected_view(state, accent);
    };

    let is_host = state.room.is_local_host();
    let synced_name = room_state
        .room_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let local = state.room.room_name_input.trim();
            (!local.is_empty()).then_some(local)
        });
    let title = match synced_name {
        Some(name) => format!("{} · {}", truncate_text(name, 20), room_state.room_code),
        None => room_state.room_code.clone(),
    };

    let sync_state_tag = if state.room.drift_controller.active_nudge_speed().is_some() {
        t(lang, "подгонка", "aligning")
    } else {
        t(lang, "синхр.", "synced")
    };
    let ms_unit = t(lang, "мс", "ms");
    let role_sub = if state.room.connecting {
        t(lang, "Восстанавливаем соединение…", "Reconnecting…").to_owned()
    } else {
        match (is_host, state.room.rtt_ms) {
            (true, Some(rtt)) => format!(
                "{} · {sync_state_tag} · {rtt} {ms_unit}",
                t(lang, "Вы ведущий", "Host")
            ),
            (true, None) => t(lang, "Вы ведущий · синхронизация…", "Host · syncing…").to_owned(),
            (false, Some(rtt)) => format!(
                "{} · {sync_state_tag} · {rtt} {ms_unit}",
                t(lang, "Участник", "Listener")
            ),
            (false, None) => t(lang, "Участник · синхронизация…", "Listener · syncing…").to_owned(),
        }
    };

    let header = row![
        column![
            text(title)
                .size(18)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
            text(role_sub).size(12).color(palette::TEXT_SECONDARY),
        ]
        .spacing(2),
        space::horizontal(),
        button(icons::settings(
            15.0,
            if state.room.settings_open {
                palette::accent_bright(accent)
            } else {
                palette::TEXT_SECONDARY
            }
        ))
        .padding(6)
        .style(theme::ghost_button)
        .on_press(Message::ToggleRoomSettings),
        button(icons::x(15.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleRoomsModal),
    ]
    .spacing(4)
    .align_y(Vertical::Center);

    // Active track card inside the room
    let play_icon: Element<'_, Message> = match state.player.playback_state {
        PlaybackState::Loading | PlaybackState::Buffering => {
            loading_dots_indicator(state.anim.time, palette::BG_BASE, 3.4)
        }
        PlaybackState::Playing => icons::pause(15.0, palette::BG_BASE).into(),
        PlaybackState::Paused | PlaybackState::Stopped => {
            icons::play(15.0, palette::BG_BASE).into()
        }
    };

    let (np_title, np_artist, np_cover) = match &state.queue.current {
        Some(t) => (
            truncate_text(&t.title, 24),
            truncate_text(&t.artist_display(), 24),
            t.best_thumbnail_url(),
        ),
        None => (
            t(lang, "Трек не выбран", "No track selected").to_owned(),
            t(lang, "Включите любой трек", "Play any track").to_owned(),
            None,
        ),
    };

    let now_card = container(
        row![
            cover_art_playing(
                &state.image_cache,
                np_cover,
                46.0,
                10.0,
                state.queue.current.is_some(),
                state.visualizer.mini_bars,
                accent,
            ),
            column![
                text(np_title)
                    .size(14)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::WHITE),
                text(np_artist).size(12).color(palette::TEXT_SECONDARY),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(
                container(play_icon)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .width(Length::Fixed(38.0))
            .height(Length::Fixed(38.0))
            .padding(0)
            .style(theme::play_circle_accent(accent))
            .on_press_maybe(
                state
                    .room
                    .can_broadcast()
                    .then_some(Message::TogglePlayPause)
            ),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    )
    .padding(12)
    .width(Length::Fill)
    .style(theme::glass_card_container(accent));

    // Presence + Invite + Finish row (exact match to Video 1 00:12-00:18)
    let mut avatar_stack = row![].spacing(4).align_y(Vertical::Center);
    for m in room_state.members.iter().take(3) {
        avatar_stack = avatar_stack.push(member_avatar(&m.name, 26.0, accent));
    }
    avatar_stack = avatar_stack.push(
        text(room_state.members.len().to_string())
            .size(12)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_SECONDARY),
    );

    let invite_btn = button(
        row![
            if state.room.copied_feedback {
                icons::check(13.0, palette::SUCCESS)
            } else {
                icons::user_plus(13.0, palette::TEXT_PRIMARY)
            },
            text(if state.room.copied_feedback {
                t(lang, "Скопировано", "Copied")
            } else {
                t(lang, "Пригласить", "Invite")
            })
            .size(12)
            .font(typo::FONT_MEDIUM),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .padding([7, 12])
    .style(theme::glass_pill_button)
    .on_press(Message::RoomCopyCode);

    let end_btn = button(
        text(if is_host {
            t(lang, "Завершить", "End")
        } else {
            t(lang, "Выйти", "Leave")
        })
        .size(12)
        .font(typo::FONT_MEDIUM),
    )
    .padding([7, 13])
    .style(theme::danger_glass_button)
    .on_press(if is_host {
        Message::RoomCloseClicked
    } else {
        Message::RoomLeaveClicked
    });

    let actions_row = row![avatar_stack, space::horizontal(), invite_btn, end_btn]
        .spacing(8)
        .align_y(Vertical::Center);

    // Optional expanded host settings drawer
    let mut top_section = column![header, now_card, actions_row]
        .spacing(12)
        .width(Length::Fill);

    let room_set_t = state
        .anim
        .room_settings
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);
    if is_host && room_set_t > 0.01 {
        let host_drawer = container(
            column![
                row![
                    text(t(
                        lang,
                        "Гости управляют плеером",
                        "Guests control playback",
                    ))
                    .size(12)
                    .color(palette::TEXT_PRIMARY),
                    space::horizontal(),
                    animated_toggle(
                        state.anim.toggles.room_collaborative,
                        room_state.settings.collaborative,
                        16.0,
                        Message::RoomToggleCollaborative,
                    ),
                ]
                .align_y(Vertical::Center),
                row![
                    text(t(lang, "Гости добавляют треки", "Guests add tracks"))
                        .size(12)
                        .color(palette::TEXT_PRIMARY),
                    space::horizontal(),
                    animated_toggle(
                        state.anim.toggles.room_guest_queue,
                        room_state.settings.allow_guest_queue,
                        16.0,
                        Message::RoomToggleGuestQueue,
                    ),
                ]
                .align_y(Vertical::Center),
            ]
            .spacing(8),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::elevated_container);

        top_section = top_section.push(animated_collapse(room_set_t, 78.0, host_drawer));
    }

    // 3-tab segmented switcher: Queue N | Chat | Members
    let q_count = room_state.queue.len();
    let q_label = if q_count > 0 {
        format!("{} {q_count}", t(lang, "Очередь", "Queue"))
    } else {
        t(lang, "Очередь", "Queue").to_owned()
    };

    const ROOM_TABS: [RoomTab; 3] = [RoomTab::Queue, RoomTab::Chat, RoomTab::Participants];
    let active_room_tab = match state.room.active_tab {
        RoomTab::Queue => 0,
        RoomTab::Chat => 1,
        RoomTab::Participants => 2,
    };

    let tabs = interactive_equal_slidebar(
        ROOM_TABS.len(),
        active_room_tab,
        state.anim.room_tab_pill.value,
        4.0,
        Length::Fill,
        30.0,
        8.0,
        4.0,
        1.0,
        |idx| Message::RoomTabSelected(ROOM_TABS[idx]),
        row![
            slidebar_label(q_label, state.room.active_tab == RoomTab::Queue, 12.0),
            slidebar_label(
                t(lang, "Чат", "Chat"),
                state.room.active_tab == RoomTab::Chat,
                12.0,
            ),
            slidebar_label(
                t(lang, "Участники", "Members"),
                state.room.active_tab == RoomTab::Participants,
                12.0,
            ),
        ]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill),
    );

    let tab_body: Element<'_, Message> = match state.room.active_tab {
        RoomTab::Queue => room_queue_tab(state, accent),
        RoomTab::Chat => room_chat_tab(state, accent),
        RoomTab::Participants => room_participants_tab(state, accent),
    };

    column![top_section, tabs, tab_body]
        .spacing(12)
        .width(Length::Fill)
        .into()
}

fn room_queue_tab(state: &AppState, _accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let Some(room_state) = &state.room.state else {
        return space::vertical().into();
    };

    let mut list = column![].spacing(6).width(Length::Fill);
    let total = room_state.queue.len();

    if room_state.queue.is_empty() {
        list = list.push(
            container(
                text(t(
                    lang,
                    "Общая очередь пуста. Добавьте треки кнопкой ниже или через ••• у любого трека.",
                    "Shared queue is empty. Add tracks below or via the ••• menu on any track.",
                ))
                .size(12)
                .color(palette::TEXT_MUTED),
            )
            .padding(16)
            .width(Length::Fill),
        );
    } else {
        let can_play_item = state.room.can_broadcast();
        let can_edit_queue = !state.room.connecting
            && (room_state.settings.collaborative
                || room_state.settings.allow_guest_queue
                || state.room.is_local_host());
        for (idx, rt) in room_state.queue.iter().enumerate() {
            let dur = rt
                .duration
                .map(format_seconds)
                .unwrap_or_else(|| "--:--".to_owned());

            let artist_line = match rt.added_by_name.as_deref() {
                Some(adder) if !adder.is_empty() => format!(
                    "{} · {}",
                    truncate_text(&rt.artist, 15),
                    truncate_text(adder, 10)
                ),
                _ => truncate_text(&rt.artist, 22),
            };

            let track_info = button(
                row![
                    cover_art(&state.image_cache, rt.cover_url.as_deref(), 38.0, 8.0),
                    column![
                        text(truncate_text(&rt.title, 21))
                            .size(13)
                            .font(typo::FONT_MEDIUM)
                            .color(palette::WHITE),
                        text(artist_line).size(11).color(palette::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .padding(0)
            .width(Length::Fill)
            .style(theme::ghost_button)
            .on_press_maybe(can_play_item.then_some(Message::RoomPlayQueueItem(idx)));

            let item_row = row![
                track_info,
                text(dur)
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(palette::TEXT_MUTED),
                button(icons::chevron_up(12.0, palette::TEXT_MUTED))
                    .padding(4)
                    .style(theme::ghost_button)
                    .on_press_maybe((can_edit_queue && idx > 0).then_some(
                        Message::RoomMoveQueueItem {
                            from: idx,
                            to: idx.saturating_sub(1),
                        }
                    )),
                button(icons::chevron_down(12.0, palette::TEXT_MUTED))
                    .padding(4)
                    .style(theme::ghost_button)
                    .on_press_maybe((can_edit_queue && idx + 1 < total).then_some(
                        Message::RoomMoveQueueItem {
                            from: idx,
                            to: idx + 1,
                        }
                    )),
                button(icons::trash_2(13.0, palette::TEXT_MUTED))
                    .padding(5)
                    .style(theme::ghost_button)
                    .on_press_maybe(can_edit_queue.then_some(Message::RoomRemoveQueueIndex(idx))),
            ]
            .spacing(5)
            .align_y(Vertical::Center);

            list = list.push(
                container(item_row)
                    .padding([6, 8])
                    .width(Length::Fill)
                    .style(theme::elevated_container),
            );
        }
    }

    let add_btn = button(
        container(
            row![
                icons::list_plus(15.0, palette::TEXT_PRIMARY),
                text(t(lang, "Добавить текущий трек", "Add current track"))
                    .size(12)
                    .font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding([10, 14])
    .style(theme::glass_pill_button)
    .on_press_maybe(
        state
            .queue
            .current
            .as_ref()
            .map(|t| Message::RoomAddTrackToQueue(t.clone())),
    );

    let mut footer_row = row![add_btn].spacing(8).align_y(Vertical::Center);
    if !room_state.queue.is_empty()
        && !state.room.connecting
        && (room_state.settings.collaborative
            || room_state.settings.allow_guest_queue
            || state.room.is_local_host())
    {
        footer_row = footer_row.push(
            button(icons::trash_2(14.0, palette::TEXT_SECONDARY))
                .padding([10, 12])
                .style(theme::glass_pill_button)
                .on_press(Message::RoomClearQueue),
        );
    }

    column![
        scrollable(list)
            .height(Length::Fixed(215.0))
            .width(Length::Fill),
        footer_row,
    ]
    .spacing(10)
    .width(Length::Fill)
    .into()
}

fn room_chat_tab(state: &AppState, accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let mut chat_list = column![].spacing(10).width(Length::Fill);

    if state.room.chat_messages.is_empty() {
        chat_list = chat_list.push(
            container(
                text(t(
                    lang,
                    "Сообщений пока нет. Напишите что-нибудь в чат комнаты.",
                    "No messages yet. Say hello in the room chat.",
                ))
                .size(12)
                .color(palette::TEXT_MUTED),
            )
            .padding(16)
            .width(Length::Fill),
        );
    } else {
        for msg in &state.room.chat_messages {
            chat_list = chat_list.push(
                row![
                    member_avatar(&msg.sender, 28.0, accent),
                    column![
                        row![
                            text(&msg.sender)
                                .size(12)
                                .font(typo::FONT_SEMIBOLD)
                                .color(palette::WHITE),
                            text(format_chat_time(msg.ts))
                                .size(10)
                                .font(typo::FONT_MONO)
                                .color(palette::TEXT_MUTED),
                        ]
                        .spacing(8)
                        .align_y(Vertical::Center),
                        text(&msg.text).size(13).color(palette::TEXT_PRIMARY),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Vertical::Top),
            );
        }
    }

    let chat_scroll = container(
        scrollable(container(chat_list).padding([6, 8]).width(Length::Fill))
            .height(Length::Fixed(215.0))
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .style(theme::glass_card_container(accent));

    let chat_input_row = row![
        text_input(t(lang, "Сообщение", "Message"), &state.room.chat_input)
            .on_input(Message::RoomChatInputChanged)
            .on_submit(Message::RoomChatSubmit)
            .padding([9, 12])
            .size(12)
            .style(theme::quiet_input)
            .width(Length::Fill),
        button(icons::send(14.0, palette::BG_BASE))
            .padding([9, 12])
            .style(theme::accent_button_tinted(accent))
            .on_press_maybe(
                (!state.room.chat_input.trim().is_empty()).then_some(Message::RoomChatSubmit),
            ),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut reactions = row![].spacing(6).align_y(Vertical::Center);
    for label in ["♥", "♫", "+1", "★"] {
        reactions = reactions.push(
            button(text(label).size(12))
                .padding([4, 10])
                .style(theme::glass_pill_button)
                .on_press_maybe((!state.room.connecting).then_some(Message::RoomReaction(label))),
        );
    }

    let mut body = column![chat_scroll].spacing(8).width(Length::Fill);
    if !state.room.reactions.is_empty() {
        let mut live_bar = row![].spacing(6).align_y(Vertical::Center);
        for (rx, _) in state.room.reactions.iter().rev().take(4) {
            live_bar = live_bar.push(
                container(
                    text(format!(
                        "{} {}",
                        rx.emoji,
                        truncate_text(&rx.sender_name, 10)
                    ))
                    .size(11)
                    .color(palette::TEXT_PRIMARY),
                )
                .padding([3, 8])
                .style(theme::elevated_container),
            );
        }
        body = body.push(live_bar);
    }
    body.push(reactions).push(chat_input_row).into()
}

fn room_participants_tab(state: &AppState, accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let Some(room_state) = &state.room.state else {
        return space::vertical().into();
    };

    let mut members_col = column![].spacing(8).width(Length::Fill);

    let local_is_host = state.room.is_local_host();
    for member in &room_state.members {
        let is_self = state.room.member_id.as_deref() == Some(member.id.as_str());
        let name_label = if is_self {
            match lang {
                Language::Ru => format!("{} · Вы", member.name),
                Language::En => format!("{} · You", member.name),
            }
        } else {
            member.name.clone()
        };
        let listening = room_state.playback.is_playing
            && (member.status == MemberStatus::Playing
                || room_state
                    .playback
                    .current_track
                    .as_ref()
                    .is_some_and(|t| member.listening_to.as_ref() == Some(&t.video_id)));
        let buffering = member.status == MemberStatus::Buffering;

        let dot_color = if state.room.connecting {
            palette::TEXT_MUTED
        } else if listening {
            palette::SUCCESS
        } else if buffering {
            palette::WARNING
        } else {
            palette::TEXT_SECONDARY
        };

        let base_status = if state.room.connecting {
            t(lang, "Нет связи", "Disconnected")
        } else if buffering {
            t(lang, "Буферизация…", "Buffering…")
        } else if listening && member.is_host {
            t(lang, "Ведущий · слушает трек", "Host · listening")
        } else if listening {
            t(lang, "Слушает трек", "Listening")
        } else if member.status == MemberStatus::Paused {
            if member.is_host {
                t(lang, "Ведущий · на паузе", "Host · paused")
            } else {
                t(lang, "На паузе", "Paused")
            }
        } else if member.is_host {
            t(lang, "Ведущий", "Host")
        } else if room_state.settings.collaborative {
            t(lang, "Может управлять плеером", "Can control playback")
        } else if room_state.settings.allow_guest_queue {
            t(lang, "Может добавлять треки", "Can add tracks")
        } else {
            t(lang, "Слушатель", "Listener")
        };

        let subtitle = match member.rtt_ms {
            Some(rtt) if !state.room.connecting => {
                format!("{base_status} · {rtt} {}", t(lang, "мс", "ms"))
            }
            _ => base_status.to_owned(),
        };

        let mut member_row = row![
            member_avatar(&member.name, 34.0, accent),
            column![
                text(name_label)
                    .size(13)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::WHITE),
                row![
                    container(space::horizontal())
                        .width(Length::Fixed(6.0))
                        .height(Length::Fixed(6.0))
                        .style(theme::live_dot(dot_color)),
                    text(subtitle).size(11).color(palette::TEXT_SECONDARY),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Vertical::Center);

        if member.is_host {
            member_row = member_row.push(icons::crown(16.0, palette::accent_bright(accent)));
        } else if local_is_host && !is_self && !state.room.connecting {
            member_row = member_row.push(
                button(
                    text(t(lang, "Ведущий", "Make host"))
                        .size(10)
                        .color(palette::TEXT_SECONDARY),
                )
                .padding([4, 8])
                .style(theme::glass_pill_button)
                .on_press(Message::RoomTransferHost(member.id.clone())),
            );
        }

        members_col = members_col.push(
            container(member_row)
                .padding([8, 10])
                .width(Length::Fill)
                .style(theme::elevated_container),
        );
    }

    members_col = members_col.push(
        text(t(
            lang,
            "Настройки прав гостей можно изменить через значок шестерёнки в правом верхнем углу комнаты.",
            "Guest permissions can be changed using the gear icon in the top-right corner of the room.",
        ))
        .size(11)
        .color(palette::TEXT_MUTED),
    );

    scrollable(members_col)
        .height(Length::Fixed(245.0))
        .width(Length::Fill)
        .into()
}

fn member_avatar<'a>(name: &str, size: f32, accent: Color) -> Element<'a, Message> {
    let initial = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_owned());

    let tint = match crate::storage::image_cache::fnv1a_64(name.as_bytes()) % 4 {
        0 => accent,
        1 => palette::SOURCE_LOCAL,
        2 => palette::SOURCE_SOUNDCLOUD,
        _ => palette::SUCCESS,
    };

    container(
        text(initial)
            .size((size * 0.44).round() as u32)
            .font(typo::FONT_BOLD)
            .color(palette::WHITE),
    )
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .style(move |_theme| container::Style {
        background: Some(iced::Background::Color(palette::with_alpha(tint, 0.34))),
        border: iced::Border {
            color: palette::with_alpha(tint, 0.60),
            width: 1.0,
            radius: (size * 0.5).into(),
        },
        ..Default::default()
    })
    .into()
}

fn format_chat_time(ts_ms: i64) -> String {
    let total_secs = (ts_ms / 1000).rem_euclid(86_400);
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    format!("{hours:02}:{mins:02}")
}
