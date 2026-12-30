use iced::mouse::Interaction;
use iced::widget::{column, container, mouse_area, row, space};
use iced::window::Direction;
use iced::{Element, Length};

use crate::app::message::Message;
use crate::app::theme;
use crate::storage::config::CornerStyle;

const EDGE_THICKNESS: f32 = 4.0;
const CORNER_SIZE: f32 = 8.0;

/// Applies native Windows 11 DWM rounded window corners, dark-mode title/shadow chrome, and a
/// theme-matched hairline border directly on the Win32 `HWND` (zero external dependencies; safely
/// ignored on Windows 10 or non-Windows platforms).
///
/// Returns `true` when Windows 11 hardware rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE`)
/// succeeded so the inner frame avoids drawing a redundant second border around the corners.
#[cfg(target_os = "windows")]
pub fn apply_native_window_corners(
    hwnd: usize,
    maximized: bool,
    corner_style: CornerStyle,
    border_rgb: [u8; 3],
    dark_mode: bool,
) -> bool {
    if hwnd == 0 {
        return false;
    }
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;

    const DWMWCP_DONOTROUND: u32 = 1;
    const DWMWCP_ROUND: u32 = 2;
    const DWMWCP_ROUNDSMALL: u32 = 3;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut core::ffi::c_void,
            dw_attribute: u32,
            pv_attribute: *const core::ffi::c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    let raw_hwnd = hwnd as *mut core::ffi::c_void;
    let dark_mode_flag: i32 = i32::from(dark_mode);
    let corner_pref: u32 = if maximized {
        DWMWCP_DONOTROUND
    } else {
        match corner_style {
            CornerStyle::None => DWMWCP_DONOTROUND,
            CornerStyle::Sharp => DWMWCP_ROUNDSMALL,
            CornerStyle::Rounded | CornerStyle::Pill => DWMWCP_ROUND,
        }
    };
    let border_color: u32 = if maximized {
        DWMWA_COLOR_NONE
    } else {
        // Win32 COLORREF is 0x00BBGGRR
        (u32::from(border_rgb[2]) << 16)
            | (u32::from(border_rgb[1]) << 8)
            | u32::from(border_rgb[0])
    };

    unsafe {
        let _ = DwmSetWindowAttribute(
            raw_hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark_mode_flag).cast(),
            core::mem::size_of::<i32>() as u32,
        );
        let hr = DwmSetWindowAttribute(
            raw_hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner_pref).cast(),
            core::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            raw_hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border_color).cast(),
            core::mem::size_of::<u32>() as u32,
        );
        hr == 0
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_native_window_corners(
    _hwnd: usize,
    _maximized: bool,
    _corner_style: CornerStyle,
    _border_rgb: [u8; 3],
    _dark_mode: bool,
) -> bool {
    false
}

