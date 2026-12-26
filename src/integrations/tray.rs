use std::hash::{Hash, Hasher};
use std::sync::Arc;

use muda::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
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

/// Native Windows system tray icon and dark-themed context menu for Sona.
pub struct TrayController {
    tray: Option<TrayIcon>,
    header_item: Option<MenuItem>,
    play_pause_item: Option<MenuItem>,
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
        let (tx, rx) = mpsc::channel(TRAY_EVENT_CHANNEL_CAP);
        let mut controller = Self {
            tray: None,
            header_item: None,
            play_pause_item: None,
            enabled,
            tx,
        };
        if enabled {
            controller.ensure_created();
        }
        (controller, TrayEventSlot::new(rx))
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

    /// Updates the live Now Playing header and Play/Pause menu item text inside the tray menu.
    pub fn set_playback_label(&self, track_label: Option<&str>, is_playing: bool) {
        if let Some(header) = &self.header_item {
            let label = match track_label {
                Some(t) if !t.trim().is_empty() => truncate_menu_label(t, 44),
                _ => "Sona · Ready".to_owned(),
            };
            header.set_text(label);
        }
        if let Some(pp) = &self.play_pause_item {
            pp.set_text(if is_playing { "Pause" } else { "Play" });
        }
    }

    pub fn destroy(&mut self) {
        self.tray = None;
        self.header_item = None;
        self.play_pause_item = None;
    }

    fn ensure_created(&mut self) {
        if self.tray.is_some() {
            return;
        }

        enable_windows_dark_menus();

        let header = MenuItem::new("Sona · Ready", false, None);
        let show_hide = MenuItem::new("Show / Hide Sona", true, None);
        let play_pause = MenuItem::new("Play", true, None);
        let next = MenuItem::new("Next Track", true, None);
        let prev = MenuItem::new("Previous Track", true, None);
        let quit = MenuItem::new("Quit Sona", true, None);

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

/// Generates a crisp 32x32 4x4-supersampled RGBA icon matching the Sona minimalist acoustic "S"
/// pulse logo (`assets/sona-logo.svg`): dark obsidian rounded square (`#0E0E11`) with subtle
/// `#26262E` hairline border and pure `#FAFAFA` geometric Sona S-wave glyph.
pub fn generate_app_icon_rgba() -> (Vec<u8>, u32) {
    const SIZE: u32 = 32;
    let mut buf = vec![0u8; (SIZE * SIZE * 4) as usize];

    // Pre-sample the Sona "S" acoustic spline curve in 24x24 logo coordinate space.
    let s_curve = sample_sona_s_curve();
    let left_wave = sample_arc((4.2, 10.2), (3.5, 12.0), (4.2, 13.8), 10);
    let right_wave = sample_arc((19.8, 10.2), (20.5, 12.0), (19.8, 13.8), 10);

    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            // 4x4 supersampling for razor-sharp anti-aliasing at 32x32
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) * 0.25;
                    let py = y as f32 + (sy as f32 + 0.5) * 0.25;

                    // Rounded squircle SDF centered at (16, 16), half-size 14.5, radius 7.0
                    let sd = rounded_box_sdf(px - 16.0, py - 16.0, 14.5, 14.5, 7.0);
                    if sd > 0.0 {
                        continue;
                    }

                    // Map 32x32 pixel into 24x24 SVG logo coordinates with 4px inset padding
                    let lx = (px - 2.0) * (24.0 / 28.0);
                    let ly = (py - 2.0) * (24.0 / 28.0);

                    let d_s = polyline_distance((lx, ly), &s_curve);
                    let d_l = polyline_distance((lx, ly), &left_wave);
                    let d_r = polyline_distance((lx, ly), &right_wave);

                    let (r, g, b) = if d_s <= 1.25 {
                        (244.0, 244.0, 245.0) // Pure monochrome #F4F4F5 Sona S-wave
                    } else if d_l <= 0.95 || d_r <= 0.95 {
                        (161.0, 161.0, 170.0) // Monochrome #A1A1AA acoustic pulse arcs
                    } else if sd > -1.1 {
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

            let idx = ((y * SIZE + x) * 4) as usize;
            if acc_a > 0.0 {
                buf[idx] = (acc_r / acc_a).round().clamp(0.0, 255.0) as u8;
                buf[idx + 1] = (acc_g / acc_a).round().clamp(0.0, 255.0) as u8;
                buf[idx + 2] = (acc_b / acc_a).round().clamp(0.0, 255.0) as u8;
                buf[idx + 3] = ((acc_a / 16.0) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    (buf, SIZE)
}

fn rounded_box_sdf(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    out + inside - r
}

fn cubic_bezier(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    (
        uuu * p0.0 + 3.0 * uu * t * p1.0 + 3.0 * u * tt * p2.0 + ttt * p3.0,
        uuu * p0.1 + 3.0 * uu * t * p1.1 + 3.0 * u * tt * p2.1 + ttt * p3.1,
    )
}

fn sample_sona_s_curve() -> Vec<(f32, f32)> {
    // Matches assets/sona-logo.svg cubic path segments
    let segs: [((f32, f32), (f32, f32), (f32, f32), (f32, f32)); 5] = [
        ((17.5, 7.2), (16.2, 5.2), (14.0, 4.2), (11.6, 4.5)),
        ((11.6, 4.5), (8.5, 4.9), (6.5, 7.0), (6.8, 9.4)),
        ((6.8, 9.4), (7.1, 11.7), (9.4, 12.4), (12.2, 12.9)),
        ((12.2, 12.9), (15.1, 13.4), (17.3, 14.3), (17.2, 16.8)),
        ((17.2, 16.8), (17.1, 19.3), (14.6, 20.6), (11.5, 20.3)),
    ];
    let tail = ((11.5, 20.3), (9.1, 20.1), (7.2, 19.0), (6.2, 17.2));

    let mut pts = Vec::with_capacity(64);
    for (p0, p1, p2, p3) in segs.into_iter().chain(std::iter::once(tail)) {
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            pts.push(cubic_bezier(p0, p1, p2, p3, t));
        }
    }
    pts
}

fn sample_arc(p0: (f32, f32), ctrl: (f32, f32), p2: (f32, f32), steps: usize) -> Vec<(f32, f32)> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            (
                u * u * p0.0 + 2.0 * u * t * ctrl.0 + t * t * p2.0,
                u * u * p0.1 + 2.0 * u * t * ctrl.1 + t * t * p2.1,
            )
        })
        .collect()
}

fn polyline_distance(p: (f32, f32), pts: &[(f32, f32)]) -> f32 {
    let mut best = f32::MAX;
    for win in pts.windows(2) {
        let d = segment_distance(p, win[0], win[1]);
        if d < best {
            best = d;
        }
    }
    best
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let abx = b.0 - a.0;
    let aby = b.1 - a.1;
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-6 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.0 + t * abx;
    let proj_y = a.1 + t * aby;
    ((p.0 - proj_x).powi(2) + (p.1 - proj_y).powi(2)).sqrt()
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
}

#[cfg(not(target_os = "windows"))]
fn enable_windows_dark_menus() {}
