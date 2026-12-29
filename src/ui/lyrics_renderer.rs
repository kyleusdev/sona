use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, rich_text, row, scrollable, space, span, text_input,
};
use iced::{Background, Border, Color, Element, Length, Padding};

use crate::app::i18n::{self, t};
use crate::app::message::Message;
use crate::app::state::{AppState, lyrics_scrollable_id};
use crate::app::theme::{self, typo};
use crate::storage::config::Language;
use crate::ui::animated_controls::animated_collapse;
use crate::ui::animation_presets::{MotionCurve, lerp};
use crate::ui::icons;
use crate::ui::smooth_scroll::{
    ScrollAxis, motion_text as text, smooth_scroll, smooth_scroll_with_extra_blur,
    velocity_to_blur_px,
};
use crate::ytm::lyrics::{
    LyricLine, LyricsData, LyricsEntry, LyricsSyncEngine, LyricsSyncMode, OFFSET_STEP_MS,
    WordHighlightState,
};

/// Minimum instrumental intro/break gap (ms) that receives a permanent fixed-height interlude
/// slot so breathing dots fade in/out cleanly with **zero** vertical layout jumps.
const INTRO_INTERLUDE_THRESHOLD_MS: u64 = 3_500;
const BREAK_INTERLUDE_THRESHOLD_MS: u64 = 2_500;

fn has_intro_interlude(lines: &[LyricLine]) -> bool {
    lines
        .first()
        .is_some_and(|l| l.timestamp_ms >= INTRO_INTERLUDE_THRESHOLD_MS)
}

fn has_break_after(lines: &[LyricLine], idx: usize) -> bool {
    let Some(curr) = lines.get(idx) else {
        return false;
    };
    let Some(next) = lines.get(idx + 1) else {
        return false;
    };
    curr.end_ms
        .is_some_and(|end| next.timestamp_ms.saturating_sub(end) >= BREAK_INTERLUDE_THRESHOLD_MS)
}

/// Estimated per-line vertical weight used for accurate viewport-centered auto-scrolling across
/// single-line and wrapped multi-line lyrics (matches the fixed-height row metrics exactly).
pub fn compute_centered_scroll_offset(lines: &[LyricLine], target_idx: usize) -> f32 {
    if lines.len() <= 1 {
        return 0.0;
    }
    let idx = target_idx.min(lines.len() - 1);

    let line_height_estimate = |line: &LyricLine| -> f32 {
        let chars = line.text.chars().count();
        let explicit_breaks = line.text.matches('\n').count();
        let wrapped_rows = (chars / 26).saturating_add(1) + explicit_breaks;
        // 30px extra-bold font * 1.28 line-height + generous 22px spacing
        (wrapped_rows as f32 * 38.5) + 28.0
    };

    let mut cumulative = Vec::with_capacity(lines.len());
    let mut running = if has_intro_interlude(lines) {
        30.0_f32
    } else {
        0.0_f32
    };
    for (i, l) in lines.iter().enumerate() {
        let h = line_height_estimate(l);
        cumulative.push(running + h * 0.5);
        running += h;
        if has_break_after(lines, i) {
            running += 30.0;
        }
    }

    let first_center = cumulative[0];
    let last_center = cumulative[lines.len() - 1];
    let span = (last_center - first_center).max(1.0);
    ((cumulative[idx] - first_center) / span).clamp(0.0, 1.0)
}

/// Renders the complete synced / word-karaoke / plain lyrics panel with:
/// - Clear sync-mode & provenance bar (`Караоке · по словам` / `Синхронизированный текст` / `Без синхронизации`)
/// - Manual offset controls (`-100мс` / `+0мс` / `+100мс`)
/// - Optional word-highlighting toggle when Enhanced LRC word timestamps exist
/// - Inline local `.lrc` file / pasted LRC loader
/// - Smoothly transitioned active line with real word-by-word karaoke sweep & intra-line progress rail.
pub fn view<'a>(state: &'a AppState, accent: Color) -> Element<'a, Message> {
    view_with_reveal(state, accent, 1.0)
}

