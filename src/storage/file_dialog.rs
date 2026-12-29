use std::path::PathBuf;

/// Opens a native OS file picker for images, animated GIFs, or background videos (off the UI thread via `spawn_blocking`).
pub fn pick_media_file(title: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        win32_open_dialog(
            title,
            "Media (Images, GIF, Video)\0*.png;*.jpg;*.jpeg;*.webp;*.gif;*.mp4;*.webm;*.mov;*.mkv;*.m4v;*.avi;*.wmv\0Video (*.mp4;*.webm;*.mov;*.mkv;*.m4v;*.avi;*.wmv)\0*.mp4;*.webm;*.mov;*.mkv;*.m4v;*.avi;*.wmv\0Images & GIF (*.png;*.jpg;*.jpeg;*.webp;*.gif)\0*.png;*.jpg;*.jpeg;*.webp;*.gif\0All files (*.*)\0*.*\0\0",
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = title;
        None
    }
}

/// Opens a native OS file picker for TrueType / OpenType fonts (`.ttf`, `.otf`).
pub fn pick_font_file(title: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        win32_open_dialog(
            title,
            "Font files (*.ttf;*.otf)\0*.ttf;*.otf\0All files (*.*)\0*.*\0\0",
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = title;
        None
    }
}

/// Opens a native OS file picker to import a Sona appearance preset (`.json`).
pub fn pick_preset_open(title: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        win32_open_dialog(
            title,
            "Sona Preset (*.json)\0*.json\0All files (*.*)\0*.*\0\0",
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = title;
        None
    }
}

/// Opens a native OS Save dialog to export a Sona appearance preset (`.json`).
pub fn pick_preset_save(title: &str, default_name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        win32_save_dialog(
            title,
            default_name,
            "Sona Preset (*.json)\0*.json\0All files (*.*)\0*.*\0\0",
            "json",
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, default_name);
        None
    }
}

#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_EXPLORER: u32 = 0x0008_0000;

    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: isize,
        h_instance: isize,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: usize,
        lp_template_name: *const u16,
        pv_reserved: *mut core::ffi::c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        fn GetSaveFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn open_dialog(title: &str, filter: &str) -> Option<PathBuf> {
        let mut file_buf = vec![0u16; 4096];
        let title_w = to_wide_null(title);
        let filter_w: Vec<u16> = filter.encode_utf16().collect();

        let mut ofn = OpenFileNameW {
            l_struct_size: core::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: 0,
            h_instance: 0,
            lpstr_filter: filter_w.as_ptr(),
            lpstr_custom_filter: core::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: core::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: core::ptr::null(),
            lpstr_title: title_w.as_ptr(),
            flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: core::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: 0,
            lp_template_name: core::ptr::null(),
            pv_reserved: core::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };

        let ok = unsafe { GetOpenFileNameW(&raw mut ofn) };
        if ok == 0 {
            return None;
        }
        let end = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        if end == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&file_buf[..end])))
    }

    pub fn save_dialog(
        title: &str,
        default_name: &str,
        filter: &str,
        def_ext: &str,
    ) -> Option<PathBuf> {
        let mut file_buf = vec![0u16; 4096];
        for (i, ch) in default_name.encode_utf16().take(240).enumerate() {
            file_buf[i] = ch;
        }
        let title_w = to_wide_null(title);
        let filter_w: Vec<u16> = filter.encode_utf16().collect();
        let def_ext_w = to_wide_null(def_ext);

        let mut ofn = OpenFileNameW {
            l_struct_size: core::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: 0,
            h_instance: 0,
            lpstr_filter: filter_w.as_ptr(),
            lpstr_custom_filter: core::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: core::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: core::ptr::null(),
            lpstr_title: title_w.as_ptr(),
            flags: OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: def_ext_w.as_ptr(),
            l_cust_data: 0,
            lpfn_hook: 0,
            lp_template_name: core::ptr::null(),
            pv_reserved: core::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };

        let ok = unsafe { GetSaveFileNameW(&raw mut ofn) };
        if ok == 0 {
            return None;
        }
        let end = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        if end == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&file_buf[..end])))
    }
}

#[cfg(target_os = "windows")]
use win32::{open_dialog as win32_open_dialog, save_dialog as win32_save_dialog};
