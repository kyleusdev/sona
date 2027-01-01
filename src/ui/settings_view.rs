use iced::alignment::{Horizontal, Vertical};
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke};
use iced::widget::{
    button, column, container, image, mouse_area, progress_bar, row, rule, scrollable, slider,
    space, stack, text_input,
};
use iced::{
    Background, Border, Color, ContentFit, Element, Length, Padding, Point, Rectangle, Renderer,
    Theme,
};

use crate::app::i18n::{self, t};
use crate::app::message::Message;
use crate::app::state::{AppState, SettingsTab, YtDlpStatus, settings_scrollable_id};
use crate::app::theme::{self, layout, radius, typo};
use crate::audio::commands::LoudnessTarget;
use crate::storage::config::{
    AccentPreset, AudioCachePreset, CornerStyle, CoverShape, EffectQuality, HeroWaveStyle,
    Language, NavMode, NavPosition, PlayerDockStyle, PlayerStyle, PlayerTitleAlign, QueuePosition,
    SeekBarStyle, ThemePreset, VisualizerStyle,
};
use crate::ui::animated_controls::{
    animated_chevron, animated_collapse, animated_fade_slide_shrink, animated_toggle,
    interactive_equal_slidebar, slidebar_label,
};
use crate::ui::components::cover_art;
use crate::ui::smooth_scroll::{motion_text as text, smooth_scroll};
use crate::ui::{appearance_studio, icons, seek_bar};
use crate::ytm::auth::{self, AuthStatus};

/// Dotify-inspired two-column Settings layout (`174118`..`174333`):
/// - Left sidebar (`216px`) with compact account header, grouped sections (`Приложение` & `Интерфейс`),
///   and live bottom search filter (`Q Поиск`)
/// - Right scrollable pane with a stable `settings_scrollable_id()` (never jumps to top when changing
///   any option!) and soft rounded surface cards per logical group.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let lang = state.lang();
    let tk = state.tokens;

    let sidebar = settings_sidebar(state, lang);

    let tab_body = match state.settings_tab {
        SettingsTab::General => general_tab(state),
        SettingsTab::Audio => audio_tab(state),
        SettingsTab::Storage => storage_tab(state),
        SettingsTab::Integrations => integrations_tab(state),
        SettingsTab::Account => account_tab(state),
        SettingsTab::About => about_tab(state),
        SettingsTab::Appearance => appearance_tab(state, accent),
        SettingsTab::Player => player_tab(state, accent),
        SettingsTab::MiniPlayer => mini_player_tab(state),
        SettingsTab::Custom => appearance_studio::custom_page(state),
    };

    let tab_t = state.anim.settings_tab_transition.progress(state.anim.now);
    let animated_body = animated_fade_slide_shrink(tab_t, 8.0, tab_body);

    let is_interface_tab = matches!(
        state.settings_tab,
        SettingsTab::Appearance
            | SettingsTab::Player
            | SettingsTab::MiniPlayer
            | SettingsTab::Custom
    );

    let mut page_header = row![
        text(state.settings_tab.label(lang))
            .size(22)
            .font(typo::bold())
            .color(tk.text),
        space::horizontal(),
    ]
    .align_y(Vertical::Center);

    if is_interface_tab {
        page_header = page_header.push(
            button(
                text(t(lang, "Сбросить оформление", "Reset appearance"))
                    .size(11.5)
                    .font(typo::medium()),
            )
            .padding([6, 13])
            .style(theme::safe_reset_button)
            .on_press(Message::ResetAppearance),
        );
    }

    let right_col = column![page_header, animated_body]
        .spacing(16)
        .max_width(760.0)
        .width(Length::Fill);

    let right_pane = smooth_scroll(
        scrollable(
            container(right_col)
                .padding(Padding {
                    top: 22.0,
                    right: 28.0,
                    bottom: layout::PAGE_PAD_BOTTOM,
                    left: 24.0,
                })
                .width(Length::Fill),
        )
        .id(settings_scrollable_id())
        .on_scroll(|vp| Message::SettingsScrolled(vp.absolute_offset().y))
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(6)
                .scroller_width(6)
                .spacing(4),
        ))
        .height(Length::Fill)
        .width(Length::Fill),
    );

    row![
        sidebar,
        rule::vertical(1).style(theme::hairline_rule),
        right_pane,
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

// ============================================================================
// Left Settings Sidebar (Dotify grouped categories + live search)
// ============================================================================

fn settings_sidebar(state: &AppState, lang: Language) -> Element<'_, Message> {
    let tk = state.tokens;
    let query = state.settings_search_query.trim().to_lowercase();

    let (avatar_letter, account_title, account_sub) = match &state.auth_status {
        AuthStatus::Authenticated { account_label, .. } => {
            let name = if account_label.trim().is_empty() {
                "YouTube Music"
            } else {
                account_label.as_str()
            };
            let first = name
                .chars()
                .next()
                .unwrap_or('S')
                .to_uppercase()
                .to_string();
            (first, name.to_owned(), t(lang, "Подключён", "Connected"))
        }
        AuthStatus::PendingDeviceCode { .. } => (
            "S".to_owned(),
            "Sona".to_owned(),
            t(lang, "Вход…", "Signing in…"),
        ),
        AuthStatus::SignedOut => (
            "S".to_owned(),
            "Sona".to_owned(),
            t(lang, "Локальный режим", "Local mode"),
        ),
    };

    let account_card = button(
        container(
            row![
                container(
                    text(avatar_letter)
                        .size(14)
                        .font(typo::bold())
                        .color(tk.text),
                )
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(tk.raised)),
                    border: Border {
                        color: tk.border_hover,
                        width: 1.0,
                        radius: radius::PILL.into(),
                    },
                    ..Default::default()
                }),
                column![
                    text(account_title)
                        .size(13)
                        .font(typo::semibold())
                        .color(tk.text),
                    text(account_sub).size(11).color(tk.muted),
                ]
                .spacing(1)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .padding([10, 10])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(tk.panel_surface())),
            border: Border {
                color: if tk.glass_enabled {
                    tk.ink(0.14)
                } else {
                    tk.border
                },
                width: layout::HAIRLINE,
                radius: theme::active_card_radius().min(14.0).into(),
            },
            ..Default::default()
        }),
    )
    .padding(0)
    .width(Length::Fill)
    .style(theme::ghost_button)
    .on_press(Message::SelectSettingsTab(SettingsTab::Account));

    let matches_query = |tab: SettingsTab| -> bool {
        if query.is_empty() {
            return true;
        }
        let keywords: &str = match tab {
            SettingsTab::General => {
                "общее основные язык language трей tray yt-dlp сессия автообновление general"
            }
            SettingsTab::Audio => {
                "аудио звук эквалайзер eq громкость loudness wasapi sinc lossless audio sound"
            }
            SettingsTab::Storage => "хранилище кэш cache диск обложки папка очистить storage",
            SettingsTab::Integrations => {
                "интеграции discord rpc smtc медиаклавиши комнаты listen together integrations"
            }
            SettingsTab::Account => "аккаунт вход google cookies youtube music account",
            SettingsTab::About => "о программе версия обновления клавиши shortcuts about",
            SettingsTab::Appearance => {
                "вид внешний тема цвет палитра стекло прозрачность шрифт font скругление масштаб навигация вкладки волна анимации appearance theme"
            }
            SettingsTab::Player => {
                "плеер стиль визуализатор ползунок прогресс обложка очередь карусель текст lyrics player"
            }
            SettingsTab::MiniPlayer => {
                "мини плеер оверлей поверх окон нижняя панель позиция экран компактный mini player overlay"
            }
            SettingsTab::Custom => {
                "кастом фон gif картинка курсор частицы дождь снег пыль файлы пресеты экспорт импорт custom"
            }
        };
        tab.label(lang).to_lowercase().contains(&query) || keywords.contains(&query)
    };

    let build_nav_item = |tab: SettingsTab| -> Element<'_, Message> {
        let active = state.settings_tab == tab;
        let icon_col = if active { tk.text } else { tk.muted };
        let icon_el: Element<'_, Message> = match tab {
            SettingsTab::General => icons::settings(15.0, icon_col).into(),
            SettingsTab::Audio => icons::volume_2(15.0, icon_col).into(),
            SettingsTab::Storage => icons::download(15.0, icon_col).into(),
            SettingsTab::Integrations => icons::link_2(15.0, icon_col).into(),
            SettingsTab::Account => icons::user(15.0, icon_col).into(),
            SettingsTab::About => icons::alert(15.0, icon_col).into(),
            SettingsTab::Appearance => icons::sliders_h(15.0, icon_col).into(),
            SettingsTab::Player => icons::play(14.0, icon_col).into(),
            SettingsTab::MiniPlayer => icons::picture_in_picture(15.0, icon_col).into(),
            SettingsTab::Custom => icons::waveform(15.0, icon_col).into(),
        };
        button(
            row![
                icon_el,
                text(tab.label(lang))
                    .size(13)
                    .font(if active {
                        typo::semibold()
                    } else {
                        typo::medium()
                    })
                    .color(if active { tk.text } else { tk.muted }),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .padding([8, 11])
        .width(Length::Fill)
        .style(move |_theme, status| {
            let bg = if active {
                Some(Background::Color(tk.raised))
            } else if matches!(status, button::Status::Hovered) {
                Some(Background::Color(tk.fill_subtle))
            } else {
                None
            };
            button::Style {
                background: bg,
                text_color: if active { tk.text } else { tk.muted },
                border: Border {
                    color: if active {
                        tk.border
                    } else {
                        Color::TRANSPARENT
                    },
                    width: if active { layout::HAIRLINE } else { 0.0 },
                    radius: 10.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(Message::SelectSettingsTab(tab))
        .into()
    };

    let mut nav_col = column![].spacing(4).width(Length::Fill);

    let app_items: Vec<SettingsTab> = SettingsTab::APP_GROUP
        .into_iter()
        .filter(|&tab| matches_query(tab))
        .collect();
    if !app_items.is_empty() {
        nav_col = nav_col.push(
            container(
                text(t(lang, "Приложение", "Application"))
                    .size(11.5)
                    .font(typo::semibold())
                    .color(tk.subtle),
            )
            .padding(Padding {
                top: 6.0,
                right: 4.0,
                bottom: 4.0,
                left: 8.0,
            }),
        );
        for tab in app_items {
            nav_col = nav_col.push(build_nav_item(tab));
        }
    }

    let iface_items: Vec<SettingsTab> = SettingsTab::INTERFACE_GROUP
        .into_iter()
        .filter(|&tab| matches_query(tab))
        .collect();
    if !iface_items.is_empty() {
        nav_col = nav_col.push(
            container(
                text(t(lang, "Интерфейс", "Interface"))
                    .size(11.5)
                    .font(typo::semibold())
                    .color(tk.subtle),
            )
            .padding(Padding {
                top: 14.0,
                right: 4.0,
                bottom: 4.0,
                left: 8.0,
            }),
        );
        for tab in iface_items {
            nav_col = nav_col.push(build_nav_item(tab));
        }
    }

    let nav_scroll = smooth_scroll(
        scrollable(nav_col)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(4).scroller_width(4),
            ))
            .height(Length::Fill)
            .width(Length::Fill),
    );

    let search_box = container(
        row![
            icons::search(14.0, tk.subtle),
            text_input(t(lang, "Поиск", "Search"), &state.settings_search_query,)
                .on_input(Message::SettingsSearchChanged)
                .padding([6, 4])
                .size(12)
                .style(theme::search_pill_input)
                .width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .padding([2, 10])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(tk.panel_surface())),
        border: Border {
            color: if tk.glass_enabled {
                tk.ink(0.14)
            } else {
                tk.border
            },
            width: layout::HAIRLINE,
            radius: theme::active_card_radius().min(12.0).into(),
        },
        ..Default::default()
    });

    container(
        column![account_card, nav_scroll, search_box]
            .spacing(12)
            .height(Length::Fill)
            .width(Length::Fill),
    )
    .padding(Padding {
        top: 16.0,
        right: 12.0,
        bottom: 14.0,
        left: 14.0,
    })
    .width(Length::Fixed(218.0))
    .height(Length::Fill)
    .into()
}

// ============================================================================
// Shared Card & Row Primitives
// ============================================================================

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let rad = theme::active_card_radius();
    let border_col = if tk.glass_enabled {
        tk.ink(0.14)
    } else {
        tk.border
    };
    container(content)
        .padding(16)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(tk.panel_surface())),
            border: Border {
                color: border_col,
                width: layout::HAIRLINE,
                radius: rad.into(),
            },
            ..Default::default()
        })
        .into()
}