/// Renders the lyrics panel with a continuous `reveal` (`0.0..=1.0`) opacity factor so
/// Fullscreen Lyrics can glide and dissolve directly over the blurred cover backdrop
/// without any rectangular scrim box.
pub fn view_with_reveal<'a>(
    state: &'a AppState,
    accent: Color,
    reveal: f32,
) -> Element<'a, Message> {
    let reveal = reveal.clamp(0.0, 1.0);
    if reveal < 0.015 {
        return space::horizontal()
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }
    let lang = state.lang();
    let Some(curr) = &state.queue.current else {
        return empty_lyrics_state(
            lang,
            t(lang, "Нет активного трека", "No active track"),
            t(
                lang,
                "Включите композицию, чтобы увидеть синхронизированный текст.",
                "Play a song to view synchronized lyrics.",
            ),
            false,
            false,
        );
    };

    let is_loading = state.lyrics_loading_for.as_deref() == Some(curr.id.as_str());
    let entry_opt = state.lyrics_cache.peek_entry(&curr.id);

    let mut panel_col = column![]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill);

    // Keep fixed 3-child column `[toolbar_slot, import_slot, body_slot]` so fading controls or
    // opening/closing the .lrc import bar NEVER shifts `body_slot`'s widget index and resets scroll!
    let controls_alpha = (state.fullscreen_controls_opacity() * reveal).clamp(0.0, 1.0);
    let toolbar_slot: Element<'_, Message> = if controls_alpha > 0.02 {
        container(lyrics_toolbar(state, entry_opt, accent, controls_alpha))
            .width(Length::Fill)
            .height(Length::Fixed(30.0))
            .align_y(Vertical::Center)
            .into()
    } else {
        container(space::horizontal())
            .width(Length::Fill)
            .height(Length::Fixed(30.0))
            .into()
    };
    panel_col = panel_col.push(toolbar_slot);

    let import_t = state
        .anim
        .lyrics_import
        .interpolate(0.0_f32, 1.0_f32, state.anim.now);
    panel_col = panel_col.push(animated_collapse(
        import_t,
        54.0,
        local_lrc_loader_bar(state, accent),
    ));

    if is_loading && entry_opt.is_none() {
        panel_col = panel_col.push(loading_lyrics_state(lang, state.anim.time));
        return panel_col.into();
    }

    if let Some(err) = &state.lyrics_error
        && entry_opt.is_none()
    {
        panel_col = panel_col.push(empty_lyrics_state(
            lang,
            t(lang, "Не удалось загрузить текст", "Failed to load lyrics"),
            err,
            true,
            true,
        ));
        return panel_col.into();
    }

    let Some(entry) = entry_opt else {
        panel_col = panel_col.push(loading_lyrics_state(lang, state.anim.time));
        return panel_col.into();
    };

    let body: Element<'_, Message> = match &entry.data {
        LyricsData::Synced(lines) => synced_lyrics_list(state, entry, lines, accent, reveal),
        LyricsData::Plain(lines) => plain_lyrics_list(lang, lines, reveal),
        LyricsData::Instrumental => empty_lyrics_state(
            lang,
            t(lang, "Инструментальный трек", "Instrumental track"),
            t(
                lang,
                "Вокальная партия отсутствует. Вы можете загрузить свой .lrc файл выше.",
                "No vocal track detected. You can load a custom .lrc file above.",
            ),
            false,
            true,
        ),
        LyricsData::NotFound => empty_lyrics_state(
            lang,
            t(lang, "Текст не найден", "Lyrics not found"),
            t(
                lang,
                "В базах Musixmatch и LRCLIB пока нет точного текста. Повторите поиск или загрузите локальный .lrc файл.",
                "No verified lyrics found on Musixmatch or LRCLIB. Retry or load a local .lrc file.",
            ),
            true,
            true,
        ),
    };

    panel_col.push(body).into()
}

fn lyrics_toolbar<'a>(
    state: &'a AppState,
    entry: Option<&'a LyricsEntry>,
    accent: Color,
    controls_alpha: f32,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let lang = state.lang();
    let mode = entry
        .map(LyricsEntry::sync_mode)
        .unwrap_or(LyricsSyncMode::NotFound);
    let source_label = entry
        .map(|e| e.source.label_localized(lang.is_en()))
        .unwrap_or("Musixmatch");
    let compact_mode_label = match mode {
        LyricsSyncMode::WordSynced => t(lang, "Караоке", "Karaoke"),
        LyricsSyncMode::LineSynced => t(lang, "Синхро", "Synced"),
        LyricsSyncMode::Unsynced => t(lang, "Обычный текст", "Plain"),
        LyricsSyncMode::Instrumental => t(lang, "Инструментал", "Instrumental"),
        LyricsSyncMode::NotFound => t(lang, "Нет текста", "No lyrics"),
    };

    let (badge_fg, badge_bg, badge_border) = match mode {
        LyricsSyncMode::WordSynced => (
            theme::with_alpha(tk.fullscreen_text, controls_alpha),
            theme::with_alpha(tk.fullscreen_text, 0.12 * controls_alpha),
            theme::with_alpha(tk.fullscreen_text, 0.22 * controls_alpha),
        ),
        LyricsSyncMode::LineSynced => (
            theme::with_alpha(tk.fullscreen_text, controls_alpha),
            theme::with_alpha(tk.fullscreen_text, 0.08 * controls_alpha),
            theme::with_alpha(tk.fullscreen_text, 0.12 * controls_alpha),
        ),
        LyricsSyncMode::Unsynced => (
            theme::with_alpha(tk.warning, controls_alpha),
            theme::with_alpha(tk.warning, 0.12 * controls_alpha),
            theme::with_alpha(tk.warning, 0.35 * controls_alpha),
        ),
        LyricsSyncMode::Instrumental | LyricsSyncMode::NotFound => (
            theme::with_alpha(tk.fullscreen_muted, controls_alpha),
            theme::with_alpha(tk.fullscreen_text, 0.05 * controls_alpha),
            theme::with_alpha(tk.fullscreen_text, 0.09 * controls_alpha),
        ),
    };

    let mut left_group = row![
        container(
            text(format!("{compact_mode_label} · {source_label}"))
                .size(10)
                .font(typo::FONT_MONO)
                .color(badge_fg),
        )
        .padding([4, 9])
        .style(theme::status_badge(badge_bg, badge_border)),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    // Only offer word-highlight toggle when true word-level timestamps exist (never fabricate for line-synced!).
    if mode == LyricsSyncMode::WordSynced {
        let active = state.lyrics_word_highlight_enabled;
        left_group = left_group.push(
            button(
                text(if active {
                    t(lang, "Слова: вкл", "Words: on")
                } else {
                    t(lang, "Слова: выкл", "Words: off")
                })
                .size(10)
                .font(typo::medium()),
            )
            .padding([4, 8])
            .style(theme::source_filter_pill(active, accent))
            .on_press(Message::ToggleLyricsWordHighlight),
        );
    }

    let centered = state.config.appearance.lyrics_centered;
    left_group = left_group.push(
        button(
            text(if centered {
                t(lang, "По центру", "Centered")
            } else {
                t(lang, "По левому", "Left")
            })
            .size(10)
            .font(typo::medium()),
        )
        .padding([4, 8])
        .style(theme::source_filter_pill(centered, accent))
        .on_press(Message::ToggleLyricsCentered(!centered)),
    );

    let mut right_group = row![].spacing(4).align_y(Vertical::Center);

    // Offset adjustment controls only when synchronized lyrics are loaded.
    if let Some(e) = entry
        && mode.is_synced()
    {
        let user_off = e.user_offset_ms;
        let ms_unit = t(lang, "мс", "ms");
        let offset_text = if user_off > 0 {
            format!("+{user_off}{ms_unit}")
        } else {
            format!("{user_off}{ms_unit}")
        };

        let offset_strip =
            container(
                row![
                    button(text("−").size(12).font(typo::bold()))
                        .padding([2, 7])
                        .style(theme::ghost_button)
                        .on_press(Message::LyricsOffsetAdjust(-OFFSET_STEP_MS)),
                    button(text(offset_text).size(10).font(typo::FONT_MONO).color(
                        if user_off != 0 {
                            tk.fullscreen_text
                        } else {
                            tk.fullscreen_muted
                        }
                    ),)
                    .padding([3, 6])
                    .style(theme::ghost_button)
                    .on_press(Message::LyricsOffsetReset),
                    button(text("+").size(12).font(typo::bold()))
                        .padding([2, 7])
                        .style(theme::ghost_button)
                        .on_press(Message::LyricsOffsetAdjust(OFFSET_STEP_MS)),
                ]
                .spacing(1)
                .align_y(Vertical::Center),
            )
            .padding([1, 3])
            .style(theme::segmented_bar_container);

        right_group = right_group.push(offset_strip);
    }

    if matches!(
        mode,
        LyricsSyncMode::WordSynced | LyricsSyncMode::LineSynced | LyricsSyncMode::Unsynced
    ) {
        right_group = right_group.push(
            button(icons::copy(12.0, tk.fullscreen_muted))
                .padding([5, 7])
                .style(theme::ghost_button)
                .on_press(Message::CopyCurrentLyrics),
        );
    }

    right_group = right_group.push(
        button(
            row![
                icons::folder_plus(12.0, tk.fullscreen_text),
                text(".lrc").size(10).font(typo::FONT_MONO),
            ]
            .spacing(5)
            .align_y(Vertical::Center),
        )
        .padding([4, 9])
        .style(theme::source_filter_pill(state.lyrics_import_open, accent))
        .on_press(Message::ToggleLyricsImportPanel),
    );

    row![left_group, space::horizontal(), right_group]
        .spacing(8)
        .padding([0, 6])
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
}

