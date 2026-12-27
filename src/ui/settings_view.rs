use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, rule, scrollable, space, text, text_input};
use iced::{Background, Border, Color, Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::{AppState, YtDlpStatus};
use crate::app::theme::{self, layout, palette, typo};
use crate::storage::config::{
    AccentPreset, AppConfig, CornerStyle, HeroWaveStyle, PlayerDockStyle, SeekBarStyle, ThemePreset,
};
use crate::ui::animated_controls::{animated_toggle, equal_sliding_segmented_bar};
use crate::ui::{icons, seek_bar};
use crate::ytm::auth::{self, AuthStatus};

/// Interactive Settings view (`Настройки`) with live Appearance Customization Studio.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let content = column![
        column![
            text("Настройки")
                .size(24)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
            text("Все изменения применяются мгновенно и сохраняются в config.toml")
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        appearance_section(state, accent),
        auth_section(state, accent),
        music_services_section(state, accent),
        stream_resolver_section(state, accent),
        audio_quality_section(state, accent),
        integrations_section(state, accent),
        storage_and_shortcuts_section(state, accent),
        about_section(state, accent),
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

fn appearance_section(state: &AppState, accent: Color) -> Element<'_, Message> {
    let app = &state.config.appearance;
    let card_r = app.corner_style.card_radius();
    let is_playing = state.player.playback_state.is_playing();

    // 1. Color Theme preset cards (6 curated dark palettes with live mini-window previews)
    let mut theme_row = row![].spacing(8).width(Length::Fill);
    for preset in ThemePreset::ALL {
        let selected = app.theme == preset;
        let [br, bg, bb] = preset.bg_base_rgb();
        let [sr, sg, sb] = preset.surface_preview_rgb();
        let [ar, ag, ab] = preset.hint_accent_rgb();
        let base_col = Color::from_rgb(
            f32::from(br) / 255.0,
            f32::from(bg) / 255.0,
            f32::from(bb) / 255.0,
        );
        let surf_col = Color::from_rgb(
            f32::from(sr) / 255.0,
            f32::from(sg) / 255.0,
            f32::from(sb) / 255.0,
        );
        let hint_col = Color::from_rgb(ar, ag, ab);

        // Mini-window preview chip: sidebar strip + surface card + accent progress bar
        let mini_preview = container(
            row![
                container(space::horizontal())
                    .width(Length::Fixed(14.0))
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(surf_col)),
                        ..Default::default()
                    }),
                container(
                    column![
                        container(space::horizontal())
                            .width(Length::Fill)
                            .height(Length::Fixed(5.0))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(Color::from_rgba(
                                    1.0, 1.0, 1.0, 0.14
                                ))),
                                border: Border {
                                    radius: 3.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                        space::vertical(),
                        container(space::horizontal())
                            .width(Length::Fill)
                            .height(Length::Fixed(3.5))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(hint_col)),
                                border: Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                    ]
                    .padding(5)
                    .width(Length::Fill)
                    .height(Length::Fill),
                )
                .width(Length::Fill)
                .height(Length::Fill),
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(36.0))
        .clip(true)
        .style(move |_| container::Style {
            background: Some(Background::Color(base_col)),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        });

        let card = button(
            column![
                mini_preview,
                text(preset.label_ru())
                    .size(11)
                    .font(if selected {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_MEDIUM
                    })
                    .color(if selected {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }),
            ]
            .spacing(7)
            .align_x(Horizontal::Center)
            .width(Length::Fill),
        )
        .padding([8, 8])
        .width(Length::FillPortion(1))
        .style(theme::customization_option_card(
            selected,
            accent,
            app.corner_style,
        ))
        .on_press(Message::SelectThemePreset(preset));

        theme_row = theme_row.push(card);
    }

    // 2. Accent color swatches (Monochrome, Dynamic from Cover Art, + 6 curated hues)
    let mut accent_row = row![].spacing(8).width(Length::Fill);
    for preset in AccentPreset::ALL {
        let selected = app.accent == preset;
        let dot_color = if preset == AccentPreset::DynamicCover {
            accent
        } else {
            let [r, g, b] = preset.swatch_rgb();
            Color::from_rgb(r, g, b)
        };
        let ring_color = if selected {
            palette::WHITE
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.16)
        };

        let swatch_dot = container(
            container(space::horizontal())
                .width(Length::Fixed(16.0))
                .height(Length::Fixed(16.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(dot_color)),
                    border: Border {
                        color: if preset == AccentPreset::DynamicCover {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.65)
                        } else {
                            Color::TRANSPARENT
                        },
                        width: if preset == AccentPreset::DynamicCover {
                            1.5
                        } else {
                            0.0
                        },
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .padding(3)
        .style(move |_| container::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            border: Border {
                color: ring_color,
                width: if selected { 1.5 } else { 1.0 },
                radius: 12.0.into(),
            },
            ..Default::default()
        });

        let swatch_btn = button(
            column![
                swatch_dot,
                text(preset.label_ru())
                    .size(10)
                    .font(if selected {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    })
                    .color(if selected {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }),
            ]
            .spacing(5)
            .align_x(Horizontal::Center)
            .width(Length::Fill),
        )
        .padding([8, 4])
        .width(Length::FillPortion(1))
        .style(theme::customization_option_card(
            selected,
            accent,
            app.corner_style,
        ))
        .on_press(Message::SelectAccentPreset(preset));

        accent_row = accent_row.push(swatch_btn);
    }

    // 3. Progress bar ("Полоска прогресса") style cards with live rendered previews
    let mut seek_row = row![].spacing(8).width(Length::Fill);
    for style in SeekBarStyle::ALL {
        let selected = app.seek_bar_style == style;
        let card = button(
            column![
                seek_bar::preview(style, accent, state.anim.wave_phase, is_playing),
                text(style.label_ru())
                    .size(11)
                    .font(if selected {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_MEDIUM
                    })
                    .color(if selected {
                        palette::WHITE
                    } else {
                        palette::TEXT_SECONDARY
                    }),
            ]
            .spacing(6)
            .align_x(Horizontal::Center)
            .width(Length::Fill),
        )
        .padding([10, 10])
        .width(Length::FillPortion(1))
        .style(theme::customization_option_card(
            selected,
            accent,
            app.corner_style,
        ))
        .on_press(Message::SelectSeekBarStyle(style));

        seek_row = seek_row.push(card);
    }

    // 4. Sliding segmented bars for Hero Wave, Corner Roundness, and Player Dock style
    let mut wave_tabs = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for ws in HeroWaveStyle::ALL {
        let active = app.wave_style == ws;
        wave_tabs = wave_tabs.push(
            button(
                container(text(ws.label_ru()).size(11).font(if active {
                    typo::FONT_SEMIBOLD
                } else {
                    typo::FONT_REGULAR
                }))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding(0)
            .style(theme::sliding_pill_button(active, 7.0))
            .on_press(Message::SelectHeroWaveStyle(ws)),
        );
    }
    let wave_bar = equal_sliding_segmented_bar(
        state.anim.wave_style_pill.value,
        HeroWaveStyle::ALL.len(),
        3.0,
        Length::Fixed(316.0),
        30.0,
        7.0,
        3,
        1.0,
        wave_tabs,
    );

    let mut corner_tabs = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for cs in CornerStyle::ALL {
        let active = app.corner_style == cs;
        corner_tabs = corner_tabs.push(
            button(
                container(text(cs.label_ru()).size(11).font(if active {
                    typo::FONT_SEMIBOLD
                } else {
                    typo::FONT_REGULAR
                }))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding(0)
            .style(theme::sliding_pill_button(active, 7.0))
            .on_press(Message::SelectCornerStyle(cs)),
        );
    }
    let corner_bar = equal_sliding_segmented_bar(
        state.anim.corner_style_pill.value,
        CornerStyle::ALL.len(),
        3.0,
        Length::Fixed(246.0),
        30.0,
        7.0,
        3,
        1.0,
        corner_tabs,
    );

    let mut dock_tabs = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for ds in PlayerDockStyle::ALL {
        let active = app.player_dock_style == ds;
        dock_tabs = dock_tabs.push(
            button(
                container(text(ds.label_ru()).size(11).font(if active {
                    typo::FONT_SEMIBOLD
                } else {
                    typo::FONT_REGULAR
                }))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding(0)
            .style(theme::sliding_pill_button(active, 7.0))
            .on_press(Message::SelectPlayerDockStyle(ds)),
        );
    }
    let dock_bar = equal_sliding_segmented_bar(
        state.anim.dock_style_pill.value,
        PlayerDockStyle::ALL.len(),
        3.0,
        Length::Fixed(246.0),
        30.0,
        7.0,
        3,
        1.0,
        dock_tabs,
    );

    let summary_label = format!(
        "{} · {}",
        app.theme.label_ru(),
        app.seek_bar_style.label_ru()
    );

    let body = column![
        row![
            text("Внешний вид и кастомизация")
                .size(15)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::WHITE),
            space::horizontal(),
            pill_badge(
                summary_label,
                palette::TEXT_PRIMARY,
                palette::BG_ELEVATED,
                palette::BORDER_SUBTLE,
                None,
            ),
            button(text("Сбросить").size(11).color(palette::TEXT_MUTED))
                .padding([5, 10])
                .style(theme::ghost_button)
                .on_press(Message::ResetAppearance),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        column![
            text("Цветовая тема")
                .size(12)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_SECONDARY),
            theme_row,
        ]
        .spacing(8),
        column![
            text("Акцентный цвет")
                .size(12)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_SECONDARY),
            accent_row,
        ]
        .spacing(8),
        column![
            text("Стиль полоски прогресса")
                .size(12)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_SECONDARY),
            seek_row,
        ]
        .spacing(8),
        rule::horizontal(1).style(theme::hairline_rule),
        row![
            column![
                text("Фон «Моей волны»")
                    .size(13)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::WHITE),
                text("3D-сетка, мягкие ленты «Аврора» или живой FFT-спектр на главной.")
                    .size(11)
                    .color(palette::TEXT_SECONDARY),
            ]
            .spacing(2)
            .width(Length::Fill),
            wave_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        row![
            column![
                text("Скругление краёв")
                    .size(13)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::WHITE),
                text("Управляет скруглением окна Windows 11, карточек, обложек и панели плеера.")
                    .size(11)
                    .color(palette::TEXT_SECONDARY),
            ]
            .spacing(2)
            .width(Length::Fill),
            corner_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        row![
            column![
                text("Нижняя панель плеера")
                    .size(13)
                    .font(typo::FONT_MEDIUM)
                    .color(palette::WHITE),
                text("Парящий скруглённый док или классический бар во всю ширину окна.")
                    .size(11)
                    .color(palette::TEXT_SECONDARY),
            ]
            .spacing(2)
            .width(Length::Fill),
            dock_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    ]
    .spacing(14);

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::glass_card_rounded(card_r))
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

