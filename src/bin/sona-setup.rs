#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Native Rust + Iced online installer & uninstaller for Sona (`sona-setup.exe`).
//!
//! - Downloads the latest `sona.exe` directly from GitHub Releases (`kyleusdev/sona`).
//! - Installs per-user to `%LOCALAPPDATA%\Programs\Sona` (no UAC / admin prompt).
//! - Creates Start Menu (and optional Desktop) shortcuts, optional Windows autostart,
//!   and registers Sona in Windows "Apps & Features" (`HKCU\...\Uninstall\Sona`).
//! - Supports `--uninstall` to cleanly remove Sona, shortcuts, and registry entries.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow};
use iced::alignment::Vertical;
use iced::widget::{button, checkbox, column, container, row, rule, space, text, text_input};
use iced::{Element, Length, Size, Task, Theme, window};

use sona::app::theme::{self, palette, typo};
use sona::integrations::tray::generate_window_icon_rgba;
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
            "Удаление Sona".to_owned()
        } else {
            "Установка Sona".to_owned()
        }
    })
    .theme(|_: &InstallerApp| theme::quiet_precision())
    .font(theme::fonts::INTER_REGULAR)
    .font(theme::fonts::INTER_MEDIUM)
    .font(theme::fonts::INTER_SEMIBOLD)
    .font(theme::fonts::INTER_BOLD)
    .default_font(typo::FONT_REGULAR)
    .window(window::Settings {
        size: Size::new(480.0, 390.0),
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
    Installing,
    Installed { version: String },
    ConfirmUninstall,
    Uninstalling,
    Uninstalled,
    Error(String),
}

#[derive(Debug, Clone)]
enum Msg {
    ReleaseLoaded(Result<ReleaseInfo, String>),
    RetryFetch,
    InstallDirChanged(String),
    ToggleDesktopShortcut(bool),
    ToggleAutostart(bool),
    ToggleLaunchAfter(bool),
    StartInstall,
    InstallFinished(Result<String, String>),
    StartUninstall,
    UninstallFinished(Result<(), String>),
    Exit,
}

struct InstallerApp {
    uninstall_mode: bool,
    stage: Stage,
    install_dir: String,
    create_desktop_shortcut: bool,
    enable_autostart: bool,
    launch_after_install: bool,
}

impl InstallerApp {
    fn boot(uninstall_mode: bool) -> (Self, Task<Msg>) {
        let install_dir = default_install_dir().to_string_lossy().into_owned();
        if uninstall_mode {
            (
                Self {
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
                };
                self.stage = Stage::Installing;
                Task::perform(
                    async move { run_install(release, opts).await.map_err(|e| e.to_string()) },
                    Msg::InstallFinished,
                )
            }
            Msg::InstallFinished(Ok(version)) => {
                self.stage = Stage::Installed { version };
                Task::none()
            }
            Msg::InstallFinished(Err(err)) => {
                self.stage = Stage::Error(err);
                Task::none()
            }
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
                std::process::exit(0);
            }
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        let header = row![
            icons::logo_mark(30.0, palette::WHITE),
            column![
                text(if self.uninstall_mode {
                    "Удаление Sona"
                } else {
                    "Установка Sona"
                })
                .size(18)
                .font(typo::FONT_BOLD)
                .color(palette::WHITE),
                text("Нативный музыкальный клиент для Windows")
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
            ]
            .spacing(2),
        ]
        .spacing(12)
        .align_y(Vertical::Center);

        let body: Element<'_, Msg> = match &self.stage {
            Stage::LoadingRelease => column![
                space::vertical(),
                text("Поиск последнего релиза на GitHub…")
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
                    text(format!("Версия v{}", info.version))
                        .size(13)
                        .font(typo::FONT_SEMIBOLD)
                        .color(palette::WHITE),
                    space::horizontal(),
                    text(format!(
                        "{} · {}",
                        info.asset_name,
                        updater::format_bytes_mb(info.asset_size)
                    ))
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                ]
                .align_y(Vertical::Center);

                let path_block = column![
                    text("Папка установки")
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
                        .label("Создать ярлык на рабочем столе")
                        .on_toggle(Msg::ToggleDesktopShortcut)
                        .size(16)
                        .text_size(13),
                    checkbox(self.enable_autostart)
                        .label("Запускать Sona вместе с Windows")
                        .on_toggle(Msg::ToggleAutostart)
                        .size(16)
                        .text_size(13),
                    checkbox(self.launch_after_install)
                        .label("Запустить Sona после установки")
                        .on_toggle(Msg::ToggleLaunchAfter)
                        .size(16)
                        .text_size(13),
                ]
                .spacing(8);

                let actions = row![
                    space::horizontal(),
                    button(text("Отмена").size(13).font(typo::FONT_MEDIUM))
                        .padding([8, 16])
                        .style(theme::secondary_button)
                        .on_press(Msg::Exit),
                    button(text("Установить").size(13).font(typo::FONT_SEMIBOLD))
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

            Stage::Installing => column![
                space::vertical(),
                text("Скачивание и установка Sona…")
                    .size(14)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::WHITE),
                text("Загружаем последний релиз с GitHub и создаём ярлыки")
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                space::vertical(),
            ]
            .spacing(6)
            .align_x(iced::Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),

            Stage::Installed { version } => column![
                space::vertical(),
                text(format!("Sona v{version} установлена"))
                    .size(16)
                    .font(typo::FONT_BOLD)
                    .color(palette::SUCCESS),
                text(format!("Папка: {}", self.install_dir))
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                space::vertical(),
                row![
                    space::horizontal(),
                    button(text("Готово").size(13).font(typo::FONT_SEMIBOLD))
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
                text("Удалить Sona с этого компьютера?")
                    .size(14)
                    .font(typo::FONT_SEMIBOLD)
                    .color(palette::WHITE),
                text("Будут удалены программа, ярлыки и запись автозапуска. Ваши настройки и кэш в %APPDATA% останутся нетронутыми.")
                    .size(12)
                    .color(palette::TEXT_SECONDARY),
                space::vertical(),
                row![
                    space::horizontal(),
                    button(text("Отмена").size(13).font(typo::FONT_MEDIUM))
                        .padding([8, 16])
                        .style(theme::secondary_button)
                        .on_press(Msg::Exit),
                    button(text("Удалить").size(13).font(typo::FONT_SEMIBOLD))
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
                text("Удаление Sona…")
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
                text("Sona удалена")
                    .size(16)
                    .font(typo::FONT_BOLD)
                    .color(palette::SUCCESS),
                space::vertical(),
                row![
                    space::horizontal(),
                    button(text("Закрыть").size(13).font(typo::FONT_SEMIBOLD))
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
                        button(text("Повторить").size(13).font(typo::FONT_MEDIUM))
                            .padding([8, 16])
                            .style(theme::secondary_button)
                            .on_press(Msg::RetryFetch),
                    );
                }
                actions = actions.push(
                    button(text("Закрыть").size(13).font(typo::FONT_SEMIBOLD))
                        .padding([8, 18])
                        .style(theme::hero_primary_pill)
                        .on_press(Msg::Exit),
                );

                column![
                    text("Произошла ошибка")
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

async fn run_install(release: ReleaseInfo, opts: InstallOptions) -> Result<String> {
    if opts.install_dir.as_os_str().is_empty() {
        return Err(anyhow!("Укажите папку для установки"));
    }

    tokio::fs::create_dir_all(&opts.install_dir)
        .await
        .with_context(|| format!("Не удалось создать папку {}", opts.install_dir.display()))?;

    let exe_path = opts.install_dir.join("sona.exe");
    updater::download_file_with_progress(&release.download_url, &exe_path, |_, _| {}).await?;

    // Copy this installer binary as `sona-uninstall.exe` so Windows Apps & Features can invoke it.
    let uninstaller_path = opts.install_dir.join("sona-uninstall.exe");
    if let Ok(self_exe) = std::env::current_exe()
        && self_exe != uninstaller_path
    {
        let _ = tokio::fs::copy(&self_exe, &uninstaller_path).await;
    }

    let version = release.version.clone();
    let install_dir = opts.install_dir.clone();
    let create_desktop = opts.create_desktop_shortcut;
    let enable_autostart = opts.enable_autostart;
    let launch_after = opts.launch_after_install;

    tokio::task::spawn_blocking(move || -> Result<()> {
        // Start Menu shortcut
        if let Some(start_menu) = start_menu_shortcut_path() {
            create_windows_shortcut(&start_menu, &exe_path, &install_dir)?;
        }

        // Optional Desktop shortcut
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
    .context("Внутренняя ошибка задачи установки")??;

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

    // Schedule self-deletion of sona-uninstall.exe and empty install folder after exit.
    if let Ok(self_exe) = std::env::current_exe() {
        let cmd_line = format!(
            "ping 127.0.0.1 -n 2 > nul & del /f /q \"{}\" & rmdir \"{}\"",
            self_exe.display(),
            install_dir.display()
        );
        let mut cmd = hidden_cmd("cmd");
        cmd.args(["/C", &cmd_line]);
        let _ = cmd.spawn();
    }

    Ok(())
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
    std::env::var("USERPROFILE")
        .ok()
        .map(|profile| PathBuf::from(profile).join("Desktop").join("Sona.lnk"))
}

fn create_windows_shortcut(link_path: &Path, target_exe: &Path, work_dir: &Path) -> Result<()> {
    let escape = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let ps_script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.IconLocation = '{},0'; \
         $s.Description = 'Sona Music Client'; \
         $s.Save()",
        escape(link_path),
        escape(target_exe),
        escape(work_dir),
        escape(target_exe),
    );

    let status = hidden_cmd("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &ps_script,
        ])
        .status()
        .context("Не удалось создать ярлык Windows")?;

    if !status.success() {
        return Err(anyhow!(
            "PowerShell завершился с ошибкой при создании ярлыка {}",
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
            .with_context(|| format!("Не удалось записать ключ реестра {name}"))?;
        if !status.success() {
            return Err(anyhow!("reg.exe вернул ошибку для {name}"));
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
        .context("Не удалось добавить Sona в автозапуск Windows")?;
    if !status.success() {
        return Err(anyhow!("reg.exe вернул ошибку при настройке автозапуска"));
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
        .with_context(|| format!("Не удалось запустить {}", exe_path.display()))?;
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
