use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, progress_bar, row, rule, space, text, text_input,
};
use iced::{Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::{AppState, PlaylistModalTab};
use crate::app::theme::{self, palette, typo};
use crate::playlists::importer::detect_link_kind;
use crate::ui::icons;

/// Dark glass import / create playlist modal (`#121216`, `1px` `#26262E`, `12px` radius).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let ui = &state.playlist_ui;

    let header = row![
        text("Add Playlist")
            .size(15)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::TEXT_PRIMARY),
        space::horizontal(),
        button(icons::x(14.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ClosePlaylistModal),
    ]
    .align_y(Vertical::Center);

    let tab_btn = |label: &'static str, icon: Element<'static, Message>, tab: PlaylistModalTab| {
        let active = ui.tab == tab;
        button(
            row![icon, text(label).size(12).font(typo::FONT_MEDIUM)]
                .spacing(7)
                .align_y(Vertical::Center),
        )
        .padding([7, 12])
        .style(theme::nav_button(active))
        .on_press(Message::PlaylistModalTabSelected(tab))
    };

    let tabs = row![
        tab_btn(
            "Link External Playlist",
            icons::link_2(14.0, palette::TEXT_SECONDARY).into(),
            PlaylistModalTab::Link
        ),
        tab_btn(
            "Create Local Playlist",
            icons::folder_plus(14.0, palette::TEXT_SECONDARY).into(),
            PlaylistModalTab::Local
        ),
    ]
    .spacing(6);

    let body: Element<'_, Message> = match ui.tab {
        PlaylistModalTab::Link => link_tab(state),
        PlaylistModalTab::Local => local_tab(state),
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

    let card = mouse_area(
        container(content)
            .padding(20)
            .width(Length::Fixed(470.0))
            .style(theme::glass_modal_container),
    )
    .on_press(Message::Noop);

    mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(Padding::new(24.0))
            .style(theme::modal_backdrop),
    )
    .on_press(Message::ClosePlaylistModal)
    .into()
}

fn link_tab(state: &AppState) -> Element<'_, Message> {
    let ui = &state.playlist_ui;
    let detected = detect_link_kind(&ui.url_input);

    let badge: Element<'_, Message> = match detected {
        Some(kind) => container(
            row![
                icons::check(12.0, palette::SUCCESS),
                text(format!("{} detected", kind.label()))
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
        None if ui.url_input.trim().is_empty() => text("YouTube Music, SoundCloud, or Spotify")
            .size(11)
            .color(palette::TEXT_MUTED)
            .into(),
        None => container(
            row![
                icons::alert(12.0, palette::WARNING),
                text("Link not recognized")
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

    let mut input = text_input("Paste a playlist link...", &ui.url_input)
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
        row![
            icons::link_2(14.0, palette::BG_BASE),
            text(if ui.importing {
                "Importing..."
            } else {
                "Import Playlist"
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
                    button(text("Cancel").size(11).font(typo::FONT_MEDIUM))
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

fn local_tab(state: &AppState) -> Element<'_, Message> {
    let ui = &state.playlist_ui;
    let name_ok = !ui.name_input.trim().is_empty();

    column![
        text_input("Playlist name", &ui.name_input)
            .on_input(Message::PlaylistNameChanged)
            .on_submit(Message::PlaylistCreateLocal)
            .padding([10, 12])
            .size(13)
            .style(theme::quiet_input)
            .width(Length::Fill),
        button(
            row![
                icons::plus(14.0, palette::BG_BASE),
                text("Create Playlist").size(13).font(typo::FONT_MEDIUM),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([10, 14])
        .style(theme::accent_button)
        .on_press_maybe(name_ok.then_some(Message::PlaylistCreateLocal)),
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}
