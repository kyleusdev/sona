use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, image, row, rule, slider, space, text, text_input};
use iced::{Background, Border, Color, ContentFit, Element, Length};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, radius, typo};
use crate::storage::media_library::MediaSlot;
use crate::storage::presets::section_label as preset_section_label;
use crate::ui::icons;

/// Stage 7 Customization Studio sections appended inside Settings → Внешний вид:
/// 1. Custom Theme Editor (RGB sliders + Dark/Light switch + live WCAG contrast indicator)
/// 2. Typography & Fonts (Inter, embedded Pixelify Sans, system OS fonts, custom `.ttf`/`.otf`)
/// 3. Appearance Media Library (image/GIF import by URL or local file + slot assignment menu + active assignments)
/// 4. Appearance Presets (selective category checkboxes, save, export `.json`, import untrusted `.json`, apply/delete).
pub fn view(state: &AppState) -> Element<'_, Message> {
    let lang = state.lang();
    column![
        rule::horizontal(1).style(theme::hairline_rule),
        effects_and_mini_player_section(state, lang),
        rule::horizontal(1).style(theme::hairline_rule),
        custom_theme_section(state, lang),
        rule::horizontal(1).style(theme::hairline_rule),
        fonts_section(state, lang),
        rule::horizontal(1).style(theme::hairline_rule),
        media_library_section(state, lang),
        rule::horizontal(1).style(theme::hairline_rule),
        presets_section(state, lang),
    ]
    .spacing(14)
    .width(Length::Fill)
    .into()
}

fn effects_and_mini_player_section(
    state: &AppState,
    lang: crate::storage::config::Language,
) -> Element<'_, Message> {
    use crate::storage::config::{ParticleMode, VisualizerStyle};

    let tk = state.tokens;
    let app = &state.config.appearance;

    let mut vis_row = row![].spacing(6).align_y(Vertical::Center);
    for vs in VisualizerStyle::ALL {
        let active = app.visualizer_style == vs;
        vis_row = vis_row.push(
            button(text(vs.label(lang)).size(11.5).font(if active {
                typo::semibold()
            } else {
                typo::regular()
            }))
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectVisualizerStyle(vs)),
        );
    }

    let mut particle_row = row![].spacing(6).align_y(Vertical::Center);
    for pm in ParticleMode::ALL {
        let active = app.particle_mode == pm;
        particle_row = particle_row.push(
            button(text(pm.label(lang)).size(11.5).font(if active {
                typo::semibold()
            } else {
                typo::regular()
            }))
            .padding([6, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectParticleMode(pm)),
        );
    }

    let mini_open = state.mini_window_id.is_some();

    column![
        studio_heading(t(
            lang,
            "Визуализатор, частицы и мини-плеер",
            "Visualizer, Particles & Mini-Player",
        )),
        row![
            text(t(lang, "Визуализатор плеера", "Player visualizer"))
                .size(13)
                .font(typo::medium())
                .color(tk.text)
                .width(Length::Fill),
            vis_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(
                lang,
                "Визуализатор поверх обложки",
                "Visualizer overlay on cover"
            ))
            .size(13)
            .font(typo::medium())
            .color(tk.text)
            .width(Length::Fill),
            button(
                text(if app.cover_visualizer_enabled {
                    t(lang, "Вкл ✓", "On ✓")
                } else {
                    t(lang, "Выкл", "Off")
                })
                .size(11.5)
                .font(typo::medium()),
            )
            .padding([5, 14])
            .style(if app.cover_visualizer_enabled {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::ToggleCoverVisualizer(
                !app.cover_visualizer_enabled
            )),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(
                lang,
                "Карусель обложек в очереди",
                "3D cover carousel in queue"
            ))
            .size(13)
            .font(typo::medium())
            .color(tk.text)
            .width(Length::Fill),
            button(
                text(if app.queue_carousel_mode {
                    t(lang, "Вкл ✓", "On ✓")
                } else {
                    t(lang, "Выкл", "Off")
                })
                .size(11.5)
                .font(typo::medium()),
            )
            .padding([5, 14])
            .style(if app.queue_carousel_mode {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::ToggleQueueCarouselMode),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(
                lang,
                "Частицы на фоне (WGSL)",
                "Background particles (WGSL)"
            ))
            .size(13)
            .font(typo::medium())
            .color(tk.text)
            .width(Length::Fill),
            particle_row,
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(lang, "Плотность частиц", "Particle density"))
                .size(13)
                .font(typo::medium())
                .color(tk.text)
                .width(Length::Fixed(185.0)),
            slider(
                0.15..=1.0_f32,
                app.particle_density,
                Message::SetParticleDensity,
            )
            .step(0.05_f32)
            .width(Length::Fill)
            .style(theme::capsule_slider),
            text(format!(
                "{}%",
                (app.particle_density * 100.0).round() as u32
            ))
            .size(11.5)
            .font(typo::FONT_MONO)
            .color(tk.muted)
            .width(Length::Fixed(42.0)),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(
                lang,
                "Параллакс частиц от курсора",
                "Particle cursor parallax"
            ))
            .size(13)
            .font(typo::medium())
            .color(tk.text)
            .width(Length::Fill),
            button(
                text(if app.particle_parallax {
                    t(lang, "Вкл ✓", "On ✓")
                } else {
                    t(lang, "Выкл", "Off")
                })
                .size(11.5)
                .font(typo::medium()),
            )
            .padding([5, 14])
            .style(if app.particle_parallax {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::ToggleParticleParallax(!app.particle_parallax)),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
        row![
            text(t(
                lang,
                "Мини-плеер поверх всех окон",
                "Always-on-top Mini-Player"
            ))
            .size(13)
            .font(typo::medium())
            .color(tk.text)
            .width(Length::Fill),
            button(
                text(if mini_open {
                    t(lang, "Закрыть мини-плеер", "Close mini-player")
                } else {
                    t(lang, "Открыть мини-плеер", "Open mini-player")
                })
                .size(11.5)
                .font(typo::medium()),
            )
            .padding([6, 14])
            .style(if mini_open {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::ToggleMiniPlayer),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    ]
    .spacing(10)
    .width(Length::Fill)
    .into()
}

fn studio_heading<'a>(label: &'a str) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    text(label)
        .size(12)
        .font(typo::semibold())
        .color(tk.subtle)
        .into()
}