fn group_label<'a>(label: &'a str) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    container(text(label).size(12).font(typo::semibold()).color(tk.subtle))
        .padding(Padding {
            top: 4.0,
            right: 0.0,
            bottom: 0.0,
            left: 2.0,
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
    let mut left = column![text(label).size(13).font(typo::medium()).color(tk.text)]
        .spacing(2)
        .width(Length::Fill);

    if let Some(desc) = description {
        left = left.push(text(desc).size(11.5).color(tk.muted));
    }

    row![left, animated_toggle(progress, value, 20.0, on_toggle)]
        .spacing(16)
        .align_y(Vertical::Center)
        .padding([3, 0])
        .into()
}

fn pill_button<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    active: bool,
    msg: Message,
) -> Element<'a, Message> {
    button(text(label).size(11.5).font(if active {
        typo::semibold()
    } else {
        typo::medium()
    }))
    .padding([6, 14])
    .style(if active {
        theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
    } else {
        theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
    })
    .on_press(msg)
    .into()
}

// ============================================================================
// 1. Общее (General)
// ============================================================================

fn general_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let app = &state.config.appearance;

    let mut lang_pills = row![].spacing(6).align_y(Vertical::Center);
    for option in Language::ALL {
        lang_pills = lang_pills.push(pill_button(
            option.label(),
            lang == option,
            Message::SelectLanguage(option),
        ));
    }

    let mut quality_pills = row![].spacing(6).align_y(Vertical::Center);
    for q in EffectQuality::ALL {
        quality_pills = quality_pills.push(pill_button(
            q.label(lang),
            app.effect_quality == q,
            Message::SelectEffectQuality(q),
        ));
    }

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

    let top_card = card(
        column![
            row![
                column![
                    text(t(lang, "Язык приложения", "App language"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(lang, "Язык интерфейса Sona", "Interface language"))
                        .size(11.5)
                        .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                lang_pills,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        ]
        .spacing(12),
    );

    let startup_card = card(
        column![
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
            rule::horizontal(1).style(theme::hairline_rule),
            setting_toggle(
                t(lang, "Сворачивать в трей", "Minimize to tray on close"),
                Some(t(
                    lang,
                    "Крестик прячет окно в трей, музыка играет дальше",
                    "Closing the window hides Sona to the tray while playback continues",
                )),
                state.anim.toggles.hide_to_tray_on_close,
                state.config.general.hide_to_tray_on_close,
                Message::ToggleHideToTrayOnClose,
            ),
            rule::horizontal(1).style(theme::hairline_rule),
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
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                column![
                    text(t(lang, "Качество эффектов", "Effects quality"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(
                        lang,
                        "Экономия GPU и батареи при включённых шейдерах",
                        "Balances GPU load when shader effects are active",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                quality_pills,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        ]
        .spacing(12),
    );

    let adv_t = state
        .anim
        .settings_advanced
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);

    let mut engine_col = column![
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
                .font(typo::medium()),
            )
            .padding([6, 12])
            .style(theme::glass_pill_button)
            .on_press_maybe((!yt_dlp_busy).then_some(Message::CheckYtDlpUpdate { silent: false })),
        ]
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        button(
            row![
                animated_chevron(adv_t, 13.0, tk.subtle),
                text(t(
                    lang,
                    "Путь к yt-dlp и папка данных",
                    "Custom yt-dlp path & data folder"
                ))
                .size(12)
                .font(typo::medium())
                .color(tk.muted),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([4, 0])
        .style(theme::ghost_button)
        .on_press(Message::ToggleSettingsAdvanced),
    ]
    .spacing(10);

    if adv_t > 0.01 {
        let adv_inner = container(
            column![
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
                            .font(typo::medium()),
                    )
                    .padding([8, 12])
                    .style(theme::glass_pill_button)
                    .on_press_maybe((!yt_dlp_busy).then_some(Message::ApplyYtDlpPath)),
                    button(
                        text(t(lang, "Скачать заново", "Re-download"))
                            .size(12)
                            .font(typo::medium()),
                    )
                    .padding([8, 12])
                    .style(theme::secondary_button)
                    .on_press_maybe((!yt_dlp_busy).then_some(Message::DownloadYtDlp)),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                row![
                    space::horizontal(),
                    button(
                        text(t(lang, "Открыть папку данных", "Open data folder"))
                            .size(12)
                            .font(typo::medium()),
                    )
                    .padding([6, 12])
                    .style(theme::glass_pill_button)
                    .on_press(Message::OpenDataFolder),
                ],
            ]
            .spacing(10),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::subtle_surface_strip);
        engine_col = engine_col.push(animated_collapse(adv_t, 112.0, adv_inner));
    }

    column![
        top_card,
        group_label(t(lang, "Запуск и ресурсы", "Startup & resources")),
        startup_card,
        group_label(t(lang, "Потоки и движок", "Streaming engine")),
        card(engine_col),
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}

// ============================================================================
// 2. Хранилище (Dotify Storage Ring Gauge + Cache Limits, `174147.png`)
// ============================================================================

fn storage_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    let max_bytes = state.config.general.audio_cache_max_mb * 1024 * 1024;
    let used_bytes = state.audio_cache_stats.total_bytes;
    let frac = if max_bytes > 0 {
        (used_bytes as f32 / max_bytes as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let used_label = i18n::format_bytes_human(lang, used_bytes);
    let limit_label = i18n::format_limit_mb(lang, state.config.general.audio_cache_max_mb);

    let ring = Canvas::new(StorageRingGauge {
        fraction: frac,
        track_color: tk.raised,
        fill_color: tk.text,
    })
    .width(Length::Fixed(108.0))
    .height(Length::Fixed(108.0));

    let ring_box = iced::widget::stack![
        ring,
        container(
            column![
                text(used_label.clone())
                    .size(16)
                    .font(typo::bold())
                    .color(tk.text),
                text(if lang.is_en() {
                    format!("of {limit_label}")
                } else {
                    format!("из {limit_label}")
                })
                .size(10.5)
                .color(tk.subtle),
            ]
            .spacing(1)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fixed(108.0))
        .height(Length::Fixed(108.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    ]
    .width(Length::Fixed(108.0))
    .height(Length::Fixed(108.0));

    let breakdown = column![
        text(t(lang, "Использование диска", "Disk usage"))
            .size(12.5)
            .font(typo::semibold())
            .color(tk.subtle),
        row![
            text(t(lang, "Треки (аудиокэш)", "Tracks (audio cache)"))
                .size(13)
                .font(typo::medium())
                .color(tk.text)
                .width(Length::Fill),
            text(format!(
                "{} · {}",
                used_label,
                i18n::files_count(lang, state.audio_cache_stats.file_count)
            ))
            .size(11.5)
            .font(typo::FONT_MONO)
            .color(tk.muted),
        ]
        .align_y(Vertical::Center),
        progress_bar(0.0..=1.0, frac)
            .girth(4.0)
            .style(theme::quiet_progress),
        row![
            text(t(lang, "Обложки в памяти", "Covers in RAM"))
                .size(13)
                .font(typo::medium())
                .color(tk.text)
                .width(Length::Fill),
            text(format!("{}", state.image_cache.memory_len()))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(tk.muted),
        ]
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Кэш ссылок потоков", "Stream URL cache"))
                .size(13)
                .font(typo::medium())
                .color(tk.text)
                .width(Length::Fill),
            text(format!("{}", state.stream_resolver.cached_count()))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(tk.muted),
        ]
        .align_y(Vertical::Center),
    ]
    .spacing(8)
    .width(Length::Fill);

    let overview_card = card(
        row![ring_box, breakdown]
            .spacing(22)
            .align_y(Vertical::Center),
    );

    let active_cache_preset = AudioCachePreset::from_mb(state.config.general.audio_cache_max_mb);
    let mut size_pills = row![].spacing(6).align_y(Vertical::Center);
    for preset in AudioCachePreset::ALL {
        size_pills = size_pills.push(pill_button(
            preset.label(lang),
            active_cache_preset == preset,
            Message::SelectAudioCachePreset(preset),
        ));
    }

    let limits_card = card(
        column![
            row![
                column![
                    text(t(lang, "Размер хранилища", "Cache size limit"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(
                        lang,
                        "Сколько места на диске можно занять под кэш треков",
                        "Maximum disk space allocated for cached audio tracks",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                size_pills,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                column![
                    text(t(lang, "Обложки и медиафайлы", "Artwork & media files"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(
                        lang,
                        "Кэш обложек альбомов и размытых фонов",
                        "Cached album artwork and blurred backdrops",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(
                    text(t(lang, "Очистить обложки", "Clear artwork"))
                        .size(12)
                        .font(typo::medium()),
                )
                .padding([6, 13])
                .style(theme::glass_pill_button)
                .on_press(Message::ClearImageCache),
                button(
                    text(t(lang, "Открыть папку", "Open folder"))
                        .size(12)
                        .font(typo::medium()),
                )
                .padding([6, 13])
                .style(theme::ghost_button)
                .on_press(Message::OpenDataFolder),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        ]
        .spacing(12),
    );

    let clear_btn = button(
        container(
            text(if lang.is_en() {
                format!("Clear audio cache ({used_label})")
            } else {
                format!("Очистить аудиокэш ({used_label})")
            })
            .size(13)
            .font(typo::semibold()),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .padding([11, 16])
    .width(Length::Fill)
    .style(theme::hero_primary_pill)
    .on_press(Message::ClearAudioCache);

    column![overview_card, limits_card, clear_btn]
        .spacing(14)
        .width(Length::Fill)
        .into()
}

struct StorageRingGauge {
    fraction: f32,
    track_color: Color,
    fill_color: Color,
}

impl canvas::Program<Message> for StorageRingGauge {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let center = Point::new(bounds.width * 0.5, bounds.height * 0.5);
        let r = bounds.width.min(bounds.height) * 0.5 - 7.0;
        if r <= 4.0 {
            return vec![frame.into_geometry()];
        }

        let track = Path::circle(center, r);
        frame.stroke(
            &track,
            Stroke::default()
                .with_width(6.5)
                .with_color(self.track_color),
        );

        let sweep = (self.fraction.clamp(0.0, 1.0) * std::f32::consts::TAU).max(0.06);
        let start = -std::f32::consts::FRAC_PI_2;
        let arc = Path::new(|b| {
            let steps = 40;
            for i in 0..=steps {
                let a = start + sweep * (i as f32 / steps as f32);
                let pt = Point::new(center.x + r * a.cos(), center.y + r * a.sin());
                if i == 0 {
                    b.move_to(pt);
                } else {
                    b.line_to(pt);
                }
            }
        });
        frame.stroke(
            &arc,
            Stroke::default()
                .with_width(6.5)
                .with_color(self.fill_color)
                .with_line_cap(canvas::LineCap::Round),
        );

        vec![frame.into_geometry()]
    }
}

// ============================================================================
// 3. Интеграции (Discord RPC, Windows SMTC & Tray, Listen Together — `174151.png`)
// ============================================================================

fn integrations_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    let discord_card = card(setting_toggle(
        "Discord Rich Presence",
        Some(t(
            lang,
            "Показывать в профиле Discord, что вы сейчас слушаете, с обложкой и таймером",
            "Shows your current track, artwork, and live elapsed progress in Discord",
        )),
        state.anim.toggles.discord_rpc_enabled,
        state.config.integrations.discord_rpc_enabled,
        Message::ToggleDiscordRpc,
    ));

    let windows_card = card(
        column![
            setting_toggle(
                t(
                    lang,
                    "Медиаклавиши Windows (SMTC)",
                    "Windows media keys (SMTC)",
                ),
                Some(t(
                    lang,
                    "Управление с клавиатуры, наушников и панели громкости Windows",
                    "Hardware media keys, headset controls, and Windows media flyout",
                )),
                state.anim.toggles.smtc_enabled,
                state.config.integrations.smtc_enabled,
                Message::ToggleSmtc,
            ),
            rule::horizontal(1).style(theme::hairline_rule),
            setting_toggle(
                t(lang, "Иконка в системном трее", "System tray icon"),
                Some(t(
                    lang,
                    "Быстрый доступ к воспроизведению и управлению из области уведомлений",
                    "Quick playback controls and status icon in the Windows system tray",
                )),
                state.anim.toggles.tray_enabled,
                state.config.integrations.tray_enabled,
                Message::ToggleTray,
            ),
        ]
        .spacing(12),
    );

    let rooms_card = card(
        row![
            column![
                text(t(lang, "Комнаты Listen Together", "Listen Together Rooms"))
                    .size(13.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(t(
                    lang,
                    "Синхронное прослушивание с друзьями через Cloudflare Workers",
                    "Real-time synchronized listening rooms powered by Cloudflare Workers",
                ))
                .size(11.5)
                .color(tk.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(
                text(t(lang, "Открыть комнаты", "Open rooms"))
                    .size(12)
                    .font(typo::medium()),
            )
            .padding([7, 14])
            .style(theme::glass_pill_button)
            .on_press(Message::ToggleRoomsModal),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    );

    column![discord_card, windows_card, rooms_card]
        .spacing(12)
        .width(Length::Fill)
        .into()
}

// ============================================================================
// 4. Вид (Dotify Appearance: Theme, Colors, Glass, Fonts `Aa`, Shape, Scale, Nav)
// ============================================================================

fn appearance_tab(state: &AppState, accent: Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let app = &state.config.appearance;
    let lang = state.lang();

    // 1. Theme filter (`Все` / `Тёмная` / `Светлая`)
    let mut theme_filter_row = row![].spacing(6).align_y(Vertical::Center);
    for (mode, lbl) in [
        (0u8, t(lang, "Все", "All")),
        (1u8, t(lang, "Тёмная", "Dark")),
        (2u8, t(lang, "Светлая", "Light")),
    ] {
        theme_filter_row = theme_filter_row.push(pill_button(
            lbl,
            state.theme_filter_mode == mode,
            Message::SelectThemeFilter(mode),
        ));
    }

    // Build theme cards list: Adaptive cover card first + filtered built-in themes (6 per row)
    let filtered_themes: Vec<ThemePreset> = ThemePreset::BUILTIN
        .iter()
        .copied()
        .filter(|p| match state.theme_filter_mode {
            1 => !p.is_light(),
            2 => p.is_light(),
            _ => true,
        })
        .collect();

    let mut theme_cards: Vec<Element<'_, Message>> = Vec::with_capacity(filtered_themes.len() + 1);

    // Special Dotify `Под трек` (Adaptive cover theme) card
    {
        let selected = app.cover_adaptive_theme;
        let card_border = if selected { tk.text } else { tk.border };
        let preview = container(
            column![
                container(
                    column![
                        container(space::horizontal())
                            .width(Length::Fixed(22.0))
                            .height(Length::Fixed(3.0))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(accent)),
                                border: Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                        container(space::horizontal())
                            .width(Length::Fixed(15.0))
                            .height(Length::Fixed(2.5))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(theme::with_alpha(
                                    accent, 0.55
                                ))),
                                border: Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                    ]
                    .spacing(4)
                    .align_x(Horizontal::Center),
                )
                .width(Length::Fill)
                .height(Length::Fixed(46.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(theme::mix(tk.background, accent, 0.22))),
                    border: Border {
                        color: card_border,
                        width: if selected { 1.6 } else { 1.0 },
                        radius: 10.0.into(),
                    },
                    ..Default::default()
                }),
                text(t(lang, "Под трек", "From cover"))
                    .size(10.5)
                    .font(if selected {
                        typo::semibold()
                    } else {
                        typo::regular()
                    })
                    .color(if selected { tk.text } else { tk.muted }),
            ]
            .spacing(5)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill);

        theme_cards.push(
            button(preview)
                .padding(0)
                .width(Length::FillPortion(1))
                .style(theme::ghost_button)
                .on_press(Message::ToggleCoverAdaptiveTheme(!app.cover_adaptive_theme))
                .into(),
        );
    }

    for preset in filtered_themes {
        let selected = app.theme == preset && !app.cover_adaptive_theme;
        let def = preset.definition();
        let base_col = theme::rgb_u8(def.background);
        let surf_col = theme::rgb_u8(def.surface);
        let acc_col = theme::rgb_u8(def.accent);
        let text_col = theme::best_on_color(base_col);
        let border_col = if selected {
            tk.text
        } else if def.is_light {
            Color::from_rgba(0.0, 0.0, 0.0, 0.14)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.10)
        };

        let preview = column![
            container(
                column![
                    container(space::horizontal())
                        .width(Length::Fixed(22.0))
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
                        .width(Length::Fixed(15.0))
                        .height(Length::Fixed(2.5))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(theme::with_alpha(text_col, 0.45))),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                ]
                .spacing(4)
                .align_x(Horizontal::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(46.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .style(move |_| container::Style {
                background: Some(Background::Color(theme::mix(base_col, surf_col, 0.45))),
                border: Border {
                    color: border_col,
                    width: if selected { 1.6 } else { 1.0 },
                    radius: 10.0.into(),
                },
                ..Default::default()
            }),
            text(preset.label(lang))
                .size(10.5)
                .font(if selected {
                    typo::semibold()
                } else {
                    typo::regular()
                })
                .color(if selected { tk.text } else { tk.muted }),
        ]
        .spacing(5)
        .align_x(Horizontal::Center)
        .width(Length::Fill);

        theme_cards.push(
            button(preview)
                .padding(0)
                .width(Length::FillPortion(1))
                .style(theme::ghost_button)
                .on_press(Message::SelectThemePreset(preset))
                .into(),
        );
    }

    let mut theme_grid = column![].spacing(10).width(Length::Fill);
    let mut iter = theme_cards.into_iter();
    loop {
        let mut r = row![].spacing(8).width(Length::Fill);
        let mut count = 0usize;
        for _ in 0..6 {
            if let Some(el) = iter.next() {
                r = r.push(el);
                count += 1;
            }
        }
        if count == 0 {
            break;
        }
        for _ in count..6 {
            r = r.push(space::horizontal().width(Length::FillPortion(1)));
        }
        theme_grid = theme_grid.push(r);
    }

    // Accent dots row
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
                        color: tk.border_hover,
                        width: 1.0,
                        radius: 9.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .padding(3)
        .style(move |_| container::Style {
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
            .padding([3, 5])
            .style(theme::ghost_button)
            .on_press(Message::SelectAccentPreset(preset)),
        );
    }

    let theme_card_col = column![
        row![
            column![
                text(t(lang, "Тема", "Theme"))
                    .size(13.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(t(
                    lang,
                    "Готовые палитры, цвета обложки или своя тема",
                    "Curated palettes, adaptive cover colors, or custom theme",
                ))
                .size(11.5)
                .color(tk.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            theme_filter_row,
        ]
        .spacing(10)
        .align_y(Vertical::Center),
        theme_grid,
        rule::horizontal(1).style(theme::hairline_rule),
        appearance_studio::custom_theme_card(state),
        rule::horizontal(1).style(theme::hairline_rule),
        column![
            text(t(lang, "Акцент", "Accent color"))
                .size(12.5)
                .font(typo::semibold())
                .color(tk.subtle),
            accent_row,
        ]
        .spacing(6),
        rule::horizontal(1).style(theme::hairline_rule),
        setting_toggle(
            t(
                lang,
                "Эффект стекла и размытие (Dual Kawase)",
                "Glass blur (Dual Kawase)"
            ),
            Some(t(
                lang,
                "GPU-размытие фона за панелями и карточками",
                "GPU Dual-Kawase blurred backdrop behind cards and panels",
            )),
            state.anim.toggles.glass_enabled,
            app.glass_enabled,
            Message::ToggleGlassEnabled,
        ),
        row![
            text(t(lang, "Прозрачность интерфейса", "Interface opacity"))
                .size(12)
                .color(tk.muted)
                .width(Length::Fixed(164.0)),
            slider(0.10..=1.0_f32, app.glass_opacity, Message::SetGlassOpacity)
                .step(0.02_f32)
                .width(Length::Fill)
                .style(theme::capsule_slider),
            text(format!("{}%", (app.glass_opacity * 100.0).round() as u32))
                .size(11)
                .font(typo::FONT_MONO)
                .color(tk.subtle)
                .width(Length::Fixed(40.0)),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
        animated_collapse(
            state
                .anim
                .glass_controls
                .interpolate(0.0_f32, 1.0_f32, state.anim.now),
            34.0,
            row![
                text(t(lang, "Сила размытия стекла", "Glass blur"))
                    .size(12)
                    .color(tk.muted)
                    .width(Length::Fixed(164.0)),
                slider(0.0..=32.0_f32, app.glass_blur, Message::SetGlassBlur)
                    .step(1.0_f32)
                    .width(Length::Fill)
                    .style(theme::capsule_slider),
                text(format!("{} px", app.glass_blur.round() as u32))
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(tk.subtle)
                    .width(Length::Fixed(40.0)),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        ),
    ]
    .spacing(12)
    .width(Length::Fill);

    // 2. Shape card (`Форма`: 4 clickable visual cards where EACH card demonstrates its own exact
    // corner roundness and applies immediately on click + live UI Scale!)
    let mut corner_cards = row![].spacing(10).width(Length::Fill);
    for cs in CornerStyle::ALL {
        let active = app.corner_style == cs;
        let sample_card_r = cs.card_radius();
        let sample_inner_r = (cs.cover_radius() * 0.85).max(0.0);
        let sample_btn_r = if cs == CornerStyle::None {
            0.0
        } else if cs == CornerStyle::Pill {
            999.0
        } else {
            (cs.card_radius() * 0.5).max(3.0)
        };
        let border_col = if active { tk.text } else { tk.border };
        let bg_col = if active {
            tk.panel_raised()
        } else {
            theme::with_alpha(tk.background, if tk.glass_enabled { 0.45 } else { 1.0 })
        };

        let sample_tile = container(
            column![
                container(space::horizontal())
                    .width(Length::Fill)
                    .height(Length::Fixed(36.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(tk.ink(if active {
                            0.16
                        } else {
                            0.10
                        }))),
                        border: Border {
                            color: tk.ink(if active { 0.22 } else { 0.08 }),
                            width: 1.0,
                            radius: sample_inner_r.into(),
                        },
                        ..Default::default()
                    }),
                row![
                    container(space::horizontal())
                        .width(Length::Fill)
                        .height(Length::Fixed(4.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(tk.ink(0.24))),
                            border: Border {
                                radius: (sample_inner_r * 0.35).into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    container(space::horizontal())
                        .width(Length::Fixed(24.0))
                        .height(Length::Fixed(10.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(if active {
                                tk.text
                            } else {
                                tk.muted
                            })),
                            border: Border {
                                radius: sample_btn_r.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            ]
            .spacing(8),
        )
        .padding(10)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_col)),
            border: Border {
                color: border_col,
                width: if active { 1.8 } else { layout::HAIRLINE },
                radius: sample_card_r.into(),
            },
            ..Default::default()
        });

        corner_cards = corner_cards.push(
            button(
                column![
                    sample_tile,
                    text(cs.label(lang))
                        .size(11.5)
                        .font(if active {
                            typo::semibold()
                        } else {
                            typo::medium()
                        })
                        .color(if active { tk.text } else { tk.muted }),
                ]
                .spacing(6)
                .align_x(Horizontal::Center)
                .width(Length::Fill),
            )
            .padding(0)
            .width(Length::FillPortion(1))
            .style(theme::ghost_button)
            .on_press(Message::SelectCornerStyle(cs)),
        );
    }

    let scales: [(f32, &str); 5] = [
        (0.75, "75%"),
        (0.90, "90%"),
        (1.00, "100%"),
        (1.10, "110%"),
        (1.25, "125%"),
    ];
    let mut scale_pills = row![].spacing(6).align_y(Vertical::Center);
    for (val, lbl) in scales {
        let active = (app.ui_scale - val).abs() < 0.03;
        scale_pills = scale_pills.push(pill_button(lbl, active, Message::SelectUiScale(val)));
    }

    let shape_card = card(
        column![
            column![
                text(t(lang, "Скругление углов", "Corner roundness"))
                    .size(13.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(t(
                    lang,
                    "Нажмите на нужную форму — скругление сразу применится ко всем карточкам и окну",
                    "Click any corner preview to apply it immediately across cards and window",
                ))
                .size(11.5)
                .color(tk.muted),
            ]
            .spacing(2),
            corner_cards,
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                column![
                    text(t(lang, "Масштаб интерфейса", "Interface scale"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(
                        lang,
                        "Размер всего интерфейса окна (применяется мгновенно)",
                        "Scales the entire interface instantaneously",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                scale_pills,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        ]
        .spacing(12),
    );

    // 3. Tabs / Navigation card (`Вкладки` — `174234.png`: 4 schematic position buttons + visual style mockups!)
    let pos_order = [
        NavPosition::Top,
        NavPosition::Bottom,
        NavPosition::Left,
        NavPosition::Right,
    ];
    let mut pos_icons = row![].spacing(6).align_y(Vertical::Center);
    for pos in pos_order {
        let active = app.nav_position == pos;
        let fg = if active { tk.on_accent } else { tk.muted };
        let schematic: Element<'_, Message> = match pos {
            NavPosition::Top => column![
                container(space::horizontal())
                    .width(Length::Fill)
                    .height(Length::Fixed(4.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(fg)),
                        border: Border {
                            radius: 1.5.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                space::vertical(),
            ]
            .padding(3)
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(16.0))
            .into(),
            NavPosition::Bottom => column![
                space::vertical(),
                container(space::horizontal())
                    .width(Length::Fill)
                    .height(Length::Fixed(4.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(fg)),
                        border: Border {
                            radius: 1.5.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            ]
            .padding(3)
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(16.0))
            .into(),
            NavPosition::Left => row![
                container(space::horizontal())
                    .width(Length::Fixed(4.0))
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(fg)),
                        border: Border {
                            radius: 1.5.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                space::horizontal(),
            ]
            .padding(3)
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(16.0))
            .into(),
            NavPosition::Right => row![
                space::horizontal(),
                container(space::horizontal())
                    .width(Length::Fixed(4.0))
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(fg)),
                        border: Border {
                            radius: 1.5.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            ]
            .padding(3)
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(16.0))
            .into(),
        };

        pos_icons = pos_icons.push(
            button(
                container(schematic)
                    .width(Length::Fixed(34.0))
                    .height(Length::Fixed(34.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectNavPosition(pos)),
        );
    }

    let mut nav_style_cards = row![].spacing(10).width(Length::Fill);
    for mode in NavMode::ALL {
        let active = app.nav_mode == mode;
        let mockup: Element<'_, Message> = match mode {
            NavMode::FullSidebar => row![
                column![
                    mini_bar(24.0, 4.0, tk.text),
                    mini_bar(20.0, 3.0, tk.muted),
                    mini_bar(22.0, 3.0, tk.muted),
                ]
                .spacing(5)
                .width(Length::Fixed(32.0)),
                mini_content_blocks(tk),
            ]
            .spacing(8)
            .align_y(Vertical::Center)
            .into(),
            NavMode::IconRail => row![
                column![
                    mini_dot(5.0, tk.text),
                    mini_dot(5.0, tk.muted),
                    mini_dot(5.0, tk.muted),
                ]
                .spacing(5)
                .align_x(Horizontal::Center)
                .width(Length::Fixed(12.0)),
                mini_content_blocks(tk),
            ]
            .spacing(8)
            .align_y(Vertical::Center)
            .into(),
            NavMode::TopTabs => column![
                row![
                    mini_bar(16.0, 3.5, tk.text),
                    mini_bar(14.0, 3.0, tk.muted),
                    mini_bar(14.0, 3.0, tk.muted),
                ]
                .spacing(6),
                mini_content_blocks(tk),
            ]
            .spacing(6)
            .into(),
        };
        nav_style_cards = nav_style_cards.push(visual_option_card(
            mode.label(lang),
            active,
            mockup,
            Message::SelectNavMode(mode),
        ));
    }

    let mut wave_pills = row![].spacing(6).align_y(Vertical::Center);
    for ws in HeroWaveStyle::ALL {
        wave_pills = wave_pills.push(pill_button(
            ws.label(lang),
            app.wave_style == ws,
            Message::SelectHeroWaveStyle(ws),
        ));
    }

    let nav_card = card(
        column![
            row![
                column![
                    text(t(lang, "Позиция вкладок", "Navigation position"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(
                        lang,
                        "У какого края окна стоит панель навигации",
                        "Window edge where the navigation bar sits",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                pos_icons,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
            column![
                text(t(lang, "Стиль вкладок", "Navigation style"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text),
                nav_style_cards,
            ]
            .spacing(8),
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                text(t(lang, "Фон «Моей волны»", "My Wave visual"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text)
                    .width(Length::Fill),
                wave_pills,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        ]
        .spacing(12),
    );

    column![
        card(theme_card_col),
        group_label(t(lang, "Текст", "Typography")),
        appearance_studio::fonts_card(state),
        group_label(t(lang, "Форма", "Shape & scale")),
        shape_card,
        group_label(t(lang, "Вкладки и главная", "Navigation & home")),
        nav_card,
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}

// ============================================================================
// 5. Плеер (Dotify Player Style Live Mockup, Visualizer, Seekbar, Cover, Queue)
// ============================================================================

fn player_tab(state: &AppState, accent: Color) -> Element<'_, Message> {
    let tk = state.tokens;
    let app = &state.config.appearance;
    let lang = state.lang();
    let is_playing = state.player.playback_state.is_playing();

    // Live Dotify-faithful player preview (`Обычный / Пластинка / Большой`, plus `Минимал / Старый`)
    let cover_url = state
        .queue
        .current
        .as_ref()
        .and_then(|tr| tr.best_thumbnail_url());
    let title_align_x = match app.player_title_align {
        PlayerTitleAlign::Left => Horizontal::Left,
        PlayerTitleAlign::Center => Horizontal::Center,
        PlayerTitleAlign::Right => Horizontal::Right,
    };

    let mock_progress = |bar_w: Length, fg: Color, bg: Color| -> Element<'_, Message> {
        row![
            container(space::horizontal())
                .width(Length::FillPortion(38))
                .height(Length::Fixed(3.5))
                .style(move |_| container::Style {
                    background: Some(Background::Color(fg)),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            container(space::horizontal())
                .width(Length::FillPortion(62))
                .height(Length::Fixed(3.5))
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        ]
        .width(bar_w)
        .into()
    };

    let mock_artist_line = |width_px: f32, fg: Color| -> Element<'_, Message> {
        if app.show_artist_avatars {
            row![mini_dot(11.0, tk.ink(0.45)), mini_bar(width_px, 4.5, fg)]
                .spacing(6)
                .align_y(Vertical::Center)
                .into()
        } else {
            mini_bar(width_px, 4.5, fg)
        }
    };

    let mockup_card: Element<'_, Message> = match app.player_style {
        PlayerStyle::Classic | PlayerStyle::Vinyl => {
            let is_vinyl = app.player_style == PlayerStyle::Vinyl;
            let cov = if is_vinyl {
                crate::ui::artwork_transition::cover_with_shape_or_override(
                    &state.anim.artwork_crossfade,
                    &state.image_cache,
                    cover_url,
                    state.active_media_handle(crate::storage::media_library::MediaSlot::Cover),
                    92.0,
                    CoverShape::Vinyl,
                    46.0,
                    state.anim.now,
                    state.anim.time,
                    is_playing,
                    app.reduce_animations,
                )
            } else {
                cover_art(&state.image_cache, cover_url, 92.0, 12.0)
            };

            let right_meta = column![
                column![
                    mini_bar(150.0, 6.5, tk.ink(0.55)),
                    mock_artist_line(92.0, tk.ink(0.28)),
                ]
                .spacing(6)
                .align_x(title_align_x)
                .width(Length::Fill),
                space::vertical().height(Length::Fixed(6.0)),
                mock_progress(Length::Fill, tk.ink(0.85), tk.ink(0.22)),
                space::vertical().height(Length::Fixed(4.0)),
                row![
                    mini_dot(6.0, tk.ink(0.32)),
                    mini_dot(18.0, tk.text),
                    mini_dot(6.0, tk.ink(0.32)),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            ]
            .spacing(3)
            .width(Length::Fill);

            container(
                row![cov, right_meta]
                    .spacing(18)
                    .align_y(Vertical::Center)
                    .width(Length::Fill),
            )
            .padding([12, 6])
            .width(Length::Fill)
            .into()
        }
        PlayerStyle::Large => {
            let banner_h = 124.0;
            let banner_rad = theme::active_card_radius().clamp(8.0, 14.0);
            let cover_handle = state
                .active_media_handle(crate::storage::media_library::MediaSlot::Cover)
                .or_else(|| cover_url.and_then(|u| state.image_cache.peek(u)));

            let bg_cover: Element<'_, Message> = if let Some(handle) = cover_handle {
                image(handle)
                    .width(Length::Fill)
                    .height(Length::Fixed(banner_h))
                    .content_fit(ContentFit::Cover)
                    .border_radius(banner_rad)
                    .into()
            } else {
                container(icons::music_note(36.0, tk.ink(0.22)))
                    .width(Length::Fill)
                    .height(Length::Fixed(banner_h))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(tk.raised)),
                        border: Border {
                            radius: banner_rad.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .into()
            };

            let scrim = container(space::horizontal())
                .width(Length::Fill)
                .height(Length::Fixed(banner_h))
                .style(move |_| {
                    let grad = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                        .add_stop(0.0, Color::from_rgba(0.0, 0.0, 0.0, 0.06))
                        .add_stop(0.38, Color::from_rgba(0.03, 0.03, 0.04, 0.36))
                        .add_stop(1.0, Color::from_rgba(0.03, 0.03, 0.04, 0.88));
                    container::Style {
                        background: Some(Background::Gradient(iced::Gradient::Linear(grad))),
                        border: Border {
                            color: tk.border,
                            width: layout::HAIRLINE,
                            radius: banner_rad.into(),
                        },
                        ..Default::default()
                    }
                });

            let overlay = container(
                column![
                    container(mini_bar(144.0, 6.5, Color::from_rgba(1.0, 1.0, 1.0, 0.72)))
                        .width(Length::Fill)
                        .align_x(title_align_x),
                    mock_progress(
                        Length::Fixed(270.0),
                        Color::from_rgba(1.0, 1.0, 1.0, 0.94),
                        Color::from_rgba(1.0, 1.0, 1.0, 0.28),
                    ),
                    row![
                        mini_dot(6.0, Color::from_rgba(1.0, 1.0, 1.0, 0.45)),
                        mini_dot(18.0, Color::WHITE),
                        mini_dot(6.0, Color::from_rgba(1.0, 1.0, 1.0, 0.45)),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                ]
                .spacing(9)
                .align_x(Horizontal::Center)
                .width(Length::Fill),
            )
            .padding([12, 22])
            .width(Length::Fill)
            .height(Length::Fixed(banner_h))
            .align_y(Vertical::Bottom);

            container(stack![bg_cover, scrim, overlay])
                .width(Length::Fill)
                .height(Length::Fixed(banner_h))
                .clip(true)
                .into()
        }
        PlayerStyle::Minimal => {
            let cov = cover_art(
                &state.image_cache,
                cover_url,
                56.0,
                app.cover_shape.radius_for(56.0, 10.0),
            );
            container(
                column![
                    cov,
                    mini_bar(112.0, 6.0, tk.ink(0.70)),
                    mock_artist_line(66.0, tk.ink(0.32)),
                    mock_progress(Length::Fixed(220.0), tk.text, tk.ink(0.18)),
                ]
                .spacing(6)
                .align_x(Horizontal::Center)
                .width(Length::Fill),
            )
            .padding([12, 14])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(theme::with_alpha(
                    tk.background,
                    if tk.glass_enabled { 0.40 } else { 0.65 },
                ))),
                border: Border {
                    color: tk.border,
                    width: layout::HAIRLINE,
                    radius: theme::active_card_radius().min(14.0).into(),
                },
                ..Default::default()
            })
            .into()
        }
        PlayerStyle::Retro => {
            let cov = cover_art(
                &state.image_cache,
                cover_url,
                64.0,
                app.cover_shape.radius_for(64.0, 10.0),
            );
            container(
                column![
                    row![
                        cov,
                        column![
                            text(
                                state
                                    .queue
                                    .current
                                    .as_ref()
                                    .map(|tr| tr.title.as_str())
                                    .unwrap_or("NOW PLAYING")
                            )
                            .size(16)
                            .font(typo::bold())
                            .color(tk.text),
                            mock_artist_line(92.0, tk.ink(0.36)),
                        ]
                        .spacing(5)
                        .align_x(title_align_x)
                        .width(Length::Fill),
                    ]
                    .spacing(14)
                    .align_y(Vertical::Center),
                    row![
                        mini_bar(5.0, 12.0, tk.text),
                        mini_bar(5.0, 20.0, tk.text),
                        mini_bar(5.0, 14.0, tk.text),
                        mini_bar(5.0, 22.0, tk.text),
                        mini_bar(5.0, 16.0, tk.text),
                        mini_bar(5.0, 10.0, tk.text),
                        mini_bar(5.0, 18.0, tk.text),
                        mini_bar(5.0, 12.0, tk.text),
                        space::horizontal(),
                        container(
                            row![
                                mini_dot(5.0, tk.on_accent),
                                mini_dot(10.0, tk.on_accent),
                                mini_dot(5.0, tk.on_accent),
                            ]
                            .spacing(6)
                            .align_y(Vertical::Center),
                        )
                        .padding([5, 12])
                        .style(move |_| container::Style {
                            background: Some(Background::Color(tk.text)),
                            border: Border {
                                radius: radius::PILL.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    ]
                    .spacing(4)
                    .align_y(Vertical::Bottom)
                    .width(Length::Fill),
                ]
                .spacing(10)
                .width(Length::Fill),
            )
            .padding(14)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(theme::with_alpha(
                    tk.background,
                    if tk.glass_enabled { 0.40 } else { 0.65 },
                ))),
                border: Border {
                    color: tk.border,
                    width: layout::HAIRLINE,
                    radius: theme::active_card_radius().min(14.0).into(),
                },
                ..Default::default()
            })
            .into()
        }
    };

    let make_style_pill = |ps: PlayerStyle| {
        let active = app.player_style == ps;
        button(
            container(text(ps.label(lang)).size(12.5).font(if active {
                typo::semibold()
            } else {
                typo::medium()
            }))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .padding([9, 10])
        .width(Length::FillPortion(1))
        .style(if active {
            theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
        } else {
            theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
        })
        .on_press(Message::SelectPlayerStyle(ps))
    };

    let mut primary_style_pills = row![].spacing(8).width(Length::Fill);
    for ps in PlayerStyle::PRIMARY {
        primary_style_pills = primary_style_pills.push(make_style_pill(ps));
    }

    let mut extra_style_pills = row![
        text(t(lang, "Дополнительно", "Extra styles"))
            .size(11.5)
            .color(tk.subtle)
            .width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Vertical::Center)
    .width(Length::Fill);
    for ps in PlayerStyle::EXTRA {
        let active = app.player_style == ps;
        extra_style_pills = extra_style_pills.push(pill_button(
            ps.label(lang),
            active,
            Message::SelectPlayerStyle(ps),
        ));
    }

    // 3 circular alignment buttons matching Dotify (`Выравнивание заголовка`)
    let mut align_btns = row![].spacing(6).align_y(Vertical::Center);
    for align_opt in PlayerTitleAlign::ALL {
        let active = app.player_title_align == align_opt;
        let fg = if active { tk.on_accent } else { tk.muted };
        let ic = match align_opt {
            PlayerTitleAlign::Left => icons::align_left(15.0, fg),
            PlayerTitleAlign::Center => icons::align_center(15.0, fg),
            PlayerTitleAlign::Right => icons::align_right(15.0, fg),
        };
        align_btns = align_btns.push(
            button(
                container(ic)
                    .width(Length::Fixed(34.0))
                    .height(Length::Fixed(34.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(move |_theme, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let bg = if active {
                    tk.text
                } else if hovered {
                    tk.ink(0.11)
                } else {
                    tk.ink(0.05)
                };
                button::Style {
                    background: Some(Background::Color(bg)),
                    text_color: fg,
                    border: Border {
                        color: if active {
                            Color::TRANSPARENT
                        } else {
                            tk.border
                        },
                        width: layout::HAIRLINE,
                        radius: radius::PILL.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(Message::SelectPlayerTitleAlign(align_opt)),
        );
    }

    let title_align_row = row![
        column![
            text(t(lang, "Выравнивание заголовка", "Title alignment"))
                .size(13)
                .font(typo::medium())
                .color(tk.text),
            text(t(
                lang,
                "Где в плеере стоят название и исполнитель",
                "Where track title and artist are aligned in the player",
            ))
            .size(11.5)
            .color(tk.muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        align_btns,
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let artist_avatars_row = setting_toggle(
        t(lang, "Аватарки артистов", "Artist avatars"),
        Some(t(
            lang,
            "Маленькое фото перед именем исполнителя",
            "Small circular photo next to the artist name",
        )),
        state.anim.toggles.artist_avatars,
        app.show_artist_avatars,
        Message::ToggleShowArtistAvatars,
    );

    let player_mockup = mockup_card;

    // Visualizer mockup cards (`174237.png`)
    let mut vis_cards = row![].spacing(8).width(Length::Fill);
    for vs in VisualizerStyle::ALL {
        let active = app.visualizer_style == vs;
        let glyph: Element<'_, Message> = match vs {
            VisualizerStyle::Off => mini_bar(28.0, 2.0, tk.subtle),
            VisualizerStyle::Bars => row![
                mini_bar(3.0, 8.0, tk.text),
                mini_bar(3.0, 15.0, tk.text),
                mini_bar(3.0, 11.0, tk.text),
                mini_bar(3.0, 17.0, tk.text),
                mini_bar(3.0, 9.0, tk.text),
            ]
            .spacing(3)
            .align_y(Vertical::Bottom)
            .into(),
            VisualizerStyle::Wave => icons::waveform(20.0, tk.text).into(),
            VisualizerStyle::Gif => text("GIF")
                .size(12)
                .font(typo::FONT_MONO)
                .color(tk.text)
                .into(),
        };
        vis_cards = vis_cards.push(visual_option_card(
            vs.label(lang),
            active,
            glyph,
            Message::SelectVisualizerStyle(vs),
        ));
    }

    // Seek bar live preview grid (2×3)
    let mut seek_grid = column![].spacing(8).width(Length::Fill);
    for row_styles in SeekBarStyle::ALL.chunks(3) {
        let mut seek_row = row![].spacing(8).width(Length::Fill);
        for &style in row_styles {
            let idx = style.index();
            let selected = app.seek_bar_style == style;
            let hover_t = state.anim.seek_preview_hover[idx];
            let demo_phase = state.anim.seek_preview_phase[idx];
            let card_btn = button(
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
                            typo::semibold()
                        } else {
                            typo::regular()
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
                    mouse_area(card_btn)
                        .on_enter(Message::SeekPreviewEntered(style))
                        .on_exit(Message::SeekPreviewExited(style)),
                )
                .width(Length::FillPortion(1)),
            );
        }
        seek_grid = seek_grid.push(seek_row);
    }

    let style_card = card(
        column![
            row![
                column![
                    text(t(lang, "Стиль плеера", "Player style"))
                        .size(13.5)
                        .font(typo::semibold())
                        .color(tk.text),
                    text(t(
                        lang,
                        "Как выглядит большой плеер",
                        "How the big player looks",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(
                    text(t(lang, "Открыть плеер →", "Open player →"))
                        .size(11.5)
                        .font(typo::medium()),
                )
                .padding([5, 11])
                .style(theme::glass_pill_button)
                .on_press(Message::Navigate(crate::app::message::Route::Queue)),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            player_mockup,
            primary_style_pills,
            extra_style_pills,
            rule::horizontal(1).style(theme::hairline_rule),
            title_align_row,
            artist_avatars_row,
            rule::horizontal(1).style(theme::hairline_rule),
            column![
                text(t(lang, "Визуализатор", "Visualizer"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text),
                vis_cards,
            ]
            .spacing(8),
            setting_toggle(
                t(
                    lang,
                    "Визуализатор поверх обложки",
                    "Visualizer overlay on cover"
                ),
                Some(t(
                    lang,
                    "Живые столбики или GIF поверх обложки играющего трека",
                    "Renders live frequency bars or GIF directly over track artwork",
                )),
                state.anim.toggles.cover_visualizer_enabled,
                app.cover_visualizer_enabled,
                Message::ToggleCoverVisualizer,
            ),
            rule::horizontal(1).style(theme::hairline_rule),
            column![
                text(t(lang, "Тип ползунка", "Progress bar style"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text),
                seek_grid,
            ]
            .spacing(8),
        ]
        .spacing(12),
    );

    let mut cover_shape_pills = row![].spacing(6).align_y(Vertical::Center);
    for cs in CoverShape::ALL {
        cover_shape_pills = cover_shape_pills.push(pill_button(
            cs.label(lang),
            app.cover_shape == cs,
            Message::SelectCoverShape(cs),
        ));
    }

    let cover_lyrics_card = card(
        column![
            row![
                text(t(lang, "Форма обложки", "Cover shape"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text)
                    .width(Length::Fill),
                cover_shape_pills,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
            rule::horizontal(1).style(theme::hairline_rule),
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
                t(lang, "Текст песни по центру", "Center-aligned lyrics"),
                None,
                state.anim.toggles.lyrics_centered,
                app.lyrics_centered,
                Message::ToggleLyricsCentered,
            ),
            setting_toggle(
                t(
                    lang,
                    "Плашка и полоска у активной строки текста",
                    "Highlight pill and bar on active lyric line",
                ),
                None,
                state.anim.toggles.lyrics_active_pill,
                app.lyrics_active_pill,
                Message::ToggleLyricsActivePill,
            ),
        ]
        .spacing(10),
    );

    let mut queue_pos_pills = row![].spacing(6).align_y(Vertical::Center);
    for qp in QueuePosition::ALL {
        queue_pos_pills = queue_pos_pills.push(pill_button(
            qp.label(lang),
            app.queue_position == qp,
            Message::SelectQueuePosition(qp),
        ));
    }

    let queue_view_cards = row![
        visual_option_card(
            t(lang, "Обычный список", "Standard list"),
            !app.queue_carousel_mode,
            column![
                mini_bar(56.0, 4.0, tk.text),
                mini_bar(48.0, 3.0, tk.muted),
                mini_bar(52.0, 3.0, tk.subtle),
            ]
            .spacing(5)
            .into(),
            if app.queue_carousel_mode {
                Message::ToggleQueueCarouselMode
            } else {
                Message::Noop
            },
        ),
        visual_option_card(
            t(lang, "Карусель обложек 3D", "3D Cover Carousel"),
            app.queue_carousel_mode,
            row![
                container(space::horizontal())
                    .width(Length::Fixed(16.0))
                    .height(Length::Fixed(22.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(tk.ink(0.20))),
                        border: Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                container(space::horizontal())
                    .width(Length::Fixed(26.0))
                    .height(Length::Fixed(28.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(tk.text)),
                        border: Border {
                            radius: 5.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                container(space::horizontal())
                    .width(Length::Fixed(16.0))
                    .height(Length::Fixed(22.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(tk.ink(0.20))),
                        border: Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            ]
            .spacing(5)
            .align_y(Vertical::Center)
            .into(),
            if !app.queue_carousel_mode {
                Message::ToggleQueueCarouselMode
            } else {
                Message::Noop
            },
        ),
    ]
    .spacing(10)
    .width(Length::Fill);

    let queue_card = card(
        column![
            row![
                column![
                    text(t(lang, "Положение очереди", "Queue position"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(
                        lang,
                        "С какой стороны от плеера стоит очередь",
                        "Where the queue sits relative to the player",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                queue_pos_pills,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
            column![
                text(t(lang, "Вид очереди", "Queue presentation"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text),
                queue_view_cards,
            ]
            .spacing(8),
        ]
        .spacing(12),
    );

    column![
        style_card,
        group_label(t(lang, "Обложка и текст", "Cover art & lyrics")),
        cover_lyrics_card,
        group_label(t(lang, "Очередь", "Queue")),
        queue_card,
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}

// ============================================================================
// 6. Мини плеер (Bottom Dock + AlwaysOnTop Overlay + 3×3 Anchor Grid — `174314..330`)
// ============================================================================

fn mini_player_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let app = &state.config.appearance;
    let lang = state.lang();
    let mini_open = state.mini_window_id.is_some();

    let dock_cards = row![
        visual_option_card(
            t(lang, "Полный (сливается)", "Edge-to-edge"),
            app.player_dock_style == PlayerDockStyle::EdgeToEdge,
            container(
                row![
                    mini_dot(12.0, tk.text),
                    mini_bar(36.0, 4.0, tk.muted),
                    space::horizontal(),
                    mini_dot(6.0, tk.muted),
                    mini_dot(6.0, tk.muted),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(tk.raised)),
                border: Border {
                    color: tk.border,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .into(),
            Message::SelectPlayerDockStyle(PlayerDockStyle::EdgeToEdge),
        ),
        visual_option_card(
            t(lang, "Плавающая капсула", "Floating pill"),
            app.player_dock_style == PlayerDockStyle::Floating,
            container(
                row![
                    mini_dot(12.0, tk.text),
                    mini_bar(32.0, 4.0, tk.muted),
                    space::horizontal(),
                    mini_dot(6.0, tk.muted),
                    mini_dot(6.0, tk.muted),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([6, 10])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(tk.raised)),
                border: Border {
                    color: tk.border_hover,
                    width: 1.0,
                    radius: radius::PILL.into(),
                },
                ..Default::default()
            })
            .into(),
            Message::SelectPlayerDockStyle(PlayerDockStyle::Floating),
        ),
    ]
    .spacing(10)
    .width(Length::Fill);

    let dock_card = card(
        column![
            column![
                text(t(lang, "Стиль нижней панели", "Bottom player bar style"))
                    .size(13.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(t(
                    lang,
                    "Маленький плеер у нижнего края основного окна",
                    "Mini bar anchored at the bottom of the main window",
                ))
                .size(11.5)
                .color(tk.muted),
            ]
            .spacing(2),
            dock_cards,
        ]
        .spacing(10),
    );

    // Dotify-style interactive 3×3 screen anchor picker (`174325.png`)
    let mut anchor_grid = column![].spacing(18).width(Length::Fill);
    for r_idx in 0..3u8 {
        let mut r = row![]
            .spacing(12)
            .width(Length::Fill)
            .align_y(Vertical::Center);
        for c_idx in 0..3u8 {
            let idx = r_idx * 3 + c_idx;
            let active = app.mini_player_anchor == idx;
            let cell_el: Element<'_, Message> = if active {
                container(
                    row![
                        mini_dot(6.0, tk.on_accent),
                        mini_bar(36.0, 3.0, tk.on_accent),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([5, 10])
                .style(move |_| container::Style {
                    background: Some(Background::Color(tk.text)),
                    border: Border {
                        radius: radius::PILL.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .into()
            } else {
                container(mini_dot(6.0, tk.ink(0.28)))
                    .padding([8, 18])
                    .into()
            };

            let align = match c_idx {
                0 => Horizontal::Left,
                1 => Horizontal::Center,
                _ => Horizontal::Right,
            };
            r = r.push(
                container(
                    button(cell_el)
                        .padding(0)
                        .style(theme::ghost_button)
                        .on_press(Message::SelectMiniPlayerAnchor(idx)),
                )
                .width(Length::FillPortion(1))
                .align_x(align),
            );
        }
        anchor_grid = anchor_grid.push(r);
    }

    let screen_box = container(anchor_grid)
        .padding([18, 22])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(tk.background)),
            border: Border {
                color: tk.border,
                width: layout::HAIRLINE,
                radius: 12.0.into(),
            },
            ..Default::default()
        });

    let overlay_card = card(
        column![
            row![
                column![
                    text(t(
                        lang,
                        "Оверлей поверх всех окон",
                        "Always-on-top mini window"
                    ))
                    .size(13.5)
                    .font(typo::semibold())
                    .color(tk.text),
                    text(t(
                        lang,
                        "Маленький плеер поверх других программ и игр",
                        "Floating compact player that stays above apps and games",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(
                    text(if mini_open {
                        t(lang, "Закрыть мини-плеер", "Close mini-player")
                    } else {
                        t(lang, "Открыть мини-плеер", "Open mini-player")
                    })
                    .size(12)
                    .font(typo::semibold()),
                )
                .padding([7, 15])
                .style(if mini_open {
                    theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
                } else {
                    theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
                })
                .on_press(Message::ToggleMiniPlayer),
            ]
            .spacing(12)
            .align_y(Vertical::Center),
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                text(t(lang, "Режим окна", "Window mode"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text)
                    .width(Length::Fill),
                pill_button(
                    t(lang, "Карточка", "Card"),
                    !app.mini_player_compact,
                    Message::ToggleMiniPlayerCompact(false),
                ),
                pill_button(
                    t(lang, "Компактный остров", "Compact island"),
                    app.mini_player_compact,
                    Message::ToggleMiniPlayerCompact(true),
                ),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
            row![
                text(t(lang, "Форма углов", "Corner shape"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text)
                    .width(Length::Fill),
                pill_button(
                    t(lang, "Квадратная", "Square"),
                    !app.mini_player_rounded,
                    Message::ToggleMiniPlayerRounded(false),
                ),
                pill_button(
                    t(lang, "Скруглённая", "Rounded"),
                    app.mini_player_rounded,
                    Message::ToggleMiniPlayerRounded(true),
                ),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
            column![
                text(t(lang, "Положение на экране", "Screen position"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text),
                screen_box,
            ]
            .spacing(8),
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                text(t(lang, "Непрозрачность", "Opacity"))
                    .size(12.5)
                    .font(typo::medium())
                    .color(tk.text)
                    .width(Length::Fixed(130.0)),
                slider(
                    0.50..=1.0_f32,
                    app.mini_player_opacity,
                    Message::SetMiniPlayerOpacity,
                )
                .step(0.02_f32)
                .width(Length::Fill)
                .style(theme::capsule_slider),
                text(format!(
                    "{}%",
                    (app.mini_player_opacity * 100.0).round() as u32
                ))
                .size(11.5)
                .font(typo::FONT_MONO)
                .color(tk.muted)
                .width(Length::Fixed(44.0)),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            row![
                text(t(lang, "Ширина", "Width"))
                    .size(12.5)
                    .font(typo::medium())
                    .color(tk.text)
                    .width(Length::Fixed(130.0)),
                slider(
                    280.0..=520.0_f32,
                    app.mini_player_width,
                    Message::SetMiniPlayerWidth,
                )
                .step(8.0_f32)
                .width(Length::Fill)
                .style(theme::capsule_slider),
                text(format!("{} px", app.mini_player_width.round() as u32))
                    .size(11.5)
                    .font(typo::FONT_MONO)
                    .color(tk.muted)
                    .width(Length::Fixed(44.0)),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        ]
        .spacing(12),
    );

    column![
        dock_card,
        group_label(t(lang, "Оверлей", "Overlay")),
        overlay_card,
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}

// ============================================================================
// 7. Аудио (Audio & DSP)
// ============================================================================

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
        col = col.push(card(
            row![
                text(fmt.tooltip_details_localized(lang.is_en()))
                    .size(12)
                    .font(typo::FONT_MONO)
                    .color(tk.muted)
                    .width(Length::Fill),
                button(
                    text(t(lang, "Панель звука / EQ", "Sound Panel / EQ"))
                        .size(11.5)
                        .font(typo::medium()),
                )
                .padding([6, 12])
                .style(theme::glass_pill_button)
                .on_press(Message::ToggleEqModal),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        ));
    }

    let loudness_card = card(
        column![
            setting_toggle(
                t(
                    lang,
                    "Выравнивание громкости (EBU R128)",
                    "Loudness normalization (EBU R128)",
                ),
                Some(t(
                    lang,
                    "Единый уровень между тихими и громкими треками без клиппинга",
                    "Consistent loudness between quiet and loud tracks without clipping",
                )),
                state.anim.toggles.loudness_normalization,
                state.config.audio.loudness_normalization,
                Message::ToggleLoudnessNormalization,
            ),
            row![
                text(t(lang, "Целевой уровень", "Target level"))
                    .size(13)
                    .font(typo::medium())
                    .color(tk.text)
                    .width(Length::Fill),
                loudness_bar,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        ]
        .spacing(12),
    );

    let dsp_card = card(
        column![
            setting_toggle(
                t(
                    lang,
                    "Нативная частота ЦАП (WASAPI)",
                    "Native DAC sample rate (WASAPI)"
                ),
                Some(t(
                    lang,
                    "Открывает выход на родной частоте трека (44.1 / 48 / 96 / 192 kHz)",
                    "Matches Windows audio output to the track's native sample rate",
                )),
                state.anim.toggles.prefer_native_sample_rate,
                state.config.audio.prefer_native_sample_rate,
                Message::TogglePreferNativeSampleRate,
            ),
            rule::horizontal(1).style(theme::hairline_rule),
            setting_toggle(
                t(lang, "32-tap Sinc-ресемплер", "32-tap Sinc resampler"),
                Some(t(
                    lang,
                    "Применяется, когда частота трека отличается от устройства вывода",
                    "Used when source and output device sample rates differ",
                )),
                state.anim.toggles.sinc_resampler,
                state.config.audio.sinc_resampler,
                Message::ToggleSincResampler,
            ),
            rule::horizontal(1).style(theme::hairline_rule),
            setting_toggle(
                t(
                    lang,
                    "True-Peak лимитер (−0.25 dBFS)",
                    "True-Peak limiter (−0.25 dBFS)"
                ),
                Some(t(
                    lang,
                    "Предотвращает клиппинг при усилении частот эквалайзера",
                    "Prevents digital clipping when boosting EQ bands",
                )),
                state.anim.toggles.true_peak_limiter,
                state.config.audio.true_peak_limiter,
                Message::ToggleTruePeakLimiter,
            ),
            rule::horizontal(1).style(theme::hairline_rule),
            setting_toggle(
                t(
                    lang,
                    "Предпочитать локальный Lossless",
                    "Prefer local Lossless"
                ),
                Some(t(
                    lang,
                    "Воспроизводит совпадающий локальный FLAC / WAV / ALAC напрямую",
                    "Plays an exact matching local FLAC / WAV / ALAC file when available",
                )),
                state.anim.toggles.prefer_local_lossless,
                state.config.audio.prefer_local_lossless,
                Message::TogglePreferLocalLossless,
            ),
            rule::horizontal(1).style(theme::hairline_rule),
            setting_toggle(
                t(
                    lang,
                    "Потоки 256 kbps (YTM Premium)",
                    "256 kbps streams (YTM Premium)"
                ),
                Some(cookies_desc),
                state.anim.toggles.use_ytm_premium_cookies,
                state.config.audio.use_ytm_premium_cookies,
                Message::ToggleUseYtmPremiumCookies,
            ),
        ]
        .spacing(10),
    );

    col.push(group_label(t(lang, "Громкость", "Loudness")))
        .push(loudness_card)
        .push(group_label(t(lang, "Вывод и DSP", "Output & DSP")))
        .push(dsp_card)
        .into()
}

// ============================================================================
// 8. Аккаунт (Account & YouTube Music Sync)
// ============================================================================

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
                .font(typo::semibold())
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
                                .font(typo::medium()),
                        )
                        .padding([7, 12])
                        .style(theme::glass_pill_button)
                        .on_press(Message::CopyText(user_code.clone())),
                        button(
                            text(t(lang, "Открыть браузер", "Open browser"))
                                .size(12)
                                .font(typo::semibold()),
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
            .font(typo::semibold()),
        )
        .padding([9, 16])
        .style(theme::hero_primary_pill)
        .on_press_maybe((!state.auth_busy).then_some(Message::StartGoogleWebLogin)),
        button(
            text(t(lang, "Код устройства", "Device code"))
                .size(12)
                .font(typo::medium()),
        )
        .padding([9, 14])
        .style(theme::glass_pill_button)
        .on_press_maybe((!state.auth_busy).then_some(Message::StartOAuthDeviceFlow)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    if state.auth_status.is_authenticated() {
        actions = actions
            .push(
                button(
                    text(t(lang, "Обновить медиатеку", "Refresh library"))
                        .size(12)
                        .font(typo::medium()),
                )
                .padding([9, 14])
                .style(theme::glass_pill_button)
                .on_press(Message::RefreshLibrary),
            )
            .push(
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
                        .font(typo::medium())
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
                &state.cookies_input,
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
                .font(typo::medium()),
            )
            .padding([9, 14])
            .style(theme::glass_pill_button)
            .on_press_maybe((!state.auth_busy).then_some(Message::ImportCookiesSubmit)),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        col = col.push(animated_collapse(ck_t, 46.0, cookie_row));
    }

    card(col)
}

// ============================================================================
// 9. О программе (About, Auto-Updater & Shortcuts)
// ============================================================================

fn about_tab(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    let update_block: Element<'_, Message> = match &state.update_status {
        crate::updater::UpdateStatus::Idle => row![
            text(t(lang, "Обновления Sona", "Sona updates"))
                .size(13)
                .font(typo::medium())
                .color(tk.text),
            space::horizontal(),
            button(
                text(t(lang, "Проверить обновления", "Check for updates"))
                    .size(12)
                    .font(typo::medium()),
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
                    .font(typo::medium()),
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
                .font(typo::medium())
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
                            .font(typo::medium()),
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
                    .font(typo::semibold()),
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
                    .font(typo::medium()),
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

    let mut shortcut_rows = column![].spacing(8).width(Length::Fill);
    for (keys, desc) in shortcuts {
        shortcut_rows = shortcut_rows.push(
            row![
                text(*desc).size(12.5).color(tk.muted).width(Length::Fill),
                container(text(*keys).size(11).font(typo::FONT_MONO).color(tk.text))
                    .padding([3, 8])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(tk.raised)),
                        border: Border {
                            color: tk.border,
                            width: layout::HAIRLINE,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    }),
            ]
            .align_y(Vertical::Center),
        );
    }

    let author_links = row![
        text(t(lang, "Автор: kyleusdev", "Author: kyleusdev"))
            .size(12.5)
            .font(typo::medium())
            .color(tk.muted),
        space::horizontal(),
        button(
            row![
                icons::link_2(12.0, tk.text),
                text("GitHub (@kyleusdev)").size(12).font(typo::medium()),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([6, 11])
        .style(theme::glass_pill_button)
        .on_press(Message::OpenExternalUrl(
            "https://github.com/kyleusdev".to_owned()
        )),
        button(
            row![
                icons::link_2(12.0, tk.text),
                text(t(lang, "Репозиторий", "Repository"))
                    .size(12)
                    .font(typo::medium()),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([6, 11])
        .style(theme::ghost_button)
        .on_press(Message::OpenExternalUrl(
            "https://github.com/kyleusdev/sona".to_owned()
        )),
        button(
            row![
                icons::link_2(12.0, tk.text),
                text(t(lang, "Сайт", "Website"))
                    .size(12)
                    .font(typo::medium()),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([6, 11])
        .style(theme::ghost_button)
        .on_press(Message::OpenExternalUrl(
            "https://kyleusdev.github.io/sona/".to_owned()
        )),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut header_card_col = column![
        row![
            icons::logo_mark(28.0, tk.text),
            column![
                text("Sona").size(16).font(typo::bold()).color(tk.text),
                text(format!("v{} · by kyleusdev", env!("CARGO_PKG_VERSION")))
                    .size(12)
                    .font(typo::FONT_MONO)
                    .color(tk.subtle),
            ]
            .spacing(1),
            space::horizontal(),
            button(
                text(t(lang, "Открыть папку данных", "Open data folder"))
                    .size(12)
                    .font(typo::medium()),
            )
            .padding([7, 12])
            .style(theme::glass_pill_button)
            .on_press(Message::OpenDataFolder),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        rule::horizontal(1).style(theme::hairline_rule),
        author_links,
        rule::horizontal(1).style(theme::hairline_rule),
        update_block,
    ]
    .spacing(12);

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
        header_card_col = header_card_col
            .push(rule::horizontal(1).style(theme::hairline_rule))
            .push(text(summary).size(11).color(tk.subtle));
    }

    column![
        card(header_card_col),
        group_label(t(lang, "Горячие клавиши", "Keyboard shortcuts")),
        card(shortcut_rows),
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}

// ============================================================================
// Tiny Visual Mockup Helpers (for Dotify-style Option Preview Cards)
// ============================================================================

fn visual_option_card<'a>(
    label: &'a str,
    active: bool,
    preview: Element<'a, Message>,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let border_col = if active { tk.text } else { tk.border };
    let bg_col = if active { tk.raised } else { tk.background };

    button(
        column![
            container(preview)
                .width(Length::Fill)
                .height(Length::Fixed(58.0))
                .padding(10)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_col)),
                    border: Border {
                        color: border_col,
                        width: if active { 1.5 } else { layout::HAIRLINE },
                        radius: 12.0.into(),
                    },
                    ..Default::default()
                }),
            text(label)
                .size(11.5)
                .font(if active {
                    typo::semibold()
                } else {
                    typo::regular()
                })
                .color(if active { tk.text } else { tk.muted }),
        ]
        .spacing(6)
        .align_x(Horizontal::Left)
        .width(Length::Fill),
    )
    .padding(0)
    .width(Length::FillPortion(1))
    .style(theme::ghost_button)
    .on_press(on_press)
    .into()
}

fn mini_bar<'a>(w: f32, h: f32, color: Color) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: (h * 0.5).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn mini_dot<'a>(size: f32, color: Color) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: (size * 0.5).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn mini_content_blocks<'a>(tk: theme::ThemeTokens) -> Element<'a, Message> {
    row![
        container(space::horizontal())
            .width(Length::FillPortion(1))
            .height(Length::Fixed(22.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(tk.ink(0.14))),
                border: Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        container(space::horizontal())
            .width(Length::FillPortion(1))
            .height(Length::Fixed(22.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(tk.ink(0.14))),
                border: Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        container(space::horizontal())
            .width(Length::FillPortion(1))
            .height(Length::Fixed(22.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(tk.ink(0.14))),
                border: Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
    ]
    .spacing(4)
    .width(Length::Fill)
    .into()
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