/// Explicitly assigns both `WM_SETICON(ICON_BIG)` and `WM_SETICON(ICON_SMALL)` on the Win32
/// `HWND` using the multi-resolution icon embedded in the executable (`assets/sona.ico`, resource
/// ID `1`), falling back to the window's existing small icon when running without embedded PE
/// resources.
///
/// `iced` / `winit` only sends `ICON_SMALL` by default, leaving `ICON_BIG == NULL` so Windows 11's
/// Taskbar falls back to Explorer's stale shortcut/icon cache instead of the live binary's icon.
#[cfg(target_os = "windows")]
pub fn apply_native_taskbar_icon(hwnd: usize) {
    use std::sync::OnceLock;

    if hwnd == 0 {
        return;
    }

    const WM_SETICON: u32 = 0x0080;
    const WM_GETICON: u32 = 0x007F;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTCOLOR: u32 = 0x0000;
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> *mut core::ffi::c_void;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn LoadImageW(
            h_inst: *mut core::ffi::c_void,
            name: *const u16,
            r#type: u32,
            cx: i32,
            cy: i32,
            fu_load: u32,
        ) -> *mut core::ffi::c_void;
        fn SendMessageW(
            h_wnd: *mut core::ffi::c_void,
            msg: u32,
            w_param: usize,
            l_param: isize,
        ) -> isize;
    }

    static CACHED_ICONS: OnceLock<(usize, usize)> = OnceLock::new();
    let (big_hicon, small_hicon) = *CACHED_ICONS.get_or_init(|| unsafe {
        let hinst = GetModuleHandleW(core::ptr::null());
        let res_id = 1usize as *const u16; // `1 ICON "sona.ico"` in assets/sona.rc
        let big_cx = GetSystemMetrics(SM_CXICON).max(32);
        let big_cy = GetSystemMetrics(SM_CYICON).max(32);
        let small_cx = GetSystemMetrics(SM_CXSMICON).max(16);
        let small_cy = GetSystemMetrics(SM_CYSMICON).max(16);

        let big = LoadImageW(hinst, res_id, IMAGE_ICON, big_cx, big_cy, LR_DEFAULTCOLOR) as usize;
        let small = LoadImageW(
            hinst,
            res_id,
            IMAGE_ICON,
            small_cx,
            small_cy,
            LR_DEFAULTCOLOR,
        ) as usize;
        (big, small)
    });

    let raw_hwnd = hwnd as *mut core::ffi::c_void;
    unsafe {
        if big_hicon != 0 {
            let _ = SendMessageW(raw_hwnd, WM_SETICON, ICON_BIG, big_hicon as isize);
        } else {
            let existing_small = SendMessageW(raw_hwnd, WM_GETICON, ICON_SMALL, 0);
            if existing_small != 0 {
                let _ = SendMessageW(raw_hwnd, WM_SETICON, ICON_BIG, existing_small);
            }
        }
        if small_hicon != 0 {
            let _ = SendMessageW(raw_hwnd, WM_SETICON, ICON_SMALL, small_hicon as isize);
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_native_taskbar_icon(_hwnd: usize) {}

/// Wraps the frameless window shell with native 8-direction resize strips (`window::drag_resize`)
/// and rounded window geometry when windowed, rendering flush edge-to-edge (preserving Fitts's Law
/// for window controls) when maximized.
pub fn wrap<'a>(
    content: Element<'a, Message>,
    maximized: bool,
    corner_style: CornerStyle,
    native_dwm_rounded: bool,
) -> Element<'a, Message> {
    // Keep the exact same widget tree topology whether windowed or maximized (simply collapsing
    // resize strips to 0px when maximized) so toggling maximize NEVER resets scrollable offsets!
    let edge = if maximized { 0.0 } else { EDGE_THICKNESS };
    let corner = if maximized { 0.0 } else { CORNER_SIZE };

    // When Windows 11 DWM already renders hardware rounded corners + DWMWA_BORDER_COLOR,
    // suppress the redundant software border to eliminate any double-line artifact in the corners.
    let draw_software_border = !maximized && !native_dwm_rounded;
    let win_radius = if draw_software_border {
        corner_style.window_radius()
    } else {
        0.0
    };

    let top_strip = row![
        resize_handle(
            Direction::NorthWest,
            Interaction::ResizingDiagonallyDown,
            Length::Fixed(corner),
            Length::Fixed(edge),
        ),
        resize_handle(
            Direction::North,
            Interaction::ResizingVertically,
            Length::Fill,
            Length::Fixed(edge),
        ),
        resize_handle(
            Direction::NorthEast,
            Interaction::ResizingDiagonallyUp,
            Length::Fixed(corner),
            Length::Fixed(edge),
        ),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(edge));

    let middle = row![
        resize_handle(
            Direction::West,
            Interaction::ResizingHorizontally,
            Length::Fixed(edge),
            Length::Fill,
        ),
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true),
        resize_handle(
            Direction::East,
            Interaction::ResizingHorizontally,
            Length::Fixed(edge),
            Length::Fill,
        ),
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    let bottom_strip = row![
        resize_handle(
            Direction::SouthWest,
            Interaction::ResizingDiagonallyUp,
            Length::Fixed(corner),
            Length::Fixed(edge),
        ),
        resize_handle(
            Direction::South,
            Interaction::ResizingVertically,
            Length::Fill,
            Length::Fixed(edge),
        ),
        resize_handle(
            Direction::SouthEast,
            Interaction::ResizingDiagonallyDown,
            Length::Fixed(corner),
            Length::Fixed(edge),
        ),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(edge));

    container(column![top_strip, middle, bottom_strip])
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(!maximized)
        .style(theme::window_frame_container(
            maximized || !draw_software_border,
            win_radius,
        ))
        .into()
}

fn resize_handle<'a>(
    direction: Direction,
    cursor: Interaction,
    width: Length,
    height: Length,
) -> Element<'a, Message> {
    mouse_area(container(space::horizontal()).width(width).height(height))
        .on_press(Message::WindowDragResize(direction))
        .interaction(cursor)
        .into()
}
