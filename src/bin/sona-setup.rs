#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Native Rust + Iced online installer & uninstaller for Sona (`sona-setup.exe`).
//!
//! - Downloads the latest `sona.exe` directly from GitHub Releases (`kyleusdev/sona`)
//!   with live progress and PE + SHA-256 integrity verification.
//! - Installs per-user to `%LOCALAPPDATA%\Programs\Sona` (no UAC / admin prompt).
//! - Creates Start Menu (and optional Desktop) shortcuts, optional Windows autostart,
//!   and registers Sona in Windows "Apps & Features" (`HKCU\...\Uninstall\Sona`).
//! - Supports `--uninstall` to cleanly remove Sona, shortcuts, and registry entries.
//! - Supports live Russian / English language switching.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow};
use futures::SinkExt;
use iced::alignment::Vertical;
use iced::widget::{
    button, checkbox, column, container, progress_bar, row, rule, space, text, text_input,
};
use iced::{Element, Length, Size, Task, Theme, window};

use sona::app::i18n::t;
use sona::app::theme::{self, palette, typo};
use sona::integrations::tray::generate_window_icon_rgba;
use sona::storage::config::{AppConfig, Language};
use sona::ui::icons;
use sona::updater::{self, ReleaseInfo};

const UNINSTALL_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Sona";
const RUN_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const APP_NAME: &str = "Sona";

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(target_os = "windows")]
const DETACHED_PROCESS: u32 = 0x0000_0008;

fn main() -> iced::Result {
    let uninstall_mode = std::env::args()
        .skip(1)
        .any(|a| matches!(a.as_str(), "--uninstall" | "/uninstall" | "-u"));

    let (icon_rgba, icon_size) = generate_window_icon_rgba();
    let window_icon = window::icon::from_rgba(icon_rgba, icon_size, icon_size).ok();

    iced::application(
        move || InstallerApp::boot(uninstall_mode),
        InstallerApp::update,
        InstallerApp::view,
    )
    .title(|state: &InstallerApp| {
        if state.uninstall_mode {
            t(state.lang, "Удаление Sona", "Uninstall Sona").to_owned()
        } else {
            t(state.lang, "Установка Sona", "Install Sona").to_owned()
        }
    })
    .theme(|_: &InstallerApp| theme::quiet_precision())
    .font(theme::fonts::INTER_REGULAR)
    .font(theme::fonts::INTER_MEDIUM)
    .font(theme::fonts::INTER_SEMIBOLD)
    .font(theme::fonts::INTER_BOLD)
    .default_font(typo::FONT_REGULAR)
    .window(window::Settings {
        size: Size::new(500.0, 410.0),
        resizable: false,
        position: window::Position::Centered,
        icon: window_icon,
        ..Default::default()
    })
    .run()
}

#[derive(Debug, Clone)]
enum Stage {
    LoadingRelease,
    Ready(ReleaseInfo),
    Installing {
        version: String,
        downloaded: u64,
        total: u64,
        verifying: bool,
    },
    Installed {
        version: String,
    },
    ConfirmUninstall,
    Uninstalling,
    Uninstalled,
    Error(String),
}

#[derive(Debug, Clone)]
enum InstallEvent {
    Progress { downloaded: u64, total: u64 },
    Verifying,
    Finished(Result<String, String>),
}

#[derive(Debug, Clone)]
enum Msg {
    ToggleLanguage,
    ReleaseLoaded(Result<ReleaseInfo, String>),
    RetryFetch,
    InstallDirChanged(String),
    ToggleDesktopShortcut(bool),
    ToggleAutostart(bool),
    ToggleLaunchAfter(bool),
    StartInstall,
    InstallEvent(InstallEvent),
    StartUninstall,
    UninstallFinished(Result<(), String>),
    Exit,
}

struct InstallerApp {
    lang: Language,
    uninstall_mode: bool,
    stage: Stage,
    install_dir: String,
    create_desktop_shortcut: bool,
    enable_autostart: bool,
    launch_after_install: bool,
}

