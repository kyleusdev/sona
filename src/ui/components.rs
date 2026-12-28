use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, image, row, scrollable, space, stack, text, text_input,
};
use iced::{Color, ContentFit, Element, Length, Padding};

use crate::app::message::{Message, Route};
use crate::app::state::{AppState, Toast, WaveMood};
use crate::app::theme::{self, layout, palette, typo};
use crate::app::update::collect_wave_tracks;
use crate::audio::visualizer::MINI_BAR_COUNT;
use crate::storage::image_cache::ImageCache;
use crate::storage::library::is_local_track_missing;
use crate::ui::animated_controls::{
    WAVE_MOOD_PILL_HEIGHT, WAVE_MOOD_PILL_SPACING, WAVE_MOOD_PILL_WIDTHS,
    variable_pill_total_width, variable_sliding_pill_bar,
};
use crate::ui::animation_presets::fade_color;
use crate::ui::{animations, artwork_transition, audio_visualizer, icons};
use crate::ytm::models::{HomeItem, Track, TrackSource};

/// Quiet three-dot pulsing loading indicator (used in transport buttons and loading cards).
pub fn loading_dots_indicator<'a>(
    anim_time: f32,
    color: Color,
    dot_size: f32,
) -> Element<'a, Message> {
    let mut dots = row![]
        .spacing((dot_size * 0.7).max(2.0))
        .align_y(Vertical::Center);
    for i in 0..3usize {
        let phase = (anim_time * 4.2 - i as f32 * 0.9).sin() * 0.5 + 0.5;
        let alpha = 0.30 + phase * 0.70;
        dots = dots.push(
            container(space::horizontal())
                .width(Length::Fixed(dot_size))
                .height(Length::Fixed(dot_size))
                .style(move |_theme| container::Style {
                    background: Some(iced::Background::Color(fade_color(color, alpha))),
                    border: iced::Border {
                        radius: (dot_size * 0.5).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        );
    }
    dots.into()
}

/// Colored indicator dot representing a track's audio source (YTM / SoundCloud / Local).
pub fn source_dot_color(track: &Track) -> Color {
    match track.resolved_source() {
        TrackSource::YouTubeMusic { .. } => palette::SOURCE_YTM,
        TrackSource::SoundCloud { .. } => palette::SOURCE_SOUNDCLOUD,
        TrackSource::LocalFile { .. } => palette::SOURCE_LOCAL,
    }
}

/// Square album-art placeholder skeleton box rendered while cover art is loading asynchronously.
pub fn cover_skeleton<'a>(size: f32) -> Element<'a, Message> {
    container(icons::music_note(size * 0.36, palette::TEXT_MUTED))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(theme::cover_placeholder)
        .into()
}

/// Renders cached rounded cover art immediately if in L1 RAM, or a clean obsidian skeleton
/// (distinguishing loading vs fallback cleanly via `artwork_transition`).
pub fn cover_art<'a>(
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    radius: f32,
) -> Element<'a, Message> {
    artwork_transition::cover_art_stateful(cache, url, size, radius, 0.0)
}

/// Cover art thumbnail with a sleek dark scrim + real-audio 4-bar equalizer overlay when active.
#[allow(clippy::too_many_arguments)]
pub fn cover_art_playing<'a>(
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    radius: f32,
    is_current: bool,
    mini_bars: [f32; MINI_BAR_COUNT],
    _accent: Color,
) -> Element<'a, Message> {
    let base = cover_art(cache, url, size, radius);
    if !is_current {
        return base;
    }

    let overlay = container(audio_visualizer::mini_bars_canvas(
        mini_bars,
        palette::WHITE,
        size * 0.44,
        size * 0.36,
    ))
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .style(move |_theme| container::Style {
        background: Some(iced::Background::Color(Color::from_rgba(
            0.0, 0.0, 0.0, 0.56,
        ))),
        border: iced::Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    });

    stack![base, overlay]
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