fn local_lrc_loader_bar<'a>(state: &'a AppState, accent: Color) -> Element<'a, Message> {
    let lang = state.lang();
    container(
        row![
            text_input(
                t(
                    lang,
                    "Путь к локальному .lrc файлу или вставьте строки [00:12.00]...",
                    "Path to a local .lrc file or paste [00:12.00] lines...",
                ),
                &state.lyrics_import_input
            )
            .on_input(Message::LyricsImportInputChanged)
            .on_submit(Message::LyricsImportSubmit)
            .padding([7, 10])
            .size(12)
            .style(theme::quiet_input)
            .width(Length::Fill),
            button(
                text(t(lang, "Загрузить", "Load"))
                    .size(11)
                    .font(typo::medium())
            )
            .padding([7, 12])
            .style(theme::accent_button_tinted(accent))
            .on_press(Message::LyricsImportSubmit),
            button(icons::x(14.0, state.tokens.muted))
                .padding(6)
                .style(theme::ghost_button)
                .on_press(Message::ToggleLyricsImportPanel),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .padding(8)
    .width(Length::Fill)
    .style(theme::glass_card_container(accent))
    .into()
}

fn synced_lyrics_list<'a>(
    state: &'a AppState,
    entry: &'a LyricsEntry,
    lines: &'a [LyricLine],
    accent: Color,
    reveal: f32,
) -> Element<'a, Message> {
    let sync = &state.lyrics_sync;
    let active_idx = sync.active_line;
    let prev_idx = state.anim.prev_active_lyric_line;
    let line_t = state.anim.lyric_line_transition.progress(state.anim.now);
    let word_karaoke_on = state.lyrics_word_highlight_enabled;

    let mut list = column![].spacing(18).width(Length::Fill);

    let centered = state.config.appearance.lyrics_centered;

    // Permanent fixed-height intro slot whenever the song starts with a >= 3.5s instrumental intro
    // so progressive countdown dots fade in/out cleanly with zero layout jump when vocals begin.
    if has_intro_interlude(lines) {
        let intro_active = sync.in_interlude && sync.next_line == Some(0);
        let intro_progress = if intro_active {
            let end_ms = lines[0].timestamp_ms.max(1) as f32;
            Some((sync.effective_ms.max(0) as f32 / end_ms).clamp(0.0, 1.0))
        } else {
            None
        };
        list = list.push(interlude_slot(
            state.anim.time,
            state.player.playback_state.is_playing(),
            intro_active,
            intro_progress,
            accent,
            reveal,
            centered,
        ));
    }

    // Dotify bold lyrics typography (30px bold, generous spacing, 100% / 55% / 25% opacity tiers).
    const SYNCED_FONT_SIZE: f32 = 30.0;
    let accent_tint = theme::accent_bright(accent);
    let anchor_idx = active_idx.or(sync.next_line).unwrap_or(0);
    let show_pill = state.config.appearance.lyrics_active_pill;
    let align_x = if centered {
        Horizontal::Center
    } else {
        Horizontal::Left
    };

    for (idx, line) in lines.iter().enumerate() {
        let is_active = active_idx == Some(idx);
        let is_outgoing = !is_active && prev_idx == Some(idx) && line_t < 0.99;
        let is_passed = match active_idx {
            Some(a) => idx < a,
            None => sync.next_line.is_some_and(|n| idx < n),
        };
        let dist = idx.abs_diff(anchor_idx);

        // Smooth distance-based opacity dissolve directly into the blurred cover-art backdrop
        // (eliminates opaque black rectangular scrims while keeping active focus crisp).
        // When auto-scroll is paused for manual reading, lift distant lines for effortless browsing.
        let target_inactive_alpha = if !state.lyrics_auto_scroll {
            match dist {
                0 | 1 => 0.62,
                2 => 0.48,
                _ => 0.36,
            }
        } else {
            match dist {
                0 | 1 => 0.54,
                2 => 0.30,
                3 => 0.17,
                4 => 0.09,
                _ => {
                    if is_passed {
                        0.04
                    } else {
                        0.055
                    }
                }
            }
        };

        let base_alpha = (if is_active {
            lerp(0.55, 1.0, line_t)
        } else if is_outgoing {
            lerp(0.70, target_inactive_alpha, line_t)
        } else {
            target_inactive_alpha
        }) * reveal;

        let active_emphasis = (if is_active {
            line_t
        } else if is_outgoing {
            1.0 - line_t
        } else {
            0.0
        }) * reveal;

        let next_line_start = lines.get(idx + 1).map(|l| l.timestamp_ms);
        let line_end_ms = line.end_ms.or(next_line_start);

        // Honest sync: smooth word/letter fill ONLY when genuine word timestamps exist.
        // For line-synced LRC, highlight the entire line cleanly at 100% white without fabricating timings.
        let line_widget: Element<'_, Message> =
            if is_active && word_karaoke_on && line.has_word_sync() {
                word_spotlight_timed_line(
                    line,
                    line_end_ms,
                    sync.effective_ms,
                    SYNCED_FONT_SIZE,
                    accent_tint,
                    align_x,
                    reveal,
                )
            } else {
                let text_color = Color::from_rgba(1.0, 1.0, 1.0, base_alpha);
                text(&line.text)
                    .size(SYNCED_FONT_SIZE)
                    .line_height(1.28)
                    .font(typo::bold())
                    .align_x(align_x)
                    .color(text_color)
                    .width(Length::Fill)
                    .into()
            };

        let row_body: Element<'_, Message> = if show_pill {
            let bar_alpha = (active_emphasis * 0.85).clamp(0.0, 0.88);
            let bar_color = Color::from_rgba(
                lerp(1.0, accent_tint.r, 0.35),
                lerp(1.0, accent_tint.g, 0.35),
                lerp(1.0, accent_tint.b, 0.35),
                bar_alpha,
            );
            let left_bar = container(space::horizontal())
                .width(Length::Fixed(3.0))
                .height(Length::Fixed(28.0))
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(bar_color)),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            row![left_bar, container(line_widget).width(Length::Fill)]
                .spacing(12)
                .align_y(Vertical::Center)
                .width(Length::Fill)
                .into()
        } else {
            container(line_widget).width(Length::Fill).into()
        };

        let seek_target =
            LyricsSyncEngine::seek_target_for_line(line, entry.lrc_offset_ms, entry.user_offset_ms);

        let line_btn = button(row_body)
            .width(Length::Fill)
            .padding(if show_pill { [10, 12] } else { [6, 8] })
            .style(lyric_row_style(
                is_active && show_pill,
                if show_pill { active_emphasis } else { 0.0 },
                base_alpha,
                accent_tint,
            ))
            .on_press(Message::SeekTo(seek_target));

        list = list.push(line_btn);

        // Fixed-height interlude slot whenever the LRC document declares an explicit >= 2.5s break
        // after this line; progressive dots fill smoothly without shifting surrounding lyrics.
        if has_break_after(lines, idx) {
            let break_active = sync.in_interlude && sync.next_line == Some(idx + 1);
            let break_progress = if break_active {
                let start = line.end_ms.unwrap_or(line.timestamp_ms);
                let end = lines
                    .get(idx + 1)
                    .map(|l| l.timestamp_ms)
                    .unwrap_or(start + 1);
                let span = end.saturating_sub(start).max(1) as f32;
                let elapsed = (sync.effective_ms - start as i64).max(0) as f32;
                Some((elapsed / span).clamp(0.0, 1.0))
            } else {
                None
            };
            list = list.push(interlude_slot(
                state.anim.time,
                state.player.playback_state.is_playing(),
                break_active,
                break_progress,
                accent,
                reveal,
                centered,
            ));
        }
    }

    let scroll_view = scrollable(
        container(list)
            .padding(Padding {
                top: 132.0,
                right: 18.0,
                bottom: 280.0,
                left: 4.0,
            })
            .width(Length::Fill),
    )
    .id(lyrics_scrollable_id())
    .direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(4)
            .scroller_width(4)
            .margin(2),
    ))
    .style(|_theme, status| {
        let hovered = matches!(
            status,
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. }
        );
        let scroller_alpha = if hovered { 0.32 } else { 0.08 };
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(Color::from_rgba(1.0, 1.0, 1.0, scroller_alpha)),
                border: Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                shadow: iced::Shadow::default(),
                icon: Color::TRANSPARENT,
            },
        }
    })
    .on_scroll(|vp| Message::LyricsScrolled {
        relative_y: vp.relative_offset().y,
        scrollable_height: (vp.content_bounds().height - vp.bounds().height).max(0.0),
    })
    .height(Length::Fill)
    .width(Length::Fill);

    let tk = state.tokens;
    let lang = state.lang();

    // Keep fixed 2-slot Stack `[scroll_view, resume_pill_slot]` and fixed 2-row Column
    // `[main_lyrics, footer_slot]` so toggling auto-scroll or fading mouse controls NEVER
    // alters the widget topology or resets the lyrics scroll position to the top!
    let resume_pill_slot: Element<'_, Message> = if !state.lyrics_auto_scroll {
        container(
            button(
                row![
                    icons::refresh_cw(12.0, tk.on_accent),
                    text(t(lang, "Вернуться к строке", "Resume auto-scroll"))
                        .size(11)
                        .font(typo::medium()),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([7, 14])
            .style(theme::hero_primary_pill)
            .on_press(Message::ResumeLyricsAutoScroll),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Right)
        .align_y(Vertical::Bottom)
        .padding(Padding {
            top: 0.0,
            right: 16.0,
            bottom: 14.0,
            left: 0.0,
        })
        .into()
    } else {
        space::horizontal()
            .width(Length::Fixed(0.0))
            .height(Length::Fixed(0.0))
            .into()
    };

    let auto_blur_px = if state.lyrics_auto_scroll && state.anim.lyrics_scroll_driving {
        let est_span_px = (lines.len() as f32 * 66.0).max(240.0);
        velocity_to_blur_px(-state.anim.lyrics_scroll_spring.velocity * est_span_px)
    } else {
        0.0
    };
    let smooth_scroll_view =
        smooth_scroll_with_extra_blur(scroll_view, ScrollAxis::Vertical, auto_blur_px);

    let main_lyrics: Element<'_, Message> =
        iced::widget::Stack::with_children(vec![smooth_scroll_view, resume_pill_slot])
            .width(Length::Fill)
            .height(Length::Fill)
            .into();

    let controls_alpha = state.fullscreen_controls_opacity();
    let footer_slot: Element<'_, Message> = if controls_alpha > 0.02 {
        container(
            row![
                text(t(
                    lang,
                    "Нажмите на строку для перехода",
                    "Click a line to seek",
                ))
                .size(11)
                .color(theme::with_alpha(tk.fullscreen_subtle, controls_alpha)),
                space::horizontal(),
                if entry.lrc_offset_ms != 0 {
                    text(format!(
                        "LRC {:+}{}",
                        entry.lrc_offset_ms,
                        t(lang, "мс", "ms")
                    ))
                    .size(10)
                    .font(typo::FONT_MONO)
                    .color(theme::with_alpha(tk.fullscreen_subtle, controls_alpha))
                } else {
                    text(i18n::lines_count(lang, lines.len()))
                        .size(10)
                        .font(typo::FONT_MONO)
                        .color(theme::with_alpha(tk.fullscreen_subtle, controls_alpha))
                },
            ]
            .padding([4, 12])
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(24.0))
        .into()
    } else {
        container(space::horizontal())
            .width(Length::Fill)
            .height(Length::Fixed(24.0))
            .into()
    };

    column![main_lyrics, footer_slot]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// A single word slice split from a lyric line while preserving exact punctuation and trailing