impl InstallerApp {
    fn boot(uninstall_mode: bool) -> (Self, Task<Msg>) {
        let lang = detect_initial_language();
        let install_dir = default_install_dir().to_string_lossy().into_owned();
        if uninstall_mode {
            (
                Self {
                    lang,
                    uninstall_mode: true,
                    stage: Stage::ConfirmUninstall,
                    install_dir,
                    create_desktop_shortcut: false,
                    enable_autostart: false,
                    launch_after_install: false,
                },
                Task::none(),
            )
        } else {
            (
                Self {
                    lang,
                    uninstall_mode: false,
                    stage: Stage::LoadingRelease,
                    install_dir,
                    create_desktop_shortcut: true,
                    enable_autostart: false,
                    launch_after_install: true,
                },
                fetch_release_task(),
            )
        }
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::ToggleLanguage => {
                self.lang = match self.lang {
                    Language::Ru => Language::En,
                    Language::En => Language::Ru,
                };
                Task::none()
            }
            Msg::ReleaseLoaded(Ok(info)) => {
                self.stage = Stage::Ready(info);
                Task::none()
            }
            Msg::ReleaseLoaded(Err(err)) => {
                self.stage = Stage::Error(err);
                Task::none()
            }
            Msg::RetryFetch => {
                self.stage = Stage::LoadingRelease;
                fetch_release_task()
            }
            Msg::InstallDirChanged(val) => {
                self.install_dir = val;
                Task::none()
            }
            Msg::ToggleDesktopShortcut(v) => {
                self.create_desktop_shortcut = v;
                Task::none()
            }
            Msg::ToggleAutostart(v) => {
                self.enable_autostart = v;
                Task::none()
            }
            Msg::ToggleLaunchAfter(v) => {
                self.launch_after_install = v;
                Task::none()
            }
            Msg::StartInstall => {
                let release = match &self.stage {
                    Stage::Ready(info) => info.clone(),
                    _ => return Task::none(),
                };
                let opts = InstallOptions {
                    install_dir: PathBuf::from(self.install_dir.trim()),
                    create_desktop_shortcut: self.create_desktop_shortcut,
                    enable_autostart: self.enable_autostart,
                    launch_after_install: self.launch_after_install,
                    lang: self.lang,
                };
                let version = release.version.clone();
                let total = release.asset_size;
                self.stage = Stage::Installing {
                    version,
                    downloaded: 0,
                    total,
                    verifying: false,
                };
                let stream = iced::stream::channel(
                    32,
                    move |mut output: futures::channel::mpsc::Sender<InstallEvent>| async move {
                        let (prog_tx, mut prog_rx) = tokio::sync::mpsc::channel::<(u64, u64)>(32);
                        let handle = tokio::spawn(async move {
                            run_install(release, opts, move |downloaded, total| {
                                let _ = prog_tx.try_send((downloaded, total));
                            })
                            .await
                            .map_err(|e| e.to_string())
                        });

                        while let Some((downloaded, total)) = prog_rx.recv().await {
                            let _ = output
                                .send(InstallEvent::Progress { downloaded, total })
                                .await;
                        }
                        let _ = output.send(InstallEvent::Verifying).await;
                        let result = handle
                            .await
                            .unwrap_or_else(|e| Err(format!("Install worker panicked: {e}")));
                        let _ = output.send(InstallEvent::Finished(result)).await;
                    },
                );
                Task::run(stream, Msg::InstallEvent)
            }
            Msg::InstallEvent(event) => match event {
                InstallEvent::Progress { downloaded, total } => {
                    if let Stage::Installing {
                        downloaded: d,
                        total: tot,
                        ..
                    } = &mut self.stage
                    {
                        *d = downloaded;
                        if total > 0 {
                            *tot = total;
                        }
                    }
                    Task::none()
                }
                InstallEvent::Verifying => {
                    if let Stage::Installing { verifying, .. } = &mut self.stage {
                        *verifying = true;
                    }
                    Task::none()
                }
                InstallEvent::Finished(Ok(version)) => {
                    self.stage = Stage::Installed { version };
                    Task::none()
                }
                InstallEvent::Finished(Err(err)) => {
                    self.stage = Stage::Error(err);
                    Task::none()
                }
            },
            Msg::StartUninstall => {
                let dir = PathBuf::from(self.install_dir.trim());
                self.stage = Stage::Uninstalling;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || run_uninstall(&dir))
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())
                    },
                    Msg::UninstallFinished,
                )
            }
            Msg::UninstallFinished(Ok(())) => {
                self.stage = Stage::Uninstalled;
                Task::none()
            }
            Msg::UninstallFinished(Err(err)) => {
                self.stage = Stage::Error(err);
                Task::none()
            }
            Msg::Exit => {
                if self.uninstall_mode && matches!(self.stage, Stage::Uninstalled) {
                    schedule_self_delete_after_exit(&PathBuf::from(self.install_dir.trim()));
                }
                std::process::exit(0);
            }
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        let lang = self.lang;
        let header = row![
            icons::logo_mark(30.0, palette::WHITE),
            column![
                text(if self.uninstall_mode {
                    t(lang, "Удаление Sona", "Uninstall Sona")
                } else {
                    t(lang, "Установка Sona", "Install Sona")
                })
                .size(18)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
                text(t(
                    lang,
                    "Нативный музыкальный клиент для Windows",
                    "Native Windows music client",
                ))
                .size(12)
                .color(palette::TEXT_SECONDARY),
            ]
            .spacing(2),
            space::horizontal(),
            button(
                text(match lang {
                    Language::Ru => "EN",
                    Language::En => "RU",
                })
                .size(11)
                .font(typo::FONT_MONO),
            )
            .padding([5, 10])
            .style(theme::glass_pill_button)
            .on_press(Msg::ToggleLanguage),
        ]
        .spacing(12)
        .align_y(Vertical::Center);

        let body: Element<'_, Msg> = match &self.stage {
            Stage::LoadingRelease => column![
                space::vertical(),
                text(t(
                    lang,
                    "Поиск последнего релиза на GitHub…",
                    "Fetching latest release from GitHub…",
                ))
                .size(13)
                .color(palette::TEXT_SECONDARY),
                space::vertical(),
            ]
            .align_x(iced::Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),

            Stage::Ready(info) => {
                let version_line = row![
                    text(format!("{} v{}", t(lang, "Версия", "Version"), info.version))
                        .size(13)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    space::horizontal(),
                    text(format!(
                        "{} · {}",
                        info.asset_name,
                        updater::format_bytes_mb_localized(info.asset_size, lang.is_en())
                    ))
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                ]
                .align_y(Vertical::Center);

                let path_block = column![
                    text(t(lang, "Папка установки", "Install folder"))
                        .size(12)
                        .font(typo::FONT_MEDIUM)
                        .color(palette::TEXT_SECONDARY),
                    text_input("%LOCALAPPDATA%\\Programs\\Sona", &self.install_dir)
                        .on_input(Msg::InstallDirChanged)
                        .size(12)
                        .padding([8, 10]),
                ]
                .spacing(6);

                let options = column![
                    checkbox(self.create_desktop_shortcut)
                        .label(t(
                            lang,
                            "Создать ярлык на рабочем столе",
                            "Create Desktop shortcut",
                        ))
                        .on_toggle(Msg::ToggleDesktopShortcut)
                        .size(16)
                        .text_size(13),
                    checkbox(self.enable_autostart)
                        .label(t(
                            lang,
                            "Запускать Sona вместе с Windows",
                            "Start Sona with Windows",
                        ))
                        .on_toggle(Msg::ToggleAutostart)
                        .size(16)
                        .text_size(13),
                    checkbox(self.launch_after_install)
                        .label(t(
                            lang,
                            "Запустить Sona после установки",
                            "Launch Sona after installation",
                        ))
                        .on_toggle(Msg::ToggleLaunchAfter)
                        .size(16)
                        .text_size(13),
                ]
                .spacing(8);

                let actions = row![
                    space::horizontal(),
                    button(
                        text(t(lang, "Отмена", "Cancel"))
                            .size(13)
                            .font(typo::FONT_MEDIUM)
                    )
                    .padding([8, 16])
                    .style(theme::secondary_button)
                    .on_press(Msg::Exit),
                    button(
                        text(t(lang, "Установить", "Install"))
                            .size(13)
                            .font(typo::FONT_SEMIBOLD)
                    )
                    .padding([8, 20])
                    .style(theme::hero_primary_pill)
                    .on_press(Msg::StartInstall),
                ]
                .spacing(10)
                .align_y(Vertical::Center);

                column![
                    version_line,
                    path_block,
                    options,
                    space::vertical(),
                    actions,
                ]
                .spacing(14)
                .height(Length::Fill)
                .into()
            }

            Stage::Installing {
                version,
                downloaded,
                total,
                verifying,
            } => {
                let frac = if *verifying {
                    1.0
                } else if *total > 0 {
                    (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let pct = (frac * 100.0).round() as u32;
                let status_line = if *verifying {
                    t(
                        lang,
                        "Проверка SHA-256 и создание ярлыков…",
                        "Verifying SHA-256 checksum and creating shortcuts…",
                    )
                    .to_owned()
                } else if *total > 0 {
                    format!(
                        "{pct}% · {} / {}",
                        updater::format_bytes_mb_localized(*downloaded, lang.is_en()),
                        updater::format_bytes_mb_localized(*total, lang.is_en()),
                    )
                } else {
                    updater::format_bytes_mb_localized(*downloaded, lang.is_en())
                };

                column![
                    space::vertical(),
                    text(match lang {
                        Language::Ru => format!("Установка Sona v{version}…"),
                        Language::En => format!("Installing Sona v{version}…"),
                    })
                    .size(15)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::WHITE),
                    progress_bar(0.0..=1.0, frac)
                        .girth(6.0)
                        .style(theme::quiet_progress),
                    text(status_line)
                        .size(12)
                        .font(typo::FONT_MONO)
                        .color(palette::TEXT_SECONDARY),
                    space::vertical(),
                ]
                .spacing(10)
                .align_x(iced::Alignment::Center)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            }

            Stage::Installed { version } => column![
                space::vertical(),
                text(match lang {
                    Language::Ru => format!("Sona v{version} установлена"),
                    Language::En => format!("Sona v{version} installed"),
                })
                .size(16)
                .font(typo::FONT_BOLD)
                .color(palette::SUCCESS),
                text(format!(
                    "{}: {}",
                    t(lang, "Папка", "Folder"),
                    self.install_dir
                ))
                .size(12)
                .color(palette::TEXT_SECONDARY),
                space::vertical(),
                row![
                    space::horizontal(),
                    button(
                        text(t(lang, "Готово", "Finish"))
                            .size(13)
                            .font(typo::FONT_SEMIBOLD)
                    )
                    .padding([8, 22])
                    .style(theme::hero_primary_pill)
                    .on_press(Msg::Exit),
                ],
            ]
            .spacing(8)
            .align_x(iced::Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),

            Stage::ConfirmUninstall => column![
                text(t(
                    lang,
                    "Удалить Sona с этого компьютера?",
                    "Uninstall Sona from this PC?",
                ))
                .size(14)
                .font(typo::FONT_SEMIBOLD)
                .color(palette::WHITE),
                text(t(
                    lang,
                    "Будут удалены программа, ярлыки и запись автозапуска. Ваши настройки и кэш в %APPDATA% останутся нетронутыми.",
                    "The application, shortcuts, and autostart entry will be removed. Your settings and cache in %APPDATA% will be kept.",
                ))
                .size(12)
                .color(palette::TEXT_SECONDARY),
                space::vertical(),
                row![
                    space::horizontal(),
                    button(
                        text(t(lang, "Отмена", "Cancel"))
                            .size(13)
                            .font(typo::FONT_MEDIUM)
                    )
                    .padding([8, 16])
                    .style(theme::secondary_button)
                    .on_press(Msg::Exit),
                    button(
                        text(t(lang, "Удалить", "Uninstall"))
                            .size(13)
                            .font(typo::FONT_SEMIBOLD)
                    )
                    .padding([8, 20])
                    .style(theme::danger_glass_button)
                    .on_press(Msg::StartUninstall),
                ]
                .spacing(10),
            ]
            .spacing(10)
            .height(Length::Fill)
            .into(),

            Stage::Uninstalling => column![
                space::vertical(),
                text(t(lang, "Удаление Sona…", "Uninstalling Sona…"))
                    .size(14)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::WHITE),
                space::vertical(),
            ]
            .align_x(iced::Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),

            Stage::Uninstalled => column![
                space::vertical(),
                text(t(lang, "Sona удалена", "Sona uninstalled"))
                    .size(16)
                    .font(typo::FONT_BOLD)
                    .color(palette::SUCCESS),
                space::vertical(),
                row![
                    space::horizontal(),
                    button(
                        text(t(lang, "Закрыть", "Close"))
                            .size(13)
                            .font(typo::FONT_SEMIBOLD)
                    )
                    .padding([8, 22])
                    .style(theme::hero_primary_pill)
                    .on_press(Msg::Exit),
                ],
            ]
            .spacing(8)
            .align_x(iced::Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),

            Stage::Error(err) => {
                let mut actions = row![space::horizontal()].spacing(10);
                if !self.uninstall_mode {
                    actions = actions.push(
                        button(
                            text(t(lang, "Повторить", "Retry"))
                                .size(13)
                                .font(typo::FONT_MEDIUM),
                        )
                        .padding([8, 16])
                        .style(theme::secondary_button)
                        .on_press(Msg::RetryFetch),
                    );
                }
                actions = actions.push(
                    button(
                        text(t(lang, "Закрыть", "Close"))
                            .size(13)
                            .font(typo::FONT_SEMIBOLD),
                    )
                    .padding([8, 18])
                    .style(theme::hero_primary_pill)
                    .on_press(Msg::Exit),
                );

                column![
                    text(t(lang, "Произошла ошибка", "An error occurred"))
                        .size(14)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::DANGER),
                    text(err.as_str()).size(12).color(palette::TEXT_SECONDARY),
                    space::vertical(),
                    actions,
                ]
                .spacing(10)
                .height(Length::Fill)
                .into()
            }
        };

        let root = column![
            header,
            rule::horizontal(1).style(theme::hairline_rule),
            body,
        ]
        .spacing(16)
        .height(Length::Fill);

        container(root)
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme: &Theme| container::Style {
                background: Some(palette::BG_BASE.into()),
                ..Default::default()
            })
            .into()
    }
}

