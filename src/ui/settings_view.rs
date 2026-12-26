use iced::alignment::Vertical;
use iced::widget::{
    button, column, container, row, rule, scrollable, space, text, text_input, toggler,
};
use iced::{Color, Element, Length, Padding};

use crate::app::message::Message;
use crate::app::state::{AppState, YtDlpStatus};
use crate::app::theme::{self, layout, palette, typo};
use crate::storage::config::AppConfig;
use crate::ui::icons;
use crate::ytm::auth::AuthStatus;

/// Interactive Settings view with constrained max-width (`860px`), pill status badges,
/// sleek pill toggles, and generous bottom padding so nothing clips behind the player bar.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let content = column![
        column![
            text("Settings")
                .size(24)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::TEXT_PRIMARY),
            text("All changes are persisted automatically to config.toml")
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        auth_section(state),
        music_services_section(state),
        stream_resolver_section(state),
        integrations_section(state),
        storage_and_shortcuts_section(state),
        about_section(state),
    ]
    .spacing(16)
    .max_width(layout::CONTENT_MAX_WIDTH)
    .width(Length::Fill);

    scrollable(
        container(content)
            .padding(Padding {
                top: layout::PAGE_PAD_TOP,
                right: layout::PAGE_PAD_X,
                bottom: layout::PAGE_PAD_BOTTOM,
                left: layout::PAGE_PAD_X,
            })
            .width(Length::Fill),
    )
    .height(Length::Fill)
    .width(Length::Fill)
    .into()
}

fn pill_badge<'a>(
    label: String,
    fg: Color,
    bg: Color,
    border: Color,
    is_ok: Option<bool>,
) -> Element<'a, Message> {
    let mut inner = row![].spacing(6).align_y(Vertical::Center);
    match is_ok {
        Some(true) => inner = inner.push(icons::check(12.0, fg)),
        Some(false) => inner = inner.push(icons::alert(12.0, fg)),
        None => {}
    }
    inner = inner.push(text(label).size(11).font(typo::FONT_MEDIUM).color(fg));

    container(inner)
        .padding([4, 10])
        .style(theme::status_badge(bg, border))
        .into()
}

