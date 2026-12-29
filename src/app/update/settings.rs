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
            if state.settings_tab != tab {
                let now = Instant::now();
                state.anim.now = now;
                state.anim.settings_tab_transition.trigger(now);
            }
            if tab != crate::app::state::SettingsTab::Appearance {
                state.anim.hovered_seek_preview = None;
            }
            state.settings_tab = tab;
            state.anim.settings_tab_pill.set_target(tab.index() as f32);
            if matches!(
                tab,
                crate::app::state::SettingsTab::General | crate::app::state::SettingsTab::About
            ) {
                return refresh_audio_cache_stats_task();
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
            state.config.save_in_background();
            Task::none()
        }
        Message::SelectEffectQuality(quality) => {
            state.config.appearance.effect_quality = quality;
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
            state.config.appearance.background_mode = mode;
            state.refresh_tokens();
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
            state.config.appearance.glass_enabled = enabled;
            state.refresh_tokens();
            state.config.save_in_background();
            Task::none()
        }
        Message::SetGlassOpacity(opacity) => {
            state.config.appearance.glass_opacity = opacity.clamp(0.35, 0.96);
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
        Message::ResetAppearance => {
            state.config.appearance = AppearanceConfig::default();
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

fn push_audio_quality(state: &AppState) {
    if let Some(engine) = &state.audio_engine {
        let _ = engine.try_send(AudioCommand::SetAudioQuality(
            state.config.audio.to_engine_settings(),
        ));
    }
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