/// Detects saved Sona language if `config.toml` already exists; otherwise inspects Windows user UI language.
fn detect_initial_language() -> Language {
    if let Some(cfg_path) = AppConfig::config_path()
        && cfg_path.exists()
    {
        return AppConfig::load_or_default().general.language;
    }

    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let primary_lang = unsafe { GetUserDefaultUILanguage() } & 0x03FF;
        // Russian (0x19), Ukrainian (0x22), Belarusian (0x23), Kazakh (0x3F) -> default to Russian;
        // other system locales default cleanly to English.
        if matches!(primary_lang, 0x19 | 0x22 | 0x23 | 0x3F) {
            Language::Ru
        } else {
            Language::En
        }
    }

    #[cfg(not(target_os = "windows"))]
    Language::Ru
}

fn fetch_release_task() -> Task<Msg> {
    Task::perform(
        async {
            updater::fetch_latest_release()
                .await
                .map_err(|e| e.to_string())
        },
        Msg::ReleaseLoaded,
    )
}

#[derive(Debug, Clone)]
struct InstallOptions {
    install_dir: PathBuf,
    create_desktop_shortcut: bool,
    enable_autostart: bool,
    launch_after_install: bool,
    lang: Language,
}

fn default_install_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local_app_data)
            .join("Programs")
            .join(APP_NAME)
    } else {
        PathBuf::from(r"C:\Programs\Sona")
    }
}