fn auth_section(state: &AppState, _accent: Color) -> Element<'_, Message> {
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
            "Не авторизован".to_owned(),
            palette::TEXT_SECONDARY,
            palette::BG_ELEVATED,
            palette::BORDER_SUBTLE,
            None,
        ),
    };

    let mut body = column![
        row![
            text("Аккаунт YouTube Music")
                .size(15)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::WHITE),
            space::horizontal(),
            badge,
        ]
        .align_y(Vertical::Center),
        text("Войдите через Google, чтобы синхронизировать «Избранное» и плейлисты. Поиск и воспроизведение работают и без входа.")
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
                    text("Откройте браузер и введите этот код для завершения входа:")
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
                                text("Скопировать").size(12).font(typo::FONT_MEDIUM),
                            ]
                            .spacing(6)
                            .align_y(Vertical::Center),
                        )
                        .padding([7, 12])
                        .style(theme::glass_pill_button)
                        .on_press(Message::CopyText(user_code.clone())),
                        button(
                            row![
                                icons::link_2(13.0, palette::BG_BASE),
                                text("Открыть браузер").size(12).font(typo::FONT_SEMIBOLD),
                            ]
                            .spacing(6)
                            .align_y(Vertical::Center),
                        )
                        .padding([7, 14])
                        .style(theme::hero_primary_pill)
                        .on_press(Message::OpenExternalUrl(verification_url.clone())),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                ]
                .spacing(8),
            )
            .padding(14)
            .width(Length::Fill)
            .style(theme::elevated_container),
        );
    }

    let mut actions = row![
        button(
            text(if state.auth_busy {
                "Выполняется вход..."
            } else {
                "Войти через Google"
            })
            .size(12)
            .font(typo::FONT_SEMIBOLD),
        )
        .padding([9, 16])
        .style(theme::hero_primary_pill)
        .on_press_maybe((!state.auth_busy).then_some(Message::StartGoogleWebLogin)),
        button(text("Код устройства").size(12).font(typo::FONT_MEDIUM))
            .padding([9, 14])
            .style(theme::glass_pill_button)
            .on_press_maybe((!state.auth_busy).then_some(Message::StartOAuthDeviceFlow)),
        button(
            text(if state.advanced_cookies_open {
                "Скрыть cookies"
            } else {
                "Cookies вручную"
            })
            .size(12)
            .font(typo::FONT_MEDIUM),
        )
        .padding([9, 12])
        .style(theme::ghost_button)
        .on_press(Message::ToggleAdvancedCookies),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if state.auth_status.is_authenticated() {
        actions = actions.push(
            button(text("Обновить медиатеку").size(12).font(typo::FONT_MEDIUM))
                .padding([9, 14])
                .style(theme::glass_pill_button)
                .on_press(Message::RefreshLibrary),
        );
        actions = actions.push(
            button(text("Выйти").size(12))
                .padding([9, 14])
                .style(theme::danger_glass_button)
                .on_press_maybe((!state.auth_busy).then_some(Message::SignOut)),
        );
    }

    body = body.push(actions);

    if state.advanced_cookies_open {
        let cookie_row = row![
            text_input(
                "Вставьте заголовок Cookie или путь к cookies.txt...",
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
                    "Обработка..."
                } else {
                    "Импорт"
                })
                .size(12)
                .font(typo::FONT_MEDIUM),
            )
            .padding([10, 14])
            .style(theme::glass_pill_button)
            .on_press_maybe((!state.auth_busy).then_some(Message::ImportCookiesSubmit)),
        ]
        .spacing(10)
        .align_y(Vertical::Center);

        body = body.push(cookie_row);
    }

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::glass_card_rounded(
            state.config.appearance.corner_style.card_radius(),
        ))
        .into()
}