/// Truncates display strings gracefully by char count so long titles keep layouts crisp.
pub fn truncate_text(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Sleek NoverPlay-style track row with rounded cover art (+ animated playing bars),
/// source dot, artist, album, monospace duration, Heart, Queue/Room button, and `•••` menu.
pub fn nover_track_row<'a>(
    state: &'a AppState,
    track: &Track,
    is_current: bool,
    show_album: bool,
    on_play: Message,
) -> Element<'a, Message> {
    let accent = state.accent_color();
    let liked = state.is_track_liked(track);

    let title_color = if is_current {
        palette::WHITE
    } else {
        palette::TEXT_PRIMARY
    };

    let dot = container(space::horizontal())
        .width(Length::Fixed(6.0))
        .height(Length::Fixed(6.0))
        .style(theme::live_dot(source_dot_color(track)));

    let title_col = column![
        text(truncate_text(
            &track.title,
            if show_album { 34 } else { 44 }
        ))
        .size(13)
        .font(typo::FONT_MEDIUM)
        .color(title_color),
        row![
            dot,
            text(truncate_text(
                &track.artist_display(),
                if show_album { 30 } else { 42 }
            ))
            .size(12)
            .color(palette::TEXT_SECONDARY),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    ]
    .spacing(2)
    .width(Length::FillPortion(5));

    let cover_r = state.config.appearance.corner_style.cover_radius();
    let mut main_row = row![
        cover_art_playing(
            &state.image_cache,
            track.best_thumbnail_url(),
            42.0,
            cover_r,
            is_current,
            state.visualizer.mini_bars,
            accent,
        ),
        title_col,
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    if show_album {
        let album_str = track
            .album
            .as_ref()
            .map(|a| truncate_text(&a.name, 24))
            .unwrap_or_default();
        main_row = main_row.push(
            container(text(album_str).size(12).color(palette::TEXT_MUTED))
                .width(Length::FillPortion(3)),
        );
    }

    main_row = main_row.push(
        container(
            text(track.format_duration())
                .size(11)
                .font(typo::FONT_MONO)
                .color(palette::TEXT_MUTED),
        )
        .width(Length::Fixed(42.0))
        .align_x(Horizontal::Right),
    );

    let play_btn = button(main_row)
        .width(Length::Fill)
        .padding([7, 10])
        .style(theme::track_row_glass(is_current, accent))
        .on_press(on_play);

    let heart_icon = if liked {
        icons::heart_filled(15.0, palette::WHITE)
    } else {
        icons::heart(15.0, palette::TEXT_MUTED)
    };

    let queue_action = if state.room.state.is_some() {
        button(icons::headphones(15.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::RoomAddTrackToQueue(track.clone()))
    } else {
        button(icons::list_plus(15.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::AddToQueue(track.clone()))
    };

    let actions = row![
        button(heart_icon)
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::ToggleLikeTrack(track.id.clone())),
        queue_action,
        button(icons::more_horizontal(15.0, palette::TEXT_SECONDARY))
            .padding(6)
            .style(theme::ghost_button)
            .on_press(Message::OpenTrackMenu(track.clone())),
    ]
    .spacing(2)
    .align_y(Vertical::Center);

    row![play_btn, actions]
        .spacing(4)
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
}

/// Compatibility wrapper used across playlists/search/library views.
pub fn track_row<'a>(
    state: &'a AppState,
    _index: usize,
    track: &Track,
    is_current: bool,
    on_play: Message,
) -> Element<'a, Message> {
    nover_track_row(state, track, is_current, true, on_play)
}

/// Reusable square glass media card used for Home shelves, Albums, Artists, and Playlists.
pub fn media_card<'a>(
    title: String,
    subtitle: String,
    cover_url: Option<&str>,
    cache: &ImageCache,
    accent: Color,
    on_press: Message,
) -> Element<'a, Message> {
    let body = column![
        cover_art(cache, cover_url, 148.0, 11.0),
        text(truncate_text(&title, 20))
            .size(13)
            .font(typo::FONT_MEDIUM)
            .color(palette::TEXT_PRIMARY),
        text(truncate_text(&subtitle, 22))
            .size(11)
            .color(palette::TEXT_SECONDARY),
    ]
    .spacing(6)
    .width(Length::Fixed(148.0));

    button(body)
        .padding(10)
        .style(theme::quick_pick_card_button(accent))
        .on_press(on_press)
        .into()
}

