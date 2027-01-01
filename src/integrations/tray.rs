use std::hash::{Hash, Hasher};
use std::sync::Arc;

use muda::{Icon as MudaIcon, IconMenuItem, Menu, MenuEvent, MenuId, PredefinedMenuItem};
use tokio::sync::{Mutex, mpsc};
use tray_icon::{
    Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

/// User actions originating from the Windows system tray icon or its context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowHide,
    Show,
    PlayPause,
    Previous,
    Next,
    Quit,
}

/// Bounded channel capacity for Windows system tray icon & menu events.
const TRAY_EVENT_CHANNEL_CAP: usize = 64;

/// Hashable handoff slot feeding tray events into Iced's `Subscription::run_with`.
#[derive(Clone)]
pub struct TrayEventSlot(Arc<Mutex<Option<mpsc::Receiver<TrayAction>>>>);

impl TrayEventSlot {
    pub fn new(rx: mpsc::Receiver<TrayAction>) -> Self {
        Self(Arc::new(Mutex::new(Some(rx))))
    }

    pub async fn take(&self) -> Option<mpsc::Receiver<TrayAction>> {
        self.0.lock().await.take()
    }
}

impl Hash for TrayEventSlot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl std::fmt::Debug for TrayEventSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayEventSlot").finish_non_exhaustive()
    }
}

use crate::storage::config::Language;

/// Native Windows system tray icon and custom dark-mode context menu with crisp icons.
pub struct TrayController {
    tray: Option<TrayIcon>,
    header_item: Option<IconMenuItem>,
    play_pause_item: Option<IconMenuItem>,
    next_item: Option<IconMenuItem>,
    prev_item: Option<IconMenuItem>,
    show_hide_item: Option<IconMenuItem>,
    quit_item: Option<IconMenuItem>,
    last_track_label: Option<String>,
    last_is_playing: Option<bool>,
    language: Language,
    enabled: bool,
    tx: mpsc::Sender<TrayAction>,
}

impl std::fmt::Debug for TrayController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayController")
            .field("enabled", &self.enabled)
            .field("active", &self.tray.is_some())
            .finish()
    }
}

impl TrayController {
    pub fn new(enabled: bool) -> (Self, TrayEventSlot) {
        Self::with_language(enabled, Language::Ru)
    }

    pub fn with_language(enabled: bool, language: Language) -> (Self, TrayEventSlot) {
        let (tx, rx) = mpsc::channel(TRAY_EVENT_CHANNEL_CAP);
        let mut controller = Self {
            tray: None,
            header_item: None,
            play_pause_item: None,
            next_item: None,
            prev_item: None,
            show_hide_item: None,
            quit_item: None,
            last_track_label: None,
            last_is_playing: None,
            language,
            enabled,
            tx,
        };
        if enabled {
            controller.ensure_created();
        }
        (controller, TrayEventSlot::new(rx))
    }