async fn run_install<F>(
    release: ReleaseInfo,
    opts: InstallOptions,
    on_progress: F,
) -> Result<String>
where
    F: FnMut(u64, u64),
{
    if opts.install_dir.as_os_str().is_empty() {
        return Err(anyhow!(t(
            opts.lang,
            "Укажите папку для установки",
            "Please specify an installation folder",
        )));
    }

    let install_dir = PathBuf::from(
        opts.install_dir
            .to_string_lossy()
            .trim()
            .trim_end_matches(['\\', '/']),
    );
    tokio::fs::create_dir_all(&install_dir)
        .await
        .with_context(|| {
            format!(
                "{} {}",
                t(
                    opts.lang,
                    "Не удалось создать папку",
                    "Failed to create folder"
                ),
                install_dir.display()
            )
        })?;

    // Stop any running Sona (e.g. minimized in tray) before overwriting sona.exe.
    let _ = hidden_cmd("taskkill")
        .args(["/IM", "sona.exe", "/F"])
        .status();
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;

    let exe_path = install_dir.join("sona.exe");
    updater::download_verified_release_binary(&release, &exe_path, on_progress).await?;

    // Persist chosen installer language on fresh installations.
    if let Some(cfg_path) = AppConfig::config_path()
        && !cfg_path.exists()
    {
        let mut cfg = AppConfig::default();
        cfg.general.language = opts.lang;
        let _ = cfg.save();
    }

    // Copy this installer binary as `sona-uninstall.exe` so Windows Apps & Features can invoke it.
    let uninstaller_path = install_dir.join("sona-uninstall.exe");
    if let Ok(self_exe) = std::env::current_exe()
        && self_exe != uninstaller_path
        && let Err(err) = tokio::fs::copy(&self_exe, &uninstaller_path).await
    {
        eprintln!("Warning: could not copy uninstaller binary: {err}");
    }

    let version = release.version.clone();
    let create_desktop = opts.create_desktop_shortcut;
    let enable_autostart = opts.enable_autostart;
    let launch_after = opts.launch_after_install;

    tokio::task::spawn_blocking(move || -> Result<()> {
        // Start Menu shortcut
        if let Some(start_menu) = start_menu_shortcut_path() {
            create_windows_shortcut(&start_menu, &exe_path, &install_dir)?;
        }

        // Optional Desktop shortcut (supports OneDrive-redirected Desktop folders)
        if create_desktop && let Some(desktop) = desktop_shortcut_path() {
            create_windows_shortcut(&desktop, &exe_path, &install_dir)?;
        }

        // Register in Windows Apps & Features
        register_uninstall_entry(&install_dir, &exe_path, &uninstaller_path, &version)?;

        // Optional Windows autostart
        if enable_autostart {
            set_autostart_entry(&exe_path)?;
        }

        if launch_after {
            spawn_detached(&exe_path)?;
        }

        Ok(())
    })
    .await
    .context("Install worker task failed")??;

    Ok(release.version)
}

