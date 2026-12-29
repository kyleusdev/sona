use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, progress_bar, row, rule, space, text, text_input,
};
use iced::{Color, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::{AppState, PlaylistModalTab};
use crate::app::theme::{self, palette, typo};
use crate::playlists::importer::detect_link_kind;
use crate::ui::animated_controls::interactive_equal_slidebar;
use crate::ui::icons;

/// Frosted-glass import / create playlist modal with smooth entrance animation.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let lang = state.lang();
    let ui = &state.playlist_ui;
    let progress = state
        .anim
        .playlist_modal
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    let header = row![
        text(t(lang, "Добавить плейлист", "Add playlist"))
            .size(17)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::WHITE),
        space::horizontal(),
        button(icons::x(15.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ClosePlaylistModal),
    ]
    .align_y(Vertical::Center);

    let tab_slot = |label: &'static str, icon: Element<'static, Message>, tab: PlaylistModalTab| {
        let active = ui.tab == tab;
        container(
            row![
                icon,
                text(label)
                    .size(12)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_MEDIUM
                    })
                    .color(if active {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    })
            ]
            .spacing(7)
            .align_y(Vertical::Center),
        )
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
    };

    const MODAL_TABS: [PlaylistModalTab; 2] = [PlaylistModalTab::Link, PlaylistModalTab::Local];
    let active_tab_idx = if ui.tab == PlaylistModalTab::Link {
        0
    } else {
        1
    };

    let tabs = interactive_equal_slidebar(
        MODAL_TABS.len(),
        active_tab_idx,
        state.anim.playlist_tab_pill.value,
        4.0,
        Length::Fill,
        34.0,
        8.0,
        4.0,
        1.0,
        |idx| Message::PlaylistModalTabSelected(MODAL_TABS[idx]),
        row![
            tab_slot(
                t(lang, "Импорт по ссылке", "Import by link"),
                icons::link_2(
                    14.0,
                    if ui.tab == PlaylistModalTab::Link {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }
                )
                .into(),
                PlaylistModalTab::Link
            ),
            tab_slot(
                t(lang, "Локальный плейлист", "Local playlist"),
                icons::folder_plus(
                    14.0,
                    if ui.tab == PlaylistModalTab::Local {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }
                )
                .into(),
                PlaylistModalTab::Local
            ),
        ]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill),
    );

    let body: Element<'_, Message> = match ui.tab {
        PlaylistModalTab::Link => link_tab(state, accent),
        PlaylistModalTab::Local => local_tab(state, accent),
    };

    let mut content = column![
        header,
        tabs,
        rule::horizontal(1).style(theme::hairline_rule),
        body
    ]
    .spacing(14)
    .width(Length::Fill);

    if let Some(err) = &ui.error {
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

    let slide_y = (1.0 - progress) * 16.0;
    let card = mouse_area(
        container(content)
            .padding(22)
            .width(Length::Fixed(480.0))
            .style(theme::glass_modal_tinted(accent, 0.25 + 0.75 * progress)),
    )
    .on_press(Message::Noop);

    mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(Padding {
                top: 24.0 + slide_y,
                right: 24.0,
                bottom: 24.0,
                left: 24.0,
            })
            .style(theme::modal_backdrop_animated(progress)),
    )
    .on_press(Message::ClosePlaylistModal)
    .into()
}

fn link_tab(state: &AppState, accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let ui = &state.playlist_ui;
    let detected = detect_link_kind(&ui.url_input);

    let badge: Element<'_, Message> = match detected {
        Some(kind) => container(
            row![
                icons::check(12.0, palette::SUCCESS),
                text(format!(
                    "{}: {}",
                    t(lang, "Распознан", "Detected"),
                    kind.label()
                ))
                .size(11)
                .font(typo::FONT_MEDIUM)
                .color(palette::SUCCESS),
                text(kind.badge())
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(palette::TEXT_SECONDARY),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([4, 10])
        .style(theme::status_badge(palette::SUCCESS_BG, palette::SUCCESS))
        .into(),
        None if ui.url_input.trim().is_empty() => text(t(
            lang,
            "Поддерживаются YouTube Music, SoundCloud и Spotify",
            "Supports YouTube Music, SoundCloud, and Spotify",
        ))
        .size(11)
        .color(palette::TEXT_MUTED)
        .into(),
        None => container(
            row![
                icons::alert(12.0, palette::WARNING),
                text(t(lang, "Ссылка не распознана", "Unrecognized link"))
                    .size(11)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::WARNING),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([4, 10])
        .style(theme::status_badge(palette::WARNING_BG, palette::WARNING))
        .into(),
    };

    let mut input = text_input(
        t(
            lang,
            "Вставьте ссылку на плейлист...",
            "Paste a playlist link...",
        ),
        &ui.url_input,
    )
    .padding([10, 12])
    .size(13)
    .style(theme::quiet_input)
    .width(Length::Fill);
    if !ui.importing {
        input = input
            .on_input(Message::PlaylistUrlChanged)
            .on_submit(Message::PlaylistImportSubmit);
    }

    let can_import = !ui.importing && detected.is_some();
    let import_btn = button(
        container(
            row![
                icons::link_2(14.0, palette::BG_BASE),
                text(if ui.importing {
                    t(lang, "Импорт...", "Importing...")
                } else {
                    t(lang, "Импортировать плейлист", "Import playlist")
                })
                .size(13)
                .font(typo::FONT_SEMIBOLD),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding([11, 16])
    .style(theme::accent_button_tinted(accent))
    .on_press_maybe(can_import.then_some(Message::PlaylistImportSubmit));

    let mut col = column![input, badge].spacing(8).width(Length::Fill);

    if ui.importing {
        let fraction = if ui.total > 0 {
            ui.done as f32 / ui.total as f32
        } else {
            0.0
        };
        col = col.push(
            column![
                progress_bar(0.0..=1.0, fraction)
                    .girth(4.0)
                    .style(theme::quiet_progress),
                row![
                    text(&ui.stage)
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(palette::TEXT_SECONDARY),
                    space::horizontal(),
                    button(
                        text(t(lang, "Отмена", "Cancel"))
                            .size(11)
                            .font(typo::FONT_MEDIUM)
                    )
                    .padding([4, 10])
                    .style(theme::ghost_button)
                    .on_press(Message::CancelPlaylistImport),
                ]
                .align_y(Vertical::Center),
            ]
            .spacing(6),
        );
    }

    col.push(import_btn).spacing(10).into()
}

fn local_tab(state: &AppState, accent: Color) -> Element<'_, Message> {
    let lang = state.lang();
    let ui = &state.playlist_ui;
    let name_ok = !ui.name_input.trim().is_empty();

    column![
        text_input(
            t(lang, "Название плейлиста", "Playlist name"),
            &ui.name_input
        )
        .on_input(Message::PlaylistNameChanged)
        .on_submit(Message::PlaylistCreateLocal)
        .padding([10, 12])
        .size(13)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            container(
                row![
                    icons::plus(14.0, palette::BG_BASE),
                    text(t(lang, "Создать плейлист", "Create playlist"))
                        .size(13)
                        .font(typo::FONT_SEMIBOLD),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding([11, 16])
        .style(theme::accent_button_tinted(accent))
        .on_press_maybe(name_ok.then_some(Message::PlaylistCreateLocal)),
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}