/// whitespace so `rich_text` renders with zero glyph shift or missing characters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordSpanSlice<'a> {
    pub core: &'a str,
    pub trailing_ws: &'a str,
    pub weight: f32,
}

/// Splits a lyric line into word slices preserving exact UTF-8 characters, punctuation, and
/// trailing whitespace, assigning natural vocal reading weights for smooth line-synced pacing.
pub fn split_words_preserving_spacing(text: &str) -> Vec<WordSpanSlice<'_>> {
    let mut out = Vec::new();
    let mut idx = 0usize;
    let len = text.len();

    while idx < len {
        let word_start = idx;
        while idx < len {
            let Some(ch) = text[idx..].chars().next() else {
                break;
            };
            if ch.is_whitespace() {
                break;
            }
            idx += ch.len_utf8();
        }
        let core_end = idx;
        while idx < len {
            let Some(ch) = text[idx..].chars().next() else {
                break;
            };
            if !ch.is_whitespace() {
                break;
            }
            idx += ch.len_utf8();
        }
        let core = &text[word_start..core_end];
        let trailing_ws = &text[core_end..idx];
        if core.is_empty() && trailing_ws.is_empty() {
            break;
        }
        let char_len = core.chars().count().max(1) as f32;
        let pause_bonus = match core.chars().last() {
            Some(',' | ';' | ':') => 0.35,
            Some('.' | '!' | '?' | '…' | '—') => 0.55,
            _ => 0.0,
        };
        let weight = if core.is_empty() {
            0.15
        } else {
            char_len.powf(0.85) + 0.75 + pause_bonus
        };
        out.push(WordSpanSlice {
            core,
            trailing_ws,
            weight,
        });
    }
    out
}