fn run_uninstall(default_dir: &Path) -> Result<()> {
    let install_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|p| p.join("sona.exe").exists() || p.join("sona-uninstall.exe").exists())
        .unwrap_or_else(|| default_dir.to_path_buf());

    // Stop running Sona if open
    let _ = hidden_cmd("taskkill")
        .args(["/IM", "sona.exe", "/F"])
        .status();

    let exe_path = install_dir.join("sona.exe");
    if exe_path.exists() {
        let _ = std::fs::remove_file(&exe_path);
    }
    let old_exe = install_dir.join("sona.exe.old");
    if old_exe.exists() {
        let _ = std::fs::remove_file(&old_exe);
    }

    if let Some(start_menu) = start_menu_shortcut_path() {
        let _ = std::fs::remove_file(start_menu);
    }
    if let Some(desktop) = desktop_shortcut_path() {
        let _ = std::fs::remove_file(desktop);
    }

    let _ = hidden_cmd("reg")
        .args(["delete", UNINSTALL_REG_KEY, "/f"])
        .status();
    let _ = hidden_cmd("reg")
        .args(["delete", RUN_REG_KEY, "/v", APP_NAME, "/f"])
        .status();

    Ok(())
}

/// Schedules safe self-deletion of `sona-uninstall.exe` and its empty install directory right
/// before exiting, passing all paths strictly via environment variables (zero shell injection).
fn schedule_self_delete_after_exit(default_dir: &Path) {
    let Ok(self_exe) = std::env::current_exe() else {
        return;
    };
    let is_installed_uninstaller = self_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("sona-uninstall.exe"));
    if !is_installed_uninstaller {
        return;
    }
    let install_dir = self_exe
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_dir.to_path_buf());

    let ps_script = "Start-Sleep -Milliseconds 900; \
        if (Test-Path -LiteralPath $env:SONA_SELF_EXE) { Remove-Item -LiteralPath $env:SONA_SELF_EXE -Force -ErrorAction SilentlyContinue }; \
        if ((Test-Path -LiteralPath $env:SONA_INSTALL_DIR) -and ((Get-ChildItem -LiteralPath $env:SONA_INSTALL_DIR -Force -ErrorAction SilentlyContinue | Measure-Object).Count -eq 0)) { \
            Remove-Item -LiteralPath $env:SONA_INSTALL_DIR -Force -ErrorAction SilentlyContinue \
        }";
    let _ = hidden_cmd("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            ps_script,
        ])
        .env("SONA_SELF_EXE", &self_exe)
        .env("SONA_INSTALL_DIR", &install_dir)
        .spawn();
}