    pub fn set_language(&mut self, language: Language) {
        if self.language == language {
            return;
        }
        self.language = language;
        let en = language.is_en();
        if let Some(next) = &self.next_item {
            next.set_text(if en {
                "Next track"
            } else {
                "Следующий трек"
            });
        }
        if let Some(prev) = &self.prev_item {
            prev.set_text(if en {
                "Previous track"
            } else {
                "Предыдущий трек"
            });
        }
        if let Some(sh) = &self.show_hide_item {
            sh.set_text(if en {
                "Show / Hide"
            } else {
                "Показать / Скрыть"
            });
        }
        if let Some(quit) = &self.quit_item {
            quit.set_text(if en { "Quit" } else { "Выйти" });
        }
        let playing = self.last_is_playing.unwrap_or(false);
        self.last_is_playing = None;
        let track = self.last_track_label.clone();
        self.set_playback_label(track.as_deref(), playing);
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if enabled {
            self.ensure_created();
        } else {
            self.destroy();
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_tooltip(&self, tooltip: &str) {
        if let Some(tray) = &self.tray {
            let _ = tray.set_tooltip(Some(tooltip));
        }
    }

    /// Updates the live Now Playing header and Play/Pause menu item text & icon inside the tray menu.
    pub fn set_playback_label(&mut self, track_label: Option<&str>, is_playing: bool) {
        let en = self.language.is_en();
        self.last_track_label = track_label.map(str::to_owned);
        if let Some(header) = &self.header_item {
            let label = match track_label {
                Some(t) if !t.trim().is_empty() => truncate_menu_label(t, 44),
                _ => {
                    if en {
                        "Sona · Nothing playing".to_owned()
                    } else {
                        "Sona · Нет трека".to_owned()
                    }
                }
            };
            header.set_text(label);
        }
        if let Some(pp) = &self.play_pause_item
            && self.last_is_playing != Some(is_playing)
        {
            self.last_is_playing = Some(is_playing);
            pp.set_text(match (is_playing, en) {
                (true, false) => "Пауза",
                (false, false) => "Играть",
                (true, true) => "Pause",
                (false, true) => "Play",
            });
            pp.set_icon(if is_playing {
                menu_icon_pause()
            } else {
                menu_icon_play()
            });
        }
    }

    pub fn destroy(&mut self) {
        MenuEvent::set_event_handler(None);
        TrayIconEvent::set_event_handler::<fn(TrayIconEvent)>(None);
        self.tray = None;
        self.header_item = None;
        self.play_pause_item = None;
        self.next_item = None;
        self.prev_item = None;
        self.show_hide_item = None;
        self.quit_item = None;
        self.last_is_playing = None;
    }

    fn ensure_created(&mut self) {
        if self.tray.is_some() {
            return;
        }

        enable_windows_dark_menus();

        let en = self.language.is_en();
        let header_label = self.last_track_label.clone().unwrap_or_else(|| {
            if en {
                "Sona · Nothing playing".to_owned()
            } else {
                "Sona · Нет трека".to_owned()
            }
        });
        let header = IconMenuItem::new(header_label, false, menu_icon_logo(), None);
        let play_pause = IconMenuItem::new(
            if en { "Play" } else { "Играть" },
            true,
            menu_icon_play(),
            None,
        );
        let next = IconMenuItem::new(
            if en {
                "Next track"
            } else {
                "Следующий трек"
            },
            true,
            menu_icon_next(),
            None,
        );
        let prev = IconMenuItem::new(
            if en {
                "Previous track"
            } else {
                "Предыдущий трек"
            },
            true,
            menu_icon_prev(),
            None,
        );
        let show_hide = IconMenuItem::new(
            if en {
                "Show / Hide"
            } else {
                "Показать / Скрыть"
            },
            true,
            menu_icon_window(),
            None,
        );
        let quit = IconMenuItem::new(
            if en { "Quit" } else { "Выйти" },
            true,
            menu_icon_quit(),
            None,
        );

        let id_show_hide: MenuId = show_hide.id().clone();
        let id_play_pause: MenuId = play_pause.id().clone();
        let id_prev: MenuId = prev.id().clone();
        let id_next: MenuId = next.id().clone();
        let id_quit: MenuId = quit.id().clone();

        let menu = Menu::new();
        let _ = menu.append_items(&[
            &header,
            &PredefinedMenuItem::separator(),
            &play_pause,
            &next,
            &prev,
            &PredefinedMenuItem::separator(),
            &show_hide,
            &quit,
        ]);

        self.header_item = Some(header);
        self.play_pause_item = Some(play_pause);
        self.next_item = Some(next);
        self.prev_item = Some(prev);
        self.show_hide_item = Some(show_hide);
        self.quit_item = Some(quit);
        self.last_is_playing = Some(false);

        let (rgba, size) = generate_app_icon_rgba();
        let icon = match TrayIconImage::from_rgba(rgba, size, size) {
            Ok(icon) => icon,
            Err(err) => {
                tracing::warn!(error = %err, "Failed to build tray icon bitmap");
                return;
            }
        };

        let tx_menu = self.tx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let action = if event.id == id_show_hide {
                Some(TrayAction::ShowHide)
            } else if event.id == id_play_pause {
                Some(TrayAction::PlayPause)
            } else if event.id == id_prev {
                Some(TrayAction::Previous)
            } else if event.id == id_next {
                Some(TrayAction::Next)
            } else if event.id == id_quit {
                Some(TrayAction::Quit)
            } else {
                None
            };
            if let Some(a) = action {
                let _ = tx_menu.try_send(a);
            }
        })));

        let tx_click = self.tx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tx_click.try_send(TrayAction::Show);
            }
        }));

        match TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Sona")
            .with_icon(icon)
            .build()
        {
            Ok(tray) => {
                tracing::info!("Created Sona Windows system tray icon");
                self.tray = Some(tray);
            }
            Err(err) => {
                tracing::warn!(error = %err, "Could not create system tray icon");
            }
        }
    }
}