fn music_services_section(state: &AppState, _accent: Color) -> Element<'_, Message> {
    let service_row =
        |name: &'static str, desc: &'static str, action_label: &'static str, msg: Message| {
            row![
                column![
                    text(name)
                        .size(13)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    text(desc).size(11).color(palette::TEXT_SECONDARY),
                ]
                .spacing(2)
                .width(Length::Fill),
                pill_badge(
                    "Готово".to_owned(),
                    palette::SUCCESS,
                    palette::SUCCESS_BG,
                    palette::SUCCESS,
                    Some(true),
                ),
                button(text(action_label).size(12).font(typo::FONT_MEDIUM))
                    .padding([7, 14])
                    .style(theme::glass_pill_button)
                    .on_press(msg),
            ]
            .spacing(10)
            .align_y(Vertical::Center)
        };

    let body = column![
        text("Музыкальные источники")
            .size(15)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::WHITE),
        service_row(
            "SoundCloud",
            "Публичные плейлисты и потоковое воспроизведение — аккаунт не требуется",
            "Импорт",
            Message::OpenPlaylistModal,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        service_row(
            "Spotify (метаданные)",
            "Импорт публичных плейлистов с автоматическим поиском треков в YTM / SoundCloud",
            "Импорт",
            Message::OpenPlaylistModal,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        service_row(
            "Локальные аудиофайлы",
            "Lossless FLAC, ALAC, WAV, AIFF (до 24-bit / 192 kHz), а также MP3, OGG и Opus",
            "Медиатека",
            Message::Navigate(Route::Library),
        ),
    ]
    .spacing(12);

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::glass_card_rounded(
            state.config.appearance.corner_style.card_radius(),
        ))
        .into()
}