fn start_menu_shortcut_path() -> Option<PathBuf> {
    std::env::var("APPDATA").ok().map(|appdata| {
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Sona.lnk")
    })
}

fn desktop_shortcut_path() -> Option<PathBuf> {
    // Query Windows Shell Desktop folder so OneDrive-redirected desktops work reliably.
    if let Ok(output) = hidden_cmd("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Environment]::GetFolderPath('Desktop')",
        ])
        .output()
        && output.status.success()
    {
        let resolved = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !resolved.is_empty() {
            return Some(PathBuf::from(resolved).join("Sona.lnk"));
        }
    }
    std::env::var("USERPROFILE")
        .ok()
        .map(|profile| PathBuf::from(profile).join("Desktop").join("Sona.lnk"))
}

fn create_windows_shortcut(link_path: &Path, target_exe: &Path, work_dir: &Path) -> Result<()> {
    let ps_script = "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut($env:SONA_LINK); \
         $s.TargetPath = $env:SONA_TARGET; \
         $s.WorkingDirectory = $env:SONA_WORKDIR; \
         $s.IconLocation = ($env:SONA_TARGET + ',0'); \
         $s.Description = 'Sona Music Client'; \
         $s.Save()";

    let status = hidden_cmd("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            ps_script,
        ])
        .env("SONA_LINK", link_path)
        .env("SONA_TARGET", target_exe)
        .env("SONA_WORKDIR", work_dir)
        .status()
        .context("Failed to create Windows shortcut")?;

    if !status.success() {
        return Err(anyhow!(
            "PowerShell failed while creating shortcut {}",
            link_path.display()
        ));
    }
    Ok(())
}