/// Home screen redesigned to match NoverPlay Reborn:
/// 1. Full-width `"Моя волна"` hero banner with live 60 FPS 3D flowing wireframe wave mesh,
///    `"Персональный микс"` eyebrow, bold title, `▶ Слушать` white pill, `Настроить` glass pill.
/// 2. Two-column main showcase:
///    - Left (`FillPortion(6)`): `"Дальше в волне"` paginated track list (`1–6 из N < >`)
///    - Right (`FillPortion(4)`): `"Быстрый выбор"` 2x2 / 3x2 rounded album/track cover grid (`< >`)
/// 3. Below the fold: `"Недавно прослушанные"` and remaining YouTube Music shelves.
pub fn home_view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let wave_tracks = collect_wave_tracks(state);
    let hero = my_wave_hero(state, &wave_tracks, accent);
    let main_split = wave_and_quick_picks_section(state, &wave_tracks, accent);

    let mut content = column![hero, main_split].spacing(22).width(Length::Fill);

    if state.home_loading && state.home_sections.is_empty() {
        content = content.push(
            container(
                row![
                    loading_dots_indicator(state.anim.time, palette::TEXT_SECONDARY, 4.0),
                    text("Загружаем персональную волну и рекомендации...")
                        .size(13)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .padding(18)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        );
    } else if let Some(err) = &state.home_error {
        content = content.push(
            container(
                column![
                    text("Не удалось загрузить рекомендации")
                        .size(14)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::DANGER),
                    text(err).size(12).color(palette::TEXT_SECONDARY),
                    button(text("Повторить").size(12).font(typo::FONT_MEDIUM))
                        .padding([7, 14])
                        .style(theme::secondary_button)
                        .on_press(Message::RefreshHome),
                ]
                .spacing(8),
            )
            .padding(18)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        );
    }

    // Recently played horizontal glass shelf
    if !state.queue.history.is_empty() {
        let mut recent_cards = row![].spacing(12);
        let mut seen = std::collections::HashSet::new();
        for track in state.queue.history.iter().rev() {
            if seen.insert(track.id.as_str()) {
                recent_cards = recent_cards.push(media_card(
                    track.title.clone(),
                    track.artist_display(),
                    track.best_thumbnail_url(),
                    &state.image_cache,
                    accent,
                    Message::PlayTrack(track.clone()),
                ));
                if seen.len() >= 12 {
                    break;
                }
            }
        }
        content = content.push(
            column![
                row![
                    text("Недавно прослушанные")
                        .size(17)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_HEADER),
                    space::horizontal(),
                    button(text("Вся история").size(12).color(palette::TEXT_SECONDARY))
                        .padding([4, 10])
                        .style(theme::ghost_button)
                        .on_press(Message::Navigate(Route::History)),
                ]
                .align_y(Vertical::Center),
                scrollable(recent_cards)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(4).scroller_width(4),
                    ))
                    .width(Length::Fill),
            ]
            .spacing(12),
        );
    }

    // Additional YouTube Music shelves below the hero & two-column showcase
    for section in state.home_sections.iter().skip(2) {
        let has_cards = section
            .items
            .iter()
            .any(|i| matches!(i, HomeItem::Album(_) | HomeItem::Playlist(_)));
        if !has_cards {
            continue;
        }
        let mut cards = row![].spacing(12);
        for item in &section.items {
            match item {
                HomeItem::Album(album) => {
                    let subtitle = match album.year {
                        Some(y) => format!("{} · {y}", album.artist_display()),
                        None => album.artist_display(),
                    };
                    cards = cards.push(media_card(
                        album.title.clone(),
                        subtitle,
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
                    let subtitle = pl.author.clone().unwrap_or_else(|| "Плейлист".to_owned());
                    cards = cards.push(media_card(
                        pl.title.clone(),
                        subtitle,
                        pl.best_thumbnail_url(),
                        &state.image_cache,
                        accent,
                        Message::OpenPlaylist {
                            id: pl.id.clone(),
                            title: pl.title.clone(),
                        },
                    ));
                }
                HomeItem::Track(t) => {
                    cards = cards.push(media_card(
                        t.title.clone(),
                        t.artist_display(),
                        t.best_thumbnail_url(),
                        &state.image_cache,
                        accent,
                        Message::PlayTrack(t.clone()),
                    ));
                }
            }
        }
        content = content.push(
            column![
                text(&section.title)
                    .size(17)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::TEXT_HEADER),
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
                top: 16.0,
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
    let is_playing = state.player.playback_state.is_playing();

    let wave_bg = animations::wave_mesh_canvas(
        state.anim.wave_phase,
        is_playing,
        state.visualizer.rms_energy,
        accent,
        state.config.appearance.wave_style,
        state.visualizer.spectrum,
    );

    let eyebrow = row![
        audio_visualizer::mini_bars_canvas(
            state.visualizer.mini_bars,
            palette::TEXT_SECONDARY,
            16.0,
            12.0,
        ),
        text(if state.wave_mood == WaveMood::All {
            "Персональный микс".to_owned()
        } else {
            format!("Персональный микс · {}", state.wave_mood.label())
        })
        .size(12)
        .font(typo::FONT_MEDIUM)
        .color(palette::TEXT_SECONDARY),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let play_btn_label = if state.playing_wave && is_playing {
        "Пауза"
    } else {
        "Слушать"
    };
    let primary_fg = if theme::is_monochrome_color(accent) {
        palette::BG_BASE
    } else {
        theme::accent_contrast_fg(accent)
    };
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
                .font(typo::FONT_SEMIBOLD)
                .color(primary_fg),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .padding([10, 22])
    .style(theme::hero_primary_pill)
    .on_press(Message::PlayMyWave);

    let tune_pill = button(
        row![
            icons::sliders_h(
                14.0,
                if state.wave_config_open {
                    palette::accent_bright(accent)
                } else {
                    palette::TEXT_PRIMARY
                }
            ),
            text("Настроить")
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(palette::TEXT_PRIMARY),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .padding([10, 18])
    .style(theme::glass_pill_button)
    .on_press(Message::ToggleWaveConfig);

    let add_wave_btn = button(
        container(icons::list_plus(15.0, palette::TEXT_PRIMARY))
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(36.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .style(theme::circle_glass_button(false, accent))
    .on_press_maybe((!wave_tracks.is_empty()).then_some(Message::AddWaveToQueue));

    let refresh_btn = button(
        container(icons::refresh_cw(14.0, palette::TEXT_PRIMARY))
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(36.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .style(theme::circle_glass_button(false, accent))
    .on_press(Message::RefreshHome);

    let mut hero_col = column![
        eyebrow,
        text("Моя волна")
            .size(typo::SIZE_HERO)
            .font(typo::FONT_BOLD)
            .color(palette::WHITE),
        row![primary_pill, tune_pill, add_wave_btn, refresh_btn]
            .spacing(10)
            .align_y(Vertical::Center),
    ]
    .spacing(12);

    if state.wave_config_open {
        let mut mood_pills = row![]
            .spacing(WAVE_MOOD_PILL_SPACING)
            .align_y(Vertical::Center);
        for (idx, mood) in WaveMood::ALL.into_iter().enumerate() {
            let active = state.wave_mood == mood;
            let pill_w = WAVE_MOOD_PILL_WIDTHS[idx];
            mood_pills = mood_pills.push(
                button(
                    container(text(mood.label()).size(11).font(if active {
                        typo::FONT_MEDIUM
                    } else {
                        typo::FONT_REGULAR
                    }))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fixed(pill_w))
                .height(Length::Fixed(WAVE_MOOD_PILL_HEIGHT))
                .padding(0)
                .style(theme::sliding_pill_button(
                    active,
                    WAVE_MOOD_PILL_HEIGHT * 0.5,
                ))
                .on_press(Message::WaveMoodSelected(mood)),
            );
        }
        let mood_bar = variable_sliding_pill_bar(
            state.anim.wave_mood_pill_x.value,
            state.anim.wave_mood_pill_w.value,
            variable_pill_total_width(&WAVE_MOOD_PILL_WIDTHS, WAVE_MOOD_PILL_SPACING),
            WAVE_MOOD_PILL_HEIGHT,
            WAVE_MOOD_PILL_HEIGHT * 0.5,
            3,
            mood_pills,
        );
        hero_col = hero_col.push(mood_bar);
    }

    let hero_height = if state.wave_config_open { 236.0 } else { 196.0 };

    let foreground = container(hero_col)
        .padding(Padding {
            top: 20.0,
            right: 28.0,
            bottom: 18.0,
            left: 2.0,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Vertical::Center);

    container(stack![wave_bg, foreground])
        .width(Length::Fill)
        .height(Length::Fixed(hero_height))
        .style(theme::hero_wave_container(accent))
        .into()
}

fn wave_and_quick_picks_section<'a>(
    state: &'a AppState,
    wave_tracks: &[Track],
    accent: Color,
) -> Element<'a, Message> {
    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());

    // Left column: "Дальше в волне" (paginated 6 tracks per page)
    let page_size = 6usize;
    let total_wave = wave_tracks.len();
    let max_wave_page = total_wave.saturating_sub(1) / page_size;
    let wave_page = state.wave_page.min(max_wave_page);
    let start_idx = wave_page * page_size;
    let end_idx = (start_idx + page_size).min(total_wave);

    let range_label = if total_wave == 0 {
        "0 треков".to_owned()
    } else {
        format!("{}–{} из {}", start_idx + 1, end_idx, total_wave)
    };

    let wave_header = row![
        text("Дальше в волне")
            .size(18)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::WHITE),
        space::horizontal(),
        text(range_label)
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
        row![
            button(
                container(icons::chevron_left(13.0, palette::TEXT_PRIMARY))
                    .width(Length::Fixed(26.0))
                    .height(Length::Fixed(26.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::circle_glass_button(false, accent))
            .on_press_maybe((wave_page > 0).then_some(Message::WavePageStep(-1))),
            button(
                container(icons::chevron_right(13.0, palette::TEXT_PRIMARY))
                    .width(Length::Fixed(26.0))
                    .height(Length::Fixed(26.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::circle_glass_button(false, accent))
            .on_press_maybe((wave_page < max_wave_page).then_some(Message::WavePageStep(1))),
        ]
        .spacing(6),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut wave_list = column![].spacing(4).width(Length::Fill);
    if wave_tracks.is_empty() {
        wave_list = wave_list.push(
            container(
                row![
                    loading_dots_indicator(state.anim.time, palette::TEXT_SECONDARY, 4.0),
                    text(if state.home_loading || state.wave_loading {
                        "Подбираем треки для вашей волны..."
                    } else {
                        "Нет треков для выбранного источника. Попробуйте «Все» или поиск."
                    })
                    .size(13)
                    .color(palette::TEXT_SECONDARY),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .padding(16)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        );
    } else {
        for (offset, track) in wave_tracks[start_idx..end_idx].iter().enumerate() {
            let abs_idx = start_idx + offset;
            let is_curr = current_id == Some(track.id.as_str());
            wave_list = wave_list.push(nover_track_row(
                state,
                track,
                is_curr,
                true,
                Message::PlayWaveTrack {
                    start_index: abs_idx,
                },
            ));
        }
    }

    let left_col = column![wave_header, wave_list]
        .spacing(12)
        .width(Length::FillPortion(6));

    // Right column: "Быстрый выбор" 2x2 / 3x2 rounded album & track grid
    let mut picks: Vec<QuickPickCardData> = Vec::new();
    for sec in &state.home_sections {
        for item in &sec.items {
            match item {
                HomeItem::Album(a) => picks.push(QuickPickCardData {
                    title: a.title.clone(),
                    subtitle: a.artist_display(),
                    cover_url: a.best_thumbnail_url().map(str::to_owned),
                    track_id: None,
                    on_press: Message::OpenAlbum {
                        id: a.id.clone(),
                        title: a.title.clone(),
                    },
                }),
                HomeItem::Playlist(p) => picks.push(QuickPickCardData {
                    title: p.title.clone(),
                    subtitle: p.author.clone().unwrap_or_else(|| "Плейлист".to_owned()),
                    cover_url: p.best_thumbnail_url().map(str::to_owned),
                    track_id: None,
                    on_press: Message::OpenPlaylist {
                        id: p.id.clone(),
                        title: p.title.clone(),
                    },
                }),
                HomeItem::Track(_) => {}
            }
        }
    }
    // Fallback to wave tracks if no albums/playlists loaded yet
    if picks.is_empty() {
        for t in wave_tracks {
            picks.push(QuickPickCardData {
                title: t.title.clone(),
                subtitle: t.artist_display(),
                cover_url: t.best_thumbnail_url().map(str::to_owned),
                track_id: Some(t.id.clone()),
                on_press: Message::PlayTrack(t.clone()),
            });
        }
    }

    let qp_page_size = 6usize;
    let qp_total = picks.len();
    let qp_max_page = qp_total.saturating_sub(1) / qp_page_size;
    let qp_page = state.quick_picks_page.min(qp_max_page);
    let qp_start = qp_page * qp_page_size;
    let qp_end = (qp_start + qp_page_size).min(qp_total);

    let qp_header = row![
        text("Быстрый выбор")
            .size(18)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::WHITE),
        space::horizontal(),
        row![
            button(
                container(icons::chevron_left(13.0, palette::TEXT_PRIMARY))
                    .width(Length::Fixed(26.0))
                    .height(Length::Fixed(26.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::circle_glass_button(false, accent))
            .on_press_maybe((qp_page > 0).then_some(Message::QuickPicksPageStep(-1))),
            button(
                container(icons::chevron_right(13.0, palette::TEXT_PRIMARY))
                    .width(Length::Fixed(26.0))
                    .height(Length::Fixed(26.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(0)
            .style(theme::circle_glass_button(false, accent))
            .on_press_maybe((qp_page < qp_max_page).then_some(Message::QuickPicksPageStep(1))),
        ]
        .spacing(6),
    ]
    .align_y(Vertical::Center);

    let mut qp_grid = column![].spacing(12).width(Length::Fill);
    let slice = &picks[qp_start..qp_end];
    for trio in slice.chunks(3) {
        let mut r = row![].spacing(12).width(Length::Fill);
        for item in trio {
            let liked = item
                .track_id
                .as_ref()
                .is_some_and(|id| state.liked_track_ids.contains(id));

            let qp_r = state.config.appearance.corner_style.cover_radius();
            let cover_el: Element<'_, Message> = if let Some(u) = item.cover_url.as_deref()
                && let Some(handle) = state.image_cache.peek(u)
            {
                image(handle)
                    .width(Length::Fill)
                    .height(Length::Fixed(132.0))
                    .content_fit(ContentFit::Cover)
                    .border_radius(qp_r)
                    .into()
            } else {
                container(icons::music_note(36.0, palette::TEXT_MUTED))
                    .width(Length::Fill)
                    .height(Length::Fixed(132.0))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(theme::cover_placeholder)
                    .into()
            };

            let mut meta_row = row![
                column![
                    text(truncate_text(&item.title, 15))
                        .size(12)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    text(truncate_text(&item.subtitle, 16))
                        .size(11)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(4)
            .padding([2, 2])
            .align_y(Vertical::Center)
            .width(Length::Fill);

            if item.track_id.is_some() && liked {
                meta_row = meta_row.push(icons::heart_filled(13.0, palette::WHITE));
            }

            let card_body = column![cover_el, meta_row].spacing(8).width(Length::Fill);

            r = r.push(
                button(card_body)
                    .padding(8)
                    .width(Length::FillPortion(1))
                    .style(theme::quick_pick_card_button(accent))
                    .on_press(item.on_press.clone()),
            );
        }
        for _ in trio.len()..3 {
            r = r.push(space::horizontal().width(Length::FillPortion(1)));
        }
        qp_grid = qp_grid.push(r);
    }

    let right_col = column![qp_header, qp_grid]
        .spacing(12)
        .width(Length::FillPortion(4));

    row![left_col, right_col]
        .spacing(24)
        .width(Length::Fill)
        .into()
}

struct QuickPickCardData {
    title: String,
    subtitle: String,
    cover_url: Option<String>,
    track_id: Option<String>,
    on_press: Message,
}

/// Dedicated Listening History screen (`История` in the sidebar bottom rail).
pub fn history_view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());

    let header = row![
        column![
            text("История прослушивания")
                .size(24)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
            text(format!(
                "{} треков в этой сессии",
                state.queue.history.len()
            ))
            .size(12)
            .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        space::horizontal(),
    ]
    .align_y(Vertical::Center);

    let mut content = column![header].spacing(20).width(Length::Fill);

    if state.queue.history.is_empty() {
        content = content.push(
            container(
                column![
                    icons::history(26.0, palette::TEXT_MUTED),
                    text("История пока пуста")
                        .size(15)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_PRIMARY),
                    text("Включите любой трек или запустите «Мою волну», чтобы здесь появилась история.")
                        .size(12)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(8)
                .align_x(Horizontal::Center),
            )
            .padding(32)
            .width(Length::Fill)
            .align_x(Horizontal::Center)
            .style(theme::glass_card_container(accent)),
        );
    } else {
        let mut list = column![].spacing(4).width(Length::Fill);
        for track in state.queue.history.iter().rev() {
            let is_curr = current_id == Some(track.id.as_str());
            list = list.push(nover_track_row(
                state,
                track,
                is_curr,
                true,
                Message::PlayTrack(track.clone()),
            ));
        }
        content = content.push(list);
    }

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

/// Authenticated Library view (`Медиатека`) showing saved playlists, albums, and local files.
pub fn library_view(state: &AppState) -> Element<'_, Message> {
    let accent = state.accent_color();
    let header = row![
        column![
            text("Медиатека")
                .size(24)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
            text(state.auth_status.summary())
                .size(12)
                .color(palette::TEXT_SECONDARY),
        ]
        .spacing(4),
        space::horizontal(),
        button(text("Импорт плейлиста").size(12).font(typo::FONT_MEDIUM))
            .padding([8, 14])
            .style(theme::glass_pill_button)
            .on_press(Message::OpenPlaylistModal),
        button(text("Обновить").size(12).font(typo::FONT_MEDIUM))
            .padding([8, 14])
            .style(theme::secondary_button)
            .on_press(Message::RefreshLibrary),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut content = column![header].spacing(22).width(Length::Fill);

    if !state.playlists.playlists.is_empty() {
        let mut cards = row![].spacing(12);
        for pl in &state.playlists.playlists {
            let sub = format!("{} · {} треков", pl.origin.badge(), pl.tracks.len());
            cards = cards.push(media_card(
                pl.name.clone(),
                sub,
                pl.cover_url.as_deref(),
                &state.image_cache,
                accent,
                Message::OpenSyncedPlaylist(pl.id.clone()),
            ));
        }
        content = content.push(
            column![
                text("Ваши плейлисты")
                    .size(17)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::TEXT_HEADER),
                scrollable(cards)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(4).scroller_width(4),
                    ))
                    .width(Length::Fill),
            ]
            .spacing(12),
        );
    }

    if !state.auth_status.has_library_cookies() {
        content = content.push(
            container(
                column![
                    text("Подключите аккаунт YouTube Music")
                        .size(15)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    text("Войдите через Google в Настройках, чтобы загрузить «Избранное», сохранённые плейлисты и альбомы.")
                        .size(12)
                        .color(palette::TEXT_SECONDARY),
                    button(text("Открыть настройки").size(12).font(typo::FONT_MEDIUM))
                        .padding([8, 16])
                        .style(theme::hero_primary_pill)
                        .on_press(Message::Navigate(Route::Settings)),
                ]
                .spacing(12),
            )
            .padding(20)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        );
    } else if state.library_loading
        && state.user_playlists.is_empty()
        && state.saved_albums.is_empty()
    {
        content = content.push(
            container(
                row![
                    loading_dots_indicator(state.anim.time, palette::TEXT_SECONDARY, 4.0),
                    text("Загрузка медиатеки YouTube Music...")
                        .size(13)
                        .color(palette::TEXT_SECONDARY),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .padding(18)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
        );
    } else {
        if !state.user_playlists.is_empty() {
            let mut cards = row![].spacing(12);
            for pl in &state.user_playlists {
                let sub = pl.author.clone().unwrap_or_else(|| "Плейлист".to_owned());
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
            content = content.push(
                column![
                    text("Плейлисты YouTube Music")
                        .size(17)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_HEADER),
                    scrollable(cards)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(4).scroller_width(4),
                        ))
                        .width(Length::Fill),
                ]
                .spacing(12),
            );
        }

        if !state.saved_albums.is_empty() {
            let mut cards = row![].spacing(12);
            for album in &state.saved_albums {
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
            content = content.push(
                column![
                    text("Сохранённые альбомы")
                        .size(17)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::TEXT_HEADER),
                    scrollable(cards)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(4).scroller_width(4),
                        ))
                        .width(Length::Fill),
                ]
                .spacing(12),
            );
        }
    }

    // Automatically grouped Local Albums from scanned local tracks
    let local_albums = state.local_library.local_albums();
    if !local_albums.is_empty() {
        let mut album_cards = row![].spacing(12);
        for album in local_albums {
            let sub = format!("{} · {} треков", album.artist_display(), album.tracks.len());
            let thumb = album.best_thumbnail_url().map(str::to_owned);
            let title = album.title.clone();
            album_cards = album_cards.push(media_card(
                title,
                sub,
                thumb.as_deref(),
                &state.image_cache,
                accent,
                Message::OpenLocalAlbum(album),
            ));
        }
        content = content.push(
            column![
                text("Локальные альбомы")
                    .size(17)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::TEXT_HEADER),
                scrollable(album_cards)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(4).scroller_width(4),
                    ))
                    .width(Length::Fill),
            ]
            .spacing(12),
        );
    }

    // Local Audio Files section
    let local_tracks = &state.local_library.local_tracks;
    let missing_count = state.local_library.count_missing_local_files();

    let local_input_row = row![
        text_input(
            "Путь к аудиофайлу или папке (MP3, FLAC, WAV, OGG, M4A, Opus)...",
            &state.local_path_input
        )
        .on_input(Message::LocalPathInputChanged)
        .on_submit(Message::ScanLocalPathSubmit)
        .padding([10, 12])
        .size(13)
        .style(theme::quiet_input)
        .width(Length::Fill),
        button(
            text(if state.local_scanning {
                "Сканирование..."
            } else {
                "Сканировать"
            })
            .size(12)
            .font(typo::FONT_MEDIUM),
        )
        .padding([10, 16])
        .style(theme::secondary_button)
        .on_press_maybe((!state.local_scanning).then_some(Message::ScanLocalPathSubmit)),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut local_header = row![
        text("Локальные аудиофайлы")
            .size(16)
            .font(typo::FONT_SEMIBOLD)
            .color(palette::TEXT_HEADER),
        space::horizontal(),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if missing_count > 0 {
        local_header = local_header.push(
            button(
                row![
                    icons::alert(12.0, palette::WARNING),
                    text(format!("Убрать недоступные ({missing_count})"))
                        .size(11)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::WARNING),
                ]
                .spacing(5)
                .align_y(Vertical::Center),
            )
            .padding([5, 10])
            .style(theme::glass_pill_button)
            .on_press(Message::PruneMissingLocalFiles),
        );
    }

    local_header = local_header.push(
        text(format!("{} треков", local_tracks.len()))
            .size(11)
            .font(typo::FONT_MONO)
            .color(palette::TEXT_MUTED),
    );

    let mut local_body = column![local_header, local_input_row]
        .spacing(12)
        .width(Length::Fill);

    if local_tracks.is_empty() {
        local_body = local_body.push(
            text("Вставьте путь к папке или перетащите аудиофайлы прямо в окно Sona — библиотека сохранится между запусками.")
                .size(12)
                .color(palette::TEXT_MUTED),
        );
    } else {
        let current_id = state.queue.current.as_ref().map(|t| t.id.as_str());
        let mut local_list = column![].spacing(4).width(Length::Fill);
        for (idx, track) in local_tracks.iter().enumerate() {
            let is_curr = current_id == Some(track.id.as_str());
            let missing = is_local_track_missing(track);
            let track_row = nover_track_row(
                state,
                track,
                is_curr,
                true,
                Message::PlayLocalTrack { start_index: idx },
            );
            let mut full_row = row![track_row].spacing(4).align_y(Vertical::Center);
            if missing {
                full_row = full_row.push(
                    container(
                        text("Нет файла")
                            .size(10)
                            .font(typo::FONT_MONO)
                            .color(palette::WARNING),
                    )
                    .padding([3, 7])
                    .style(theme::status_badge(palette::WARNING_BG, palette::WARNING)),
                );
            }
            full_row = full_row.push(
                button(icons::x(13.0, palette::TEXT_MUTED))
                    .padding(6)
                    .style(theme::ghost_button)
                    .on_press(Message::RemoveLocalTrack(track.id.clone())),
            );
            local_list = local_list.push(full_row);
        }
        local_body = local_body.push(local_list);
    }

    content = content.push(
        container(local_body)
            .padding(20)
            .width(Length::Fill)
            .style(theme::glass_card_container(accent)),
    );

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

/// Sleek matte-charcoal pill toast with smooth fade + vertical slide entrance/exit animation.
pub fn toast_overlay<'a>(toast: &'a Toast, accent: Color, progress: f32) -> Element<'a, Message> {
    let p = progress.clamp(0.0, 1.0);
    let text_color = fade_color(
        if toast.is_error {
            palette::DANGER
        } else {
            palette::WHITE
        },
        p,
    );

    let banner = container(
        row![
            text(&toast.message)
                .size(13)
                .font(typo::FONT_MEDIUM)
                .color(text_color),
            button(icons::x(13.0, fade_color(palette::TEXT_SECONDARY, p)))
                .padding(4)
                .style(theme::ghost_button)
                .on_press(Message::DismissToast),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    )
    .padding([10, 18])
    .style(move |_theme| {
        let base = theme::toast_container(accent, toast.is_error)(_theme);
        container::Style {
            background: base.background.map(|bg| match bg {
                iced::Background::Color(c) => iced::Background::Color(fade_color(c, p)),
                other => other,
            }),
            border: iced::Border {
                color: fade_color(base.border.color, p),
                ..base.border
            },
            ..base
        }
    });

    let slide_offset = (1.0 - p) * 14.0;

    container(banner)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Bottom)
        .padding(Padding {
            top: 0.0,
            right: 20.0,
            bottom: (layout::PLAYER_DOCK_TOTAL_HEIGHT + 16.0 - slide_offset).max(8.0),
            left: 20.0,
        })
        .into()
}