/// Embedded transparent Sona logo mark composited into window, taskbar, and tray icons.
const LOGO_ICON_PNG: &[u8] = include_bytes!("../../assets/sona-logo.png");

/// Generates a crisp 32x32 RGBA icon matching the Sona logo (`assets/sona-logo.png`):
/// dark obsidian rounded squircle (`#0E0E11`) with subtle `#30303A` hairline border
/// and the crisp white Sona emblem.
pub fn generate_app_icon_rgba() -> (Vec<u8>, u32) {
    generate_sized_app_icon_rgba(32)
}

/// Generates a crisp 64x64 HiDPI RGBA icon for the Windows window titlebar, taskbar, and login popup.
pub fn generate_window_icon_rgba() -> (Vec<u8>, u32) {
    generate_sized_app_icon_rgba(64)
}

fn generate_sized_app_icon_rgba(size: u32) -> (Vec<u8>, u32) {
    let mut buf = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let margin = (size / 8).max(3);
    let inner = size - margin * 2;

    let logo_rgba = image::load_from_memory(LOGO_ICON_PNG)
        .map(|img| {
            img.resize_exact(inner, inner, image::imageops::FilterType::Lanczos3)
                .to_rgba8()
        })
        .ok();

    let half = s * 0.5;
    let box_half = s * (14.5 / 32.0);
    let corner_r = s * (7.0 / 32.0);
    let border_w = s * (1.1 / 32.0);

    for y in 0..size {
        for x in 0..size {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) * 0.25;
                    let py = y as f32 + (sy as f32 + 0.5) * 0.25;

                    let sd = rounded_box_sdf(px - half, py - half, box_half, box_half, corner_r);
                    if sd > 0.0 {
                        continue;
                    }

                    let (r, g, b) = if sd > -border_w {
                        (48.0, 48.0, 58.0) // Subtle #30303A hairline border
                    } else {
                        (14.0, 14.0, 17.0) // Obsidian surface #0E0E11
                    };

                    acc_r += r;
                    acc_g += g;
                    acc_b += b;
                    acc_a += 1.0;
                }
            }

            let idx = ((y * size + x) * 4) as usize;
            if acc_a > 0.0 {
                let mut r = acc_r / acc_a;
                let mut g = acc_g / acc_a;
                let mut b = acc_b / acc_a;

                if let Some(ref logo) = logo_rgba
                    && (margin..size - margin).contains(&x)
                    && (margin..size - margin).contains(&y)
                {
                    let px = logo.get_pixel(x - margin, y - margin);
                    let la = f32::from(px[3]) / 255.0;
                    if la > 0.0 {
                        r = r * (1.0 - la) + f32::from(px[0]) * la;
                        g = g * (1.0 - la) + f32::from(px[1]) * la;
                        b = b * (1.0 - la) + f32::from(px[2]) * la;
                    }
                }

                buf[idx] = r.round().clamp(0.0, 255.0) as u8;
                buf[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
                buf[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
                buf[idx + 3] = ((acc_a / 16.0) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    (buf, size)
}

// ============================================================================
// Crisp 16x16 Monochrome Vector-Sampled Icons for the Dark Tray Context Menu
// ============================================================================

fn menu_icon_logo() -> Option<MudaIcon> {
    let img = image::load_from_memory(LOGO_ICON_PNG).ok()?;
    let small = img
        .resize_exact(16, 16, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    MudaIcon::from_rgba(small.into_raw(), 16, 16).ok()
}

fn render_menu_glyph(color: [u8; 3], predicate: impl Fn(f32, f32) -> bool) -> Option<MudaIcon> {
    const N: u32 = 16;
    let mut buf = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let mut hits = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) * 0.25;
                    let py = y as f32 + (sy as f32 + 0.5) * 0.25;
                    if predicate(px, py) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let idx = ((y * N + x) * 4) as usize;
                buf[idx] = color[0];
                buf[idx + 1] = color[1];
                buf[idx + 2] = color[2];
                buf[idx + 3] = ((hits as f32 / 16.0) * 255.0).round() as u8;
            }
        }
    }
    MudaIcon::from_rgba(buf, N, N).ok()
}