fn register_uninstall_entry(
    install_dir: &Path,
    exe_path: &Path,
    uninstaller_path: &Path,
    version: &str,
) -> Result<()> {
    let uninstall_cmd = format!("\"{}\" --uninstall", uninstaller_path.display());
    let entries = [
        ("DisplayName", "REG_SZ", APP_NAME.to_owned()),
        ("DisplayVersion", "REG_SZ", version.to_owned()),
        ("Publisher", "REG_SZ", "kyleusdev".to_owned()),
        (
            "InstallLocation",
            "REG_SZ",
            install_dir.to_string_lossy().into_owned(),
        ),
        ("DisplayIcon", "REG_SZ", format!("{},0", exe_path.display())),
        ("UninstallString", "REG_SZ", uninstall_cmd),
        ("NoModify", "REG_DWORD", "1".to_owned()),
        ("NoRepair", "REG_DWORD", "1".to_owned()),
    ];

    for (name, kind, value) in entries {
        let status = hidden_cmd("reg")
            .args([
                "add",
                UNINSTALL_REG_KEY,
                "/v",
                name,
                "/t",
                kind,
                "/d",
                &value,
                "/f",
            ])
            .status()
            .with_context(|| format!("Failed to write registry key {name}"))?;
        if !status.success() {
            return Err(anyhow!("reg.exe failed for {name}"));
        }
    }
    Ok(())
}

fn set_autostart_entry(exe_path: &Path) -> Result<()> {
    let value = format!("\"{}\"", exe_path.display());
    let status = hidden_cmd("reg")
        .args([
            "add",
            RUN_REG_KEY,
            "/v",
            APP_NAME,
            "/t",
            "REG_SZ",
            "/d",
            &value,
            "/f",
        ])
        .status()
        .context("Failed to register Windows autostart")?;
    if !status.success() {
        return Err(anyhow!("reg.exe failed while configuring autostart"));
    }
    Ok(())
}

fn spawn_detached(exe_path: &Path) -> Result<()> {
    let mut cmd = Command::new(exe_path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(DETACHED_PROCESS);
    }
    cmd.spawn()
        .with_context(|| format!("Failed to launch {}", exe_path.display()))?;
    Ok(())
}

fn hidden_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}
