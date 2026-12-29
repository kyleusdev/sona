use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, mouse_area, progress_bar, row, rule, scrollable, slider, space,
    text, text_input,
};
use iced::{Background, Border, Color, Element, Length, Padding};

use crate::app::i18n::{self, t};
use crate::app::message::Message;
use crate::app::state::{AppState, SettingsTab, YtDlpStatus};
use crate::app::theme::{self, layout, typo};
use crate::audio::commands::LoudnessTarget;
use crate::storage::config::{
    AccentPreset, AudioCachePreset, BackgroundMode, CornerStyle, CoverShape, EffectQuality,
    HeroWaveStyle, Language, NavMode, NavPosition, PlayerDockStyle, PlayerStyle, QueuePosition,
    SeekBarStyle, ThemePreset,
};
use crate::ui::animated_controls::{
    animated_chevron, animated_collapse, animated_fade_slide_shrink, animated_toggle,
    interactive_equal_slidebar, slidebar_label,
};
use crate::ui::{icons, seek_bar};
use crate::ytm::auth::{self, AuthStatus};

/// Clean, tabbed Settings view without boxed card clutter or decorative badges.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let lang = state.lang();

    let mut tabs_row = row![].spacing(20).align_y(Vertical::Center);
    for tab in SettingsTab::ALL {
        let active = state.settings_tab == tab;
        tabs_row = tabs_row.push(
            button(
                column![
                    text(tab.label(lang))
                        .size(15)
                        .font(if active {
                            typo::FONT_BOLD
                        } else {
                            typo::FONT_MEDIUM
                        }),
                    container(space::horizontal())
                        .width(Length::Fixed(22.0))
                        .height(Length::Fixed(2.0))
                        .style(theme::tab_underline_bar(active)),
                ]
                .spacing(6)
                .align_x(Horizontal::Left),
            )
            .padding([4, 2])
            .style(theme::borderless_tab_button(active))
            .on_press(Message::SelectSettingsTab(tab)),
        );
    }
    let tabs_bar = column![tabs_row, rule::horizontal(1).style(theme::hairline_rule)].spacing(6);

    let tab_body = match state.settings_tab {
        SettingsTab::General => general_tab(state, accent),
        SettingsTab::Appearance => appearance_tab(state, accent),
        SettingsTab::Audio => audio_tab(state),
        SettingsTab::Account => account_tab(state),
        SettingsTab::About => about_tab(state),
    };
    let tab_t = state.anim.settings_tab_transition.progress(state.anim.now);
    let animated_body = animated_fade_slide_shrink(tab_t, 9.0, tab_body);

    let tk = state.tokens;
    let content = column![
        text(t(lang, "Настройки", "Settings"))
            .size(24)
            .font(typo::FONT_BOLD)
            .color(tk.text),
        tabs_bar,
        animated_body,
    ]
    .spacing(20)
    .max_width(760.0)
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

fn section_label<'a>(label: &'a str) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    container(
        text(label)
            .size(12)
            .font(typo::FONT_SEMIBOLD)
            .color(tk.subtle),
    )
    .padding(Padding {
        top: 8.0,
        right: 0.0,
        bottom: 2.0,
        left: 0.0,
    })
    .into()
}

fn setting_toggle<'a>(
    label: &'a str,
    description: Option<&'a str>,
    progress: f32,
    value: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let mut left = column![
        text(label)
            .size(13)
            .font(typo::FONT_MEDIUM)
            .color(tk.text),
    ]
    .spacing(2)
    .width(Length::Fill);

    if let Some(desc) = description {
        left = left.push(text(desc).size(12).color(tk.muted));
    }

    row![left, animated_toggle(progress, value, 18.0, on_toggle)]
        .spacing(16)
        .align_y(Vertical::Center)
        .padding([4, 0])
        .into()
}

