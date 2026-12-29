use std::collections::HashSet;

use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Geometry, Path};
use iced::widget::{
    Image, button, column, container, row, rule, scrollable, space, stack, text, tooltip,
};
use iced::{Background, Border, Color, ContentFit, Element, Length, Padding, Point, Rectangle, Renderer, Theme};

use crate::app::i18n::t;
use crate::app::message::{Message, Route};
use crate::app::state::{AppState, WaveMood};
use crate::app::theme::{self, layout, radius, typo};
use crate::app::update::collect_wave_tracks;
use crate::ui::components::{
    cover_art, loading_dots_indicator, media_card, nover_track_row, truncate_text,
};
use crate::ui::{animations, audio_visualizer, icons};
use crate::ytm::models::{HomeItem, Track};

/// Redesigned Dotify-inspired Home screen preserving every Sona wave & feed feature:
/// - Two-tone bold Hero (`"Из того, что / вам близко"`) with WGSL halftone dot-matrix blob
/// - 4 vertical-strip halftone collage cards (`Для вас`, `Открытия`, `Новые имена`, `Вкус по треку`)
/// - Compact 3-column `«Недавнее»` grid with mini-EQ on the currently playing track
/// - Preserved `Быстрый выбор`, `Дальше в волне`, and additional YouTube Music shelves.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let accent = tk.accent;
    let lang = state.lang();
    let wave_tracks = collect_wave_tracks(state);

    let mut content = column![
        my_wave_hero(state, &wave_tracks, accent),
        collage_cards_row(state, &wave_tracks),
        recent_grid_section(state, accent),
        wave_and_quick_picks_section(state, &wave_tracks, accent),
    ]
    .spacing(28)
    .width(Length::Fill);

    if state.home_loading && state.home_sections.is_empty() {
        content = content.push(
            container(
                row![
                    loading_dots_indicator(state.anim.time, tk.muted, 4.0),
                    text(t(lang, "Загрузка ленты...", "Loading feed..."))
                        .size(13)
                        .color(tk.muted),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .padding([12, 4])
            .width(Length::Fill),
        );
    } else if let Some(err) = &state.home_error {
        content = content.push(
            container(
                row![
                    icons::alert(16.0, tk.danger),
                    column![
                        text(t(
                            lang,
                            "Не удалось загрузить ленту YouTube Music",
                            "Failed to load YouTube Music feed",
                        ))
                        .size(13)
                        .font(typo::semibold())
                        .color(tk.text),
                        text(err.as_str()).size(11).color(tk.muted),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    button(
                        text(t(lang, "Повторить", "Retry"))
                            .size(12)
                            .font(typo::medium()),
                    )
                    .padding([7, 14])
                    .style(theme::glass_pill_button)
                    .on_press(Message::RefreshHome),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .padding([12, 16])
            .width(Length::Fill)
            .style(theme::subtle_surface_strip),
        );
    }

    for section in state.home_sections.iter().skip(2) {
        if section.items.is_empty() {
            continue;
        }
        let has_cards = section
            .items
            .iter()
            .any(|item| matches!(item, HomeItem::Album(_) | HomeItem::Playlist(_)));
        if !has_cards {
            continue;
        }
        let mut cards = row![].spacing(12);
        for item in &section.items {
            match item {
                HomeItem::Album(album) => {
                    cards = cards.push(media_card(
                        album.title.clone(),
                        album.artist_display(),
                        album.best_thumbnail_url(),
                        &state.image_cache,
                        accent,
                        Message::OpenAlbum {
                            id: album.id.clone(),
                            title: album.title.clone(),
                        },
                    ));
                }
                HomeItem::Playlist(pl) => {
                    let sub = pl
                        .author
                        .clone()
                        .unwrap_or_else(|| t(lang, "Плейлист", "Playlist").to_owned());
                    cards = cards.push(media_card(
                        pl.title.clone(),
                        sub,
                        pl.best_thumbnail_url(),
                        &state.image_cache,
                        accent,
                        Message::OpenPlaylist {
                            id: pl.id.clone(),
                            title: pl.title.clone(),
                        },
                    ));
                }
                HomeItem::Track(track) => {
                    cards = cards.push(media_card(
                        track.title.clone(),
                        track.artist_display(),
                        track.best_thumbnail_url(),
                        &state.image_cache,
                        accent,
                        Message::PlayTrack(track.clone()),
                    ));
                }
            }
        }

        content = content.push(
            column![
                text(section.title.as_str())
                    .size(typo::SIZE_SECTION)
                    .font(typo::bold())
                    .color(tk.text_header),
                scrollable(cards)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(4).scroller_width(4),
                    ))
                    .width(Length::Fill),
            ]
            .spacing(12),
        );
    }

    scrollable(
        container(content)
            .padding(Padding {
                top: 12.0,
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

fn my_wave_hero<'a>(
    state: &'a AppState,
    wave_tracks: &[Track],
    accent: Color,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let is_playing = state.player.playback_state.is_playing();

    let wave_bg = animations::wave_mesh_canvas(
        state.anim.wave_phase,
        is_playing,
        state.visualizer.rms_energy,
        accent,
        state.config.appearance.wave_style,
        state.visualizer.spectrum,
    );

    let hero_title: Element<'_, Message> = if lang.is_en() {
        column![
            text("From what's")
                .size(typo::SIZE_HERO)
                .line_height(1.06)
                .font(typo::bold())
                .color(tk.text),
            row![
                text("close ")
                    .size(typo::SIZE_HERO)
                    .line_height(1.06)
                    .font(typo::bold())
                    .color(tk.text),
                text("to you")
                    .size(typo::SIZE_HERO)
                    .line_height(1.06)
                    .font(typo::bold())
                    .color(tk.muted),
            ]
            .spacing(0),
        ]
        .spacing(0)
        .into()
    } else {
        column![
            text("Из того, что")
                .size(typo::SIZE_HERO)
                .line_height(1.06)
                .font(typo::bold())
                .color(tk.text),
            row![
                text("вам ")
                    .size(typo::SIZE_HERO)
                    .line_height(1.06)
                    .font(typo::bold())
                    .color(tk.text),
                text("близко")
                    .size(typo::SIZE_HERO)
                    .line_height(1.06)
                    .font(typo::bold())
                    .color(tk.muted),
            ]
            .spacing(0),
        ]
        .spacing(0)
        .into()
    };

    let subtitle_label = {
        let mut parts = vec![t(lang, "Мой вкус", "My taste").to_owned()];
        if state.wave_mood != WaveMood::All {
            parts.push(state.wave_mood.label_localized(lang).to_owned());
        }
        if state.wave_language != crate::ytm::client::WaveLanguageFilter::Any {
            parts.push(state.wave_language.label(lang).to_owned());
        }
        parts.join(" · ")
    };

    let play_btn_label = if state.playing_wave && is_playing {
        t(lang, "Пауза", "Pause")
    } else {
        t(lang, "Слушать", "Listen")
    };
    let primary_fg = tk.on_accent;
    let play_btn_icon: Element<'_, Message> = if state.playing_wave && is_playing {
        icons::pause(13.0, primary_fg).into()
    } else {
        icons::play(13.0, primary_fg).into()
    };

    let primary_pill = button(
        row![
            play_btn_icon,
            text(play_btn_label)
                .size(13)
                .font(typo::semibold())
                .color(primary_fg),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .padding([11, 24])
    .style(theme::hero_primary_pill)
    .on_press(Message::PlayMyWave);

    let mood_btn = home_tooltip(
        button(
            container(icons::sliders_h(
                15.0,
                if state.wave_config_open {
                    tk.text
                } else {
                    tk.muted
                },
            ))
            .width(Length::Fixed(38.0))
            .height(Length::Fixed(38.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(state.wave_config_open, accent))
        .on_press(Message::ToggleWaveConfig),
        t(lang, "Настроить настроение волны", "Tune wave mood"),
    );

    let add_wave_btn = home_tooltip(
        button(
            container(icons::list_plus(15.0, tk.muted))
                .width(Length::Fixed(38.0))
                .height(Length::Fixed(38.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(false, accent))
        .on_press_maybe((!wave_tracks.is_empty()).then_some(Message::AddWaveToQueue)),
        t(lang, "Добавить волну в очередь", "Add wave to queue"),
    );

    let refresh_btn = home_tooltip(
        button(
            container(icons::refresh_cw(14.0, tk.muted))
                .width(Length::Fixed(38.0))
                .height(Length::Fixed(38.0))
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(false, accent))
        .on_press(Message::RefreshHome),
        t(lang, "Обновить волну", "Refresh wave"),
    );

    let hero_col = column![
        hero_title,
        text(subtitle_label)
            .size(13)
            .font(typo::medium())
            .color(tk.muted),
        row![primary_pill, mood_btn, add_wave_btn, refresh_btn]
            .spacing(10)
            .align_y(Vertical::Center),
    ]
    .spacing(12);

    let foreground = container(hero_col)
        .padding(Padding {
            top: 16.0,
            right: 28.0,
            bottom: 16.0,
            left: 2.0,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Vertical::Center);

    let hero_card = container(stack![wave_bg, foreground])
        .width(Length::Fill)
        .height(Length::Fixed(232.0))
        .style(theme::hero_wave_container(accent));

    if !state.wave_config_open {
        return hero_card.into();
    }

    // Dotify 3×4 "Какое настроение?" tile grid + Track Language filter (`d2_026.png`, Section 4.3)
    let mut mood_grid = column![].spacing(8).width(Length::Fill);
    for chunk in WaveMood::ALL.chunks(4) {
        let mut r = row![].spacing(8).width(Length::Fill);
        for &mood in chunk {
            let active = state.wave_mood == mood;
            let icon_col = if active { tk.on_accent } else { tk.muted };
            let icon_el: Element<'_, Message> = match mood {
                WaveMood::All => icons::waveform(15.0, icon_col).into(),
                WaveMood::Chill => icons::headphones(15.0, icon_col).into(),
                WaveMood::Joy => icons::heart(15.0, icon_col).into(),
                WaveMood::Sleep => icons::music_note(15.0, icon_col).into(),
                WaveMood::Energy => icons::play(15.0, icon_col).into(),
                WaveMood::Night => icons::disc(15.0, icon_col).into(),
                WaveMood::Melancholy => icons::mic_2(15.0, icon_col).into(),
                WaveMood::Rage => icons::alert(15.0, icon_col).into(),
                WaveMood::Focus => icons::sliders(15.0, icon_col).into(),
                WaveMood::Summer => icons::refresh_cw(15.0, icon_col).into(),
                WaveMood::Discovery => icons::search(15.0, icon_col).into(),
                WaveMood::Iceberg => icons::library(15.0, icon_col).into(),
            };
            r = r.push(
                button(
                    row![
                        icon_el,
                        text(mood.label_localized(lang))
                            .size(12.5)
                            .font(if active {
                                typo::semibold()
                            } else {
                                typo::medium()
                            })
                            .color(if active { tk.on_accent } else { tk.text }),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                )
                .padding([10, 12])
                .width(Length::FillPortion(1))
                .style(if active {
                    theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
                } else {
                    theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
                })
                .on_press(Message::WaveMoodSelected(mood)),
            );
        }
        mood_grid = mood_grid.push(r);
    }

    let mut lang_row = row![
        text(t(lang, "Язык треков", "Track language"))
            .size(12)
            .font(typo::semibold())
            .color(tk.subtle),
        space::horizontal(),
    ]
    .spacing(6)
    .align_y(Vertical::Center);
    for lf in crate::ytm::client::WaveLanguageFilter::ALL {
        let active = state.wave_language == lf;
        lang_row = lang_row.push(
            button(
                text(lf.label(lang))
                    .size(11.5)
                    .font(if active { typo::semibold() } else { typo::regular() }),
            )
            .padding([5, 12])
            .style(if active {
                theme::hero_primary_pill as fn(&iced::Theme, button::Status) -> button::Style
            } else {
                theme::glass_pill_button as fn(&iced::Theme, button::Status) -> button::Style
            })
            .on_press(Message::WaveLanguageSelected(lf)),
        );
    }

    let mood_panel = container(
        column![
            row![
                text(t(lang, "Какое настроение?", "What's your mood?"))
                    .size(15)
                    .font(typo::bold())
                    .color(tk.text),
                space::horizontal(),
                button(icons::x(13.0, tk.muted))
                    .padding(4)
                    .style(theme::ghost_button)
                    .on_press(Message::ToggleWaveConfig),
            ]
            .align_y(Vertical::Center),
            mood_grid,
            rule::horizontal(1).style(theme::hairline_rule),
            lang_row,
        ]
        .spacing(12)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::subtle_surface_strip);

    column![hero_card, mood_panel]
        .spacing(12)
        .width(Length::Fill)
        .into()
}

/// 4 Dotify-inspired vertical-strip halftone collage cards wired to real Sona wave & taste data:
/// `Для вас`, `Открытия`, `Новые имена`, `Вкус по треку`.
fn collage_cards_row<'a>(state: &'a AppState, wave_tracks: &[Track]) -> Element<'a, Message> {
    let lang = state.lang();

    // 1. Для вас — personalized wave tracks
    let for_you_tracks: Vec<Track> = wave_tracks.iter().take(12).cloned().collect();
    let for_you_sub = format_artist_summary(
        &for_you_tracks,
        lang,
        t(lang, "Персональная подборка", "Personalized mix"),
    );

    // 2. Открытия — less-played / non-liked tracks distinct from card 1's lead covers
    let for_you_lead: HashSet<&str> = for_you_tracks.iter().take(4).map(|tr| tr.id.as_str()).collect();
    let mut discovery_tracks: Vec<Track> = wave_tracks
        .iter()
        .filter(|tr| !for_you_lead.contains(tr.id.as_str()) && !state.liked_track_ids.contains(&tr.id))
        .take(12)
        .cloned()
        .collect();
    if discovery_tracks.len() < 4 {
        for tr in wave_tracks.iter().skip(4) {
            if !discovery_tracks.iter().any(|x| x.id == tr.id) {
                discovery_tracks.push(tr.clone());
                if discovery_tracks.len() >= 12 {
                    break;
                }
            }
        }
    }
    if discovery_tracks.len() < 4 {
        for sec in &state.home_sections {
            for item in &sec.items {
                if let HomeItem::Track(tr) = item
                    && !discovery_tracks.iter().any(|x| x.id == tr.id)
                {
                    discovery_tracks.push(tr.clone());
                }
            }
        }
    }
    if discovery_tracks.is_empty() {
        discovery_tracks = wave_tracks.iter().rev().take(10).cloned().collect();
    }
    let discovery_sub = format_artist_summary(
        &discovery_tracks,
        lang,
        t(lang, "Свежие находки для вас", "Fresh finds for you"),
    );
    let discovery_msg = if discovery_tracks.is_empty() {
        Message::WaveMoodSelected(WaveMood::Discovery)
    } else {
        Message::PlayTrackList {
            tracks: discovery_tracks.clone(),
            start_index: 0,
            shuffle: false,
        }
    };

    // 3. Новые имена — artists with lowest historical play count in taste_profile
    let mut new_names_tracks: Vec<Track> = wave_tracks
        .iter()
        .filter(|tr| {
            let artist_key = tr.artist_display().to_lowercase();
            state
                .taste_profile
                .artists
                .values()
                .find(|a| a.display_name.to_lowercase() == artist_key)
                .map(|a| a.play_count <= 2)
                .unwrap_or(true)
        })
        .skip(2)
        .take(12)
        .cloned()
        .collect();
    if new_names_tracks.len() < 4 {
        new_names_tracks = wave_tracks.iter().rev().take(10).cloned().collect();
    }
    let new_names_sub = format_artist_summary(
        &new_names_tracks,
        lang,
        t(lang, "Незнакомые исполнители", "Unheard artists"),
    );
    let new_names_msg = if new_names_tracks.is_empty() {
        Message::WaveMoodSelected(WaveMood::Discovery)
    } else {
        Message::PlayTrackList {
            tracks: new_names_tracks.clone(),
            start_index: 0,
            shuffle: true,
        }
    };

    // 4. Вкус по треку — anchored on current / most recently played / top liked track
    let seed_track = state
        .queue
        .current
        .clone()
        .or_else(|| state.queue.history.last().cloned())
        .or_else(|| state.local_library.liked_tracks.first().cloned())
        .or_else(|| wave_tracks.first().cloned());

    let mut seed_mix: Vec<Track> = Vec::new();
    if let Some(seed) = &seed_track {
        seed_mix.push(seed.clone());
        let seed_artist = seed.artist_display().to_lowercase();
        for tr in wave_tracks {
            if tr.id != seed.id
                && (tr.artist_display().to_lowercase() == seed_artist || seed_mix.len() < 12)
            {
                seed_mix.push(tr.clone());
                if seed_mix.len() >= 12 {
                    break;
                }
            }
        }
    }
    let seed_sub = match &seed_track {
        Some(seed) => format!(
            "{} · {}",
            truncate_text(&seed.title, 18),
            truncate_text(&seed.artist_display(), 18)
        ),
        None => t(lang, "Подборка по вашему треку", "Mix from your track").to_owned(),
    };
    let seed_msg = if seed_mix.is_empty() {
        Message::PlayMyWave
    } else {
        Message::PlayTrackList {
            tracks: seed_mix.clone(),
            start_index: 0,
            shuffle: false,
        }
    };

    row![
        collage_card(
            state,
            t(lang, "Для вас", "For You"),
            for_you_sub,
            &for_you_tracks,
            0,
            Message::PlayMyWave,
        ),
        collage_card(
            state,
            t(lang, "Открытия", "Discoveries"),
            discovery_sub,
            &discovery_tracks,
            1,
            discovery_msg,
        ),
        collage_card(
            state,
            t(lang, "Новые имена", "New Names"),
            new_names_sub,
            &new_names_tracks,
            2,
            new_names_msg,
        ),
        collage_card(
            state,
            t(lang, "Вкус по треку", "Track Taste"),
            seed_sub,
            &seed_mix,
            3,
            seed_msg,
        ),
    ]
    .spacing(16)
    .width(Length::Fill)
    .into()
}

fn collage_card<'a>(
    state: &'a AppState,
    title: &'static str,
    subtitle: String,
    tracks: &[Track],
    seed_variant: usize,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = state.tokens;

    // Collect up to 4 distinct cover URLs for vertical strip slices.
    let mut urls: Vec<&str> = Vec::with_capacity(4);
    for tr in tracks {
        if let Some(u) = tr.best_thumbnail_url()
            && !urls.contains(&u)
        {
            urls.push(u);
            if urls.len() == 4 {
                break;
            }
        }
    }

    let mut strips = row![].spacing(0).width(Length::Fill).height(Length::Fill);
    let strip_count = 4usize;
    let fallback_tints = [
        [0.14_f32, 0.14, 0.16],
        [0.18, 0.16, 0.22],
        [0.14, 0.18, 0.20],
        [0.20, 0.15, 0.16],
    ];
    for i in 0..strip_count {
        let maybe_handle = urls
            .get(i)
            .and_then(|u| state.image_cache.peek(u));
        let strip_radius = iced::border::Radius {
            top_left: if i == 0 { radius::CARD } else { 0.0 },
            bottom_left: if i == 0 { radius::CARD } else { 0.0 },
            top_right: if i + 1 == strip_count {
                radius::CARD
            } else {
                0.0
            },
            bottom_right: if i + 1 == strip_count {
                radius::CARD
            } else {
                0.0
            },
        };
        let strip_el: Element<'_, Message> = if let Some(handle) = maybe_handle {
            container(
                Image::new(handle)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .border_radius(strip_radius)
                    .content_fit(ContentFit::Cover),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .clip(true)
            .into()
        } else {
            let rgb = fallback_tints[(i + seed_variant) % fallback_tints.len()];
            let c = if tk.is_light {
                Color::from_rgb(0.84 - rgb[0] * 0.4, 0.84 - rgb[1] * 0.4, 0.87 - rgb[2] * 0.4)
            } else {
                Color::from_rgb(rgb[0], rgb[1], rgb[2])
            };
            container(space::horizontal())
                .width(Length::FillPortion(1))
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(c)),
                    border: Border {
                        radius: strip_radius,
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .into()
        };
        strips = strips.push(strip_el);
    }

    let raster_overlay = Canvas::new(HalftoneCardOverlay {
        is_light: tk.is_light,
        seed: seed_variant,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let artwork = container(stack![strips, raster_overlay])
        .width(Length::Fill)
        .height(Length::Fixed(152.0))
        .clip(true)
        .style(move |_| container::Style {
            background: Some(Background::Color(tk.surface)),
            border: Border {
                color: tk.border,
                width: layout::HAIRLINE,
                radius: radius::CARD.into(),
            },
            ..Default::default()
        });

    let card_body = column![
        artwork,
        column![
            text(title)
                .size(14)
                .font(typo::semibold())
                .color(tk.text),
            text(truncate_text(&subtitle, 34))
                .size(11.5)
                .color(tk.muted),
        ]
        .spacing(2)
        .padding(Padding {
            top: 8.0,
            right: 2.0,
            bottom: 0.0,
            left: 2.0,
        }),
    ]
    .width(Length::Fill);

    button(card_body)
        .padding(4)
        .width(Length::FillPortion(1))
        .style(theme::quick_pick_card_button(tk.accent))
        .on_press(on_press)
        .into()
}

struct HalftoneCardOverlay {
    is_light: bool,
    seed: usize,
}

#[derive(Default)]
struct HalftoneOverlayState {
    cache: canvas::Cache,
    last_light: bool,
}

impl canvas::Program<Message> for HalftoneCardOverlay {
    type State = HalftoneOverlayState;

    fn update(
        &self,
        state: &mut Self::State,
        _event: &canvas::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if state.last_light != self.is_light {
            state.last_light = self.is_light;
            state.cache.clear();
        }
        None
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let is_light = self.is_light;
        let seed = self.seed;
        let geo = state.cache.draw(renderer, bounds.size(), |frame| {
            let w = bounds.width;
            let h = bounds.height;
            if w < 12.0 || h < 12.0 {
                return;
            }
            // Subtle dot-matrix halftone mask reminiscent of Dotify's cover collages.
            let step = 6.5_f32;
            let dot_col = if is_light {
                Color::from_rgba(1.0, 1.0, 1.0, 0.24)
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.34)
            };
            let cols = (w / step).ceil() as i32;
            let rows = (h / step).ceil() as i32;
            for r in 0..rows {
                let y = r as f32 * step + step * 0.5;
                let ny = y / h;
                for c in 0..cols {
                    let x = c as f32 * step + step * 0.5;
                    let nx = x / w;
                    // Gentle organic variation across the card so dots fade softly toward edges.
                    let edge_fade = (1.0 - (nx - 0.5).abs() * 0.55) * (1.0 - ny * 0.30);
                    let wave = ((nx * 4.5 + seed as f32 * 1.3).sin()
                        * (ny * 3.8 + seed as f32 * 0.7).cos())
                        * 0.22;
                    let radius = (1.25 + (1.0 - edge_fade) * 0.95 + wave).clamp(0.75, 2.25);
                    let dot = Path::circle(Point::new(x, y), radius);
                    frame.fill(&dot, dot_col);
                }
            }

            // Crisp vertical hairline dividers between cover strips.
            let div_col = Color::from_rgba(0.0, 0.0, 0.0, 0.28);
            for idx in 1..4 {
                let x = (w * idx as f32 / 4.0).round();
                let line = Path::rectangle(Point::new(x, 0.0), iced::Size::new(1.0, h));
                frame.fill(&line, div_col);
            }
        });
        vec![geo]
    }
}

/// Compact 3-column `«Недавнее»` grid (`34px` cover, title, artist, duration or mini-EQ when playing).
fn recent_grid_section<'a>(state: &'a AppState, accent: Color) -> Element<'a, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    let mut seen = HashSet::new();
    let mut recent: Vec<&Track> = Vec::new();
    for tr in state.queue.history.iter().rev() {
        if seen.insert(tr.id.as_str()) {
            recent.push(tr);
            if recent.len() >= 12 {
                break;
            }
        }
    }
    if recent.len() < 9 {
        for listen in state.queue.listens.iter().rev() {
            if seen.insert(listen.track.id.as_str()) {
                recent.push(&listen.track);
                if recent.len() >= 12 {
                    break;
                }
            }
        }
    }

    if recent.is_empty() {
        return space::horizontal().height(Length::Fixed(0.0)).into();
    }

    let header = button(
        row![
            text(t(lang, "Недавнее", "Recent"))
                .size(typo::SIZE_SECTION)
                .font(typo::bold())
                .color(tk.text_header),
            icons::chevron_right(16.0, tk.muted),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .padding([2, 0])
    .style(theme::ghost_button)
    .on_press(Message::Navigate(Route::History));

    let is_playing = state.player.playback_state.is_playing();
    let current_id = state.queue.current.as_ref().map(|tr| tr.id.as_str());

    let mut grid_rows = column![].spacing(6).width(Length::Fill);
    for chunk in recent.chunks(3) {
        let mut r = row![].spacing(10).width(Length::Fill);
        for track in chunk {
            let is_current = current_id == Some(track.id.as_str());
            let trailing: Element<'_, Message> = if is_current && is_playing {
                audio_visualizer::mini_bars_canvas(
                    state.visualizer.mini_bars,
                    accent,
                    18.0,
                    14.0,
                )
            } else {
                text(track.format_duration())
                    .size(11)
                    .font(typo::FONT_MONO)
                    .color(if is_current { tk.accent } else { tk.subtle })
                    .into()
            };

            let item = button(
                row![
                    cover_art(&state.image_cache, track.best_thumbnail_url(), 34.0, 6.0),
                    column![
                        text(truncate_text(&track.title, 26))
                            .size(12.5)
                            .font(if is_current {
                                typo::semibold()
                            } else {
                                typo::medium()
                            })
                            .color(if is_current { tk.accent } else { tk.text }),
                        text(truncate_text(&track.artist_display(), 28))
                            .size(11)
                            .color(tk.muted),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    trailing,
                ]
                .spacing(10)
                .align_y(Vertical::Center)
                .width(Length::Fill),
            )
            .width(Length::FillPortion(1))
            .padding([6, 8])
            .style(theme::track_row_glass(is_current, accent))
            .on_press(Message::PlayTrack((*track).clone()));

            r = r.push(item);
        }
        for _ in chunk.len()..3 {
            r = r.push(space::horizontal().width(Length::FillPortion(1)));
        }
        grid_rows = grid_rows.push(r);
    }

    column![header, grid_rows]
        .spacing(12)
        .width(Length::Fill)
        .into()
}

/// Preserved Sona `Быстрый выбор` (3×2 grid) and `Дальше в волне` paginated queue preview.
fn wave_and_quick_picks_section<'a>(
    state: &'a AppState,
    wave_tracks: &[Track],
    accent: Color,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let mut quick_pick_cards: Vec<QuickPickCardData> = Vec::new();
    for section in &state.home_sections {
        for item in &section.items {
            match item {
                HomeItem::Album(album) => quick_pick_cards.push(QuickPickCardData {
                    title: album.title.clone(),
                    subtitle: album.artist_display(),
                    cover_url: album.best_thumbnail_url().map(str::to_owned),
                    on_press: Message::OpenAlbum {
                        id: album.id.clone(),
                        title: album.title.clone(),
                    },
                    liked: false,
                }),
                HomeItem::Playlist(pl) => quick_pick_cards.push(QuickPickCardData {
                    title: pl.title.clone(),
                    subtitle: pl
                        .author
                        .clone()
                        .unwrap_or_else(|| t(lang, "Плейлист", "Playlist").to_owned()),
                    cover_url: pl.best_thumbnail_url().map(str::to_owned),
                    on_press: Message::OpenPlaylist {
                        id: pl.id.clone(),
                        title: pl.title.clone(),
                    },
                    liked: false,
                }),
                HomeItem::Track(_) => {}
            }
        }
    }
    if quick_pick_cards.is_empty() {
        for track in wave_tracks {
            quick_pick_cards.push(QuickPickCardData {
                title: track.title.clone(),
                subtitle: track.artist_display(),
                cover_url: track.best_thumbnail_url().map(str::to_owned),
                on_press: Message::PlayTrack(track.clone()),
                liked: state.is_track_liked(track),
            });
        }
    }

    let qp_page_size = 6usize;
    let qp_total = quick_pick_cards.len();
    let qp_max_page = qp_total.saturating_sub(1) / qp_page_size;
    let qp_page = state.quick_picks_page.min(qp_max_page);
    let qp_start = qp_page * qp_page_size;
    let qp_slice: &[QuickPickCardData] = if qp_start < qp_total {
        &quick_pick_cards[qp_start..(qp_start + qp_page_size).min(qp_total)]
    } else {
        &[]
    };

    let qp_header = row![
        text(t(lang, "Быстрый выбор", "Quick Picks"))
            .size(typo::SIZE_SECTION)
            .font(typo::bold())
            .color(tk.text_header),
        space::horizontal(),
        button(
            container(icons::chevron_left(
                14.0,
                if qp_page > 0 { tk.text } else { tk.subtle },
            ))
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(false, accent))
        .on_press_maybe((qp_page > 0).then_some(Message::QuickPicksPageStep(-1))),
        button(
            container(icons::chevron_right(
                14.0,
                if qp_page < qp_max_page {
                    tk.text
                } else {
                    tk.subtle
                },
            ))
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(false, accent))
        .on_press_maybe((qp_page < qp_max_page).then_some(Message::QuickPicksPageStep(1))),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut qp_grid = column![].spacing(8).width(Length::Fill);
    for row_items in qp_slice.chunks(3) {
        let mut r = row![].spacing(10).width(Length::Fill);
        for card in row_items {
            let mut tile_row = row![
                cover_art(&state.image_cache, card.cover_url.as_deref(), 48.0, 8.0),
                column![
                    text(truncate_text(&card.title, 26))
                        .size(13)
                        .font(typo::medium())
                        .color(tk.text),
                    text(truncate_text(&card.subtitle, 28))
                        .size(11.5)
                        .color(tk.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Vertical::Center)
            .width(Length::Fill);

            if card.liked {
                tile_row = tile_row.push(icons::heart_filled(12.0, tk.accent));
            }

            r = r.push(
                button(tile_row)
                    .width(Length::FillPortion(1))
                    .padding([8, 10])
                    .style(theme::quick_pick_card_button(accent))
                    .on_press(card.on_press.clone()),
            );
        }
        for _ in row_items.len()..3 {
            r = r.push(space::horizontal().width(Length::FillPortion(1)));
        }
        qp_grid = qp_grid.push(r);
    }

    let wave_page_size = 6usize;
    let wave_total = wave_tracks.len();
    let wave_max_page = wave_total.saturating_sub(1) / wave_page_size;
    let wave_page = state.wave_page.min(wave_max_page);
    let wave_start = wave_page * wave_page_size;
    let wave_end = (wave_start + wave_page_size).min(wave_total);
    let wave_range_label = if wave_total == 0 {
        String::new()
    } else if lang.is_en() {
        format!("{}–{} of {}", wave_start + 1, wave_end, wave_total)
    } else {
        format!("{}–{} из {}", wave_start + 1, wave_end, wave_total)
    };

    let wave_header = row![
        text(t(lang, "Дальше в волне", "Up next in Wave"))
            .size(typo::SIZE_SECTION)
            .font(typo::bold())
            .color(tk.text_header),
        space::horizontal(),
        text(wave_range_label)
            .size(11)
            .font(typo::FONT_MONO)
            .color(tk.subtle),
        button(
            container(icons::chevron_left(
                14.0,
                if wave_page > 0 { tk.text } else { tk.subtle },
            ))
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(false, accent))
        .on_press_maybe((wave_page > 0).then_some(Message::WavePageStep(-1))),
        button(
            container(icons::chevron_right(
                14.0,
                if wave_page < wave_max_page {
                    tk.text
                } else {
                    tk.subtle
                },
            ))
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .style(theme::circle_glass_button(false, accent))
        .on_press_maybe((wave_page < wave_max_page).then_some(Message::WavePageStep(1))),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut wave_list = column![].spacing(4).width(Length::Fill);
    if wave_tracks.is_empty() {
        let notice = if state.wave_loading {
            t(
                lang,
                "Подбираем треки для вашей волны...",
                "Curating tracks for your wave...",
            )
        } else {
            t(
                lang,
                "Нажмите «Слушать», чтобы запустить волну.",
                "Press Listen to start your personal wave.",
            )
        };
        wave_list = wave_list.push(container(text(notice).size(13).color(tk.muted)).padding([10, 4]));
    } else {
        for (offset, track) in wave_tracks[wave_start..wave_end].iter().enumerate() {
            let abs_idx = wave_start + offset;
            let is_current = state
                .queue
                .current
                .as_ref()
                .is_some_and(|c| c.id == track.id);
            wave_list = wave_list.push(nover_track_row(
                state,
                track,
                is_current,
                true,
                Message::PlayWaveTrack {
                    start_index: abs_idx,
                },
            ));
        }
    }

    let mut sections = column![].spacing(24).width(Length::Fill);
    if !qp_slice.is_empty() {
        sections = sections.push(column![qp_header, qp_grid].spacing(12).width(Length::Fill));
    }
    sections = sections.push(
        column![wave_header, wave_list]
            .spacing(10)
            .width(Length::Fill),
    );
    sections.into()
}

fn format_artist_summary(tracks: &[Track], lang: crate::storage::config::Language, fallback: &str) -> String {
    let mut artists: Vec<String> = Vec::new();
    for tr in tracks {
        let name = tr.artist_display();
        if !name.is_empty() && !artists.iter().any(|a| a.eq_ignore_ascii_case(&name)) {
            artists.push(name);
        }
    }
    if artists.is_empty() {
        return fallback.to_owned();
    }
    if artists.len() <= 3 {
        artists.join(", ")
    } else {
        let head = artists[..3].join(", ");
        let rest = artists.len() - 3;
        if lang.is_en() {
            format!("{head} and {rest} more")
        } else {
            format!("{head} и ещё {rest}")
        }
    }
}

fn home_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    tooltip(
        content,
        container(
            text(label)
                .size(11)
                .font(typo::medium())
                .color(tk.text),
        )
        .padding([6, 10])
        .style(theme::tooltip_container),
        tooltip::Position::Bottom,
    )
    .gap(6.0)
    .into()
}

struct QuickPickCardData {
    title: String,
    subtitle: String,
    cover_url: Option<String>,
    on_press: Message,
    liked: bool,
}