fn stream_resolver_section(state: &AppState, accent: Color) -> Element<'_, Message> {
    let badge = match &state.yt_dlp_status {
        YtDlpStatus::Checking => pill_badge(
            "Проверка yt-dlp...".to_owned(),
            palette::TEXT_MUTED,
            palette::BG_ELEVATED,
            palette::BORDER_SUBTLE,
            None,
        ),
        YtDlpStatus::Downloading => pill_badge(
            "Загрузка yt-dlp...".to_owned(),
            palette::accent_bright(accent),
            palette::with_alpha(accent, 0.14),
            palette::with_alpha(accent, 0.35),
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
            "yt-dlp не найден".to_owned(),
            palette::WARNING,
            palette::WARNING_BG,
            palette::WARNING,
            Some(false),
        ),
    };

    let path_row = row![
        text_input(
            "Путь к yt-dlp (оставьте пустым для PATH)",
            &state.yt_dlp_path_input
        )
        .on_input(Message::YtDlpPathInputChanged)
        .on_submit(Message::ApplyYtDlpPath)
        .padding([10, 12])
        .size(13)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(text("Проверить").size(12).font(typo::FONT_MEDIUM))
            .padding([10, 16])
            .style(theme::glass_pill_button)
            .on_press(Message::ApplyYtDlpPath),
        button(
            text(if matches!(state.yt_dlp_status, YtDlpStatus::Downloading) {
                "Загрузка..."
            } else {
                "Скачать"
            })
            .size(12)
            .font(typo::FONT_MEDIUM),
        )
        .padding([10, 16])
        .style(theme::secondary_button)
        .on_press_maybe(
            (!matches!(state.yt_dlp_status, YtDlpStatus::Downloading))
                .then_some(Message::DownloadYtDlp),
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut body = column![
        row![
            text("Воспроизведение и yt-dlp")
                .size(15)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::WHITE),
            space::horizontal(),
            badge,
        ]
        .align_y(Vertical::Center),
        path_row,
    ]
    .spacing(12);

    if matches!(state.yt_dlp_status, YtDlpStatus::Missing(_)) {
        body = body.push(
            text("Установка: winget install yt-dlp.yt-dlp")
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        );
    }

    body = body
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(setting_toggle_row(
            "Запоминать состояние плеера",
            "Восстанавливает текущий трек, очередь, позицию, скорость, громкость, повтор, перемешивание и размеры окна.",
            state.anim.toggles.continue_where_left_off,
            state.config.general.continue_where_left_off,
            Message::ToggleContinueWhereLeftOff,
        ));

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::glass_card_rounded(
            state.config.appearance.corner_style.card_radius(),
        ))
        .into()
}