/// Estimates the song's real vocal tempo (ms per character) from its own dense synced lines
/// (30th percentile across lines with `>= 10` chars), so line-synced word spotlight pacing
/// stays tightly locked to the singer instead of dragging across trailing breaths or instrumental gaps.
pub fn estimate_song_ms_per_char(lines: &[LyricLine]) -> f32 {
    let mut samples: Vec<f32> = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        let chars = line.text.chars().count();
        if chars < 10 {
            continue;
        }
        let end_ms = line
            .end_ms
            .or_else(|| lines.get(idx + 1).map(|n| n.timestamp_ms));
        let Some(end) = end_ms.filter(|&e| e > line.timestamp_ms) else {
            continue;
        };
        let gap = end - line.timestamp_ms;
        if (400..=6_500).contains(&gap) {
            samples.push(gap as f32 / chars as f32);
        }
    }
    if samples.is_empty() {
        return 68.0;
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    let p30_idx = ((samples.len() as f32 - 1.0) * 0.30).round() as usize;
    samples[p30_idx.min(samples.len() - 1)].clamp(45.0, 92.0)
}

/// Computes the effective vocal duration (ms) for a line-synced lyric line so trailing silences
/// or instrumental breaks after the line never cause word highlights to crawl behind the singer.
pub fn paced_vocal_duration_ms(
    line: &LyricLine,
    line_end_ms: Option<u64>,
    song_ms_per_char: f32,
) -> f32 {
    let chars = line.text.chars().count().max(1) as f32;
    let estimated_vocal_ms = (chars * song_ms_per_char + 180.0).clamp(650.0, 5_500.0);
    match line_end_ms.filter(|&e| e > line.timestamp_ms) {
        Some(end) => {
            let raw_gap = (end - line.timestamp_ms) as f32;
            // If explicit `end_ms` exists, trust it with a tiny lead; otherwise cap at estimated vocal pace.
            if line.end_ms.is_some() {
                (raw_gap * 0.92).max(250.0)
            } else {
                (raw_gap * 0.88).min(estimated_vocal_ms).max(250.0)
            }
        }
        None => estimated_vocal_ms,
    }
}