fn auth_section(state: &AppState) -> Element<'_, Message> {
    let badge = match &state.auth_status {
        AuthStatus::Authenticated { .. } => pill_badge(
            state.auth_status.summary(),
            palette::SUCCESS,
            palette::SUCCESS_BG,
            palette::SUCCESS,
            Some(true),
        ),
        AuthStatus::PendingDeviceCode { .. } => pill_badge(
            state.auth_status.summary(),
            palette::WARNING,
            palette::WARNING_BG,
            palette::WARNING,
            Some(false),
        ),
        AuthStatus::SignedOut => pill_badge(
            state.auth_status.summary(),
            palette::TEXT_SECONDARY,
            palette::BG_ELEVATED,
            palette::BORDER_SUBTLE,
            None,
        ),
    };

    let mut body = column![
        row![
            text("YouTube Music Account")
                .size(14)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_HEADER),
            space::horizontal(),
            badge,
        ]
        .align_y(Vertical::Center),
        text("Sign in via your browser to sync Liked Songs and Playlists. Public search and playback work without signing in.")
            .size(12)
            .color(palette::TEXT_SECONDARY),
    ]
    .spacing(12);

    if let AuthStatus::PendingDeviceCode {
        verification_url,
        user_code,
    } = &state.auth_status
    {
        body = body.push(
            container(
                column![
                    text("Browser opened — paste this code to finish signing in:")
                        .size(12)
                        .color(palette::TEXT_SECONDARY),
                    row![
                        text(user_code)
                            .size(18)
                            .font(typo::FONT_MONO)
                            .color(palette::WHITE),
                        space::horizontal(),
                        button(
                            row![
                                icons::copy(13.0, palette::TEXT_PRIMARY),
                                text("Copy Code").size(12).font(typo::FONT_MEDIUM),
                            ]
                            .spacing(6)
                            .align_y(Vertical::Center),
                        )
                        .padding([7, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::CopyText(user_code.clone())),
                        button(
                            row![
                                icons::link_2(13.0, palette::BG_BASE),
                                text("Open Browser").size(12).font(typo::FONT_MEDIUM),
                            ]
                            .spacing(6)
                            .align_y(Vertical::Center),
                        )
                        .padding([7, 12])
                        .style(theme::accent_button)
                        .on_press(Message::OpenExternalUrl(verification_url.clone())),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                ]
                .spacing(8),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::elevated_container),
        );
    }

    let mut actions = row![
        button(
            text(if state.auth_busy {
                "Signing in..."
            } else {
                "Sign in with Google"
            })
            .size(12)
            .font(typo::FONT_MEDIUM),
        )
        .padding([8, 14])
        .style(theme::accent_button)
        .on_press_maybe((!state.auth_busy).then_some(Message::StartGoogleWebLogin)),
        button(text("Device Code").size(12).font(typo::FONT_MEDIUM))
            .padding([8, 12])
            .style(theme::secondary_button)
            .on_press_maybe((!state.auth_busy).then_some(Message::StartOAuthDeviceFlow)),
        button(
            text(if state.advanced_cookies_open {
                "Hide Cookies"
            } else {
                "Advanced: Cookies"
            })
            .size(12)
            .font(typo::FONT_MEDIUM),
        )
        .padding([8, 12])
        .style(theme::ghost_button)
        .on_press(Message::ToggleAdvancedCookies),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if state.auth_status.is_authenticated() {
        actions = actions.push(
            button(text("Refresh Library").size(12).font(typo::FONT_MEDIUM))
                .padding([8, 14])
                .style(theme::secondary_button)
                .on_press(Message::RefreshLibrary),
        );
        actions = actions.push(
            button(text("Sign Out").size(12))
                .padding([8, 14])
                .style(theme::ghost_button)
                .on_press_maybe((!state.auth_busy).then_some(Message::SignOut)),
        );
    }

    body = body.push(actions);

    if state.advanced_cookies_open {
        let cookie_row = row![
            text_input(
                "Paste Cookie header or full path to cookies.txt...",
                &state.cookies_input
            )
            .on_input(Message::CookiesInputChanged)
            .on_submit(Message::ImportCookiesSubmit)
            .padding([10, 12])
            .size(13)
            .style(theme::quiet_input)
            .width(Length::Fill),
            button(
                text(if state.auth_busy {
                    "Working..."
                } else {
                    "Import"
                })
                .size(12)
                .font(typo::FONT_MEDIUM),
            )
            .padding([10, 14])
            .style(theme::secondary_button)
            .on_press_maybe((!state.auth_busy).then_some(Message::ImportCookiesSubmit)),
        ]
        .spacing(10)
        .align_y(Vertical::Center);

        body = body.push(cookie_row);
    }

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::card_container)
        .into()
}

fn music_services_section(_state: &AppState) -> Element<'_, Message> {
    let service_row =
        |name: &'static str, desc: &'static str, action_label: &'static str, msg: Message| {
            row![
                column![
                    text(name)
                        .size(13)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_PRIMARY),
                    text(desc).size(11).color(palette::TEXT_SECONDARY),
                ]
                .spacing(2)
                .width(Length::Fill),
                pill_badge(
                    "Ready".to_owned(),
                    palette::SUCCESS,
                    palette::SUCCESS_BG,
                    palette::SUCCESS,
                    Some(true),
                ),
                button(text(action_label).size(12).font(typo::FONT_MEDIUM))
                    .padding([7, 12])
                    .style(theme::secondary_button)
                    .on_press(msg),
            ]
            .spacing(10)
            .align_y(Vertical::Center)
        };

    let body = column![
        text("Connected Music Services")
            .size(14)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_HEADER),
        service_row(
            "SoundCloud",
            "Public playlists & track playback — no account required",
            "Import",
            Message::OpenPlaylistModal,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        service_row(
            "Spotify (Metadata)",
            "Import public playlists with automatic YTM/SoundCloud matching — no Premium required",
            "Import",
            Message::OpenPlaylistModal,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        service_row(
            "Local Audio Files",
            "Scan local folders for FLAC, MP3, WAV, OGG, and Opus tracks",
            "Open Library",
            Message::Navigate(crate::app::message::Route::Library),
        ),
    ]
    .spacing(12);

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::card_container)
        .into()
}

fn stream_resolver_section(state: &AppState) -> Element<'_, Message> {
    let badge = match &state.yt_dlp_status {
        YtDlpStatus::Checking => pill_badge(
            "Checking yt-dlp...".to_owned(),
            palette::TEXT_MUTED,
            palette::BG_ELEVATED,
            palette::BORDER_SUBTLE,
            None,
        ),
        YtDlpStatus::Available(ver) => pill_badge(
            format!("yt-dlp {ver}"),
            palette::SUCCESS,
            palette::SUCCESS_BG,
            palette::SUCCESS,
            Some(true),
        ),
        YtDlpStatus::Missing(_) => pill_badge(
            "yt-dlp not found".to_owned(),
            palette::WARNING,
            palette::WARNING_BG,
            palette::WARNING,
            Some(false),
        ),
    };

    let path_row = row![
        text_input(
            "Custom yt-dlp executable path (leave blank to use PATH)",
            &state.yt_dlp_path_input
        )
        .on_input(Message::YtDlpPathInputChanged)
        .on_submit(Message::ApplyYtDlpPath)
        .padding([10, 12])
        .size(13)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(text("Apply & Test").size(12).font(typo::FONT_MEDIUM))
            .padding([10, 14])
            .style(theme::secondary_button)
            .on_press(Message::ApplyYtDlpPath),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut body = column![
        row![
            text("Playback & Stream Resolver")
                .size(14)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_HEADER),
            space::horizontal(),
            badge,
        ]
        .align_y(Vertical::Center),
        path_row,
    ]
    .spacing(12);

    if matches!(state.yt_dlp_status, YtDlpStatus::Missing(_)) {
        body = body.push(
            text("Install via: winget install yt-dlp.yt-dlp")
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        );
    }

    body = body
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(setting_toggle_row(
            "Remember last track & playback state",
            "Restores volume, mute, repeat, shuffle, and window dimensions on launch.",
            state.config.general.continue_where_left_off,
            Message::ToggleContinueWhereLeftOff,
        ));

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::card_container)
        .into()
}