fn audio_quality_section(state: &AppState, _accent: Color) -> Element<'_, Message> {
    let header_badge = match &state.player.format_info {
        Some(fmt) if fmt.is_hi_res || fmt.is_lossless => pill_badge(
            fmt.badge_label(),
            palette::WHITE,
            Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            Color::from_rgba(1.0, 1.0, 1.0, 0.34),
            Some(true),
        ),
        Some(fmt) => pill_badge(
            fmt.badge_label(),
            palette::TEXT_PRIMARY,
            palette::BG_ELEVATED,
            palette::BORDER_SUBTLE,
            None,
        ),
        None => pill_badge(
            "64-bit DSP · WASAPI".to_owned(),
            palette::TEXT_SECONDARY,
            palette::BG_ELEVATED,
            palette::BORDER_SUBTLE,
            None,
        ),
    };

    let cookies_desc = if auth::has_ytm_cookies_file() {
        "Cookies сохранены — yt-dlp запрашивает 256 kbps AAC/Opus для аккаунтов YouTube Music Premium."
    } else if state.auth_status.has_library_cookies() {
        "Перезайдите через Google или повторно импортируйте cookies, чтобы активировать 256 kbps Premium в yt-dlp."
    } else {
        "При входе в аккаунт YouTube Music Premium передаёт cookies в yt-dlp для потоков 256 kbps вместо 160 kbps Opus."
    };

    let mut body = column![
        row![
            text("Качество звука и Lossless DSP")
                .size(15)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::WHITE),
            space::horizontal(),
            header_badge,
        ]
        .align_y(Vertical::Center),
    ]
    .spacing(12);

    if let Some(ref fmt) = state.player.format_info {
        body = body.push(
            container(
                column![
                    text("Активный сигнальный тракт")
                        .size(11)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_MUTED),
                    text(fmt.tooltip_details())
                        .size(12)
                        .font(typo::FONT_MONO)
                        .color(palette::TEXT_PRIMARY),
                ]
                .spacing(3),
            )
            .padding([10, 14])
            .width(Length::Fill)
            .style(theme::elevated_container),
        );
    }

    body = body
        .push(setting_toggle_row(
            "Нативная частота ЦАП (WASAPI Native Rate)",
            "Открывает аудиовыход Windows на родной частоте трека (44.1 / 48 / 96 / 192 kHz), полностью обходя ресемплинг.",
            state.anim.toggles.prefer_native_sample_rate,
            state.config.audio.prefer_native_sample_rate,
            Message::TogglePreferNativeSampleRate,
        ))
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(setting_toggle_row(
            "32-tap Sinc-ресемплер (Blackman-Harris)",
            "Студийный полифазный ресемплер (> 92 дБ подавление алиасинга), когда частота источника отличается от ЦАП.",
            state.anim.toggles.sinc_resampler,
            state.config.audio.sinc_resampler,
            Message::ToggleSincResampler,
        ))
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(setting_toggle_row(
            "True-Peak лимитер (−0.25 dBFS, 64-bit)",
            "Прозрачная защита от цифрового клиппинга и искажений при усилении баса и пресетах эквалайзера.",
            state.anim.toggles.true_peak_limiter,
            state.config.audio.true_peak_limiter,
            Message::ToggleTruePeakLimiter,
        ))
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(setting_toggle_row(
            "Автоподмена на локальный Lossless",
            "Если в вашей медиатеке найден точно совпадающий FLAC / WAV / ALAC / AIFF, воспроизводит его напрямую без потерь.",
            state.anim.toggles.prefer_local_lossless,
            state.config.audio.prefer_local_lossless,
            Message::TogglePreferLocalLossless,
        ))
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(setting_toggle_row(
            "Потоки 256 kbps через cookies YTM Premium",
            cookies_desc,
            state.anim.toggles.use_ytm_premium_cookies,
            state.config.audio.use_ytm_premium_cookies,
            Message::ToggleUseYtmPremiumCookies,
        ));

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::glass_card_rounded(
            state.config.appearance.corner_style.card_radius(),
        ))
        .into()
}