// ============================================================================
// 1. Custom Theme Editor
// ============================================================================

fn custom_theme_section(
    state: &AppState,
    lang: crate::storage::config::Language,
) -> Element<'_, Message> {
    let tk = state.tokens;
    let ct = &state.config.appearance.custom_theme;
    let is_custom_active = state.config.appearance.theme
        == crate::storage::config::ThemePreset::Custom
        && !state.config.appearance.cover_adaptive_theme;

    let contrast = theme::contrast_ratio(theme::rgb_u8(ct.text), theme::rgb_u8(ct.background));
    let contrast_label = if contrast >= 4.5 {
        format!("WCAG AA {:.1}:1 ✓", contrast)
    } else {
        if lang.is_en() {
            format!("Raw {:.1}:1 (auto-lifted to ≥4.5:1)", contrast)
        } else {
            format!("Исх. {:.1}:1 (авто-подъём до ≥4.5:1)", contrast)
        }
    };

    let header = row![
        studio_heading(t(lang, "Своя тема", "Custom Theme")),
        space::horizontal(),
        text(contrast_label)
            .size(11)
            .font(typo::FONT_MONO)
            .color(if contrast >= 4.5 {
                tk.success
            } else {
                tk.warning
            }),
        button(
            text(if state.custom_theme_open {
                t(lang, "Скрыть редактор", "Hide editor")
            } else if is_custom_active {
                t(lang, "Редактировать (активна)", "Edit (active)")
            } else {
                t(lang, "Настроить цвета", "Customize colors")
            })
            .size(11.5)
            .font(typo::medium()),
        )
        .padding([6, 12])
        .style(if is_custom_active {
            theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
        } else {
            theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
        })
        .on_press(Message::ToggleCustomThemeEditor),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if !state.custom_theme_open {
        return header.into();
    }

    let mode_row = row![
        text(t(lang, "База темы", "Theme base"))
            .size(12.5)
            .font(typo::medium())
            .color(tk.text)
            .width(Length::Fill),
        button(
            text(t(lang, "Тёмная", "Dark"))
                .size(11.5)
                .font(typo::medium()),
        )
        .padding([5, 12])
        .style(if !ct.is_light {
            theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
        } else {
            theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
        })
        .on_press(Message::ToggleCustomThemeLight(false)),
        button(
            text(t(lang, "Светлая", "Light"))
                .size(11.5)
                .font(typo::medium()),
        )
        .padding([5, 12])
        .style(if ct.is_light {
            theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
        } else {
            theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
        })
        .on_press(Message::ToggleCustomThemeLight(true)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let editor = container(
        column![
            mode_row,
            color_rgb_row(
                t(lang, "Фон окна", "Background"),
                "background",
                ct.background
            ),
            color_rgb_row(t(lang, "Поверхность", "Surface"), "surface", ct.surface),
            color_rgb_row(t(lang, "Поднятая", "Raised"), "raised", ct.raised),
            color_rgb_row(t(lang, "Текст", "Text"), "text", ct.text),
            color_rgb_row(t(lang, "Акцент", "Accent"), "accent", ct.accent),
            color_rgb_row(t(lang, "Ошибка", "Danger"), "danger", ct.danger),
        ]
        .spacing(10),
    )
    .padding(14)
    .width(Length::Fill)
    .style(theme::subtle_surface_strip);

    column![header, editor]
        .spacing(10)
        .width(Length::Fill)
        .into()
}

fn color_rgb_row<'a>(label: &'a str, field: &'static str, rgb: [u8; 3]) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let swatch_col = theme::rgb_u8(rgb);
    let hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);

    let swatch = container(space::horizontal())
        .width(Length::Fixed(18.0))
        .height(Length::Fixed(18.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(swatch_col)),
            border: Border {
                color: tk.border_strong,
                width: 1.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        });

    row![
        swatch,
        text(label)
            .size(12)
            .font(typo::medium())
            .color(tk.text)
            .width(Length::Fixed(96.0)),
        text("R").size(10.5).color(tk.subtle),
        slider(0..=255_u8, rgb[0], move |v| {
            Message::CustomThemeColorChanged {
                field,
                channel: 0,
                value: v,
            }
        })
        .width(Length::FillPortion(1))
        .style(theme::capsule_slider),
        text("G").size(10.5).color(tk.subtle),
        slider(0..=255_u8, rgb[1], move |v| {
            Message::CustomThemeColorChanged {
                field,
                channel: 1,
                value: v,
            }
        })
        .width(Length::FillPortion(1))
        .style(theme::capsule_slider),
        text("B").size(10.5).color(tk.subtle),
        slider(0..=255_u8, rgb[2], move |v| {
            Message::CustomThemeColorChanged {
                field,
                channel: 2,
                value: v,
            }
        })
        .width(Length::FillPortion(1))
        .style(theme::capsule_slider),
        text(hex)
            .size(11)
            .font(typo::FONT_MONO)
            .color(tk.muted)
            .width(Length::Fixed(62.0)),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .into()
}

// ============================================================================
// 2. Typography & Fonts
// ============================================================================

fn fonts_section(state: &AppState, lang: crate::storage::config::Language) -> Element<'_, Message> {
    let tk = state.tokens;
    let active_family = state.config.appearance.font_family.as_str();

    // Curated built-in + reliable Cyrillic-capable system fonts found on this machine.
    let preferred_system = [
        "Segoe UI",
        "Arial",
        "Verdana",
        "Tahoma",
        "Trebuchet MS",
        "Georgia",
        "Consolas",
        "Cascadia Mono",
        "JetBrains Mono",
        "Roboto",
    ];
    let mut font_choices: Vec<String> = vec!["Inter".to_owned(), "Pixelify Sans".to_owned()];
    for pref in preferred_system {
        if state
            .system_fonts
            .iter()
            .any(|f| f.eq_ignore_ascii_case(pref))
            && !font_choices.iter().any(|c| c.eq_ignore_ascii_case(pref))
        {
            font_choices.push(pref.to_owned());
        }
    }
    if !font_choices
        .iter()
        .any(|c| c.eq_ignore_ascii_case(active_family))
    {
        font_choices.push(active_family.to_owned());
    }

    let mut rows_col = column![].spacing(6).width(Length::Fill);
    for chunk in font_choices.chunks(5) {
        let mut r = row![].spacing(6).align_y(Vertical::Center);
        for fam in chunk {
            let active = active_family.eq_ignore_ascii_case(fam);
            let fam_clone = fam.clone();
            let preview_font = iced::Font {
                family: theme::fonts_mgr::intern_family_name(fam),
                weight: if active {
                    iced::font::Weight::Semibold
                } else {
                    iced::font::Weight::Normal
                },
                ..iced::Font::DEFAULT
            };
            r = r.push(
                button(text(fam.clone()).size(11.5).font(preview_font))
                    .padding([6, 12])
                    .style(if active {
                        theme::hero_primary_pill
                            as fn(&iced::Theme, button::Status) -> button::Style
                    } else {
                        theme::glass_pill_button
                            as fn(&iced::Theme, button::Status) -> button::Style
                    })
                    .on_press(Message::SelectFontFamily(fam_clone)),
            );
        }
        rows_col = rows_col.push(r);
    }

    let custom_font_row = row![
        text_input(
            t(
                lang,
                "Путь к своему шрифту (.ttf / .otf)...",
                "Path to custom font (.ttf / .otf)...",
            ),
            &state.font_path_input,
        )
        .on_input(Message::FontPathInputChanged)
        .on_submit(Message::LoadCustomFontSubmit)
        .padding([8, 12])
        .size(12)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(t(lang, "Загрузить шрифт", "Load font"))
                .size(12)
                .font(typo::medium()),
        )
        .padding([8, 14])
        .style(theme::glass_pill_button)
        .on_press(Message::LoadCustomFontSubmit),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let active_note = if lang.is_en() {
        format!(
            "Active font: {} ({} OS fonts available)",
            active_family,
            state.system_fonts.len()
        )
    } else {
        format!(
            "Текущий шрифт: {} (доступно системных: {})",
            active_family,
            state.system_fonts.len()
        )
    };

    column![
        row![
            studio_heading(t(lang, "Шрифт интерфейса", "Interface Font")),
            space::horizontal(),
            text(active_note).size(11).color(tk.subtle),
        ]
        .align_y(Vertical::Center),
        rows_col,
        custom_font_row,
    ]
    .spacing(10)
    .width(Length::Fill)
    .into()
}