fn integrations_section(state: &AppState) -> Element<'_, Message> {
    let body = column![
        text("Windows Integrations")
            .size(14)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_HEADER),
        setting_toggle_row(
            "Windows Media Transport Controls (SMTC)",
            "Expose track metadata, cover art, and hardware media keys to Windows.",
            state.config.integrations.smtc_enabled,
            Message::ToggleSmtc,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        setting_toggle_row(
            "Discord Rich Presence",
            "Show active track, artist, cover art, and live timestamps in Discord.",
            state.config.integrations.discord_rpc_enabled,
            Message::ToggleDiscordRpc,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        setting_toggle_row(
            "System Tray Icon",
            "Display native tray icon with Show/Hide, playback controls, and Quit.",
            state.config.integrations.tray_enabled,
            Message::ToggleTray,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        setting_toggle_row(
            "Minimize to Tray on Close",
            "Keep music playing in the background when closing the main window.",
            state.config.general.hide_to_tray_on_close,
            Message::ToggleHideToTrayOnClose,
        ),
    ]
    .spacing(12);

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::card_container)
        .into()
}

fn storage_and_shortcuts_section(state: &AppState) -> Element<'_, Message> {
    let config_path = AppConfig::config_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable".to_owned());

    let body = column![
        text("Storage & Shortcuts")
            .size(14)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_HEADER),
        row![
            column![
                text(format!("Config file: {config_path}"))
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                text(format!(
                    "Cover art cached in RAM: {} entries  ·  Stream URLs cached: {}",
                    state.image_cache.memory_len(),
                    state.stream_resolver.cached_count()
                ))
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
            ]
            .spacing(4),
            space::horizontal(),
            button(text("Clear Cover Cache").size(12).font(typo::FONT_MEDIUM))
                .padding([8, 14])
                .style(theme::secondary_button)
                .on_press(Message::ClearImageCache),
        ]
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        text("Shortcuts:  Space (Play/Pause)  ·  Ctrl+F (Search)  ·  Left/Right (Seek ±5s)  ·  Up/Down (Volume)  ·  M (Mute)")
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(12);

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::card_container)
        .into()
}

fn about_section(state: &AppState) -> Element<'_, Message> {
    let data_root = AppConfig::app_data_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable".to_owned());

    let mut body = column![
        row![
            row![
                icons::logo_mark(20.0, palette::TEXT_PRIMARY),
                column![
                    text("Sona")
                        .size(15)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_PRIMARY),
                    text(format!(
                        "Version {} · Native Rust + Iced · Windows x64",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                ]
                .spacing(2),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            space::horizontal(),
            pill_badge(
                "Zero WebView".to_owned(),
                palette::TEXT_SECONDARY,
                palette::BG_ELEVATED,
                palette::BORDER_SUBTLE,
                None,
            ),
        ]
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        text(format!("Data directory: {data_root}"))
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(10);

    if let Some(report) = &state.migration_report {
        let summary = format!(
            "Migrated legacy YTMD settings ({} sections, {} warnings, {} unrecognized keys; legacy files preserved)",
            report.migrated_sections.len(),
            report.warnings.len(),
            report.unrecognized_keys.len()
        );
        body = body.push(
            row![
                pill_badge(
                    "YTMD Migrated".to_owned(),
                    palette::SUCCESS,
                    palette::SUCCESS_BG,
                    palette::SUCCESS,
                    Some(true),
                ),
                text(summary).size(11).color(palette::TEXT_SECONDARY),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        );
    }

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::card_container)
        .into()
}

fn setting_toggle_row<'a>(
    label: &'a str,
    description: &'a str,
    value: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    row![
        column![
            text(label)
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_PRIMARY),
            text(description).size(12).color(palette::TEXT_SECONDARY),
        ]
        .spacing(2)
        .width(Length::Fill),
        toggler(value)
            .on_toggle(on_toggle)
            .size(16)
            .style(theme::quiet_toggler),
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .into()
}