fn integrations_section(state: &AppState, _accent: Color) -> Element<'_, Message> {
    let body = column![
        text("Интеграции Windows")
            .size(15)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::WHITE),
        setting_toggle_row(
            "Windows Media Transport Controls (SMTC)",
            "Отображение трека, обложки и управление мультимедийными клавишами Windows.",
            state.anim.toggles.smtc_enabled,
            state.config.integrations.smtc_enabled,
            Message::ToggleSmtc,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        setting_toggle_row(
            "Discord Rich Presence",
            "Показывать текущий трек, обложку и таймкод в статусе Discord.",
            state.anim.toggles.discord_rpc_enabled,
            state.config.integrations.discord_rpc_enabled,
            Message::ToggleDiscordRpc,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        setting_toggle_row(
            "Иконка в системном трее",
            "Быстрое управление воспроизведением и сворачивание окна из трея.",
            state.anim.toggles.tray_enabled,
            state.config.integrations.tray_enabled,
            Message::ToggleTray,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        setting_toggle_row(
            "Сворачивать в трей при закрытии",
            "Музыка продолжит играть в фоне после нажатия на крестик.",
            state.anim.toggles.hide_to_tray_on_close,
            state.config.general.hide_to_tray_on_close,
            Message::ToggleHideToTrayOnClose,
        ),
    ]
    .spacing(12);

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::glass_card_rounded(
            state.config.appearance.corner_style.card_radius(),
        ))
        .into()
}

fn storage_and_shortcuts_section(state: &AppState, _accent: Color) -> Element<'_, Message> {
    let config_path = AppConfig::config_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Недоступно".to_owned());

    let body = column![
        text("Хранилище и горячие клавиши")
            .size(15)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::WHITE),
        row![
            column![
                text(format!("Файл настроек: {config_path}"))
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                text(format!(
                    "Обложек в RAM: {}  ·  Ссылок в кэше: {}",
                    state.image_cache.memory_len(),
                    state.stream_resolver.cached_count()
                ))
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
            ]
            .spacing(4),
            space::horizontal(),
            button(text("Очистить кэш обложек").size(12).font(typo::FONT_MEDIUM))
                .padding([8, 16])
                .style(theme::glass_pill_button)
                .on_press(Message::ClearImageCache),
        ]
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        text("Клавиши: Space (Пауза) · Ctrl+K/F (Поиск) · ←/→ (±5с) · Shift+←/→ или P/N (Треки) · ↑/↓ (Громкость) · M (Звук) · L (Текст) · E (EQ) · Q (Очередь) · S (Шаффл) · R (Повтор) · Esc (Закрыть)")
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        text("Drag & Drop: перетащите аудиофайлы, папку с музыкой или .lrc файл прямо в окно Sona.")
            .size(11)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(12);

    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(theme::glass_card_rounded(
            state.config.appearance.corner_style.card_radius(),
        ))
        .into()
}