// ============================================================================
// 3. Appearance Media Library (Image / GIF by URL or file + Slot Menu)
// ============================================================================

fn media_library_section(
    state: &AppState,
    lang: crate::storage::config::Language,
) -> Element<'_, Message> {
    let tk = state.tokens;

    let add_bar = row![
        text_input(
            t(
                lang,
                "URL или путь к картинке / GIF (PNG, JPG, WebP, GIF до 10 МБ)...",
                "Image / GIF URL or local file path (PNG, JPG, WebP, GIF up to 10 MB)...",
            ),
            &state.media_input,
        )
        .on_input(Message::MediaInputChanged)
        .on_submit(Message::AddMediaSubmit)
        .padding([8, 12])
        .size(12)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(if state.media_loading {
                t(lang, "Загрузка…", "Loading…")
            } else {
                t(lang, "Добавить", "Add media")
            })
            .size(12)
            .font(typo::medium()),
        )
        .padding([8, 14])
        .style(theme::hero_primary_pill)
        .on_press_maybe((!state.media_loading).then_some(Message::AddMediaSubmit)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut content = column![
        studio_heading(t(lang, "Медиатека оформления", "Appearance Media Library")),
        add_bar,
    ]
    .spacing(10)
    .width(Length::Fill);

    if state.media_library.items.is_empty() {
        content = content.push(
            text(t(
                lang,
                "Добавьте картинку или GIF, затем нажмите на карточку, чтобы назначить её на фон, обложку, визуализатор, частицы или курсор.",
                "Add an image or GIF, then click any card to assign it to background, cover art, visualizer, particles, or cursor.",
            ))
            .size(12)
            .color(tk.muted),
        );
    } else {
        let mut grid = column![].spacing(10).width(Length::Fill);
        for chunk in state.media_library.items.chunks(4) {
            let mut r = row![].spacing(10).width(Length::Fill);
            for item in chunk {
                let menu_open = state.media_menu_open_id.as_deref() == Some(item.id.as_str());
                let preview_el: Element<'_, Message> =
                    if let Some(asset) = state.decoded_media.get(&item.id) {
                        image(asset.preview_handle.clone())
                            .width(Length::Fill)
                            .height(Length::Fixed(86.0))
                            .content_fit(ContentFit::Cover)
                            .border_radius(8.0)
                            .into()
                    } else {
                        container(icons::music_note(22.0, tk.subtle))
                            .width(Length::Fill)
                            .height(Length::Fixed(86.0))
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center)
                            .style(theme::subtle_surface_strip)
                            .into()
                    };

                let badge_txt = if item.is_gif { "GIF" } else { "IMG" };
                let card_btn = button(
                    column![
                        preview_el,
                        row![
                            text(item.label.clone())
                                .size(11.5)
                                .font(typo::medium())
                                .color(tk.text)
                                .width(Length::Fill),
                            text(badge_txt)
                                .size(9.5)
                                .font(typo::FONT_MONO)
                                .color(tk.subtle),
                        ]
                        .spacing(6)
                        .align_y(Vertical::Center),
                    ]
                    .spacing(6),
                )
                .padding(8)
                .width(Length::Fill)
                .style(theme::customization_option_card(
                    menu_open,
                    tk.accent,
                    state.config.appearance.corner_style,
                ))
                .on_press(Message::ToggleMediaItemMenu(item.id.clone()));

                let mut slot_col = column![card_btn].spacing(6).width(Length::FillPortion(1));

                if menu_open {
                    let mut menu_buttons = column![].spacing(4).width(Length::Fill);
                    for slot in MediaSlot::ALL {
                        let assigned_here = state
                            .media_library
                            .assignments
                            .get(&slot)
                            .map(String::as_str)
                            == Some(item.id.as_str());
                        menu_buttons = menu_buttons.push(
                            button(
                                row![
                                    text(slot.label(lang))
                                        .size(11)
                                        .font(if assigned_here {
                                            typo::semibold()
                                        } else {
                                            typo::regular()
                                        })
                                        .width(Length::Fill),
                                    if assigned_here {
                                        text("✓").size(11)
                                    } else {
                                        text("").size(11)
                                    },
                                ]
                                .align_y(Vertical::Center),
                            )
                            .padding([5, 8])
                            .width(Length::Fill)
                            .style(if assigned_here {
                                theme::hero_primary_pill
                                    as fn(&iced::Theme, button::Status) -> button::Style
                            } else {
                                theme::ghost_button
                                    as fn(&iced::Theme, button::Status) -> button::Style
                            })
                            .on_press(Message::AssignMediaToSlot {
                                item_id: item.id.clone(),
                                slot,
                            }),
                        );
                    }
                    menu_buttons = menu_buttons.push(
                        button(
                            text(t(lang, "Удалить файл", "Delete media"))
                                .size(11)
                                .font(typo::medium())
                                .color(tk.danger),
                        )
                        .padding([5, 8])
                        .width(Length::Fill)
                        .style(theme::ghost_button)
                        .on_press(Message::DeleteMediaItem(item.id.clone())),
                    );
                    slot_col = slot_col.push(
                        container(menu_buttons)
                            .padding(6)
                            .width(Length::Fill)
                            .style(theme::subtle_surface_strip),
                    );
                }

                r = r.push(slot_col);
            }
            for _ in chunk.len()..4 {
                r = r.push(space::horizontal().width(Length::FillPortion(1)));
            }
            grid = grid.push(r);
        }
        content = content.push(grid);
    }

    // Active assignments summary with 1-click remove buttons
    if !state.media_library.assignments.is_empty() {
        let mut active_list = column![
            text(t(lang, "Текущие назначения", "Active assignments"))
                .size(11.5)
                .font(typo::semibold())
                .color(tk.subtle),
        ]
        .spacing(6)
        .width(Length::Fill);

        for slot in MediaSlot::ALL {
            if let Some(item) = state.media_library.item_for_slot(slot) {
                active_list = active_list.push(
                    container(
                        row![
                            text(slot.slot_name(lang))
                                .size(12)
                                .font(typo::semibold())
                                .color(tk.text)
                                .width(Length::Fixed(116.0)),
                            text(item.label.clone())
                                .size(12)
                                .color(tk.muted)
                                .width(Length::Fill),
                            button(
                                row![
                                    icons::x(11.0, tk.danger),
                                    text(t(lang, "Убрать", "Clear")).size(11).color(tk.danger),
                                ]
                                .spacing(4)
                                .align_y(Vertical::Center),
                            )
                            .padding([4, 10])
                            .style(theme::ghost_button)
                            .on_press(Message::ClearMediaSlot(slot)),
                        ]
                        .spacing(8)
                        .align_y(Vertical::Center),
                    )
                    .padding([6, 10])
                    .width(Length::Fill)
                    .style(theme::subtle_surface_strip),
                );
            }
        }
        content = content.push(active_list);
    }

    content.into()
}