fn menu_icon_play() -> Option<MudaIcon> {
    render_menu_glyph([244, 244, 246], |x, y| {
        point_in_triangle((x, y), (4.5, 3.0), (13.0, 8.0), (4.5, 13.0))
    })
}

fn menu_icon_pause() -> Option<MudaIcon> {
    render_menu_glyph([244, 244, 246], |x, y| {
        (3.2..=12.8).contains(&y) && ((4.0..=6.8).contains(&x) || (9.2..=12.0).contains(&x))
    })
}

fn menu_icon_next() -> Option<MudaIcon> {
    render_menu_glyph([220, 220, 226], |x, y| {
        point_in_triangle((x, y), (3.0, 3.5), (10.2, 8.0), (3.0, 12.5))
            || ((11.2..=13.0).contains(&x) && (3.5..=12.5).contains(&y))
    })
}

fn menu_icon_prev() -> Option<MudaIcon> {
    render_menu_glyph([220, 220, 226], |x, y| {
        point_in_triangle((x, y), (13.0, 3.5), (5.8, 8.0), (13.0, 12.5))
            || ((3.0..=4.8).contains(&x) && (3.5..=12.5).contains(&y))
    })
}

fn menu_icon_window() -> Option<MudaIcon> {
    render_menu_glyph([210, 210, 218], |x, y| {
        let outer = rounded_box_sdf(x - 8.0, y - 8.0, 5.4, 4.6, 1.5);
        let inner = rounded_box_sdf(x - 8.0, y - 8.0, 4.0, 3.2, 0.8);
        let top_bar = (4.2..=6.2).contains(&y) && (3.4..=12.6).contains(&x);
        (outer <= 0.0 && inner > 0.0) || top_bar
    })
}

fn menu_icon_quit() -> Option<MudaIcon> {
    render_menu_glyph([235, 118, 118], |x, y| {
        let d1 = segment_dist((x, y), (4.2, 4.2), (11.8, 11.8));
        let d2 = segment_dist((x, y), (11.8, 4.2), (4.2, 11.8));
        d1 <= 0.95 || d2 <= 0.95
    })
}

fn point_in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let cross = |u: (f32, f32), v: (f32, f32), w: (f32, f32)| {
        (u.0 - w.0) * (v.1 - w.1) - (v.0 - w.0) * (u.1 - w.1)
    };
    let d1 = cross(p, a, b);
    let d2 = cross(p, b, c);
    let d3 = cross(p, c, a);
    let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
    let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
    !(has_neg && has_pos)
}

fn segment_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let abx = b.0 - a.0;
    let aby = b.1 - a.1;
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-6 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / len_sq).clamp(0.0, 1.0);
    ((p.0 - (a.0 + t * abx)).powi(2) + (p.1 - (a.1 + t * aby)).powi(2)).sqrt()
}

fn rounded_box_sdf(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    out + inside - r
}

fn truncate_menu_label(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        let cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Enables native Windows 10/11 dark mode for Win32 popup context menus (tray menu) via
/// `uxtheme.dll` ordinals 135 (`SetPreferredAppMode(ForceDark)`) and 136 (`FlushMenuThemes`).
#[cfg(target_os = "windows")]
fn enable_windows_dark_menus() {
    use std::ffi::c_void;
    use std::sync::Once;

    static INIT_DARK_MENUS: Once = Once::new();
    INIT_DARK_MENUS.call_once(|| {
        unsafe extern "system" {
            fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
            fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
        }

        unsafe {
            let uxtheme = LoadLibraryA(c"uxtheme.dll".as_ptr().cast::<u8>());
            if uxtheme.is_null() {
                return;
            }
            // Ordinal 135: SetPreferredAppMode(PreferredAppMode::ForceDark = 2)
            let set_mode_ptr = GetProcAddress(uxtheme, 135usize as *const u8);
            if !set_mode_ptr.is_null() {
                let set_preferred_app_mode: extern "system" fn(i32) -> i32 =
                    std::mem::transmute(set_mode_ptr);
                let _ = set_preferred_app_mode(2);
            }
            // Ordinal 136: FlushMenuThemes()
            let flush_ptr = GetProcAddress(uxtheme, 136usize as *const u8);
            if !flush_ptr.is_null() {
                let flush_menu_themes: extern "system" fn() = std::mem::transmute(flush_ptr);
                flush_menu_themes();
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn enable_windows_dark_menus() {}