/// Smooth bell envelope (`0.0 -> 1.0 -> 0.0`) driving the subtle translucent glass highlight pill
/// around the actively sung word with crisp onset so fast words remain legible and responsive.
pub fn word_spotlight_envelope(progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    if p < 0.08 {
        MotionCurve::EaseOutCubic.sample(p / 0.08)
    } else if p > 0.90 {
        1.0 - MotionCurve::EaseInOutCubic.sample((p - 0.90) / 0.10)
    } else {
        1.0
    }
}

fn split_trailing_whitespace(s: &str) -> (&str, &str) {
    let trimmed = s.trim_end_matches(char::is_whitespace);
    let split = trimmed.len();
    (&s[..split], &s[split..])
}

/// Smooth continuous letter-by-letter luminous wipe across an actively sung word:
/// sung prefix stays bright `#FFFFFF`, the moving vocal frontier glides smoothly through
/// adjacent characters with a soft 2-character feather, and unsung suffix remains dimmed (`0.30`).
fn emit_active_word_spans<'a>(
    spans: &mut Vec<iced::widget::text::Span<'a, (), iced::Font>>,
    core: &'a str,
    trailing_ws: &'a str,
    progress: f32,
    font_size: f32,
    _accent_tint: Color,
    reveal: f32,
) {
    const UPCOMING_ALPHA: f32 = 0.30;
    let p = progress.clamp(0.0, 1.0);

    if !core.is_empty() {
        let char_indices: Vec<(usize, char)> = core.char_indices().collect();
        let n = char_indices.len();
        if n <= 1 {
            let alpha = lerp(UPCOMING_ALPHA, 1.0, MotionCurve::EaseOutCubic.sample(p)) * reveal;
            spans.push(
                span(core)
                    .font(typo::bold())
                    .size(font_size)
                    .line_height(1.28)
                    .color(Color::from_rgba(1.0, 1.0, 1.0, alpha)),
            );
        } else {
            let cursor = p * (n as f32 + 1.2);
            let full_idx = (cursor.floor() as isize - 1).clamp(0, n as isize) as usize;
            let frontier_end = (full_idx + 2).min(n);

            // 1. Fully sung prefix (100% pure white)
            if full_idx > 0 {
                let end_byte = char_indices
                    .get(full_idx)
                    .map(|&(b, _)| b)
                    .unwrap_or(core.len());
                spans.push(
                    span(&core[..end_byte])
                        .font(typo::bold())
                        .size(font_size)
                        .line_height(1.28)
                        .color(Color::from_rgba(1.0, 1.0, 1.0, reveal)),
                );
            }

            // 2. Smooth 2-character gliding frontier across letters
            for i in full_idx..frontier_end {
                let start_b = char_indices[i].0;
                let end_b = char_indices
                    .get(i + 1)
                    .map(|&(b, _)| b)
                    .unwrap_or(core.len());
                let local_p = (cursor - i as f32).clamp(0.0, 1.0);
                let alpha = lerp(
                    UPCOMING_ALPHA,
                    1.0,
                    MotionCurve::EaseOutCubic.sample(local_p),
                ) * reveal;
                spans.push(
                    span(&core[start_b..end_b])
                        .font(typo::bold())
                        .size(font_size)
                        .line_height(1.28)
                        .color(Color::from_rgba(1.0, 1.0, 1.0, alpha)),
                );
            }

            // 3. Remaining unsung suffix
            if frontier_end < n {
                let start_b = char_indices[frontier_end].0;
                spans.push(
                    span(&core[start_b..])
                        .font(typo::bold())
                        .size(font_size)
                        .line_height(1.28)
                        .color(Color::from_rgba(1.0, 1.0, 1.0, UPCOMING_ALPHA * reveal)),
                );
            }
        }
    }

    if !trailing_ws.is_empty() {
        let ws_alpha = (if p > 0.88 { 0.96 } else { UPCOMING_ALPHA }) * reveal;
        spans.push(
            span(trailing_ws)
                .font(typo::bold())
                .size(font_size)
                .line_height(1.28)
                .color(Color::from_rgba(1.0, 1.0, 1.0, ws_alpha)),
        );
    }
}

