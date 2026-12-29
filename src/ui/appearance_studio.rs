use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, image, row, rule, slider, space, text_input};
use iced::{Background, Border, ContentFit, Element, Length, Padding};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, layout, radius, typo};
use crate::storage::config::{BackgroundMode, Language, ParticleMode};
use crate::storage::media_library::MediaSlot;
use crate::storage::presets::section_label as preset_section_label;
use crate::ui::animated_controls::{animated_collapse, animated_toggle};
use crate::ui::icons;
use crate::ui::smooth_scroll::motion_text as text;

/// Dotify-inspired **«Кастом»** page (`Снимок экрана 174333.png`):
/// - Card 1: 5 clean slot rows (`Фон`, `Обложка`, `Визуализатор`, `Курсор`, `Частицы`) with
///   1-click `+` picker (native file dialog or existing media) + inline fine-tuning controls
/// - Card 2: `Ваши файлы` (clean centered empty state with `↑ Файл` + `🔗 Ссылка`, or 4-col grid)
/// - Card 3: `Пресеты` (clean centered empty state with `+ Сохранить` + `↓ Импорт`, or saved list).
pub fn custom_page(state: &AppState) -> Element<'_, Message> {
    let lang = state.lang();
    let tk = state.tokens;
    let app = &state.config.appearance;

    // ------------------------------------------------------------------------
    // 1. Five Media Customization Slots (Dotify `Кастом` top card)
    // ------------------------------------------------------------------------
    let mut slots_col = column![].spacing(4).width(Length::Fill);
    let slot_specs: [(MediaSlot, &str, &str, &str, &str); 5] = [
        (
            MediaSlot::Background,
            "Фон",
            "Background",
            "Картинка, GIF или видео за всем окном",
            "Image, GIF, or video behind the window",
        ),
        (
            MediaSlot::Cover,
            "Обложка",
            "Cover art",
            "Вместо обложек треков",
            "Replaces track cover artwork",
        ),
        (
            MediaSlot::Visualizer,
            "Визуализатор",
            "Visualizer",
            "На обложке, пока играет музыка",
            "Animated overlay on cover while playing",
        ),
        (
            MediaSlot::Cursor,
            "Курсор",
            "Cursor",
            "Вместо указателя мыши",
            "Replaces the mouse pointer inside Sona",
        ),
        (
            MediaSlot::Particles,
            "Частицы",
            "Particles",
            "Поверх окна (дождь, снег, пыль или свой спрайт)",
            "Ambient overlay (rain, snow, dust, or custom sprite)",
        ),
    ];

    for (idx, (slot, ru_title, en_title, ru_sub, en_sub)) in slot_specs.into_iter().enumerate() {
        if idx > 0 {
            slots_col = slots_col.push(rule::horizontal(1).style(theme::hairline_rule));
        }

        let assigned = state.media_library.item_for_slot(slot);
        let picker_open = state.custom_slot_picker == Some(slot);

        let icon_box: Element<'_, Message> = if let Some(item) = assigned
            && let Some(asset) = state.decoded_media.get(&item.id)
        {
            container(
                image(asset.preview_handle.clone())
                    .width(Length::Fixed(42.0))
                    .height(Length::Fixed(42.0))
                    .content_fit(ContentFit::Cover)
                    .border_radius(10.0),
            )
            .width(Length::Fixed(42.0))
            .height(Length::Fixed(42.0))
            .into()
        } else {
            let slot_icon: Element<'_, Message> = match slot {
                MediaSlot::Background => icons::picture_in_picture(18.0, tk.muted).into(),
                MediaSlot::Cover => icons::disc(18.0, tk.muted).into(),
                MediaSlot::Visualizer => icons::waveform(18.0, tk.muted).into(),
                MediaSlot::Cursor => icons::send(17.0, tk.muted).into(),
                MediaSlot::Particles => icons::sliders_h(18.0, tk.muted).into(),
            };
            container(slot_icon)
                .width(Length::Fixed(42.0))
                .height(Length::Fixed(42.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(tk.raised)),
                    border: Border {
                        color: tk.border,
                        width: layout::HAIRLINE,
                        radius: 10.0.into(),
                    },
                    ..Default::default()
                })
                .into()
        };

        let subtitle_text = if let Some(item) = assigned {
            format!("{} · {}", item.label, item.kind_badge())
        } else {
            t(lang, ru_sub, en_sub).to_owned()
        };

        // 1-click `+`: if library already has items, toggle inline picker; if empty, jump straight
        // to the native OS file picker and auto-assign to this slot!
        let add_msg = if state.media_library.items.is_empty() && !picker_open {
            Message::BrowseMediaFile(Some(slot))
        } else {
            Message::ToggleCustomSlotPicker(slot)
        };

        let mut right_actions = row![].spacing(6).align_y(Vertical::Center);
        if assigned.is_some() {
            right_actions = right_actions.push(
                button(icons::x(14.0, tk.danger))
                    .padding(7)
                    .style(theme::ghost_button)
                    .on_press(Message::ClearMediaSlot(slot)),
            );
        }
        right_actions = right_actions.push(
            button(if picker_open {
                icons::x(16.0, tk.text)
            } else {
                icons::plus(16.0, tk.muted)
            })
            .padding(7)
            .style(theme::ghost_button)
            .on_press(add_msg),
        );

        let slot_row = row![
            icon_box,
            column![
                text(t(lang, ru_title, en_title))
                    .size(13.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(subtitle_text).size(11.5).color(if assigned.is_some() {
                    tk.text
                } else {
                    tk.muted
                }),
            ]
            .spacing(2)
            .width(Length::Fill),
            right_actions,
        ]
        .spacing(12)
        .padding([8, 4])
        .align_y(Vertical::Center);

        let picker_t = if app.reduce_animations {
            if picker_open { 1.0 } else { 0.0 }
        } else {
            state.anim.custom_slot_picker_anim[slot.index()].interpolate(
                0.0_f32,
                1.0_f32,
                state.anim.now,
            )
        };

        // Inline slot picker when expanded (smooth animated unfold)
        let picker_drawer: Element<'_, Message> = if picker_t > 0.01 {
            let mut picker_col = column![].spacing(8).width(Length::Fill);
            let mut quick_bar = row![
                button(
                    row![
                        icons::download(13.0, tk.on_accent),
                        text(t(lang, "Выбрать файл с ПК", "Pick from computer"))
                            .size(11.5)
                            .font(typo::semibold()),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([6, 12])
                .style(theme::hero_primary_pill)
                .on_press(Message::BrowseMediaFile(Some(slot))),
                button(
                    row![
                        icons::link_2(13.0, tk.text),
                        text(t(lang, "По ссылке (URL)", "From URL"))
                            .size(11.5)
                            .font(typo::medium()),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([6, 12])
                .style(theme::glass_pill_button)
                .on_press(Message::ToggleCustomUrlInput),
            ]
            .spacing(8)
            .align_y(Vertical::Center);

            if assigned.is_some() {
                quick_bar = quick_bar.push(space::horizontal()).push(
                    button(
                        text(t(lang, "Очистить слот", "Clear slot"))
                            .size(11.5)
                            .color(tk.danger),
                    )
                    .padding([6, 10])
                    .style(theme::ghost_button)
                    .on_press(Message::ClearMediaSlot(slot)),
                );
            }
            picker_col = picker_col.push(quick_bar);

            let compatible_items: Vec<_> = state
                .media_library
                .items
                .iter()
                .filter(|item| slot == MediaSlot::Background || !item.is_video)
                .take(6)
                .collect();
            if !compatible_items.is_empty() {
                let mut thumbs = row![].spacing(8).align_y(Vertical::Center);
                for item in compatible_items {
                    let is_here = assigned.is_some_and(|a| a.id == item.id);
                    let thumb: Element<'_, Message> =
                        if let Some(asset) = state.decoded_media.get(&item.id) {
                            image(asset.preview_handle.clone())
                                .width(Length::Fixed(52.0))
                                .height(Length::Fixed(52.0))
                                .content_fit(ContentFit::Cover)
                                .border_radius(8.0)
                                .into()
                        } else {
                            container(icons::music_note(16.0, tk.subtle))
                                .width(Length::Fixed(52.0))
                                .height(Length::Fixed(52.0))
                                .align_x(Horizontal::Center)
                                .align_y(Vertical::Center)
                                .style(theme::subtle_surface_strip)
                                .into()
                        };
                    thumbs = thumbs.push(
                        button(thumb)
                            .padding(3)
                            .style(theme::customization_option_card(
                                is_here,
                                tk.accent,
                                app.corner_style,
                            ))
                            .on_press(Message::AssignMediaToSlot {
                                item_id: item.id.clone(),
                                slot,
                            }),
                    );
                }
                picker_col = picker_col.push(thumbs);
            }

            let card_box = container(picker_col)
                .padding(12)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(tk.raised)),
                    border: Border {
                        color: tk.border,
                        width: layout::HAIRLINE,
                        radius: 12.0.into(),
                    },
                    ..Default::default()
                });
            animated_collapse(
                picker_t,
                132.0,
                container(card_box)
                    .padding(Padding {
                        top: 4.0,
                        right: 0.0,
                        bottom: 4.0,
                        left: 0.0,
                    })
                    .width(Length::Fill),
            )
        } else {
            animated_collapse(0.0, 132.0, space::horizontal())
        };

        let mut slot_group = column![slot_row, picker_drawer]
            .spacing(0)
            .width(Length::Fill);

        // Inline background fine-tuning directly beneath the Фон slot (smooth animated unfold)
        if slot == MediaSlot::Background {
            let bg_visible = assigned.is_some() || app.background_mode != BackgroundMode::Solid;
            let bg_t = if app.reduce_animations {
                if bg_visible { 1.0 } else { 0.0 }
            } else {
                state
                    .anim
                    .bg_controls
                    .interpolate(0.0_f32, 1.0_f32, state.anim.now)
            };
            let bg_drawer: Element<'_, Message> = if bg_t > 0.01 {
                let mut bg_modes = row![].spacing(6).align_y(Vertical::Center);
                for bm in BackgroundMode::ALL {
                    let active = app.background_mode == bm;
                    bg_modes = bg_modes.push(
                        button(text(bm.label(lang)).size(11).font(if active {
                            typo::semibold()
                        } else {
                            typo::regular()
                        }))
                        .padding([5, 11])
                        .style(if active {
                            theme::hero_primary_pill
                                as fn(&iced::Theme, button::Status) -> button::Style
                        } else {
                            theme::glass_pill_button
                                as fn(&iced::Theme, button::Status) -> button::Style
                        })
                        .on_press(Message::SelectBackgroundMode(bm)),
                    );
                }
                let bg_controls = container(
                    column![
                        row![
                            text(t(lang, "Режим фона", "Background mode"))
                                .size(12)
                                .color(tk.muted)
                                .width(Length::Fill),
                            bg_modes,
                        ]
                        .align_y(Vertical::Center),
                        row![
                            text(t(lang, "Затемнение", "Dimming"))
                                .size(12)
                                .color(tk.muted)
                                .width(Length::Fixed(104.0)),
                            slider(
                                0.0..=0.90_f32,
                                app.background_dim,
                                Message::SetBackgroundDim
                            )
                            .step(0.02_f32)
                            .width(Length::Fill)
                            .style(theme::capsule_slider),
                            text(format!("{}%", (app.background_dim * 100.0).round() as u32))
                                .size(11)
                                .font(typo::FONT_MONO)
                                .color(tk.subtle)
                                .width(Length::Fixed(38.0)),
                        ]
                        .spacing(10)
                        .align_y(Vertical::Center),
                        row![
                            text(t(lang, "Размытие", "Blur"))
                                .size(12)
                                .color(tk.muted)
                                .width(Length::Fixed(104.0)),
                            slider(
                                0.0..=32.0_f32,
                                app.background_blur,
                                Message::SetBackgroundBlur
                            )
                            .step(1.0_f32)
                            .width(Length::Fill)
                            .style(theme::capsule_slider),
                            text(format!("{} px", app.background_blur.round() as u32))
                                .size(11)
                                .font(typo::FONT_MONO)
                                .color(tk.subtle)
                                .width(Length::Fixed(38.0)),
                        ]
                        .spacing(10)
                        .align_y(Vertical::Center),
                    ]
                    .spacing(8),
                )
                .padding([10, 12])
                .width(Length::Fill)
                .style(theme::subtle_surface_strip);
                animated_collapse(
                    bg_t,
                    124.0,
                    container(bg_controls)
                        .padding(Padding {
                            top: 4.0,
                            right: 0.0,
                            bottom: 4.0,
                            left: 0.0,
                        })
                        .width(Length::Fill),
                )
            } else {
                animated_collapse(0.0, 124.0, space::horizontal())
            };
            slot_group = slot_group.push(bg_drawer);
        }

        // Inline particle mode & controls right under Частицы
        if slot == MediaSlot::Particles {
            let mut p_pills = row![].spacing(6).align_y(Vertical::Center);
            for pm in ParticleMode::ALL {
                let active = app.particle_mode == pm;
                p_pills = p_pills.push(
                    button(text(pm.label(lang)).size(11).font(if active {
                        typo::semibold()
                    } else {
                        typo::regular()
                    }))
                    .padding([5, 11])
                    .style(if active {
                        theme::hero_primary_pill
                            as fn(&iced::Theme, button::Status) -> button::Style
                    } else {
                        theme::glass_pill_button
                            as fn(&iced::Theme, button::Status) -> button::Style
                    })
                    .on_press(Message::SelectParticleMode(pm)),
                );
            }
            let p_t = if app.reduce_animations {
                if app.particle_mode != ParticleMode::Off {
                    1.0
                } else {
                    0.0
                }
            } else {
                state
                    .anim
                    .particle_controls
                    .interpolate(0.0_f32, 1.0_f32, state.anim.now)
            };
            let p_extra: Element<'_, Message> = if p_t > 0.01 {
                animated_collapse(
                    p_t,
                    68.0,
                    column![
                        space::vertical().height(Length::Fixed(8.0)),
                        row![
                            text(t(lang, "Плотность", "Density"))
                                .size(12)
                                .color(tk.muted)
                                .width(Length::Fixed(104.0)),
                            slider(
                                0.15..=1.0_f32,
                                app.particle_density,
                                Message::SetParticleDensity
                            )
                            .step(0.05_f32)
                            .width(Length::Fill)
                            .style(theme::capsule_slider),
                            text(format!(
                                "{}%",
                                (app.particle_density * 100.0).round() as u32
                            ))
                            .size(11)
                            .font(typo::FONT_MONO)
                            .color(tk.subtle)
                            .width(Length::Fixed(38.0)),
                        ]
                        .spacing(10)
                        .align_y(Vertical::Center),
                        space::vertical().height(Length::Fixed(8.0)),
                        row![
                            text(t(lang, "Параллакс от курсора", "Cursor parallax"))
                                .size(12)
                                .color(tk.muted)
                                .width(Length::Fill),
                            animated_toggle(
                                state.anim.toggles.particle_parallax,
                                app.particle_parallax,
                                18.0,
                                Message::ToggleParticleParallax,
                            ),
                        ]
                        .align_y(Vertical::Center),
                    ]
                    .spacing(0)
                    .width(Length::Fill),
                )
            } else {
                animated_collapse(0.0, 68.0, space::horizontal())
            };

            let p_col = column![
                row![
                    text(t(lang, "Эффект частиц", "Particle effect"))
                        .size(12)
                        .color(tk.muted)
                        .width(Length::Fill),
                    p_pills,
                ]
                .align_y(Vertical::Center),
                p_extra,
            ]
            .spacing(0);

            slot_group = slot_group.push(
                container(
                    container(p_col)
                        .padding([10, 12])
                        .width(Length::Fill)
                        .style(theme::subtle_surface_strip),
                )
                .padding(Padding {
                    top: 4.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                })
                .width(Length::Fill),
            );
        }

        slots_col = slots_col.push(slot_group);
    }

    let slots_card = surface_card(slots_col.into());

    // ------------------------------------------------------------------------
    // 2. Ваши файлы (Dotify centered empty state OR clean 4-column media grid)
    // ------------------------------------------------------------------------
    let files_section = custom_files_section(state, lang);

    // ------------------------------------------------------------------------
    // 3. Пресеты (Dotify centered empty state OR saved preset cards)
    // ------------------------------------------------------------------------
    let presets_section = custom_presets_section(state, lang);

    column![slots_card, files_section, presets_section]
        .spacing(18)
        .width(Length::Fill)
        .into()
}