// ============================================================================
// 4. Appearance Presets (Selective Capture / Export / Untrusted Import)
// ============================================================================

fn presets_section(
    state: &AppState,
    lang: crate::storage::config::Language,
) -> Element<'_, Message> {
    let tk = state.tokens;
    let sec = state.preset_sections;

    let section_toggles = [
        ("theme", sec.theme),
        ("bg", sec.background_and_glass),
        ("font", sec.font),
        ("layout", sec.layout),
        ("player", sec.player),
        ("effects", sec.effects),
    ];

    let mut chips_row = row![].spacing(6).align_y(Vertical::Center);
    for (key, enabled) in section_toggles {
        let lbl = preset_section_label(key, lang);
        chips_row = chips_row.push(
            button(
                text(if enabled {
                    format!("✓ {lbl}")
                } else {
                    lbl.to_owned()
                })
                .size(11)
                .font(if enabled {
                    typo::semibold()
                } else {
                    typo::regular()
                }),
            )
            .padding([5, 10])
            .style(if enabled {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::TogglePresetSection(key)),
        );
    }

    let save_row = row![
        text_input(
            t(lang, "Название пресета...", "Preset name..."),
            &state.preset_name_input,
        )
        .on_input(Message::PresetNameChanged)
        .on_submit(Message::SavePresetSubmit)
        .padding([8, 12])
        .size(12)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(t(lang, "Сохранить", "Save"))
                .size(12)
                .font(typo::medium()),
        )
        .padding([8, 14])
        .style(theme::hero_primary_pill)
        .on_press(Message::SavePresetSubmit),
        button(
            text(t(lang, "Экспорт .json", "Export .json"))
                .size(12)
                .font(typo::medium()),
        )
        .padding([8, 14])
        .style(theme::glass_pill_button)
        .on_press(Message::ExportPresetSubmit),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let import_row = row![
        text_input(
            t(
                lang,
                "Путь к файлу пресета (.json) для импорта...",
                "Path to preset file (.json) to import...",
            ),
            &state.preset_import_path_input,
        )
        .on_input(Message::PresetImportPathChanged)
        .on_submit(Message::ImportPresetSubmit)
        .padding([8, 12])
        .size(12)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(t(lang, "Импорт", "Import"))
                .size(12)
                .font(typo::medium()),
        )
        .padding([8, 14])
        .style(theme::glass_pill_button)
        .on_press(Message::ImportPresetSubmit),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut col = column![
        studio_heading(t(lang, "Пресеты оформления", "Appearance Presets")),
        text(t(
            lang,
            "Выберите разделы, которые войдут в пресет:",
            "Choose which sections to include in the preset:",
        ))
        .size(11.5)
        .color(tk.muted),
        chips_row,
        save_row,
        import_row,
    ]
    .spacing(10)
    .width(Length::Fill);

    if !state.saved_presets.is_empty() {
        let mut list = column![].spacing(6).width(Length::Fill);
        for (idx, (_path, preset)) in state.saved_presets.iter().enumerate() {
            list = list.push(
                container(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(8.0))
                            .height(Length::Fixed(8.0))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(tk.accent)),
                                border: Border {
                                    radius: radius::PILL.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                        text(preset.name.clone())
                            .size(12.5)
                            .font(typo::medium())
                            .color(tk.text)
                            .width(Length::Fill),
                        text(preset.appearance.theme.label(lang))
                            .size(11)
                            .color(tk.subtle),
                        button(
                            text(t(lang, "Применить", "Apply"))
                                .size(11.5)
                                .font(typo::medium()),
                        )
                        .padding([5, 12])
                        .style(theme::glass_pill_button)
                        .on_press(Message::ApplySavedPreset(idx)),
                        button(icons::x(12.0, Color::from_rgb(0.94, 0.46, 0.46)))
                            .padding([5, 8])
                            .style(theme::ghost_button)
                            .on_press(Message::DeleteSavedPreset(idx)),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                )
                .padding([7, 10])
                .width(Length::Fill)
                .style(theme::subtle_surface_strip),
            );
        }
        col = col.push(list);
    }

    col.into()
}
