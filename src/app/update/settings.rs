use std::time::Instant;

use futures::SinkExt;
use iced::Task;

use crate::app::i18n::{self, t};
use crate::app::message::Message;
use crate::app::state::{AppState, YtDlpStatus};
use crate::audio::commands::AudioCommand;
use crate::storage::config::AppearanceConfig;
use crate::updater::{self, UpdateDownloadEvent, UpdateStatus};
use crate::ytm::resolver::{StreamResolver, YtDlpUpdateOutcome};

use super::{navigation, playback};

pub(super) fn handle(state: &mut AppState, message: Message) -> Task<Message> {
    let lang = state.lang();
    match message {
        // Settings navigation & advanced disclosure
        Message::SelectSettingsTab(tab) => {
            let tab_changed = state.settings_tab != tab;
            if tab_changed {
                let now = Instant::now();
                state.anim.now = now;
                state.anim.settings_tab_transition.trigger(now);
                state.settings_scroll_y = 0.0;
            }
            if !matches!(
                tab,
                crate::app::state::SettingsTab::Appearance | crate::app::state::SettingsTab::Player
            ) {
                state.anim.hovered_seek_preview = None;
            }
            state.settings_tab = tab;
            state.anim.settings_tab_pill.set_target(tab.index() as f32);
            let mut tasks: Vec<Task<Message>> = Vec::new();
            if tab_changed {
                tasks.push(iced::widget::operation::snap_to(
                    crate::app::state::settings_scrollable_id(),
                    iced::widget::scrollable::RelativeOffset::START,
                ));
            }
            if matches!(
                tab,
                crate::app::state::SettingsTab::General
                    | crate::app::state::SettingsTab::Storage
                    | crate::app::state::SettingsTab::About
            ) {
                tasks.push(refresh_audio_cache_stats_task());
            }
            Task::batch(tasks)
        }
        Message::SettingsScrolled(y) => {
            state.settings_scroll_y = y.max(0.0);
            Task::none()
        }
        Message::SettingsSearchChanged(query) => {
            state.settings_search_query = query;
            Task::none()
        }
        Message::SelectThemeFilter(mode) => {
            state.theme_filter_mode = mode.min(2);
            Task::none()
        }
        Message::SelectFontFilter(mode) => {
            state.font_filter_mode = mode.min(2);
            Task::none()
        }
        Message::SelectUiScale(scale) => {
            state.config.appearance.ui_scale = scale.clamp(0.75, 1.25);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleCustomSlotPicker(slot) => {
            let now = Instant::now();
            state.anim.now = now;
            if state.custom_slot_picker == Some(slot) {
                state.custom_slot_picker = None;
            } else {
                state.custom_slot_picker = Some(slot);
            }
            sync_custom_slot_picker_anims(state, now);
            Task::none()
        }
        Message::ToggleCustomUrlInput => {
            let now = Instant::now();
            state.anim.now = now;
            state.custom_url_open = !state.custom_url_open;
            state.anim.custom_url.go_mut(state.custom_url_open, now);
            Task::none()
        }
        Message::TogglePresetSavePanel => {
            let now = Instant::now();
            state.anim.now = now;
            state.preset_save_open = !state.preset_save_open;
            state.anim.preset_save.go_mut(state.preset_save_open, now);
            Task::none()
        }
        Message::BrowseMediaFile(auto_slot) => {
            let title =
                if auto_slot == Some(crate::storage::media_library::MediaSlot::Background) {
                    t(
                        lang,
                        "Выберите картинку, GIF или видео",
                        "Select image, GIF, or video",
                    )
                } else {
                    t(
                        lang,
                        "Выберите картинку, GIF или видео",
                        "Select image, GIF, or video",
                    )
                }
                .to_owned();
            Task::perform(
                async move {
                    let path = tokio::task::spawn_blocking(move || {
                        crate::storage::file_dialog::pick_media_file(&title)
                    })
                    .await
                    .ok()
                    .flatten()
                    .map(|p| p.to_string_lossy().into_owned());
                    (path, auto_slot)
                },
                |(path, auto_slot)| Message::MediaFilePicked { path, auto_slot },
            )
        }
        Message::MediaFilePicked { path, auto_slot } => {
            let Some(raw) = path else {
                return Task::none();
            };
            if state.media_loading {
                return Task::none();
            }
            let Some(paths) = crate::storage::config::SonaPaths::default_root() else {
                return Task::none();
            };
            state.media_loading = true;
            state.background_generation = state.background_generation.wrapping_add(128);
            let gen_base = state.background_generation;
            let media_dir = paths.media_dir();
            Task::perform(
                async move {
                    let result = crate::storage::media_library::ingest_media_source(
                        raw, media_dir, gen_base,
                    )
                    .await;
                    (result, auto_slot)
                },
                |(result, auto_slot)| Message::MediaIngested { result, auto_slot },
            )
        }
        Message::BrowseFontFile => {
            let title = t(
                lang,
                "Выберите шрифт (.ttf, .otf)",
                "Select font (.ttf, .otf)",
            )
            .to_owned();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::storage::file_dialog::pick_font_file(&title)
                    })
                    .await
                    .ok()
                    .flatten()
                    .map(|p| p.to_string_lossy().into_owned())
                },
                Message::FontFilePicked,
            )
        }
        Message::FontFilePicked(path) => {
            let Some(raw) = path else {
                return Task::none();
            };
            let Some(paths) = crate::storage::config::SonaPaths::default_root() else {
                return Task::none();
            };
            let fonts_dir = paths.fonts_dir();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::app::theme::fonts_mgr::import_custom_font_file(
                            std::path::Path::new(&raw),
                            &fonts_dir,
                        )
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("Font task failed: {e}")))
                },
                Message::CustomFontLoaded,
            )
        }
        Message::BrowseImportPresetFile => {
            let title = t(
                lang,
                "Импорт пресета Sona (.json)",
                "Import Sona preset (.json)",
            )
            .to_owned();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::storage::file_dialog::pick_preset_open(&title)
                    })
                    .await
                    .ok()
                    .flatten()
                    .map(|p| p.to_string_lossy().into_owned())
                },
                Message::ImportPresetFilePicked,
            )
        }
        Message::ImportPresetFilePicked(path) => {
            let Some(raw) = path else {
                return Task::none();
            };
            state.preset_import_path_input = raw;
            handle(state, Message::ImportPresetSubmit)
        }
        Message::BrowseExportPresetFile => {
            let title = t(
                lang,
                "Экспорт пресета Sona (.json)",
                "Export Sona preset (.json)",
            )
            .to_owned();
            let default_name = if state.preset_name_input.trim().is_empty() {
                "sona-preset.json".to_owned()
            } else {
                format!("{}.json", state.preset_name_input.trim())
            };
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::storage::file_dialog::pick_preset_save(&title, &default_name)
                    })
                    .await
                    .ok()
                    .flatten()
                    .map(|p| p.to_string_lossy().into_owned())
                },
                Message::ExportPresetFilePicked,
            )
        }
        Message::ExportPresetFilePicked(path) => {
            let Some(dest_str) = path else {
                return Task::none();
            };
            let name = if state.preset_name_input.trim().is_empty() {
                std::path::Path::new(&dest_str)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("sona-preset")
                    .to_owned()
            } else {
                state.preset_name_input.trim().to_owned()
            };
            let media_filenames = collect_media_filenames(&state.media_library);
            let preset = crate::storage::presets::AppearancePreset::capture(
                name,
                state.preset_sections,
                &state.config.appearance,
                media_filenames,
            );
            match preset.export_to_file(std::path::Path::new(&dest_str)) {
                Ok(()) => {
                    state.show_toast(
                        if lang.is_en() {
                            format!("Exported to {dest_str}")
                        } else {
                            format!("Экспортировано в {dest_str}")
                        },
                        false,
                    );
                }
                Err(err) => state.show_toast(err, true),
            }
            Task::none()
        }
        Message::ToggleMiniPlayerCompact(compact) => {
            state.config.appearance.mini_player_compact = compact;
            state.config.save_in_background();
            if let Some(mini_id) = state.mini_window_id {
                let w = state.config.appearance.mini_player_width;
                let h = if compact { 64.0 } else { 114.0 };
                return iced::window::resize(mini_id, iced::Size::new(w, h));
            }
            Task::none()
        }
        Message::ToggleMiniPlayerRounded(rounded) => {
            state.config.appearance.mini_player_rounded = rounded;
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectMiniPlayerAnchor(anchor) => {
            state.config.appearance.mini_player_anchor = anchor.min(8);
            state.config.save_in_background();
            if let Some(mini_id) = state.mini_window_id {
                let w = state.config.appearance.mini_player_width;
                let h = if state.config.appearance.mini_player_compact {
                    64.0
                } else {
                    114.0
                };
                if let Some(pos) = navigation::mini_player_screen_point(anchor.min(8), w, h) {
                    return iced::window::move_to(mini_id, pos);
                }
            }
            Task::none()
        }
        Message::SetMiniPlayerOpacity(opacity) => {
            state.config.appearance.mini_player_opacity = opacity.clamp(0.50, 1.0);
            state.config.save_in_background();
            Task::none()
        }
        Message::SetMiniPlayerWidth(width) => {
            state.config.appearance.mini_player_width = width.clamp(280.0, 520.0);
            state.config.save_in_background();
            if let Some(mini_id) = state.mini_window_id {
                let h = if state.config.appearance.mini_player_compact {
                    64.0
                } else {
                    114.0
                };
                return iced::window::resize(
                    mini_id,
                    iced::Size::new(state.config.appearance.mini_player_width, h),
                );
            }
            Task::none()
        }
        Message::ToggleSettingsAdvanced => {
            let now = Instant::now();
            state.anim.now = now;
            state.settings_advanced_open = !state.settings_advanced_open;
            state
                .anim
                .settings_advanced
                .go_mut(state.settings_advanced_open, now);
            Task::none()
        }
        Message::OpenDataFolder => {
            if let Some(dir) = crate::storage::config::AppConfig::app_data_dir() {
                #[cfg(target_os = "windows")]
                {
                    use std::os::windows::process::CommandExt;
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(&dir)
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn();
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
                }
            }
            Task::none()
        }

        // UI Language
        Message::SelectLanguage(next_lang) => {
            if state.config.general.language == next_lang {
                return Task::none();
            }
            state.config.general.language = next_lang;
            state
                .anim
                .language_pill
                .set_target(next_lang.index() as f32);
            state.tray.set_language(next_lang);
            state.config.save_in_background();
            Task::none()
        }

        // yt-dlp path, bootstrap & auto-update
        Message::YtDlpPathInputChanged(val) => {
            state.yt_dlp_path_input = val;
            Task::none()
        }
        Message::ApplyYtDlpPath => {
            let trimmed = state.yt_dlp_path_input.trim().to_owned();
            let path_opt = (!trimmed.is_empty()).then_some(trimmed);
            state.config.general.yt_dlp_path = path_opt.clone();
            state.stream_resolver.set_custom_path(path_opt);
            state.yt_dlp_status = YtDlpStatus::Checking;
            state.config.save_in_background();

            let resolver = state.stream_resolver.clone();
            Task::perform(
                async move {
                    resolver
                        .ensure_managed_tools(false)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::YtDlpProbeResult,
            )
        }
        Message::DownloadYtDlp => {
            state.yt_dlp_status = YtDlpStatus::Downloading;
            state.yt_dlp_updating = true;
            state.show_toast(
                t(
                    lang,
                    "Загрузка актуального yt-dlp и JS-рантайма...",
                    "Downloading latest yt-dlp and JS runtime...",
                ),
                false,
            );
            let resolver = state.stream_resolver.clone();
            Task::perform(
                async move {
                    resolver
                        .ensure_managed_tools(true)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::YtDlpProbeResult,
            )
        }
        Message::YtDlpProbeResult(res) => {
            let was_downloading = matches!(state.yt_dlp_status, YtDlpStatus::Downloading);
            state.yt_dlp_updating = false;
            state.yt_dlp_status = match res {
                Ok(ver) => {
                    if was_downloading {
                        state.show_toast(
                            if lang.is_en() {
                                format!("Stream resolver ready (yt-dlp {ver}).")
                            } else {
                                format!("yt-dlp готов к работе ({ver}).")
                            },
                            false,
                        );
                    }
                    YtDlpStatus::Available(ver)
                }
                Err(err) => {
                    if was_downloading {
                        state.show_toast(
                            if lang.is_en() {
                                format!("yt-dlp setup failed: {err}")
                            } else {
                                format!("Ошибка установки yt-dlp: {err}")
                            },
                            true,
                        );
                    }
                    YtDlpStatus::Missing(err)
                }
            };
            Task::none()
        }
        Message::ToggleAutoUpdateYtDlp(enabled) => {
            state.config.general.auto_update_yt_dlp = enabled;
            state.stream_resolver.set_auto_update_yt_dlp(enabled);
            state.config.save_in_background();
            Task::none()
        }
        Message::CheckYtDlpUpdate { silent } => {
            if state.yt_dlp_updating || matches!(state.yt_dlp_status, YtDlpStatus::Downloading) {
                return Task::none();
            }
            state.yt_dlp_updating = true;
            if !silent {
                state.show_toast(
                    t(
                        lang,
                        "Проверяем обновления yt-dlp...",
                        "Checking for yt-dlp updates...",
                    ),
                    false,
                );
            }
            let resolver = state.stream_resolver.clone();
            Task::perform(
                async move {
                    resolver
                        .check_and_update_yt_dlp(!silent)
                        .await
                        .map_err(|e| e.to_string())
                },
                move |result| Message::YtDlpUpdateFinished { silent, result },
            )
        }
        Message::YtDlpUpdateFinished { silent, result } => {
            state.yt_dlp_updating = false;
            match result {
                Ok(YtDlpUpdateOutcome::Updated { current, .. }) => {
                    state.yt_dlp_status = YtDlpStatus::Available(current.clone());
                    state.show_toast(
                        if lang.is_en() {
                            format!("yt-dlp updated to {current}")
                        } else {
                            format!("yt-dlp обновлён до {current}")
                        },
                        false,
                    );
                }
                Ok(YtDlpUpdateOutcome::UpToDate(ver)) => {
                    state.yt_dlp_status = YtDlpStatus::Available(ver.clone());
                    if !silent {
                        state.show_toast(
                            if lang.is_en() {
                                format!("yt-dlp is already up to date ({ver})")
                            } else {
                                format!("Установлена последняя версия yt-dlp ({ver})")
                            },
                            false,
                        );
                    }
                }
                Ok(YtDlpUpdateOutcome::Throttled(ver)) => {
                    if matches!(state.yt_dlp_status, YtDlpStatus::Checking) {
                        state.yt_dlp_status = YtDlpStatus::Available(ver);
                    }
                }
                Ok(YtDlpUpdateOutcome::SkippedCustomPath(ver)) => {
                    state.yt_dlp_status = YtDlpStatus::Available(ver);
                    if !silent {
                        state.show_toast(
                            t(
                                lang,
                                "Указан свой путь к yt-dlp — автообновление пропущено.",
                                "Custom yt-dlp path is set — automatic update skipped.",
                            ),
                            false,
                        );
                    }
                }
                Err(err) => {
                    if silent {
                        tracing::debug!(error = %err, "Silent yt-dlp update check failed");
                    } else {
                        state.show_toast(
                            if lang.is_en() {
                                format!("yt-dlp update failed: {err}")
                            } else {
                                format!("Не удалось обновить yt-dlp: {err}")
                            },
                            true,
                        );
                    }
                }
            }
            Task::none()
        }

        // Integrations & General Toggles
        Message::ToggleDiscordRpc(enabled) => {
            state.config.integrations.discord_rpc_enabled = enabled;
            state.discord_rpc.set_enabled(enabled);
            if enabled {
                playback::sync_integrations(state);
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleSmtc(enabled) => {
            state.config.integrations.smtc_enabled = enabled;
            state.smtc.set_enabled(enabled);
            if enabled {
                playback::sync_integrations(state);
            }
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleTray(enabled) => {
            state.config.integrations.tray_enabled = enabled;
            state.tray.set_enabled(enabled);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleHideToTrayOnClose(enabled) => {
            state.config.general.hide_to_tray_on_close = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleContinueWhereLeftOff(enabled) => {
            state.config.general.continue_where_left_off = enabled;
            state.config.save_in_background();
            Task::none()
        }

        // Audio DSP, Loudness Normalization & Quality Toggles
        Message::ToggleSincResampler(enabled) => {
            state.config.audio.sinc_resampler = enabled;
            push_audio_quality(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleTruePeakLimiter(enabled) => {
            state.config.audio.true_peak_limiter = enabled;
            push_audio_quality(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::TogglePreferNativeSampleRate(enabled) => {
            state.config.audio.prefer_native_sample_rate = enabled;
            push_audio_quality(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::TogglePreferLocalLossless(enabled) => {
            state.config.audio.prefer_local_lossless = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleUseYtmPremiumCookies(enabled) => {
            state.config.audio.use_ytm_premium_cookies = enabled;
            state.stream_resolver.set_use_ytm_cookies(enabled);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleLoudnessNormalization(enabled) => {
            state.config.audio.loudness_normalization = enabled;
            push_audio_quality(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectLoudnessTarget(target) => {
            state.config.audio.loudness_target = target;
            state
                .anim
                .loudness_target_pill
                .set_target(target.index() as f32);
            push_audio_quality(state);
            state.config.save_in_background();
            Task::none()
        }

        // Audio Disk Cache Size & Maintenance
        Message::SelectAudioCachePreset(preset) => {
            let max_mb = preset.max_mb();
            let max_files = preset.max_files();
            if state.config.general.audio_cache_max_mb == max_mb
                && state.config.general.audio_cache_max_files == max_files
            {
                return Task::none();
            }
            state.config.general.audio_cache_max_mb = max_mb;
            state.config.general.audio_cache_max_files = max_files;
            state
                .anim
                .audio_cache_pill
                .set_target(preset.index() as f32);
            state
                .stream_resolver
                .set_audio_cache_limits(max_files, max_mb);
            state.config.save_in_background();

            let resolver = state.stream_resolver.clone();
            Task::perform(
                async move {
                    // Brief settle delay so sliding past a smaller preset mid-drag never
                    // evicts cached files before the user releases on their target preset.
                    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                    tokio::task::spawn_blocking(move || {
                        resolver.prune_audio_cache_now();
                        StreamResolver::audio_cache_stats()
                    })
                    .await
                    .unwrap_or_default()
                },
                Message::AudioCacheStatsLoaded,
            )
        }
        Message::ClearAudioCache => Task::perform(
            async move {
                tokio::task::spawn_blocking(StreamResolver::clear_audio_cache)
                    .await
                    .unwrap_or(0)
            },
            Message::AudioCacheCleared,
        ),
        Message::AudioCacheCleared(count) => {
            state.audio_cache_stats = Default::default();
            state.show_toast(
                if lang.is_en() {
                    format!("Audio cache cleared ({}).", i18n::files_count(lang, count))
                } else {
                    format!("Аудиокэш очищен ({}).", i18n::files_count(lang, count))
                },
                false,
            );
            refresh_audio_cache_stats_task()
        }
        Message::AudioCacheStatsLoaded(stats) => {
            state.audio_cache_stats = stats;
            Task::none()
        }

        // Appearance Customization Studio
        Message::SelectThemePreset(preset) => {
            state.config.appearance.theme = preset;
            state.sync_accent_from_current_track();
            navigation::apply_window_chrome(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectAccentPreset(accent) => {
            state.config.appearance.accent = accent;
            state.sync_accent_from_current_track();
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectSeekBarStyle(style) => {
            state.config.appearance.seek_bar_style = style;
            state.config.save_in_background();
            Task::none()
        }
        Message::SeekBarHoverChanged(hovered) => {
            state.anim.seek_bar_hovered = hovered;
            Task::none()
        }
        Message::SeekPreviewEntered(style) => {
            state.anim.hovered_seek_preview = Some(style);
            Task::none()
        }
        Message::SeekPreviewExited(style) => {
            if state.anim.hovered_seek_preview == Some(style) {
                state.anim.hovered_seek_preview = None;
            }
            Task::none()
        }
        Message::SelectHeroWaveStyle(style) => {
            state.config.appearance.wave_style = style;
            state.anim.wave_style_pill.set_target(style.index() as f32);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectCornerStyle(style) => {
            state.config.appearance.corner_style = style;
            state
                .anim
                .corner_style_pill
                .set_target(style.index() as f32);
            state.refresh_tokens();
            navigation::apply_window_chrome(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectNavMode(mode) => {
            state.config.appearance.nav_mode = mode;
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectNavPosition(pos) => {
            state.config.appearance.nav_position = pos;
            state.config.save_in_background();
            Task::none()
        }
        Message::OpenAccountSettings => {
            let now = Instant::now();
            state.anim.now = now;
            if state.settings_tab != crate::app::state::SettingsTab::Account {
                state.anim.settings_tab_transition.trigger(now);
            }
            let task = navigation::navigate_to(state, crate::app::message::Route::Settings, true);
            state.settings_tab = crate::app::state::SettingsTab::Account;
            state
                .anim
                .settings_tab_pill
                .set_target(crate::app::state::SettingsTab::Account.index() as f32);
            task
        }
        Message::SelectPlayerDockStyle(style) => {
            state.config.appearance.player_dock_style = style;
            state.anim.dock_style_pill.set_target(style.index() as f32);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectPlayerStyle(style) => {
            state.config.appearance.player_style = style;
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectPlayerTitleAlign(align) => {
            state.config.appearance.player_title_align = align;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleShowArtistAvatars(enabled) => {
            state.config.appearance.show_artist_avatars = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectCoverShape(shape) => {
            state.config.appearance.cover_shape = shape;
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectQueuePosition(pos) => {
            state.config.appearance.queue_position = pos;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleShowTracksListened(enabled) => {
            state.config.appearance.show_tracks_listened = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleLyricsCentered(enabled) => {
            state.config.appearance.lyrics_centered = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleLyricsActivePill(enabled) => {
            state.config.appearance.lyrics_active_pill = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleReduceAnimations(enabled) => {
            state.config.appearance.reduce_animations = enabled;
            state.sync_video_backdrop();
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectEffectQuality(quality) => {
            state.config.appearance.effect_quality = quality;
            state.sync_video_backdrop();
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleCoverAdaptiveTheme(enabled) => {
            state.config.appearance.cover_adaptive_theme = enabled;
            state.sync_accent_from_current_track();
            navigation::apply_window_chrome(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectBackgroundMode(mode) => {
            let now = Instant::now();
            state.anim.now = now;
            state.config.appearance.background_mode = mode;
            state.refresh_tokens();
            state.sync_video_backdrop();
            sync_custom_disclosure_anims(state, now);
            state.config.save_in_background();
            Task::none()
        }
        Message::SetBackgroundDim(dim) => {
            state.config.appearance.background_dim = dim.clamp(0.0, 0.92);
            state.config.save_in_background();
            Task::none()
        }
        Message::SetBackgroundBlur(blur) => {
            state.config.appearance.background_blur = blur.clamp(0.0, 32.0);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleGlassEnabled(enabled) => {
            let now = Instant::now();
            state.anim.now = now;
            state.config.appearance.glass_enabled = enabled;
            state.anim.glass_controls.go_mut(enabled, now);
            if enabled && state.config.appearance.glass_opacity >= 0.98 {
                state.config.appearance.glass_opacity = 0.72;
            }
            state.refresh_tokens();
            state.sync_video_backdrop();
            state.config.save_in_background();
            Task::none()
        }
        Message::SetGlassOpacity(opacity) => {
            state.config.appearance.glass_opacity = opacity.clamp(0.10, 1.0);
            state.refresh_tokens();
            state.config.save_in_background();
            Task::none()
        }
        Message::SetGlassBlur(blur) => {
            state.config.appearance.glass_blur = blur.clamp(0.0, 32.0);
            state.config.save_in_background();
            Task::none()
        }
        Message::BackgroundImageDecoded(pixels) => {
            state.background_pixels = pixels;
            Task::none()
        }

        // Stage 7: Custom Theme Editor
        Message::ToggleCustomThemeEditor => {
            let now = Instant::now();
            state.anim.now = now;
            state.custom_theme_open = !state.custom_theme_open;
            state.anim.custom_theme.go_mut(state.custom_theme_open, now);
            Task::none()
        }
        Message::CustomThemeColorChanged {
            field,
            channel,
            value,
        } => {
            let idx = channel.min(2);
            let ct = &mut state.config.appearance.custom_theme;
            match field {
                "background" => ct.background[idx] = value,
                "surface" => ct.surface[idx] = value,
                "raised" => ct.raised[idx] = value,
                "text" => ct.text[idx] = value,
                "accent" => ct.accent[idx] = value,
                "danger" => ct.danger[idx] = value,
                _ => {}
            }
            state.config.appearance.theme = crate::storage::config::ThemePreset::Custom;
            state.config.appearance.cover_adaptive_theme = false;
            state.sync_accent_from_current_track();
            navigation::apply_window_chrome(state);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleCustomThemeLight(is_light) => {
            state.config.appearance.custom_theme.is_light = is_light;
            state.config.appearance.theme = crate::storage::config::ThemePreset::Custom;
            state.config.appearance.cover_adaptive_theme = false;
            state.sync_accent_from_current_track();
            navigation::apply_window_chrome(state);
            state.config.save_in_background();
            Task::none()
        }

        // Stage 7: Fonts (System + Embedded Pixelify Sans + Custom .ttf/.otf)
        Message::SystemFontsLoaded(families) => {
            state.system_fonts = families;
            Task::none()
        }
        Message::SelectFontFamily(family) => {
            let trimmed = family.trim().to_owned();
            if !trimmed.is_empty() {
                state.config.appearance.font_family = trimmed;
                state.refresh_tokens();
                state.config.save_in_background();
            }
            Task::none()
        }
        Message::SelectFontWeight(weight) => {
            let valid = match weight {
                400 | 500 | 600 | 700 => weight,
                _ => 0,
            };
            state.config.appearance.font_weight = valid;
            state.refresh_tokens();
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectNunitoRoundedBold => {
            state.config.appearance.font_family = "Nunito".to_owned();
            state.config.appearance.font_weight = 700;
            state.refresh_tokens();
            state.config.save_in_background();
            Task::none()
        }
        Message::FontPathInputChanged(val) => {
            state.font_path_input = val;
            Task::none()
        }
        Message::LoadCustomFontSubmit => {
            let raw = state.font_path_input.trim().trim_matches('"').to_owned();
            if raw.is_empty() {
                return Task::none();
            }
            let Some(paths) = crate::storage::config::SonaPaths::default_root() else {
                return Task::none();
            };
            let fonts_dir = paths.fonts_dir();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::app::theme::fonts_mgr::import_custom_font_file(
                            std::path::Path::new(&raw),
                            &fonts_dir,
                        )
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("Font task failed: {e}")))
                },
                Message::CustomFontLoaded,
            )
        }
        Message::CustomFontLoaded(result) => match result {
            Ok((filename, family, bytes)) => {
                state.config.appearance.custom_font_file = Some(filename.clone());
                state.config.appearance.font_family = family.clone();
                state.font_path_input.clear();
                state.refresh_tokens();
                state.config.save_in_background();
                state.show_toast(
                    if lang.is_en() {
                        format!("Font loaded: {family}")
                    } else {
                        format!("Шрифт загружен: {family}")
                    },
                    false,
                );
                if crate::app::theme::fonts_mgr::mark_font_loaded_once(&filename) {
                    iced::font::load(bytes).map(|_| Message::Noop)
                } else {
                    Task::none()
                }
            }
            Err(err) => {
                state.show_toast(
                    if lang.is_en() {
                        format!("Font error: {err}")
                    } else {
                        format!("Ошибка шрифта: {err}")
                    },
                    true,
                );
                Task::none()
            }
        },

        // Stage 7: Appearance Media Library (Image / GIF by URL or file)
        Message::MediaInputChanged(val) => {
            state.media_input = val;
            Task::none()
        }
        Message::AddMediaSubmit => {
            if state.media_loading {
                return Task::none();
            }
            let src = state.media_input.trim().to_owned();
            if src.is_empty() {
                return Task::none();
            }
            let Some(paths) = crate::storage::config::SonaPaths::default_root() else {
                return Task::none();
            };
            let auto_slot = state.custom_slot_picker;
            state.media_loading = true;
            state.background_generation = state.background_generation.wrapping_add(128);
            let gen_base = state.background_generation;
            let media_dir = paths.media_dir();
            Task::perform(
                async move {
                    let result = crate::storage::media_library::ingest_media_source(
                        src, media_dir, gen_base,
                    )
                    .await;
                    (result, auto_slot)
                },
                |(result, auto_slot)| Message::MediaIngested { result, auto_slot },
            )
        }
        Message::MediaIngested { result, auto_slot } => {
            state.media_loading = false;
            match result {
                Ok((item, asset)) => {
                    let label = item.label.clone();
                    let item_id = item.id.clone();
                    let is_video = item.is_video;
                    state.decoded_media.insert(item_id.clone(), asset);
                    state.media_library.items.insert(0, item);
                    // Videos always target the Background slot when auto-assigned from a slot picker.
                    let resolved_slot = if is_video {
                        auto_slot.map(|_| crate::storage::media_library::MediaSlot::Background)
                    } else {
                        auto_slot
                    };
                    if let Some(slot) = resolved_slot {
                        state.media_library.assignments.insert(slot, item_id);
                        state.custom_slot_picker = None;
                        if slot == crate::storage::media_library::MediaSlot::Background {
                            state.config.appearance.background_mode =
                                crate::storage::config::BackgroundMode::Image;
                            state.refresh_tokens();
                            state.config.save_in_background();
                        }
                        state.sync_video_backdrop();
                        state.show_toast(
                            if lang.is_en() {
                                format!("Assigned {label} → {}", slot.slot_name(lang))
                            } else {
                                format!("Назначено: {label} → {}", slot.slot_name(lang))
                            },
                            false,
                        );
                    } else {
                        state.show_toast(
                            if lang.is_en() {
                                format!("Added to media library: {label}")
                            } else {
                                format!("Добавлено в файлы: {label}")
                            },
                            false,
                        );
                    }
                    state.media_library.save_in_background();
                    state.media_input.clear();
                    state.custom_url_open = false;
                    let now = Instant::now();
                    state.anim.now = now;
                    state.anim.custom_url.go_mut(false, now);
                    sync_custom_slot_picker_anims(state, now);
                    sync_custom_disclosure_anims(state, now);
                }
                Err(err) => {
                    state.show_toast(
                        if lang.is_en() {
                            format!("Media import failed: {err}")
                        } else {
                            format!("Не удалось загрузить медиа: {err}")
                        },
                        true,
                    );
                }
            }
            Task::none()
        }
        Message::StoredMediaLoaded(assets) => {
            for asset in assets {
                state.decoded_media.insert(asset.id.clone(), asset);
            }
            state.sync_video_backdrop();
            Task::none()
        }
        Message::ToggleMediaItemMenu(id) => {
            if state.media_menu_open_id.as_deref() == Some(id.as_str()) {
                state.media_menu_open_id = None;
            } else {
                state.media_menu_open_id = Some(id);
            }
            Task::none()
        }
        Message::AssignMediaToSlot { item_id, slot } => {
            let now = Instant::now();
            state.anim.now = now;
            state.media_library.assignments.insert(slot, item_id);
            state.media_menu_open_id = None;
            state.custom_slot_picker = None;
            state.media_library.save_in_background();
            if slot == crate::storage::media_library::MediaSlot::Background {
                state.config.appearance.background_mode =
                    crate::storage::config::BackgroundMode::Image;
                state.refresh_tokens();
                state.config.save_in_background();
            }
            state.sync_video_backdrop();
            sync_custom_slot_picker_anims(state, now);
            sync_custom_disclosure_anims(state, now);
            state.show_toast(
                if lang.is_en() {
                    format!("Assigned to {}", slot.slot_name(lang))
                } else {
                    format!("Назначено: {}", slot.slot_name(lang))
                },
                false,
            );
            Task::none()
        }
        Message::ClearMediaSlot(slot) => {
            let now = Instant::now();
            state.anim.now = now;
            state.media_library.assignments.remove(&slot);
            state.media_library.save_in_background();
            if slot == crate::storage::media_library::MediaSlot::Background
                && state.config.appearance.background_image_path.is_none()
                && state.config.appearance.background_mode
                    == crate::storage::config::BackgroundMode::Image
            {
                state.config.appearance.background_mode =
                    crate::storage::config::BackgroundMode::Solid;
                state.refresh_tokens();
                state.config.save_in_background();
            }
            state.sync_video_backdrop();
            sync_custom_disclosure_anims(state, now);
            Task::none()
        }
        Message::DeleteMediaItem(id) => {
            let now = Instant::now();
            state.anim.now = now;
            let media_dir =
                crate::storage::config::SonaPaths::default_root().map(|p| p.media_dir());
            state.media_library.remove_item(&id, media_dir.as_deref());
            state.decoded_media.remove(&id);
            state.sync_video_backdrop();
            sync_custom_disclosure_anims(state, now);
            if state.media_menu_open_id.as_deref() == Some(id.as_str()) {
                state.media_menu_open_id = None;
            }
            state.media_library.save_in_background();
            Task::none()
        }

        // Stage 7: Appearance Presets (Capture / Save / Apply / Export / Import)
        Message::PresetNameChanged(val) => {
            state.preset_name_input = val;
            Task::none()
        }
        Message::PresetImportPathChanged(val) => {
            state.preset_import_path_input = val;
            Task::none()
        }
        Message::TogglePresetSection(key) => {
            match key {
                "theme" => state.preset_sections.theme = !state.preset_sections.theme,
                "bg" => {
                    state.preset_sections.background_and_glass =
                        !state.preset_sections.background_and_glass;
                }
                "font" => state.preset_sections.font = !state.preset_sections.font,
                "layout" => state.preset_sections.layout = !state.preset_sections.layout,
                "player" => state.preset_sections.player = !state.preset_sections.player,
                "effects" => state.preset_sections.effects = !state.preset_sections.effects,
                _ => {}
            }
            Task::none()
        }
        Message::SavePresetSubmit => {
            let Some(paths) = crate::storage::config::SonaPaths::default_root() else {
                return Task::none();
            };
            let name = if state.preset_name_input.trim().is_empty() {
                t(lang, "Мой пресет", "My Preset").to_owned()
            } else {
                state.preset_name_input.trim().to_owned()
            };
            let media_filenames = collect_media_filenames(&state.media_library);
            let preset = crate::storage::presets::AppearancePreset::capture(
                name.clone(),
                state.preset_sections,
                &state.config.appearance,
                media_filenames,
            );
            let dest = crate::storage::presets::preset_file_path(&paths.presets_dir(), &name);
            match preset.export_to_file(&dest) {
                Ok(()) => {
                    state.saved_presets =
                        crate::storage::presets::list_saved_presets(&paths.presets_dir());
                    state.preset_name_input.clear();
                    state.show_toast(
                        if lang.is_en() {
                            format!("Preset saved: {name}")
                        } else {
                            format!("Пресет сохранён: {name}")
                        },
                        false,
                    );
                }
                Err(err) => {
                    state.show_toast(err, true);
                }
            }
            Task::none()
        }
        Message::ExportPresetSubmit => {
            let Some(paths) = crate::storage::config::SonaPaths::default_root() else {
                return Task::none();
            };
            let name = if state.preset_name_input.trim().is_empty() {
                "sona-preset".to_owned()
            } else {
                state.preset_name_input.trim().to_owned()
            };
            let media_filenames = collect_media_filenames(&state.media_library);
            let preset = crate::storage::presets::AppearancePreset::capture(
                name.clone(),
                state.preset_sections,
                &state.config.appearance,
                media_filenames,
            );
            let dest = crate::storage::presets::preset_file_path(&paths.presets_dir(), &name);
            match preset.export_to_file(&dest) {
                Ok(()) => {
                    state.saved_presets =
                        crate::storage::presets::list_saved_presets(&paths.presets_dir());
                    state.show_toast(
                        if lang.is_en() {
                            format!("Exported to {}", dest.display())
                        } else {
                            format!("Экспортировано в {}", dest.display())
                        },
                        false,
                    );
                }
                Err(err) => state.show_toast(err, true),
            }
            Task::none()
        }
        Message::ImportPresetSubmit => {
            let raw = state
                .preset_import_path_input
                .trim()
                .trim_matches('"')
                .to_owned();
            if raw.is_empty() {
                return Task::none();
            }
            match crate::storage::presets::AppearancePreset::import_from_file(std::path::Path::new(
                &raw,
            )) {
                Ok(preset) => {
                    let pname = preset.name.clone();
                    preset.apply_onto(&mut state.config.appearance);
                    state.preset_import_path_input.clear();
                    if let Some(paths) = crate::storage::config::SonaPaths::default_root() {
                        let dest =
                            crate::storage::presets::preset_file_path(&paths.presets_dir(), &pname);
                        let _ = preset.export_to_file(&dest);
                        state.saved_presets =
                            crate::storage::presets::list_saved_presets(&paths.presets_dir());
                    }
                    let now = Instant::now();
                    state.anim.now = now;
                    state.sync_accent_from_current_track();
                    state.sync_video_backdrop();
                    sync_custom_disclosure_anims(state, now);
                    state
                        .anim
                        .queue_carousel
                        .go_mut(state.config.appearance.queue_carousel_mode, now);
                    navigation::apply_window_chrome(state);
                    state.config.save_in_background();
                    state.show_toast(
                        if lang.is_en() {
                            format!("Preset imported & applied: {pname}")
                        } else {
                            format!("Пресет импортирован и применён: {pname}")
                        },
                        false,
                    );
                }
                Err(err) => {
                    state.show_toast(
                        if lang.is_en() {
                            format!("Import error: {err}")
                        } else {
                            format!("Ошибка импорта: {err}")
                        },
                        true,
                    );
                }
            }
            Task::none()
        }
        Message::ApplySavedPreset(idx) => {
            if let Some((_, preset)) = state.saved_presets.get(idx).cloned() {
                let now = Instant::now();
                state.anim.now = now;
                let pname = preset.name.clone();
                preset.apply_onto(&mut state.config.appearance);
                state.sync_accent_from_current_track();
                state.sync_video_backdrop();
                sync_custom_disclosure_anims(state, now);
                state
                    .anim
                    .queue_carousel
                    .go_mut(state.config.appearance.queue_carousel_mode, now);
                navigation::apply_window_chrome(state);
                state.config.save_in_background();
                state.show_toast(
                    if lang.is_en() {
                        format!("Applied preset: {pname}")
                    } else {
                        format!("Применён пресет: {pname}")
                    },
                    false,
                );
            }
            Task::none()
        }
        Message::DeleteSavedPreset(idx) => {
            if idx < state.saved_presets.len() {
                let (path, _) = state.saved_presets.remove(idx);
                let _ = std::fs::remove_file(path);
            }
            Task::none()
        }

        // Stage 8: Particles, Visualizers & 3D Queue Carousel
        Message::SelectParticleMode(mode) => {
            let now = Instant::now();
            state.anim.now = now;
            state.config.appearance.particle_mode = mode;
            sync_custom_disclosure_anims(state, now);
            state.config.save_in_background();
            Task::none()
        }
        Message::SetParticleDensity(density) => {
            state.config.appearance.particle_density = density.clamp(0.15, 1.0);
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleParticleParallax(enabled) => {
            state.config.appearance.particle_parallax = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectVisualizerStyle(style) => {
            state.config.appearance.visualizer_style = style;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleCoverVisualizer(enabled) => {
            state.config.appearance.cover_visualizer_enabled = enabled;
            state.config.save_in_background();
            Task::none()
        }
        Message::ToggleQueueCarouselMode => {
            let now = Instant::now();
            state.anim.now = now;
            state.config.appearance.queue_carousel_mode =
                !state.config.appearance.queue_carousel_mode;
            state
                .anim
                .queue_carousel
                .go_mut(state.config.appearance.queue_carousel_mode, now);
            state.config.save_in_background();
            Task::none()
        }

        Message::ResetAppearance => {
            let now = Instant::now();
            state.anim.now = now;
            state.config.appearance = AppearanceConfig::default();
            state.media_library.assignments.clear();
            state.media_library.save_in_background();
            state.sync_video_backdrop();
            state.media_menu_open_id = None;
            state.custom_slot_picker = None;
            sync_custom_slot_picker_anims(state, now);
            sync_custom_disclosure_anims(state, now);
            state
                .anim
                .queue_carousel
                .go_mut(state.config.appearance.queue_carousel_mode, now);
            state
                .anim
                .wave_style_pill
                .set_target(state.config.appearance.wave_style.index() as f32);
            state
                .anim
                .corner_style_pill
                .set_target(state.config.appearance.corner_style.index() as f32);
            state
                .anim
                .dock_style_pill
                .set_target(state.config.appearance.player_dock_style.index() as f32);
            state.sync_accent_from_current_track();
            navigation::apply_window_chrome(state);
            state.config.save_in_background();
            state.show_toast(
                t(
                    lang,
                    "Внешний вид сброшен по умолчанию.",
                    "Appearance reset to defaults.",
                ),
                false,
            );
            Task::none()
        }

        // Image Cache
        Message::ClearImageCache => {
            let cache = state.image_cache.clone();
            Task::perform(
                async move { cache.clear_all().await },
                Message::ImageCacheCleared,
            )
        }
        Message::ImageCacheCleared(count) => {
            state.show_toast(
                if lang.is_en() {
                    format!(
                        "Artwork cache cleared ({}).",
                        i18n::files_count(lang, count)
                    )
                } else {
                    format!("Кэш обложек очищен ({}).", i18n::files_count(lang, count))
                },
                false,
            );
            Task::none()
        }

        // Auto-updater (GitHub Releases with streaming progress & SHA-256 verification)
        Message::CheckForUpdates { silent } => {
            if matches!(
                state.update_status,
                UpdateStatus::Checking | UpdateStatus::Downloading { .. }
            ) {
                return Task::none();
            }
            if !silent {
                state.update_status = UpdateStatus::Checking;
            }
            Task::perform(
                async { updater::check_for_update().await.map_err(|e| e.to_string()) },
                move |result| Message::UpdateCheckFinished { silent, result },
            )
        }
        Message::UpdateCheckFinished { silent, result } => match result {
            Ok(Some(release)) => {
                let version = release.version.clone();
                state.update_status = UpdateStatus::Available(release);
                state.show_toast_task(
                    if lang.is_en() {
                        format!("Sona v{version} is available — open Settings → About to update")
                    } else {
                        format!(
                            "Доступно обновление Sona v{version} — откройте Настройки → О программе"
                        )
                    },
                    false,
                )
            }
            Ok(None) => {
                state.update_status = UpdateStatus::UpToDate;
                if silent {
                    Task::none()
                } else {
                    state.show_toast_task(
                        t(
                            lang,
                            "Установлена последняя версия Sona",
                            "Sona is already up to date",
                        ),
                        false,
                    )
                }
            }
            Err(err) => {
                if silent {
                    tracing::debug!("Silent update check skipped: {err}");
                    Task::none()
                } else {
                    state.update_status = UpdateStatus::Error(err.clone());
                    state.show_toast_task(
                        if lang.is_en() {
                            format!("Update check failed: {err}")
                        } else {
                            format!("Ошибка проверки обновлений: {err}")
                        },
                        true,
                    )
                }
            }
        },
        Message::StartAppUpdate => {
            let release = match &state.update_status {
                UpdateStatus::Available(info) => info.clone(),
                _ => return Task::none(),
            };
            let version = release.version.clone();
            let total = release.asset_size;
            state.update_status = UpdateStatus::Downloading {
                version: version.clone(),
                downloaded: 0,
                total,
            };
            let toast_task = state.show_toast_task(
                if lang.is_en() {
                    format!("Downloading Sona v{version}…")
                } else {
                    format!("Скачивание Sona v{version}…")
                },
                false,
            );

            let stream_version = version.clone();
            let dl_stream = iced::stream::channel(
                32,
                move |mut output: futures::channel::mpsc::Sender<UpdateDownloadEvent>| async move {
                    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::channel::<(u64, u64)>(32);
                    let dl_handle = tokio::spawn(async move {
                        updater::download_self_update_with_progress(
                            &release,
                            move |downloaded, total| {
                                let _ = prog_tx.try_send((downloaded, total));
                            },
                        )
                        .await
                        .map_err(|e| e.to_string())
                    });

                    while let Some((downloaded, total)) = prog_rx.recv().await {
                        let _ = output
                            .send(UpdateDownloadEvent::Progress { downloaded, total })
                            .await;
                    }
                    let _ = output.send(UpdateDownloadEvent::Verifying).await;
                    let result = dl_handle
                        .await
                        .unwrap_or_else(|e| Err(format!("Download task panicked: {e}")));
                    let _ = output.send(UpdateDownloadEvent::Finished(result)).await;
                },
            );

            let dl_task = Task::run(dl_stream, move |event| Message::AppUpdateDownloadEvent {
                version: stream_version.clone(),
                event,
            });
            Task::batch([toast_task, dl_task])
        }
        Message::AppUpdateDownloadEvent { version, event } => match event {
            UpdateDownloadEvent::Progress { downloaded, total } => {
                state.update_status = UpdateStatus::Downloading {
                    version,
                    downloaded,
                    total,
                };
                Task::none()
            }
            UpdateDownloadEvent::Verifying => Task::none(),
            UpdateDownloadEvent::Finished(Ok(staged_path)) => {
                // Flush user config, session, and release system tray / Connect before restart exit.
                let _ = state.config.save();
                if state.config.general.continue_where_left_off {
                    let snapshot = crate::storage::session::PlaybackSession::from_state(
                        &state.queue,
                        state.player.position,
                        state.player.playback_speed,
                    );
                    if let Some(path) =
                        crate::storage::config::SonaPaths::default_root().map(|p| p.queue_file())
                    {
                        let _ = snapshot.save_to(&path);
                    }
                }
                state.connect_client.disconnect();
                state.tray.destroy();

                if let Err(err) =
                    updater::apply_self_update_and_restart(&staged_path, Some(&version))
                {
                    let msg = err.to_string();
                    state.update_status = UpdateStatus::Error(msg.clone());
                    state.show_toast_task(
                        if lang.is_en() {
                            format!("Failed to apply update: {msg}")
                        } else {
                            format!("Не удалось применить обновление: {msg}")
                        },
                        true,
                    )
                } else {
                    Task::none()
                }
            }
            UpdateDownloadEvent::Finished(Err(err)) => {
                state.update_status = UpdateStatus::Error(err.clone());
                state.show_toast_task(
                    if lang.is_en() {
                        format!("Update download failed: {err}")
                    } else {
                        format!("Ошибка скачивания обновления: {err}")
                    },
                    true,
                )
            }
        },
        _ => Task::none(),
    }
}

fn sync_custom_slot_picker_anims(state: &mut AppState, now: Instant) {
    let active_idx = state.custom_slot_picker.map(|s| s.index());
    for (idx, anim) in state.anim.custom_slot_picker_anim.iter_mut().enumerate() {
        anim.go_mut(active_idx == Some(idx), now);
    }
}

fn sync_custom_disclosure_anims(state: &mut AppState, now: Instant) {
    let bg_open = state
        .media_library
        .item_for_slot(crate::storage::media_library::MediaSlot::Background)
        .is_some()
        || state.config.appearance.background_mode != crate::storage::config::BackgroundMode::Solid;
    state.anim.bg_controls.go_mut(bg_open, now);

    let particles_open =
        state.config.appearance.particle_mode != crate::storage::config::ParticleMode::Off;
    state.anim.particle_controls.go_mut(particles_open, now);
}

fn push_audio_quality(state: &AppState) {
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SetAudioQuality(
            state.config.audio.to_engine_settings(),
        ));
    }
}

fn collect_media_filenames(
    store: &crate::storage::media_library::MediaLibraryStore,
) -> std::collections::HashMap<crate::storage::media_library::MediaSlot, String> {
    let mut out = std::collections::HashMap::new();
    for (&slot, id) in &store.assignments {
        if let Some(item) = store.items.iter().find(|it| &it.id == id) {
            out.insert(slot, item.filename.clone());
        }
    }
    out
}

pub(super) fn refresh_audio_cache_stats_task() -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(StreamResolver::audio_cache_stats)
                .await
                .unwrap_or_default()
        },
        Message::AudioCacheStatsLoaded,
    )
}