fn general_tab(state: &AppState, _accent: Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    // Language selector
    let mut lang_labels = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for option in Language::ALL {
        lang_labels = lang_labels.push(slidebar_label(option.label(), lang == option, 11.0));
    }
    let language_bar = interactive_equal_slidebar(
        Language::ALL.len(),
        lang.index(),
        state.anim.language_pill.value,
        3.0,
        Length::Fixed(196.0),
        30.0,
        7.0,
        3.0,
        1.0,
        |idx| Message::SelectLanguage(Language::ALL[idx]),
        lang_labels,
    );

    // Audio disk cache preset selector
    let active_cache_preset = AudioCachePreset::from_mb(state.config.general.audio_cache_max_mb);
    let mut cache_labels = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for preset in AudioCachePreset::ALL {
        cache_labels = cache_labels.push(slidebar_label(
            preset.label(lang),
            active_cache_preset == preset,
            11.0,
        ));
    }
    let cache_bar = interactive_equal_slidebar(
        AudioCachePreset::ALL.len(),
        active_cache_preset.index(),
        state.anim.audio_cache_pill.value,
        3.0,
        Length::Fixed(264.0),
        30.0,
        7.0,
        3.0,
        1.0,
        |idx| Message::SelectAudioCachePreset(AudioCachePreset::ALL[idx]),
        cache_labels,
    );

    let cache_usage = match lang {
        Language::Ru => format!(
            "Занято {} из {} · {}",
            i18n::format_bytes_human(lang, state.audio_cache_stats.total_bytes),
            i18n::format_limit_mb(lang, state.config.general.audio_cache_max_mb),
            i18n::files_count(lang, state.audio_cache_stats.file_count),
        ),
        Language::En => format!(
            "Using {} of {} · {}",
            i18n::format_bytes_human(lang, state.audio_cache_stats.total_bytes),
            i18n::format_limit_mb(lang, state.config.general.audio_cache_max_mb),
            i18n::files_count(lang, state.audio_cache_stats.file_count),
        ),
    };

    let yt_dlp_busy =
        state.yt_dlp_updating || matches!(state.yt_dlp_status, YtDlpStatus::Downloading);
    let yt_dlp_status_text = if state.yt_dlp_updating {
        t(lang, "Обновление yt-dlp…", "Updating yt-dlp…").to_owned()
    } else {
        match &state.yt_dlp_status {
            YtDlpStatus::Checking => t(lang, "Проверка yt-dlp…", "Checking yt-dlp…").to_owned(),
            YtDlpStatus::Downloading => {
                t(lang, "Загрузка yt-dlp…", "Downloading yt-dlp…").to_owned()
            }
            YtDlpStatus::Available(ver) => format!("yt-dlp {ver}"),
            YtDlpStatus::Missing(_) => t(lang, "yt-dlp не найден", "yt-dlp not found").to_owned(),
        }
    };

    let mut col = column![
        // Language
        row![
            column![
                text(t(lang, "Язык интерфейса / Language", "Interface language"))
                    .size(13)
                    .font(typo::FONT_MEDIUM)
                    .color(tk.text),
            ]
            .width(Length::Fill),
            language_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .padding([4, 0]),
        rule::horizontal(1).style(theme::hairline_rule),
        // Playback
        section_label(t(lang, "Воспроизведение", "Playback")),
        setting_toggle(
            t(lang, "Запоминать сессию", "Remember playback session"),
            Some(t(
                lang,
                "Восстанавливает трек, очередь, позицию и громкость при запуске",
                "Restores current track, queue, position, and volume on launch",
            )),
            state.anim.toggles.continue_where_left_off,
            state.config.general.continue_where_left_off,
            Message::ToggleContinueWhereLeftOff,
        ),
        setting_toggle(
            t(lang, "Автообновление yt-dlp", "Auto-update yt-dlp"),
            Some(t(
                lang,
                "Поддерживает воспроизведение при изменениях на стороне YouTube",
                "Keeps playback working when YouTube changes stream extractors",
            )),
            state.anim.toggles.auto_update_yt_dlp,
            state.config.general.auto_update_yt_dlp,
            Message::ToggleAutoUpdateYtDlp,
        ),
        row![
            text(yt_dlp_status_text)
                .size(12)
                .font(typo::FONT_MONO)
                .color(match &state.yt_dlp_status {
                    YtDlpStatus::Missing(_) => tk.warning,
                    _ => tk.subtle,
                }),
            space::horizontal(),
            button(
                text(if state.yt_dlp_updating {
                    t(lang, "Обновление…", "Updating…")
                } else {
                    t(lang, "Обновить yt-dlp", "Update yt-dlp")
                })
                .size(12)
                .font(typo::FONT_MEDIUM),
            )
            .padding([6, 12])
            .style(theme::glass_pill_button)
            .on_press_maybe((!yt_dlp_busy).then_some(Message::CheckYtDlpUpdate { silent: false })),
        ]
        .align_y(Vertical::Center)
        .padding([2, 0]),
        rule::horizontal(1).style(theme::hairline_rule),
        // Cache
        section_label(t(lang, "Кэш", "Cache")),
        row![
            column![
                text(t(lang, "Лимит аудиокэша", "Audio disk cache"))
                    .size(13)
                    .font(typo::FONT_MEDIUM)
                    .color(tk.text),
                text(cache_usage).size(12).color(tk.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            cache_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .padding([4, 0]),
        row![
            space::horizontal(),
            button(
                text(t(lang, "Очистить аудиокэш", "Clear audio cache"))
                    .size(12)
                    .font(typo::FONT_MEDIUM),
            )
            .padding([6, 12])
            .style(theme::glass_pill_button)
            .on_press(Message::ClearAudioCache),
            button(
                text(t(lang, "Очистить обложки", "Clear artwork"))
                    .size(12)
                    .font(typo::FONT_MEDIUM),
            )
            .padding([6, 12])
            .style(theme::ghost_button)
            .on_press(Message::ClearImageCache),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        // Windows integrations
        section_label("Windows"),
        setting_toggle(
            t(
                lang,
                "Медиаклавиши Windows (SMTC)",
                "Windows media keys (SMTC)"
            ),
            None,
            state.anim.toggles.smtc_enabled,
            state.config.integrations.smtc_enabled,
            Message::ToggleSmtc,
        ),
        setting_toggle(
            "Discord Rich Presence",
            None,
            state.anim.toggles.discord_rpc_enabled,
            state.config.integrations.discord_rpc_enabled,
            Message::ToggleDiscordRpc,
        ),
        setting_toggle(
            t(lang, "Иконка в системном трее", "System tray icon"),
            None,
            state.anim.toggles.tray_enabled,
            state.config.integrations.tray_enabled,
            Message::ToggleTray,
        ),
        setting_toggle(
            t(
                lang,
                "Сворачивать в трей при закрытии",
                "Minimize to tray on close"
            ),
            None,
            state.anim.toggles.hide_to_tray_on_close,
            state.config.general.hide_to_tray_on_close,
            Message::ToggleHideToTrayOnClose,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        // Collapsible Advanced section with smooth rotating chevron + height reveal
        button(
            row![
                animated_chevron(
                    state
                        .anim
                        .settings_advanced
                        .interpolate(0.0_f32, 1.0_f32, state.anim.now),
                    13.0,
                    tk.subtle,
                ),
                text(t(lang, "Дополнительно", "Advanced"))
                    .size(12)
                    .font(typo::FONT_MEDIUM)
                    .color(tk.muted),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([6, 0])
        .style(theme::ghost_button)
        .on_press(Message::ToggleSettingsAdvanced),
    ]
    .spacing(12)
    .width(Length::Fill);

    let adv_t = state
        .anim
        .settings_advanced
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);
    if adv_t > 0.01 {
        let ram_info = match lang {
            Language::Ru => format!(
                "В памяти: {} обложек · {} ссылок",
                state.image_cache.memory_len(),
                state.stream_resolver.cached_count()
            ),
            Language::En => format!(
                "In memory: {} covers · {} cached URLs",
                state.image_cache.memory_len(),
                state.stream_resolver.cached_count()
            ),
        };

        let adv_panel = container(
            column![
                text(t(
                    lang,
                    "Путь к yt-dlp (пусто = автоматический поиск)",
                    "Custom yt-dlp path (empty = auto)",
                ))
                .size(12)
                .color(tk.muted),
                row![
                    text_input("yt-dlp.exe", &state.yt_dlp_path_input)
                        .on_input(Message::YtDlpPathInputChanged)
                        .on_submit(Message::ApplyYtDlpPath)
                        .padding([8, 10])
                        .size(12)
                        .style(theme::quiet_input)
                        .width(Length::Fill),
                    button(
                        text(t(lang, "Проверить", "Verify"))
                            .size(12)
                            .font(typo::FONT_MEDIUM)
                    )
                    .padding([8, 12])
                    .style(theme::glass_pill_button)
                    .on_press_maybe((!yt_dlp_busy).then_some(Message::ApplyYtDlpPath)),
                    button(
                        text(t(lang, "Скачать заново", "Re-download"))
                            .size(12)
                            .font(typo::FONT_MEDIUM)
                    )
                    .padding([8, 12])
                    .style(theme::secondary_button)
                    .on_press_maybe((!yt_dlp_busy).then_some(Message::DownloadYtDlp)),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                row![
                    text(ram_info)
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(tk.subtle),
                    space::horizontal(),
                    button(
                        text(t(lang, "Открыть папку данных", "Open data folder"))
                            .size(12)
                            .font(typo::FONT_MEDIUM)
                    )
                    .padding([6, 12])
                    .style(theme::glass_pill_button)
                    .on_press(Message::OpenDataFolder),
                ]
                .align_y(Vertical::Center),
            ]
            .spacing(10),
        )
        .padding(14)
        .width(Length::Fill)
        .style(theme::subtle_surface_strip);

        col = col.push(animated_collapse(adv_t, 152.0, adv_panel));
    }

    col.into()
}

fn appearance_tab(state: &AppState, accent: Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let app = &state.config.appearance;
    let lang = state.lang();
    let is_playing = state.player.playback_state.is_playing();

    // 1. 24 curated themes in 3 rows of 8 preview cards (16 dark/tinted + 8 light)
    let mut theme_grid = column![].spacing(8).width(Length::Fill);
    for chunk in ThemePreset::BUILTIN.chunks(8) {
        let mut r = row![].spacing(8).width(Length::Fill);
        for &preset in chunk {
            let selected = app.theme == preset && !app.cover_adaptive_theme;
            let def = preset.definition();
            let base_col = theme::rgb_u8(def.background);
            let surf_col = theme::rgb_u8(def.surface);
            let acc_col = theme::rgb_u8(def.accent);
            let text_col = theme::best_on_color(base_col);
            let border_col = if selected {
                tk.accent
            } else if def.is_light {
                Color::from_rgba(0.0, 0.0, 0.0, 0.14)
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.10)
            };

            let card_preview = container(
                column![
                    container(space::horizontal())
                        .width(Length::Fixed(24.0))
                        .height(Length::Fixed(3.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(acc_col)),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    container(space::horizontal())
                        .width(Length::Fixed(16.0))
                        .height(Length::Fixed(2.5))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(theme::with_alpha(text_col, 0.45))),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    text(preset.label(lang))
                        .size(10)
                        .font(if selected {
                            typo::FONT_SEMIBOLD
                        } else {
                            typo::FONT_REGULAR
                        })
                        .color(text_col),
                    container(space::horizontal())
                        .width(Length::Fixed(5.0))
                        .height(Length::Fixed(5.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(acc_col)),
                            border: Border {
                                radius: 3.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                ]
                .spacing(4)
                .align_x(Horizontal::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding([8, 4])
            .style(move |_| container::Style {
                background: Some(Background::Color(theme::mix(base_col, surf_col, 0.45))),
                border: Border {
                    color: border_col,
                    width: if selected { 1.6 } else { 1.0 },
                    radius: 10.0.into(),
                },
                ..Default::default()
            });

            r = r.push(
                button(card_preview)
                    .padding(0)
                    .width(Length::FillPortion(1))
                    .style(theme::ghost_button)
                    .on_press(Message::SelectThemePreset(preset)),
            );
        }
        theme_grid = theme_grid.push(r);
    }

    // 2. Minimal circular accent swatches
    let mut accent_row = row![].spacing(10).align_y(Vertical::Center);
    for preset in AccentPreset::ALL {
        let selected = app.accent == preset;
        let dot_color = if preset == AccentPreset::DynamicCover {
            accent
        } else {
            let [r, g, b] = preset.swatch_rgb();
            Color::from_rgb(r, g, b)
        };
        let ring = if selected {
            tk.text
        } else {
            Color::TRANSPARENT
        };

        let dot = container(
            container(space::horizontal())
                .width(Length::Fixed(18.0))
                .height(Length::Fixed(18.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(dot_color)),
                    border: Border {
                        color: if preset == AccentPreset::DynamicCover {
                            tk.ink(0.65)
                        } else {
                            tk.border_hover
                        },
                        width: 1.0,
                        radius: 9.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .padding(3)
        .style(move |_| container::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            border: Border {
                color: ring,
                width: if selected { 1.5 } else { 0.0 },
                radius: 13.0.into(),
            },
            ..Default::default()
        });

        accent_row = accent_row.push(
            button(
                column![
                    dot,
                    text(preset.label(lang)).size(10).color(if selected {
                        tk.text
                    } else {
                        tk.subtle
                    }),
                ]
                .spacing(4)
                .align_x(Horizontal::Center),
            )
            .padding([4, 6])
            .style(theme::ghost_button)
            .on_press(Message::SelectAccentPreset(preset)),
        );
    }

    // 3. Progress bar styles (2x3 grid) — hovering any card plays a live animated preview in place!
    let mut seek_grid = column![].spacing(8).width(Length::Fill);
    for row_styles in SeekBarStyle::ALL.chunks(3) {
        let mut seek_row = row![].spacing(8).width(Length::Fill);
        for &style in row_styles {
            let idx = style.index();
            let selected = app.seek_bar_style == style;
            let hover_t = state.anim.seek_preview_hover[idx];
            let demo_phase = state.anim.seek_preview_phase[idx];
            let card = button(
                column![
                    seek_bar::preview(
                        style,
                        accent,
                        hover_t,
                        demo_phase,
                        state.anim.wave_phase,
                        is_playing,
                    ),
                    text(style.label(lang))
                        .size(11)
                        .font(if selected || hover_t > 0.4 {
                            typo::FONT_SEMIBOLD
                        } else {
                            typo::FONT_REGULAR
                        })
                        .color(if selected || hover_t > 0.4 {
                            tk.text
                        } else {
                            tk.muted
                        }),
                ]
                .spacing(6)
                .align_x(Horizontal::Center)
                .width(Length::Fill),
            )
            .padding([8, 8])
            .width(Length::Fill)
            .style(theme::customization_option_card(
                selected,
                accent,
                app.corner_style,
            ))
            .on_press(Message::SelectSeekBarStyle(style));

            seek_row = seek_row.push(
                container(
                    mouse_area(card)
                        .on_enter(Message::SeekPreviewEntered(style))
                        .on_exit(Message::SeekPreviewExited(style)),
                )
                .width(Length::FillPortion(1)),
            );
        }
        seek_grid = seek_grid.push(seek_row);
    }

    // 4. Draggable segmented slidebars
    let mut wave_labels = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for ws in HeroWaveStyle::ALL {
        wave_labels = wave_labels.push(slidebar_label(ws.label(lang), app.wave_style == ws, 11.0));
    }
    let wave_bar = interactive_equal_slidebar(
        HeroWaveStyle::ALL.len(),
        app.wave_style.index(),
        state.anim.wave_style_pill.value,
        3.0,
        Length::Fixed(370.0),
        30.0,
        7.0,
        3.0,
        1.0,
        |idx| Message::SelectHeroWaveStyle(HeroWaveStyle::ALL[idx]),
        wave_labels,
    );

    let mut corner_labels = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for cs in CornerStyle::ALL {
        corner_labels =
            corner_labels.push(slidebar_label(cs.label(lang), app.corner_style == cs, 11.0));
    }
    let corner_bar = interactive_equal_slidebar(
        CornerStyle::ALL.len(),
        app.corner_style.index(),
        state.anim.corner_style_pill.value,
        3.0,
        Length::Fixed(240.0),
        30.0,
        7.0,
        3.0,
        1.0,
        |idx| Message::SelectCornerStyle(CornerStyle::ALL[idx]),
        corner_labels,
    );

    let mut dock_labels = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for ds in PlayerDockStyle::ALL {
        dock_labels = dock_labels.push(slidebar_label(
            ds.label(lang),
            app.player_dock_style == ds,
            11.0,
        ));
    }
    let dock_bar = interactive_equal_slidebar(
        PlayerDockStyle::ALL.len(),
        app.player_dock_style.index(),
        state.anim.dock_style_pill.value,
        3.0,
        Length::Fixed(240.0),
        30.0,
        7.0,
        3.0,
        1.0,
        |idx| Message::SelectPlayerDockStyle(PlayerDockStyle::ALL[idx]),
        dock_labels,
    );

    let mut nav_mode_row = row![].spacing(6).align_y(Vertical::Center);
    for mode in NavMode::ALL {
        let active = app.nav_mode == mode;
        nav_mode_row = nav_mode_row.push(
            button(
                text(mode.label(lang))
                    .size(11)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    }),
            )
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectNavMode(mode)),
        );
    }

    let mut nav_pos_row = row![].spacing(6).align_y(Vertical::Center);
    for pos in NavPosition::ALL {
        let active = app.nav_position == pos;
        nav_pos_row = nav_pos_row.push(
            button(
                text(pos.label(lang))
                    .size(11)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    }),
            )
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectNavPosition(pos)),
        );
    }

    let mut player_style_row = row![].spacing(6).align_y(Vertical::Center);
    for ps in PlayerStyle::ALL {
        let active = app.player_style == ps;
        player_style_row = player_style_row.push(
            button(
                text(ps.label(lang))
                    .size(11)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    }),
            )
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectPlayerStyle(ps)),
        );
    }

    let mut cover_shape_row = row![].spacing(6).align_y(Vertical::Center);
    for cs in CoverShape::ALL {
        let active = app.cover_shape == cs;
        cover_shape_row = cover_shape_row.push(
            button(
                text(cs.label(lang))
                    .size(11)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    }),
            )
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectCoverShape(cs)),
        );
    }

    let mut queue_pos_row = row![].spacing(6).align_y(Vertical::Center);
    for qp in QueuePosition::ALL {
        let active = app.queue_position == qp;
        queue_pos_row = queue_pos_row.push(
            button(
                text(qp.label(lang))
                    .size(11)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    }),
            )
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectQueuePosition(qp)),
        );
    }

    let mut bg_mode_row = row![].spacing(6).align_y(Vertical::Center);
    for bm in BackgroundMode::ALL {
        let active = app.background_mode == bm;
        bg_mode_row = bg_mode_row.push(
            button(
                text(bm.label(lang))
                    .size(11)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    }),
            )
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectBackgroundMode(bm)),
        );
    }

    let mut quality_row = row![].spacing(6).align_y(Vertical::Center);
    for q in EffectQuality::ALL {
        let active = app.effect_quality == q;
        quality_row = quality_row.push(
            button(
                text(q.label(lang))
                    .size(11)
                    .font(if active {
                        typo::FONT_SEMIBOLD
                    } else {
                        typo::FONT_REGULAR
                    }),
            )
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectEffectQuality(q)),
        );
    }

    column![
        row![
            section_label(t(lang, "Темы (24)", "Themes (24)")),
            space::horizontal(),
            button(
                text(t(lang, "Сбросить оформление", "Reset appearance"))
                    .size(11)
                    .font(typo::FONT_MEDIUM),
            )
            .padding([5, 12])
            .style(theme::safe_reset_button)
            .on_press(Message::ResetAppearance),
        ]
        .align_y(Vertical::Center),
        theme_grid,
        section_label(t(lang, "Акцент", "Accent")),
        accent_row,
        section_label(t(lang, "Полоска прогресса", "Progress bar")),
        seek_grid,
        rule::horizontal(1).style(theme::hairline_rule),
        row![
            text(t(lang, "Фон «Моей волны»", "My Wave background"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            wave_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Скругление", "Corner style"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            corner_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Нижняя панель плеера", "Bottom player bar"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            dock_bar,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        section_label(t(lang, "Расположение и навигация", "Layout & Navigation")),
        row![
            text(t(lang, "Стиль навигации", "Navigation style"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            nav_mode_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Положение навигации", "Navigation position"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            nav_pos_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        section_label(t(lang, "Плеер и очередь", "Player & Queue")),
        row![
            text(t(lang, "Стиль плеера", "Player style"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            player_style_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Форма обложки", "Cover shape"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            cover_shape_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Положение очереди", "Queue position"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            queue_pos_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        setting_toggle(
            t(
                lang,
                "Счётчик прослушанных треков под обложкой",
                "Show listened tracks counter under cover",
            ),
            None,
            state.anim.toggles.show_tracks_listened,
            app.show_tracks_listened,
            Message::ToggleShowTracksListened,
        ),
        setting_toggle(
            t(
                lang,
                "Текст песни по центру",
                "Center-aligned lyrics",
            ),
            None,
            state.anim.toggles.lyrics_centered,
            app.lyrics_centered,
            Message::ToggleLyricsCentered,
        ),
        setting_toggle(
            t(
                lang,
                "Плашка и полоска у активной строки текста",
                "Highlight pill and side bar on active lyric line",
            ),
            None,
            state.anim.toggles.lyrics_active_pill,
            app.lyrics_active_pill,
            Message::ToggleLyricsActivePill,
        ),
        rule::horizontal(1).style(theme::hairline_rule),
        section_label(t(lang, "Фон, цвета обложки и стекло", "Background, Cover Colors & Glass")),
        setting_toggle(
            t(
                lang,
                "Цвета темы из обложки трека",
                "Adaptive theme from track cover",
            ),
            Some(t(
                lang,
                "Плавно перекрашивает интерфейс под обложку с проверкой контраста WCAG",
                "Smoothly adapts interface palette to artwork with WCAG contrast checking",
            )),
            state.anim.toggles.cover_adaptive_theme,
            app.cover_adaptive_theme,
            Message::ToggleCoverAdaptiveTheme,
        ),
        row![
            text(t(lang, "Режим фона", "Background mode"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            bg_mode_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Затемнение фона", "Background dimming"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fixed(185.0)),
            slider(0.0..=0.90_f32, app.background_dim, Message::SetBackgroundDim)
                .step(0.02_f32)
                .width(Length::Fill)
                .style(theme::capsule_slider),
            text(format!("{}%", (app.background_dim * 100.0).round() as u32))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(tk.muted)
                .width(Length::Fixed(42.0)),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Размытие фона", "Background blur"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fixed(185.0)),
            slider(0.0..=32.0_f32, app.background_blur, Message::SetBackgroundBlur)
                .step(1.0_f32)
                .width(Length::Fill)
                .style(theme::capsule_slider),
            text(format!("{} px", app.background_blur.round() as u32))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(tk.muted)
                .width(Length::Fixed(42.0)),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        setting_toggle(
            t(lang, "Стеклянные панели (Dual Kawase)", "Glass panels (Dual Kawase)"),
            Some(t(
                lang,
                "Полупрозрачные поверхности с GPU-размытием фона под панелями",
                "Translucent panels revealing GPU Dual-Kawase blurred backdrop",
            )),
            state.anim.toggles.glass_enabled,
            app.glass_enabled,
            Message::ToggleGlassEnabled,
        ),
        row![
            text(t(lang, "Непрозрачность стекла", "Glass opacity"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fixed(185.0)),
            slider(0.35..=0.95_f32, app.glass_opacity, Message::SetGlassOpacity)
                .step(0.02_f32)
                .width(Length::Fill)
                .style(theme::capsule_slider),
            text(format!("{}%", (app.glass_opacity * 100.0).round() as u32))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(tk.muted)
                .width(Length::Fixed(42.0)),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Сила размытия стекла", "Glass blur strength"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fixed(185.0)),
            slider(0.0..=32.0_f32, app.glass_blur, Message::SetGlassBlur)
                .step(1.0_f32)
                .width(Length::Fill)
                .style(theme::capsule_slider),
            text(format!("{} px", app.glass_blur.round() as u32))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(tk.muted)
                .width(Length::Fixed(42.0)),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        section_label(t(lang, "Производительность и движение", "Motion & Performance")),
        setting_toggle(
            t(lang, "Уменьшить анимации", "Reduce animations"),
            Some(t(
                lang,
                "Отключает декоративное движение волн, частиц и визуализаторов",
                "Disables decorative wave, particle, and visualizer motion",
            )),
            state.anim.toggles.reduce_animations,
            app.reduce_animations,
            Message::ToggleReduceAnimations,
        ),
        row![
            text(t(lang, "Качество эффектов", "Effects quality"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text)
                .width(Length::Fill),
            quality_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    ]
    .spacing(14)
    .width(Length::Fill)
    .into()
}

fn audio_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    let mut loudness_labels = row![].spacing(3).width(Length::Fill).height(Length::Fill);
    for target in LoudnessTarget::ALL {
        loudness_labels = loudness_labels.push(slidebar_label(
            target.label(lang.is_en()),
            state.config.audio.loudness_target == target,
            11.0,
        ));
    }
    let loudness_bar = interactive_equal_slidebar(
        LoudnessTarget::ALL.len(),
        state.config.audio.loudness_target.index(),
        state.anim.loudness_target_pill.value,
        3.0,
        Length::Fixed(336.0),
        30.0,
        7.0,
        3.0,
        1.0,
        |idx| Message::SelectLoudnessTarget(LoudnessTarget::ALL[idx]),
        loudness_labels,
    );

    let cookies_desc = if auth::has_ytm_cookies_file() {
        t(
            lang,
            "Cookies активны — доступны потоки 256 kbps для YouTube Music Premium",
            "Cookies active — requests 256 kbps streams for YouTube Music Premium",
        )
    } else {
        t(
            lang,
            "Использует cookies аккаунта для потоков 256 kbps вместо 160 kbps",
            "Uses account cookies for 256 kbps streams instead of 160 kbps",
        )
    };

    let mut col = column![].spacing(12).width(Length::Fill);

    if let Some(ref fmt) = state.player.format_info {
        col = col.push(
            container(
                text(fmt.tooltip_details_localized(lang.is_en()))
                    .size(12)
                    .font(typo::FONT_MONO)
                    .color(tk.muted),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(theme::subtle_surface_strip),
        );
    }

    col = col
        .push(section_label(t(lang, "Громкость", "Loudness")))
        .push(setting_toggle(
            t(
                lang,
                "Выравнивание громкости (EBU R128)",
                "Loudness normalization (EBU R128)",
            ),
            Some(t(
                lang,
                "Поддерживает единый уровень между тихими и громкими треками без клиппинга",
                "Keeps perceived loudness consistent between quiet and loud tracks without clipping",
            )),
            state.anim.toggles.loudness_normalization,
            state.config.audio.loudness_normalization,
            Message::ToggleLoudnessNormalization,
        ))
        .push(
            row![
                text(t(lang, "Целевой уровень", "Target level"))
                    .size(13)
                    .font(typo::FONT_MEDIUM)
                    .color(tk.text)
                    .width(Length::Fill),
                loudness_bar,
            ]
            .spacing(12)
            .align_y(Vertical::Center)
            .padding([2, 0]),
        )
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(section_label(t(lang, "Вывод и DSP", "Output & DSP")))
        .push(setting_toggle(
            t(lang, "Нативная частота ЦАП (WASAPI)", "Native DAC sample rate (WASAPI)"),
            Some(t(
                lang,
                "Открывает выход на родной частоте трека (44.1 / 48 / 96 / 192 kHz)",
                "Matches Windows audio output to the track's native sample rate",
            )),
            state.anim.toggles.prefer_native_sample_rate,
            state.config.audio.prefer_native_sample_rate,
            Message::TogglePreferNativeSampleRate,
        ))
        .push(setting_toggle(
            t(lang, "32-tap Sinc-ресемплер", "32-tap Sinc resampler"),
            Some(t(
                lang,
                "Применяется, когда частота трека отличается от устройства вывода",
                "Used when source and output device sample rates differ",
            )),
            state.anim.toggles.sinc_resampler,
            state.config.audio.sinc_resampler,
            Message::ToggleSincResampler,
        ))
        .push(setting_toggle(
            t(lang, "True-Peak лимитер (−0.25 dBFS)", "True-Peak limiter (−0.25 dBFS)"),
            Some(t(
                lang,
                "Предотвращает клиппинг при усилении частот эквалайзера",
                "Prevents digital clipping when boosting EQ bands",
            )),
            state.anim.toggles.true_peak_limiter,
            state.config.audio.true_peak_limiter,
            Message::ToggleTruePeakLimiter,
        ))
        .push(setting_toggle(
            t(lang, "Предпочитать локальный Lossless", "Prefer local Lossless"),
            Some(t(
                lang,
                "Воспроизводит совпадающий локальный FLAC / WAV / ALAC напрямую",
                "Plays an exact matching local FLAC / WAV / ALAC file when available",
            )),
            state.anim.toggles.prefer_local_lossless,
            state.config.audio.prefer_local_lossless,
            Message::TogglePreferLocalLossless,
        ))
        .push(setting_toggle(
            t(lang, "Потоки 256 kbps (YTM Premium)", "256 kbps streams (YTM Premium)"),
            Some(cookies_desc),
            state.anim.toggles.use_ytm_premium_cookies,
            state.config.audio.use_ytm_premium_cookies,
            Message::ToggleUseYtmPremiumCookies,
        ));

    col.into()
}

fn account_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let status_dot = match &state.auth_status {
        AuthStatus::Authenticated { .. } => tk.success,
        AuthStatus::PendingDeviceCode { .. } => tk.warning,
        AuthStatus::SignedOut => tk.subtle,
    };

    let mut col = column![
        row![
            container(space::horizontal())
                .width(Length::Fixed(8.0))
                .height(Length::Fixed(8.0))
                .style(theme::live_dot(status_dot)),
            text(i18n::auth_summary(lang, &state.auth_status))
                .size(14)
                .font(typo::FONT_SEMIBOLD)
                .color(tk.text),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        text(t(
            lang,
            "При входе через Google лайки треков, «Избранное», плейлисты и альбомы синхронизируются напрямую с YouTube Music.",
            "Signing in with Google syncs track likes, Liked Songs, playlists, and albums directly with YouTube Music.",
        ))
        .size(12)
        .color(tk.muted),
    ]
    .spacing(12)
    .width(Length::Fill);

    if let AuthStatus::PendingDeviceCode {
        verification_url,
        user_code,
    } = &state.auth_status
    {
        col = col.push(
            container(
                column![
                    text(t(
                        lang,
                        "Откройте браузер и введите код:",
                        "Open your browser and enter this code:",
                    ))
                    .size(12)
                    .color(tk.muted),
                    row![
                        text(user_code)
                            .size(18)
                            .font(typo::FONT_MONO)
                            .color(tk.text),
                        space::horizontal(),
                        button(
                            text(t(lang, "Скопировать", "Copy"))
                                .size(12)
                                .font(typo::FONT_MEDIUM)
                        )
                        .padding([7, 12])
                        .style(theme::glass_pill_button)
                        .on_press(Message::CopyText(user_code.clone())),
                        button(
                            text(t(lang, "Открыть браузер", "Open browser"))
                                .size(12)
                                .font(typo::FONT_SEMIBOLD)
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
            .style(theme::subtle_surface_strip),
        );
    }

    let mut actions = row![
        button(
            text(if state.auth_busy {
                t(lang, "Выполняется вход…", "Signing in…")
            } else {
                t(lang, "Войти через Google", "Sign in with Google")
            })
            .size(12)
            .font(typo::FONT_SEMIBOLD),
        )
        .padding([9, 16])
        .style(theme::hero_primary_pill)
        .on_press_maybe((!state.auth_busy).then_some(Message::StartGoogleWebLogin)),
        button(
            text(t(lang, "Код устройства", "Device code"))
                .size(12)
                .font(typo::FONT_MEDIUM)
        )
        .padding([9, 14])
        .style(theme::glass_pill_button)
        .on_press_maybe((!state.auth_busy).then_some(Message::StartOAuthDeviceFlow)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    if state.auth_status.is_authenticated() {
        actions = actions.push(
            button(
                text(t(lang, "Обновить медиатеку", "Refresh library"))
                    .size(12)
                    .font(typo::FONT_MEDIUM),
            )
            .padding([9, 14])
            .style(theme::glass_pill_button)
            .on_press(Message::RefreshLibrary),
        );
        actions = actions.push(
            button(text(t(lang, "Выйти", "Sign out")).size(12))
                .padding([9, 14])
                .style(theme::danger_glass_button)
                .on_press_maybe((!state.auth_busy).then_some(Message::SignOut)),
        );
    }

    let ck_t = state
        .anim
        .advanced_cookies
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    col = col
        .push(actions)
        .push(rule::horizontal(1).style(theme::hairline_rule))
        .push(
            button(
                row![
                    animated_chevron(ck_t, 13.0, tk.subtle),
                    text(t(lang, "Импорт cookies вручную", "Manual cookie import"))
                        .size(12)
                        .font(typo::FONT_MEDIUM)
                        .color(tk.muted),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([4, 0])
            .style(theme::ghost_button)
            .on_press(Message::ToggleAdvancedCookies),
        );

    if ck_t > 0.01 {
        let cookie_row = row![
            text_input(
                t(
                    lang,
                    "Заголовок Cookie или путь к cookies.txt…",
                    "Cookie header or path to cookies.txt…",
                ),
                &state.cookies_input
            )
            .on_input(Message::CookiesInputChanged)
            .on_submit(Message::ImportCookiesSubmit)
            .padding([9, 12])
            .size(12)
            .style(theme::quiet_input)
            .width(Length::Fill),
            button(
                text(if state.auth_busy {
                    t(lang, "Импорт…", "Importing…")
                } else {
                    t(lang, "Импорт", "Import")
                })
                .size(12)
                .font(typo::FONT_MEDIUM),
            )
            .padding([9, 14])
            .style(theme::glass_pill_button)
            .on_press_maybe((!state.auth_busy).then_some(Message::ImportCookiesSubmit)),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        col = col.push(animated_collapse(ck_t, 46.0, cookie_row));
    }

    col.into()
}

fn about_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    let update_block: Element<'_, Message> = match &state.update_status {
        crate::updater::UpdateStatus::Idle => row![
            text(t(lang, "Обновления Sona", "Sona updates"))
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text),
            space::horizontal(),
            button(
                text(t(lang, "Проверить обновления", "Check for updates"))
                    .size(12)
                    .font(typo::FONT_MEDIUM)
            )
            .padding([7, 14])
            .style(theme::glass_pill_button)
            .on_press(Message::CheckForUpdates { silent: false }),
        ]
        .align_y(Vertical::Center)
        .into(),
        crate::updater::UpdateStatus::Checking => row![
            text(t(lang, "Проверка обновлений…", "Checking for updates…"))
                .size(13)
                .color(tk.muted),
        ]
        .into(),
        crate::updater::UpdateStatus::UpToDate => row![
            row![
                icons::check(14.0, tk.success),
                text(t(lang, "Установлена актуальная версия", "Up to date"))
                    .size(13)
                    .color(tk.text),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
            space::horizontal(),
            button(
                text(t(lang, "Проверить снова", "Check again"))
                    .size(12)
                    .font(typo::FONT_MEDIUM)
            )
            .padding([7, 14])
            .style(theme::ghost_button)
            .on_press(Message::CheckForUpdates { silent: false }),
        ]
        .align_y(Vertical::Center)
        .into(),
        crate::updater::UpdateStatus::Available(release) => {
            let mut action_row = row![
                text(match lang {
                    Language::Ru => format!(
                        "Доступна Sona v{} ({})",
                        release.version,
                        i18n::format_mb_or_dash(lang, release.asset_size)
                    ),
                    Language::En => format!(
                        "Sona v{} available ({})",
                        release.version,
                        i18n::format_mb_or_dash(lang, release.asset_size)
                    ),
                })
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(tk.text),
                space::horizontal(),
            ]
            .spacing(8)
            .align_y(Vertical::Center);

            if !release.html_url.is_empty() {
                action_row = action_row.push(
                    button(
                        text(t(lang, "Что нового", "Release notes"))
                            .size(12)
                            .font(typo::FONT_MEDIUM),
                    )
                    .padding([7, 12])
                    .style(theme::ghost_button)
                    .on_press(Message::OpenExternalUrl(release.html_url.clone())),
                );
            }

            action_row = action_row.push(
                button(
                    text(match lang {
                        Language::Ru => format!("Обновить до v{}", release.version),
                        Language::En => format!("Update to v{}", release.version),
                    })
                    .size(12)
                    .font(typo::FONT_SEMIBOLD),
                )
                .padding([7, 16])
                .style(theme::hero_primary_pill)
                .on_press(Message::StartAppUpdate),
            );

            let notes_excerpt = release_notes_preview(&release.release_notes);
            if notes_excerpt.is_empty() {
                action_row.into()
            } else {
                column![
                    action_row,
                    container(text(notes_excerpt).size(12).color(tk.muted))
                        .padding([10, 12])
                        .width(Length::Fill)
                        .style(theme::subtle_surface_strip),
                ]
                .spacing(10)
                .width(Length::Fill)
                .into()
            }
        }
        crate::updater::UpdateStatus::Downloading {
            version,
            downloaded,
            total,
        } => {
            let frac = if *total > 0 {
                (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let pct = (frac * 100.0).round() as u32;
            let progress_label = if *total > 0 {
                format!(
                    "{pct}% · {} / {}",
                    i18n::format_mb_or_dash(lang, *downloaded),
                    i18n::format_mb_or_dash(lang, *total)
                )
            } else {
                i18n::format_mb_or_dash(lang, *downloaded)
            };

            column![
                row![
                    text(match lang {
                        Language::Ru => format!("Загрузка v{version}…"),
                        Language::En => format!("Downloading v{version}…"),
                    })
                    .size(13)
                    .color(tk.text),
                    space::horizontal(),
                    text(progress_label)
                        .size(11)
                        .font(typo::FONT_MONO)
                        .color(tk.muted),
                ]
                .align_y(Vertical::Center),
                progress_bar(0.0..=1.0, frac)
                    .girth(4.0)
                    .style(theme::quiet_progress),
            ]
            .spacing(8)
            .width(Length::Fill)
            .into()
        }
        crate::updater::UpdateStatus::Error(err) => row![
            text(err.as_str()).size(12).color(tk.danger),
            space::horizontal(),
            button(
                text(t(lang, "Повторить", "Retry"))
                    .size(12)
                    .font(typo::FONT_MEDIUM)
            )
            .padding([6, 12])
            .style(theme::glass_pill_button)
            .on_press(Message::CheckForUpdates { silent: false }),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
    };

    let shortcuts: &[(&str, &str)] = match lang {
        Language::Ru => &[
            ("Space", "Пауза / Воспроизведение"),
            ("Ctrl+K / Ctrl+F", "Поиск"),
            ("← / →", "Перемотка ±5 с"),
            ("Shift+← / →  или  P / N", "Предыдущий / Следующий трек"),
            ("↑ / ↓  ·  M", "Громкость · Без звука"),
            ("L  ·  E  ·  Q", "Текст · Эквалайзер · Очередь"),
            ("S  ·  R  ·  Esc", "Перемешать · Повтор · Закрыть"),
        ],
        Language::En => &[
            ("Space", "Play / Pause"),
            ("Ctrl+K / Ctrl+F", "Search"),
            ("← / →", "Seek ±5s"),
            ("Shift+← / →  or  P / N", "Previous / Next track"),
            ("↑ / ↓  ·  M", "Volume · Mute"),
            ("L  ·  E  ·  Q", "Lyrics · Equalizer · Queue"),
            ("S  ·  R  ·  Esc", "Shuffle · Repeat · Close"),
        ],
    };

    let mut shortcut_rows = column![].spacing(6).width(Length::Fill);
    for (keys, desc) in shortcuts {
        shortcut_rows = shortcut_rows.push(
            row![
                text(*desc)
                    .size(12)
                    .color(tk.muted)
                    .width(Length::Fill),
                text(*keys)
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(tk.subtle),
            ]
            .align_y(Vertical::Center),
        );
    }

    let mut col = column![
        row![
            icons::logo_mark(28.0, tk.text),
            column![
                text("Sona")
                    .size(16)
                    .font(typo::FONT_BOLD)
                    .color(tk.text),
                text(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .size(12)
                    .font(typo::FONT_MONO)
                    .color(tk.subtle),
            ]
            .spacing(1),
            space::horizontal(),
            button(
                text(t(lang, "Открыть папку данных", "Open data folder"))
                    .size(12)
                    .font(typo::FONT_MEDIUM)
            )
            .padding([7, 12])
            .style(theme::glass_pill_button)
            .on_press(Message::OpenDataFolder),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        update_block,
        rule::horizontal(1).style(theme::hairline_rule),
        section_label(t(lang, "Горячие клавиши", "Keyboard shortcuts")),
        shortcut_rows,
    ]
    .spacing(12)
    .width(Length::Fill);

    if let Some(report) = &state.migration_report {
        let summary = match lang {
            Language::Ru => format!(
                "Перенесены настройки из YTMD ({} секций)",
                report.migrated_sections.len(),
            ),
            Language::En => format!(
                "Imported settings from YTMD ({} sections)",
                report.migrated_sections.len(),
            ),
        };
        col = col
            .push(rule::horizontal(1).style(theme::hairline_rule))
            .push(text(summary).size(11).color(tk.subtle));
    }

    col.into()
}

fn release_notes_preview(notes: &str) -> String {
    let mut lines = Vec::new();
    for raw in notes.lines() {
        let clean = raw.trim().trim_start_matches('#').trim();
        if clean.is_empty() {
            continue;
        }
        lines.push(clean);
        if lines.len() >= 4 {
            break;
        }
    }
    let joined = lines.join("\n");
    if joined.chars().count() > 260 {
        let cut: String = joined.chars().take(259).collect();
        format!("{}…", cut.trim_end())
    } else {
        joined
    }
}
