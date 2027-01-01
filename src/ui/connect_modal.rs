use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, mouse_area, row, slider, space, text_input};
use iced::{Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, typo};
use crate::ui::animated_controls::animated_collapse;
use crate::ui::components::truncate_text;
use crate::ui::icons;
use crate::ui::smooth_scroll::motion_text as text;

/// Floating Sona Connect popover (Spotify Connect-style multi-device control & audio handoff).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let accent = state.accent_color();
    let conn = &state.connect;

    let my_id = state.connect_client.device_id();
    let is_connected = conn.connected && conn.state.is_some();

    let header = row![
        icons::devices(18.0, if is_connected { accent } else { tk.text }),
        column![
            text("Sona Connect")
                .size(16)
                .font(typo::bold())
                .color(tk.text),
            text(if is_connected {
                t(
                    lang,
                    "Синхронизация и пульт между ПК и телефоном",
                    "Sync & remote control across PC and phone",
                )
            } else {
                t(
                    lang,
                    "Привяжи телефон и управляй музыкой как в Spotify",
                    "Link your phone to control playback like Spotify Connect",
                )
            })
            .size(11)
            .color(tk.muted),
        ]
        .spacing(2),
        space::horizontal(),
        button(icons::x(15.0, tk.muted))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleConnectModal),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let divider = container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(theme::rail_divider);
    let mut content = column![header, divider].spacing(14);

    if let Some(err) = &conn.error {
        content = content.push(
            container(text(err.as_str()).size(12).color(tk.danger))
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::status_badge(
                    Color {
                        a: 0.14,
                        ..tk.danger
                    },
                    Color {
                        a: 0.40,
                        ..tk.danger
                    },
                )),
        );
    }

    if let Some(st) = &conn.state {
        let pair_key = st.pair_key.as_str();
        let active_id = st.active_device_id.as_deref();
        let active_is_remote = active_id.is_some() && active_id != Some(my_id);

        // Pair Key bar with Copy & Disconnect
        let key_row = container(
            row![
                column![
                    text(t(lang, "Ключ привязки · сохранён", "Pair key · saved"))
                        .size(10)
                        .color(accent),
                    text(pair_key).size(15).font(typo::FONT_MONO).color(tk.text),
                ]
                .spacing(2),
                space::horizontal(),
                button(
                    row![
                        icons::copy(13.0, tk.text),
                        text(t(lang, "Копировать", "Copy")).size(12).color(tk.text),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([6, 10])
                .style(theme::secondary_button)
                .on_press(Message::ConnectCopyKey),
                button(icons::log_out(14.0, tk.danger))
                    .padding(7)
                    .style(theme::ghost_button)
                    .on_press(Message::ConnectDisconnectClicked),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .padding([10, 12])
        .width(Length::Fill)
        .style(theme::card_container);

        content = content.push(key_row);

        // Connected Devices list
        content = content.push(
            text(t(lang, "Устройства онлайн", "Connected devices"))
                .size(12)
                .font(typo::semibold())
                .color(tk.muted),
        );

        let mut dev_list = column![].spacing(8);
        for dev in &st.devices {
            let is_me = dev.device_id == my_id;
            let is_active = active_id == Some(dev.device_id.as_str());
            let badge = if dev.platform == "android" {
                "Android"
            } else {
                "Windows"
            };
            let title_line = if is_me {
                format!("{} ({})", dev.name, t(lang, "этот ПК", "this PC"))
            } else {
                dev.name.clone()
            };
            let sub_line = if is_active {
                if st.playback.is_playing {
                    t(lang, "Играет сейчас", "Playing now").to_owned()
                } else {
                    t(lang, "Активно (пауза)", "Active (paused)").to_owned()
                }
            } else {
                format!("{badge} · {}", t(lang, "в сети", "online"))
            };

            let action: Element<'_, Message> = if is_active {
                container(
                    text(t(lang, "Активно", "Active"))
                        .size(11)
                        .font(typo::semibold())
                        .color(tk.on_accent),
                )
                .padding([4, 9])
                .style(theme::status_badge(accent, accent))
                .into()
            } else {
                let target_id = dev.device_id.clone();
                button(
                    text(if is_me {
                        t(lang, "Сюда", "Play here")
                    } else {
                        t(lang, "Перевести", "Switch")
                    })
                    .size(11)
                    .font(typo::semibold())
                    .color(tk.text),
                )
                .padding([5, 10])
                .style(theme::secondary_button)
                .on_press(Message::ConnectTransferToDevice(target_id))
                .into()
            };

            let row_card = container(
                row![
                    container(space::horizontal())
                        .width(Length::Fixed(8.0))
                        .height(Length::Fixed(8.0))
                        .style(theme::live_dot(if is_active { accent } else { tk.success })),
                    column![
                        text(truncate_text(&title_line, 26))
                            .size(13)
                            .font(typo::semibold())
                            .color(if is_active { accent } else { tk.text }),
                        text(sub_line).size(11).color(tk.muted),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    action,
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(theme::card_container);

            dev_list = dev_list.push(row_card);
        }

        if st.devices.len() <= 1 {
            dev_list = dev_list.push(
                text(t(
                    lang,
                    "Открой Sona на телефоне в той же Wi-Fi сети — он найдёт этот ПК сам, без ввода кода",
                    "Open Sona on your phone on the same Wi-Fi — it discovers this PC automatically, no code needed",
                ))
                .size(11)
                .color(tk.muted),
            );
        }

        // Show nearby Wi-Fi devices safely without adopting unauthenticated UDP pair keys.
        let my_hint = crate::connect::lan::pair_key_hint(pair_key);
        let extra_lan: Vec<_> = conn
            .lan_peers
            .iter()
            .filter(|p| !st.devices.iter().any(|d| d.device_id == p.device_id))
            .collect();
        if !extra_lan.is_empty() {
            dev_list = dev_list.push(
                text(t(lang, "Найдено рядом по Wi-Fi", "Found nearby on Wi-Fi"))
                    .size(11)
                    .font(typo::semibold())
                    .color(tk.muted),
            );
            for peer in extra_lan {
                let same_key = !my_hint.is_empty() && peer.pair_hint == my_hint;
                let status_label = if same_key {
                    t(lang, "Тот же ключ · Готово", "Same key · Ready")
                } else {
                    t(
                        lang,
                        "Введите ключ с этого ПК на телефоне",
                        "Enter this PC's pair key on your phone",
                    )
                };
                dev_list = dev_list.push(
                    container(
                        row![
                            column![
                                text(truncate_text(&peer.name, 26))
                                    .size(13)
                                    .font(typo::semibold())
                                    .color(tk.text),
                                text(format!("Wi-Fi · {} · {status_label}", peer.ip))
                                    .size(11)
                                    .color(if same_key { accent } else { tk.muted }),
                            ]
                            .spacing(1)
                            .width(Length::Fill),
                        ]
                        .spacing(8)
                        .align_y(Vertical::Center),
                    )
                    .padding([9, 12])
                    .width(Length::Fill)
                    .style(theme::card_container),
                );
            }
        }

        content = content.push(dev_list);

        // Remote Controller Card when music is currently playing on the OTHER device (e.g. S25 Ultra!)
        if active_is_remote {
            let active_name = st
                .devices
                .iter()
                .find(|d| Some(d.device_id.as_str()) == active_id)
                .map(|d| d.name.as_str())
                .unwrap_or("Phone");
            let track_title = st
                .playback
                .track
                .as_ref()
                .map(|tr| truncate_text(&tr.title, 32))
                .unwrap_or_else(|| t(lang, "Ничего не играет", "Idle").to_owned());
            let track_artist = st
                .playback
                .track
                .as_ref()
                .map(|tr| truncate_text(&tr.artist, 32))
                .unwrap_or_default();

            let remote_card = container(
                column![
                    row![
                        text(format!(
                            "{}: {}",
                            t(lang, "Пульт управления", "Controlling"),
                            active_name
                        ))
                        .size(11)
                        .font(typo::semibold())
                        .color(accent),
                        space::horizontal(),
                        button(
                            text(t(lang, "Забрать на ПК", "Move to PC"))
                                .size(11)
                                .font(typo::semibold())
                                .color(tk.on_accent),
                        )
                        .padding([4, 9])
                        .style(theme::hero_primary_pill)
                        .on_press(Message::ConnectTransferToDevice(my_id.to_owned())),
                    ]
                    .align_y(Vertical::Center),
                    column![
                        text(track_title)
                            .size(14)
                            .font(typo::semibold())
                            .color(tk.text),
                        text(track_artist).size(12).color(tk.muted),
                    ]
                    .spacing(1),
                    row![
                        button(icons::skip_back(16.0, tk.text))
                            .padding(8)
                            .style(theme::ghost_button)
                            .on_press(Message::ConnectRemoteCommand("PREV".to_owned())),
                        button(if st.playback.is_playing {
                            icons::pause(18.0, tk.on_accent)
                        } else {
                            icons::play(18.0, tk.on_accent)
                        })
                        .padding(10)
                        .style(theme::play_circle_large_button(accent))
                        .on_press(Message::ConnectRemoteCommand("TOGGLE".to_owned())),
                        button(icons::skip_forward(16.0, tk.text))
                            .padding(8)
                            .style(theme::ghost_button)
                            .on_press(Message::ConnectRemoteCommand("NEXT".to_owned())),
                        space::horizontal(),
                        icons::volume_2(14.0, tk.muted),
                        slider(
                            0.0..=1.0,
                            st.playback.volume.clamp(0.0, 1.0),
                            Message::ConnectRemoteVolume,
                        )
                        .step(0.02_f32)
                        .style(theme::glow_slider(accent))
                        .width(Length::Fixed(100.0)),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                ]
                .spacing(10),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::elevated_container);

            content = content.push(remote_card);
        }
    } else {
        // Disconnected view: show nearby Wi-Fi devices safely (never auto-adopting raw UDP keys)
        if !conn.lan_peers.is_empty() {
            let saved_hint = crate::connect::lan::pair_key_hint(&conn.pair_key_input);
            content = content.push(
                text(t(lang, "Найдено рядом по Wi-Fi", "Found nearby on Wi-Fi"))
                    .size(12)
                    .font(typo::semibold())
                    .color(accent),
            );
            let mut lan_col = column![].spacing(8);
            for peer in &conn.lan_peers {
                let same_saved = !saved_hint.is_empty() && peer.pair_hint == saved_hint;
                let mut peer_row = row![
                    column![
                        text(truncate_text(&peer.name, 26))
                            .size(13)
                            .font(typo::semibold())
                            .color(tk.text),
                        text(format!(
                            "Wi-Fi · {}{}",
                            peer.ip,
                            if same_saved {
                                t(lang, " · сохранённый ключ", " · saved key")
                            } else {
                                t(
                                    lang,
                                    " · введите код привязки ниже",
                                    " · enter pair key below",
                                )
                            }
                        ))
                        .size(11)
                        .color(tk.muted),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                ]
                .spacing(8)
                .align_y(Vertical::Center);
                if same_saved {
                    let saved_key = conn.pair_key_input.clone();
                    peer_row = peer_row.push(
                        button(
                            text(t(lang, "Подключить", "Connect"))
                                .size(11)
                                .font(typo::semibold())
                                .color(tk.on_accent),
                        )
                        .padding([6, 12])
                        .style(theme::hero_primary_pill)
                        .on_press(Message::ConnectJoinLanPeer(saved_key)),
                    );
                }
                lan_col = lan_col.push(
                    container(peer_row)
                        .padding([10, 12])
                        .width(Length::Fill)
                        .style(theme::card_container),
                );
            }
            content = content.push(lan_col);
        }

        let quick_enable = button(
            text(if conn.connecting {
                t(
                    lang,
                    "Включаем Wi-Fi поиск...",
                    "Enabling Wi-Fi discovery...",
                )
            } else {
                t(
                    lang,
                    "Включить Sona Connect (Wi-Fi)",
                    "Enable Sona Connect (Wi-Fi)",
                )
            })
            .size(13)
            .font(typo::semibold())
            .color(tk.on_accent),
        )
        .padding([10, 14])
        .width(Length::Fill)
        .style(theme::hero_primary_pill)
        .on_press(Message::ConnectGeneratePairKey);

        let manual_toggle = button(
            text(if conn.show_manual_key {
                t(lang, "Скрыть ввод ключа", "Hide manual pair key")
            } else {
                t(
                    lang,
                    "Или ввести ключ вручную (вне Wi-Fi)",
                    "Or enter key manually (outside Wi-Fi)",
                )
            })
            .size(11)
            .color(tk.muted),
        )
        .padding([4, 6])
        .style(theme::ghost_button)
        .on_press(Message::ToggleConnectManualKey);

        content = content.push(quick_enable).push(manual_toggle);

        let manual_t = state
            .anim
            .connect_manual_key
            .interpolate(0.0_f32, 1.0_f32, state.anim.now);
        let name_input = column![
            text(t(lang, "Имя этого ПК", "This PC name"))
                .size(11)
                .color(tk.muted),
            text_input("Windows PC", &conn.device_name_input)
                .on_input(Message::ConnectDeviceNameChanged)
                .padding([8, 12])
                .size(13)
                .style(theme::quiet_input),
        ]
        .spacing(5);

        let pair_input = column![
            text(t(lang, "Ключ привязки", "Pair key"))
                .size(11)
                .color(tk.muted),
            row![
                text_input("K7M2-9Q4P", &conn.pair_key_input)
                    .on_input(Message::ConnectPairKeyInputChanged)
                    .on_submit(Message::ConnectJoinClicked)
                    .padding([8, 12])
                    .size(13)
                    .style(theme::quiet_input),
                button(
                    text(t(lang, "Подключить", "Connect"))
                        .size(12)
                        .font(typo::semibold())
                        .color(tk.on_accent),
                )
                .padding([9, 14])
                .style(theme::hero_primary_pill)
                .on_press(Message::ConnectJoinClicked),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        ]
        .spacing(5);

        content = content.push(animated_collapse(
            manual_t,
            132.0,
            column![name_input, pair_input].spacing(10),
        ));
    }

    let modal_t = state
        .anim
        .connect_modal
        .interpolate(0.0_f32, 1.0_f32, state.anim.now)
        .clamp(0.0, 1.0);
    let slide_offset = (1.0 - modal_t) * 16.0;

    let card = mouse_area(
        container(content)
            .padding(18)
            .width(Length::Fixed(390.0))
            .style(theme::glass_modal_tinted(accent, modal_t)),
    )
    .on_press(Message::Noop);

    mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Right)
            .align_y(Vertical::Bottom)
            .padding(Padding {
                top: layout::TOPBAR_HEIGHT + 16.0,
                right: 18.0,
                bottom: layout::PLAYER_DOCK_TOTAL_HEIGHT + 12.0 - slide_offset,
                left: 16.0,
            })
            .style(theme::modal_backdrop_animated(0.45 * modal_t)),
    )
    .on_press(Message::ToggleConnectModal)
    .into()
}