/// Emits an already-sung word on the active line, keeping the sung portion radiant white (`0.96`).
fn emit_passed_word_spans<'a>(
    spans: &mut Vec<iced::widget::text::Span<'a, (), iced::Font>>,
    core: &'a str,
    trailing_ws: &'a str,
    settle: f32,
    font_size: f32,
    _accent_tint: Color,
    reveal: f32,
) {
    let s = MotionCurve::EaseOutCubic.sample(settle.clamp(0.0, 1.0));
    let alpha = lerp(1.0, 0.96, s) * reveal;

    if !core.is_empty() {
        spans.push(
            span(core)
                .font(typo::bold())
                .size(font_size)
                .line_height(1.28)
                .color(Color::from_rgba(1.0, 1.0, 1.0, alpha)),
        );
    }

    if !trailing_ws.is_empty() {
        spans.push(
            span(trailing_ws)
                .font(typo::bold())
                .size(font_size)
                .line_height(1.28)
                .color(Color::from_rgba(1.0, 1.0, 1.0, alpha)),
        );
    }
}

/// Renders a true word-synchronized active line (Musixmatch RichSync / Enhanced LRC)
/// with smooth letter-by-letter luminous progression.
fn word_spotlight_timed_line<'a>(
    line: &'a LyricLine,
    line_end_ms: Option<u64>,
    effective_ms: i64,
    font_size: f32,
    accent_tint: Color,
    align_x: Horizontal,
    reveal: f32,
) -> Element<'a, Message> {
    let mut spans: Vec<iced::widget::text::Span<'a, (), iced::Font>> =
        Vec::with_capacity(line.words.len() * 3 + 2);

    for (w_idx, word) in line.words.iter().enumerate() {
        let next_start = line.words.get(w_idx + 1).map(|n| n.start_ms);
        let word_state = LyricsSyncEngine::word_state(word, next_start, line_end_ms, effective_ms);
        let (core, trailing_ws) = split_trailing_whitespace(word.text.as_str());

        match word_state {
            WordHighlightState::Upcoming => {
                spans.push(
                    span(word.text.as_str())
                        .font(typo::bold())
                        .size(font_size)
                        .line_height(1.28)
                        .color(Color::from_rgba(1.0, 1.0, 1.0, 0.30 * reveal)),
                );
            }
            WordHighlightState::Active { progress } => {
                emit_active_word_spans(
                    &mut spans,
                    core,
                    trailing_ws,
                    progress,
                    font_size,
                    accent_tint,
                    reveal,
                );
            }
            WordHighlightState::Passed => {
                let end_ms = LyricsSyncEngine::effective_word_end_ms(word, next_start, line_end_ms);
                let elapsed_after = (effective_ms - end_ms as i64).max(0) as f32;
                let settle = (elapsed_after / 260.0).clamp(0.0, 1.0);
                emit_passed_word_spans(
                    &mut spans,
                    core,
                    trailing_ws,
                    settle,
                    font_size,
                    accent_tint,
                    reveal,
                );
            }
        }
    }

    rich_text(spans).align_x(align_x).width(Length::Fill).into()
}

fn plain_lyrics_list<'a>(lang: Language, lines: &'a [String], reveal: f32) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let mut list = column![].spacing(12).width(Length::Fill);

    for line in lines {
        if line.trim().is_empty() {
            list = list.push(space::vertical().height(Length::Fixed(10.0)));
        } else {
            list = list.push(
                text(line)
                    .size(19)
                    .font(typo::medium())
                    .color(theme::with_alpha(tk.fullscreen_text, 0.84 * reveal)),
            );
        }
    }

    let scroll = smooth_scroll(
        scrollable(
            container(list)
                .padding(Padding {
                    top: 28.0,
                    right: 16.0,
                    bottom: 100.0,
                    left: 10.0,
                })
                .width(Length::Fill),
        )
        .id(lyrics_scrollable_id())
        .height(Length::Fill)
        .width(Length::Fill),
    );

    let note = container(
        text(t(
            lang,
            "Таймкоды недоступны — отображён обычный текст. Можно загрузить свой .lrc выше.",
            "Timestamps unavailable — showing plain lyrics. You can load a .lrc file above.",
        ))
        .size(11)
        .color(theme::with_alpha(
            tk.fullscreen_subtle,
            tk.fullscreen_subtle.a * reveal,
        )),
    )
    .padding([4, 10]);

    column![scroll, note]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Fixed-height instrumental interlude slot featuring Apple Music–style progressive countdown dots