fn custom_files_section(state: &AppState, lang: Language) -> Element<'_, Message> {
    let tk = state.tokens;
    let url_t = if state.config.appearance.reduce_animations {
        if state.custom_url_open { 1.0 } else { 0.0 }
    } else {
        state
            .anim
            .custom_url
            .interpolate(0.0_f32, 1.0_f32, state.anim.now)
    };

    let url_drawer: Element<'_, Message> = if url_t > 0.01 {
        let url_bar = row![
            text_input(
                t(
                    lang,
                    "Прямая ссылка на картинку / GIF / видео или путь к файлу...",
                    "Direct image / GIF / video URL or local file path...",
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
                    t(lang, "Добавить", "Add")
                })
                .size(12)
                .font(typo::semibold()),
            )
            .padding([8, 14])
            .style(theme::hero_primary_pill)
            .on_press_maybe((!state.media_loading).then_some(Message::AddMediaSubmit)),
            button(icons::x(14.0, tk.muted))
                .padding(7)
                .style(theme::ghost_button)
                .on_press(Message::ToggleCustomUrlInput),
        ]
        .spacing(8)
        .align_y(Vertical::Center);
        animated_collapse(
            url_t,
            52.0,
            container(url_bar)
                .padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 12.0,
                    left: 0.0,
                })
                .width(Length::Fill),
        )
    } else {
        animated_collapse(0.0, 52.0, space::horizontal())
    };

    let mut body = column![url_drawer].spacing(0).width(Length::Fill);

    if state.media_library.items.is_empty() {
        let empty = container(
            column![
                text(t(lang, "Файлов пока нет", "No files yet"))
                    .size(14.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(t(
                    lang,
                    "Загрузите картинку, GIF или видео (MP4, WebM, MOV, MKV) с ПК, перетащите в окно или вставьте ссылку",
                    "Upload an image, GIF, or video (MP4, WebM, MOV, MKV) from your PC, drop onto the window, or paste a link",
                ))
                .size(12)
                .color(tk.muted),
                row![
                    button(
                        row![
                            icons::download(14.0, tk.text),
                            text(t(lang, "Файл", "File"))
                                .size(12.5)
                                .font(typo::medium()),
                        ]
                        .spacing(7)
                        .align_y(Vertical::Center),
                    )
                    .padding([8, 16])
                    .style(theme::glass_pill_button)
                    .on_press_maybe(
                        (!state.media_loading).then_some(Message::BrowseMediaFile(None))
                    ),
                    button(
                        row![
                            icons::link_2(14.0, tk.text),
                            text(t(lang, "Ссылка", "Link"))
                                .size(12.5)
                                .font(typo::medium()),
                        ]
                        .spacing(7)
                        .align_y(Vertical::Center),
                    )
                    .padding([8, 16])
                    .style(theme::glass_pill_button)
                    .on_press(Message::ToggleCustomUrlInput),
                ]
                .spacing(10)
                .padding(Padding {
                    top: 6.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            ]
            .spacing(6)
            .align_x(Horizontal::Center),
        )
        .padding([24, 12])
        .width(Length::Fill)
        .align_x(Horizontal::Center);
        body = body.push(empty);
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

                let badge_txt = item.kind_badge();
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
                        if item.is_video && slot != MediaSlot::Background {
                            continue;
                        }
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
                            text(t(lang, "Удалить файл", "Delete file"))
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
        body = body.push(grid);
    }

    let mut header = row![
        text(t(lang, "Ваши файлы", "Your files"))
            .size(12.5)
            .font(typo::semibold())
            .color(tk.subtle),
        space::horizontal(),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    if !state.media_library.items.is_empty() {
        header = header
            .push(
                button(
                    row![
                        icons::download(12.0, tk.text),
                        text(t(lang, "Файл", "File"))
                            .size(11.5)
                            .font(typo::medium()),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([5, 11])
                .style(theme::glass_pill_button)
                .on_press_maybe((!state.media_loading).then_some(Message::BrowseMediaFile(None))),
            )
            .push(
                button(
                    row![
                        icons::link_2(12.0, tk.text),
                        text(t(lang, "Ссылка", "Link"))
                            .size(11.5)
                            .font(typo::medium()),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([5, 11])
                .style(theme::glass_pill_button)
                .on_press(Message::ToggleCustomUrlInput),
            );
    }

    column![header, surface_card(body.into())]
        .spacing(8)
        .width(Length::Fill)
        .into()
}

fn custom_presets_section(state: &AppState, lang: Language) -> Element<'_, Message> {
    let tk = state.tokens;
    let sec = state.preset_sections;
    let save_t = if state.config.appearance.reduce_animations {
        if state.preset_save_open { 1.0 } else { 0.0 }
    } else {
        state
            .anim
            .preset_save
            .interpolate(0.0_f32, 1.0_f32, state.anim.now)
    };

    let save_drawer: Element<'_, Message> = if save_t > 0.01 {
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
                    .font(typo::semibold()),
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
            .on_press(Message::BrowseExportPresetFile),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        let save_box = container(
            column![
                text(t(
                    lang,
                    "Какие разделы сохранить в пресет:",
                    "Sections to include in the preset:",
                ))
                .size(11.5)
                .color(tk.muted),
                chips_row,
                save_row,
            ]
            .spacing(10),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::subtle_surface_strip);

        animated_collapse(
            save_t,
            142.0,
            container(save_box)
                .padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 12.0,
                    left: 0.0,
                })
                .width(Length::Fill),
        )
    } else {
        animated_collapse(0.0, 142.0, space::horizontal())
    };

    let mut body = column![save_drawer].spacing(0).width(Length::Fill);

    if state.saved_presets.is_empty() && !state.preset_save_open {
        let empty = container(
            column![
                text(t(lang, "Пресетов пока нет", "No presets yet"))
                    .size(14.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(t(
                    lang,
                    "Пресет запоминает тему, вид и всё, что стоит в слотах",
                    "A preset saves your theme, layout, and everything in your slots",
                ))
                .size(12)
                .color(tk.muted),
                row![
                    button(
                        row![
                            icons::plus(14.0, tk.text),
                            text(t(lang, "Сохранить", "Save"))
                                .size(12.5)
                                .font(typo::medium()),
                        ]
                        .spacing(7)
                        .align_y(Vertical::Center),
                    )
                    .padding([8, 16])
                    .style(theme::glass_pill_button)
                    .on_press(Message::TogglePresetSavePanel),
                    button(
                        row![
                            icons::download(14.0, tk.text),
                            text(t(lang, "Импорт", "Import"))
                                .size(12.5)
                                .font(typo::medium()),
                        ]
                        .spacing(7)
                        .align_y(Vertical::Center),
                    )
                    .padding([8, 16])
                    .style(theme::glass_pill_button)
                    .on_press(Message::BrowseImportPresetFile),
                ]
                .spacing(10)
                .padding(Padding {
                    top: 6.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            ]
            .spacing(6)
            .align_x(Horizontal::Center),
        )
        .padding([24, 12])
        .width(Length::Fill)
        .align_x(Horizontal::Center);
        body = body.push(empty);
    } else if !state.saved_presets.is_empty() {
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
                        button(icons::x(12.0, tk.danger))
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
        body = body.push(list);
    }

    let mut header = row![
        text(t(lang, "Пресеты", "Presets"))
            .size(12.5)
            .font(typo::semibold())
            .color(tk.subtle),
        space::horizontal(),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    if !state.saved_presets.is_empty() || state.preset_save_open {
        header = header
            .push(
                button(
                    row![
                        icons::plus(12.0, tk.text),
                        text(if state.preset_save_open {
                            t(lang, "Скрыть", "Hide")
                        } else {
                            t(lang, "Сохранить", "Save")
                        })
                        .size(11.5)
                        .font(typo::medium()),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([5, 11])
                .style(theme::glass_pill_button)
                .on_press(Message::TogglePresetSavePanel),
            )
            .push(
                button(
                    row![
                        icons::download(12.0, tk.text),
                        text(t(lang, "Импорт", "Import"))
                            .size(11.5)
                            .font(typo::medium()),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([5, 11])
                .style(theme::glass_pill_button)
                .on_press(Message::BrowseImportPresetFile),
            );
    }

    column![header, surface_card(body.into())]
        .spacing(8)
        .width(Length::Fill)
        .into()
}

// ============================================================================
// Reusable Dotify-Style Custom Theme Editor Card (used inside Settings -> Вид)
// ============================================================================

pub fn custom_theme_card(state: &AppState) -> Element<'_, Message> {
    let lang = state.lang();
    let tk = state.tokens;
    let ct = &state.config.appearance.custom_theme;
    let is_custom_active = state.config.appearance.theme
        == crate::storage::config::ThemePreset::Custom
        && !state.config.appearance.cover_adaptive_theme;

    let contrast = theme::contrast_ratio(theme::rgb_u8(ct.text), theme::rgb_u8(ct.background));
    let contrast_label = if contrast >= 4.5 {
        format!("WCAG AA {:.1}:1 ✓", contrast)
    } else if lang.is_en() {
        format!("Raw {:.1}:1 (auto-lifted ≥4.5:1)", contrast)
    } else {
        format!("Исх. {:.1}:1 (авто-подъём ≥4.5:1)", contrast)
    };

    let header = row![
        column![
            text(t(lang, "Своя тема", "Custom theme"))
                .size(13)
                .font(typo::semibold())
                .color(tk.text),
            text(contrast_label)
                .size(11)
                .font(typo::FONT_MONO)
                .color(if contrast >= 4.5 {
                    tk.success
                } else {
                    tk.warning
                }),
        ]
        .spacing(2)
        .width(Length::Fill),
        button(
            text(if state.custom_theme_open {
                t(lang, "Скрыть цвета", "Hide editor")
            } else if is_custom_active {
                t(lang, "Настроить (активна)", "Edit (active)")
            } else {
                t(lang, "Настроить цвета", "Customize colors")
            })
            .size(11.5)
            .font(typo::medium()),
        )
        .padding([6, 13])
        .style(if is_custom_active {
            theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
        } else {
            theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
        })
        .on_press(Message::ToggleCustomThemeEditor),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let editor_t = if state.config.appearance.reduce_animations {
        if state.custom_theme_open { 1.0 } else { 0.0 }
    } else {
        state
            .anim
            .custom_theme
            .interpolate(0.0_f32, 1.0_f32, state.anim.now)
    };

    let editor_drawer: Element<'_, Message> = if editor_t > 0.01 {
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
        .padding(12)
        .width(Length::Fill)
        .style(theme::subtle_surface_strip);

        animated_collapse(
            editor_t,
            258.0,
            container(editor)
                .padding(Padding {
                    top: 10.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                })
                .width(Length::Fill),
        )
    } else {
        animated_collapse(0.0, 258.0, space::horizontal())
    };

    column![header, editor_drawer]
        .spacing(0)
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
// Reusable Dotify-Style `Aa` Typography & Font Picker Card (`174210.png`)
// ============================================================================

pub fn fonts_card(state: &AppState) -> Element<'_, Message> {
    let lang = state.lang();
    let tk = state.tokens;
    let active_family = state.config.appearance.font_family.as_str();
    let active_weight = state.config.appearance.font_weight;
    let filter_mode = state.font_filter_mode;

    let builtin = ["Inter", "Nunito", "Pixelify Sans"];
    let preferred_system = [
        "Segoe UI",
        "Arial",
        "Verdana",
        "Tahoma",
        "Georgia",
        "Consolas",
        "Cascadia Mono",
        "Roboto",
    ];

    let mut font_choices: Vec<String> = Vec::new();
    if filter_mode == 0 || filter_mode == 1 {
        for f in builtin {
            font_choices.push(f.to_owned());
        }
    }
    if filter_mode == 0 || filter_mode == 2 {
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
    }
    if !font_choices
        .iter()
        .any(|c| c.eq_ignore_ascii_case(active_family))
    {
        font_choices.push(active_family.to_owned());
    }

    let filter_tabs = [
        (0u8, t(lang, "Все", "All")),
        (1u8, t(lang, "Встроенные", "Built-in")),
        (2u8, t(lang, "Система", "System")),
    ];
    let mut filter_row = row![].spacing(6).align_y(Vertical::Center);
    for (idx, lbl) in filter_tabs {
        let active = filter_mode == idx;
        filter_row = filter_row.push(
            button(text(lbl).size(11.5).font(if active {
                typo::semibold()
            } else {
                typo::medium()
            }))
            .padding([5, 13])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectFontFilter(idx)),
        );
    }
    let rounded_bold_active = active_family.eq_ignore_ascii_case("Nunito") && active_weight == 700;
    filter_row = filter_row
        .push(
            button(
                text(t(lang, "Rounded Bold ★", "Rounded Bold ★"))
                    .size(11.5)
                    .font(iced::Font {
                        family: theme::fonts_mgr::intern_family_name("Nunito"),
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    }),
            )
            .padding([5, 12])
            .style(if rounded_bold_active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectNunitoRoundedBold),
        )
        .push(space::horizontal())
        .push(
            button(
                row![
                    icons::download(12.0, tk.text),
                    text(t(lang, "Свой .ttf / .otf", "Load .ttf / .otf"))
                        .size(11.5)
                        .font(typo::medium()),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([5, 12])
            .style(theme::glass_pill_button)
            .on_press(Message::BrowseFontFile),
        );

    // Dotify `Aa` visual font cards (4 per row)
    let mut cards_grid = column![].spacing(8).width(Length::Fill);
    for chunk in font_choices.chunks(4) {
        let mut r = row![].spacing(8).width(Length::Fill);
        for fam in chunk {
            let active = active_family.eq_ignore_ascii_case(fam);
            let fam_clone = fam.clone();
            let preview_font = iced::Font {
                family: theme::fonts_mgr::intern_family_name(fam),
                weight: if fam.eq_ignore_ascii_case("Nunito") {
                    iced::font::Weight::Bold
                } else {
                    iced::font::Weight::Medium
                },
                ..iced::Font::DEFAULT
            };
            let display_name = if fam.eq_ignore_ascii_case("Inter") {
                t(lang, "Стандартный", "Default").to_owned()
            } else if fam.eq_ignore_ascii_case("Nunito") {
                "Nunito Rounded".to_owned()
            } else {
                fam.clone()
            };
            let card_border = if active { tk.text } else { tk.border };
            let card_bg = if active {
                tk.panel_raised()
            } else {
                theme::with_alpha(tk.background, if tk.glass_enabled { 0.42 } else { 1.0 })
            };
            let cr = theme::active_card_radius().min(14.0);
            r = r.push(
                button(
                    container(
                        column![
                            text("Aa").size(24).font(preview_font).color(if active {
                                tk.text
                            } else {
                                tk.muted
                            }),
                            text(display_name)
                                .size(11)
                                .font(if active {
                                    typo::semibold()
                                } else {
                                    typo::regular()
                                })
                                .color(if active { tk.text } else { tk.subtle }),
                        ]
                        .spacing(6)
                        .align_x(Horizontal::Center)
                        .width(Length::Fill),
                    )
                    .padding([14, 8])
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(card_bg)),
                        border: Border {
                            color: card_border,
                            width: if active { 1.5 } else { layout::HAIRLINE },
                            radius: cr.into(),
                        },
                        ..Default::default()
                    }),
                )
                .padding(0)
                .width(Length::FillPortion(1))
                .style(theme::ghost_button)
                .on_press(Message::SelectFontFamily(fam_clone)),
            );
        }
        for _ in chunk.len()..4 {
            r = r.push(space::horizontal().width(Length::FillPortion(1)));
        }
        cards_grid = cards_grid.push(r);
    }

    // Dotify Font Weight selector (`Авто / 400 / 500 / 600 / 700` — `174210.png`)
    let weights: [(u16, &str); 5] = [
        (0, t(lang, "Авто", "Auto")),
        (400, "400"),
        (500, "500"),
        (600, "600"),
        (700, "700"),
    ];
    let mut weight_row = row![].spacing(6).align_y(Vertical::Center);
    for (w, lbl) in weights {
        let active = active_weight == w;
        weight_row = weight_row.push(
            button(text(lbl).size(11.5).font(if active {
                typo::semibold()
            } else {
                typo::medium()
            }))
            .padding([5, 13])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::SelectFontWeight(w)),
        );
    }

    surface_card(
        column![
            column![
                text(t(lang, "Шрифт", "Font"))
                    .size(13.5)
                    .font(typo::semibold())
                    .color(tk.text),
                text(t(
                    lang,
                    "Встроен Nunito Rounded (округлый аналог SF Pro Rounded) + поддержка своих .ttf / .otf",
                    "Includes Nunito Rounded (SF Pro Rounded style) + custom .ttf / .otf fonts",
                ))
                .size(11.5)
                .color(tk.muted),
            ]
            .spacing(2),
            filter_row,
            cards_grid,
            rule::horizontal(1).style(theme::hairline_rule),
            row![
                column![
                    text(t(lang, "Жирность шрифта", "Font weight"))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(t(
                        lang,
                        "Толщина шрифта по всему интерфейсу (700 = Bold)",
                        "Base typeface weight across the interface (700 = Bold)",
                    ))
                    .size(11.5)
                    .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                weight_row,
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        ]
        .spacing(12)
        .width(Length::Fill)
        .into(),
    )
}

fn surface_card<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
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