fn about_section(state: &AppState, _accent: Color) -> Element<'_, Message> {
    let data_root = AppConfig::app_data_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Недоступно".to_owned());

    let update_row: Element<'_, Message> = match &state.update_status {
        crate::updater::UpdateStatus::Idle => row![
            text("Автообновление через GitHub Releases")
                .size(12)
                .color(palette::TEXT_SECONDARY),
            space::horizontal(),
            button(
                text("Проверить обновления")
                    .size(12)
                    .font(typo::FONT_MEDIUM)
            )
            .padding([6, 12])
            .style(theme::secondary_button)
            .on_press(Message::CheckForUpdates { silent: false }),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
        crate::updater::UpdateStatus::Checking => row![
            text("Проверка обновлений на GitHub…")
                .size(12)
                .color(palette::TEXT_SECONDARY),
            space::horizontal(),
            pill_badge(
                "Проверка…".to_owned(),
                palette::TEXT_SECONDARY,
                palette::BG_ELEVATED,
                palette::BORDER_SUBTLE,
                None,
            ),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
        crate::updater::UpdateStatus::UpToDate => row![
            pill_badge(
                "Актуальная версия".to_owned(),
                palette::SUCCESS,
                palette::SUCCESS_BG,
                palette::SUCCESS,
                Some(true),
            ),
            space::horizontal(),
            button(text("Проверить снова").size(12).font(typo::FONT_MEDIUM))
                .padding([6, 12])
                .style(theme::secondary_button)
                .on_press(Message::CheckForUpdates { silent: false }),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
        crate::updater::UpdateStatus::Available(release) => row![
            pill_badge(
                format!(
                    "Доступна v{} ({})",
                    release.version,
                    crate::updater::format_bytes_mb(release.asset_size)
                ),
                palette::WARNING,
                palette::WARNING_BG,
                palette::WARNING,
                Some(false),
            ),
            space::horizontal(),
            button(
                text(format!("Обновить до v{}", release.version))
                    .size(12)
                    .font(typo::FONT_SEMIBOLD),
            )
            .padding([7, 14])
            .style(theme::hero_primary_pill)
            .on_press(Message::StartAppUpdate),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
        crate::updater::UpdateStatus::Downloading => row![
            text("Скачивание обновления и перезапуск…")
                .size(12)
                .color(palette::TEXT_SECONDARY),
            space::horizontal(),
            pill_badge(
                "Загрузка…".to_owned(),
                palette::WARNING,
                palette::WARNING_BG,
                palette::WARNING,
                None,
            ),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
        crate::updater::UpdateStatus::Error(err) => row![
            text(err.as_str()).size(12).color(palette::DANGER),
            space::horizontal(),
            button(text("Повторить").size(12).font(typo::FONT_MEDIUM))
                .padding([6, 12])
                .style(theme::secondary_button)
                .on_press(Message::CheckForUpdates { silent: false }),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
    };

    let mut body = column![
        row![
            row![
                icons::logo_mark(28.0, palette::WHITE),
                column![
                    text("Sona")
                        .size(16)
                        .font(typo::FONT_BOLD)
                        .color(palette::WHITE),
                    text(format!(
                        "Версия {} · Native Rust + Iced 0.14 · Windows x64",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                ]
                .spacing(2),
            ]
            .spacing(12)
            .align_y(Vertical::Center),
            space::horizontal(),
            pill_badge(
                "Zero WebView · 60 FPS".to_owned(),
                palette::TEXT_SECONDARY,
                palette::BG_ELEVATED,
                palette::BORDER_SUBTLE,
                None,
            ),
        ]
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        update_row,
        rule::horizontal(1).style(theme::hairline_rule),
        text(format!("Папка данных: {data_root}"))
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    ]
    .spacing(10);

    if let Some(report) = &state.migration_report {
        let summary = format!(
            "Перенесены настройки YTMD ({} секций, {} предупреждений)",
            report.migrated_sections.len(),
            report.warnings.len(),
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
        .style(theme::glass_card_rounded(
            state.config.appearance.corner_style.card_radius(),
        ))
        .into()
}

fn setting_toggle_row<'a>(
    label: &'a str,
    description: &'a str,
    progress: f32,
    value: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    row![
        column![
            text(label)
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(palette::WHITE),
            text(description).size(12).color(palette::TEXT_SECONDARY),
        ]
        .spacing(2)
        .width(Length::Fill),
        animated_toggle(progress, value, 18.0, on_toggle),
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .into()
}