/// that fill sequentially left-to-right based on real elapsed interlude progress (zero layout jump)
/// and match the active lyrics alignment (`centered` vs left-aligned).
#[allow(clippy::too_many_arguments)]
fn interlude_slot<'a>(
    anim_time: f32,
    playing: bool,
    active: bool,
    progress: Option<f32>,
    accent: Color,
    reveal: f32,
    centered: bool,
) -> Element<'a, Message> {
    let accent_tint = theme::accent_bright(accent);
    let mut dots = row![].spacing(8).align_y(Vertical::Center);
    for i in 0..3usize {
        let (alpha, dot_size) = if !active {
            (0.0, 6.0)
        } else if let Some(p) = progress {
            let seg_start = i as f32 / 3.0;
            let seg_fill = ((p - seg_start) * 3.0).clamp(0.0, 1.0);
            let pulse = if playing && seg_fill > 0.02 && seg_fill < 0.99 {
                ((anim_time * 3.2).sin() * 0.5 + 0.5) * 0.14
            } else {
                0.0
            };
            let a = (lerp(0.18, 0.88, MotionCurve::EaseOutCubic.sample(seg_fill)) + pulse)
                .clamp(0.0, 0.96);
            let sz = lerp(5.5, 7.2, seg_fill);
            (a, sz)
        } else if playing {
            let phase = (anim_time * 2.6 - i as f32 * 0.75).sin() * 0.5 + 0.5;
            (0.22 + phase * 0.52, lerp(5.5, 6.8, phase))
        } else {
            (0.28, 6.0)
        };
        let dot_color = Color::from_rgba(
            lerp(1.0, accent_tint.r, 0.20),
            lerp(1.0, accent_tint.g, 0.20),
            lerp(1.0, accent_tint.b, 0.20),
            alpha * reveal,
        );
        dots = dots.push(
            container(space::horizontal())
                .width(Length::Fixed(dot_size))
                .height(Length::Fixed(dot_size))
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(dot_color)),
                    border: Border {
                        radius: (dot_size * 0.5).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        );
    }
    container(dots)
        .width(Length::Fill)
        .height(Length::Fixed(22.0))
        .align_x(if centered {
            Horizontal::Center
        } else {
            Horizontal::Left
        })
        .align_y(Vertical::Center)
        .padding(if centered { [0, 0] } else { [0, 26] })
        .into()
}

/// Subtle, restrained three-dot indicator used for loading lyrics.
fn interlude_cue<'a>(anim_time: f32, playing: bool) -> Element<'a, Message> {
    interlude_slot(
        anim_time,
        playing,
        true,
        None,
        theme::active_tokens().accent,
        1.0,
        true,
    )
}

fn loading_lyrics_state<'a>(lang: Language, anim_time: f32) -> Element<'a, Message> {
    let phase = (anim_time * 3.0).sin() * 0.5 + 0.5;
    container(
        column![
            interlude_cue(anim_time, true),
            text(t(
                lang,
                "Поиск синхронизированного текста...",
                "Searching for synchronized lyrics...",
            ))
            .size(15)
            .font(typo::medium())
            .color(Color::from_rgba(1.0, 1.0, 1.0, 0.55 + phase * 0.25)),
        ]
        .spacing(8)
        .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .into()
}

fn empty_lyrics_state<'a>(
    lang: Language,
    title: &'a str,
    subtitle: &'a str,
    show_retry: bool,
    show_load_lrc: bool,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let mut col = column![
        icons::mic_2(26.0, tk.fullscreen_subtle),
        text(title)
            .size(18)
            .font(typo::semibold())
            .color(tk.fullscreen_text),
        text(subtitle).size(13).color(tk.fullscreen_muted),
    ]
    .spacing(8)
    .align_x(Horizontal::Center);

    let mut actions = row![].spacing(8).align_y(Vertical::Center);
    if show_retry {
        actions = actions.push(
            button(
                text(t(lang, "Повторить поиск", "Retry search"))
                    .size(12)
                    .font(typo::medium()),
            )
            .padding([8, 16])
            .style(theme::glass_pill_button)
            .on_press(Message::RetryLyrics),
        );
    }
    if show_load_lrc {
        actions = actions.push(
            button(
                text(t(lang, "Загрузить .lrc", "Load .lrc"))
                    .size(12)
                    .font(typo::medium()),
            )
            .padding([8, 16])
            .style(theme::secondary_button)
            .on_press(Message::ToggleLyricsImportPanel),
        );
    }
    if show_retry || show_load_lrc {
        col = col.push(actions);
    }

    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .into()
}

fn lyric_row_style(
    is_active: bool,
    emphasis: f32,
    alpha: f32,
    accent_tint: Color,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let active_bg = Color::from_rgba(
            lerp(1.0, accent_tint.r, 0.25),
            lerp(1.0, accent_tint.g, 0.25),
            lerp(1.0, accent_tint.b, 0.25),
            (0.035 * emphasis).clamp(0.0, 0.045),
        );
        let bg = match (is_active, status) {
            (true, button::Status::Hovered) => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.065)))
            }
            (true, _) => Some(Background::Color(active_bg)),
            (false, button::Status::Hovered) => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.05)))
            }
            (false, button::Status::Pressed) => {
                Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.11)))
            }
            (false, _) if emphasis > 0.02 => Some(Background::Color(active_bg)),
            (false, _) => None,
        };

        let text_color = if is_active {
            Color::from_rgba(1.0, 1.0, 1.0, alpha)
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Color::from_rgba(1.0, 1.0, 1.0, 0.78)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, alpha)
        };

        button::Style {
            background: bg,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    }
}
