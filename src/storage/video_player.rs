//! Real-time streaming video background decoder for Sona.
//!
//! Decodes looping background videos off the UI thread into a single bounded `Arc<BackgroundPixels>`
//! double-buffer (`~3.6 MB` RAM at 720p regardless of video duration) that feeds directly into the
//! GPU Dual-Kawase backdrop shader (`src/ui/shaders/glass.rs`):
//!
//! 1. **Tier 1 (Windows Native — zero external dependencies):** Windows Media Foundation
//!    (`IMFSourceReader` with hardware transforms & video processing -> `MFVideoFormat_RGB32`)
//!    supporting MP4 (H.264/HEVC), MOV, M4V, WMV, AVI, and MKV out of the box on Windows 10/11.
//! 2. **Tier 2 (Automatic fallback):** `ffmpeg` subprocess (`CREATE_NO_WINDOW`) on `PATH` or
//!    `%APPDATA%\Sona\bin\ffmpeg.exe` for exotic codecs such as WebM VP8/VP9/AV1 if the OS lacks
//!    a Media Foundation codec pack.
//!
//! Sleeps on a `Condvar` at 0.0% CPU whenever paused, minimized/hidden to tray, or when
//! `reduce_animations` / `EffectQuality::Off` disables live backdrop effects.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use iced::widget::image::Handle as ImageHandle;

use crate::ui::shaders::glass::BackgroundPixels;

/// Maximum decoded video backdrop width (keeps GPU upload <0.5 ms and RAM ~3.6 MB per frame).
pub const MAX_VIDEO_WIDTH: u32 = 1280;
/// Maximum decoded video backdrop height.
pub const MAX_VIDEO_HEIGHT: u32 = 720;
/// Minimum interval between emitted background frames (~30 FPS ceiling for smooth low-CPU playback).
const MIN_FRAME_INTERVAL_MS: u64 = 32;
/// Monotonic global generation counter so every video frame gets a unique GPU upload key.
static VIDEO_FRAME_GEN: AtomicU64 = AtomicU64::new(0x5649_4400_0000_0001);

#[inline]
fn next_frame_generation() -> u64 {
    VIDEO_FRAME_GEN.fetch_add(1, Ordering::Relaxed)
}

/// Returns `true` if `path` has a recognized video file extension.
pub fn is_video_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" | "wmv"
            )
        })
}

/// Detects supported video container formats strictly by header magic bytes.
pub fn detect_video_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 {
        return None;
    }
    // ISO Base Media File Format (MP4 / M4V / QuickTime MOV): box size + "ftyp"
    if &bytes[4..8] == b"ftyp" {
        if bytes.len() >= 12 && &bytes[8..12] == b"qt  " {
            return Some("mov");
        }
        return Some("mp4");
    }
    // EBML container (Matroska MKV / WebM)
    if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        let probe_len = bytes.len().min(96);
        if bytes[..probe_len]
            .windows(4)
            .any(|w| w.eq_ignore_ascii_case(b"webm"))
        {
            return Some("webm");
        }
        return Some("mkv");
    }
    // RIFF AVI
    if &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        return Some("avi");
    }
    // ASF / WMV GUID: 30 26 B2 75 8E 66 CF 11 A6 D9 00 AA 00 62 CE 6C
    if bytes.starts_with(&[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11]) {
        return Some("wmv");
    }
    None
}

/// Computes aspect-preserving even dimensions bounded by `(MAX_VIDEO_WIDTH, MAX_VIDEO_HEIGHT)`.
pub fn fit_video_dimensions(src_w: u32, src_h: u32) -> (u32, u32) {
    let w = src_w.max(2);
    let h = src_h.max(2);
    if w <= MAX_VIDEO_WIDTH && h <= MAX_VIDEO_HEIGHT {
        return (w, h);
    }
    let scale = (MAX_VIDEO_WIDTH as f32 / w as f32).min(MAX_VIDEO_HEIGHT as f32 / h as f32);
    let dw = ((w as f32 * scale).round() as u32).clamp(2, MAX_VIDEO_WIDTH) & !1;
    let dh = ((h as f32 * scale).round() as u32).clamp(2, MAX_VIDEO_HEIGHT) & !1;
    (dw.max(2), dh.max(2))
}

/// Converts a BGRA/RGB32 video buffer (handling both positive top-down and negative bottom-up
/// Windows Media Foundation strides) into packed RGBA8 while scaling down to `(dst_w, dst_h)`.
pub fn bgra_stride_to_rgba_scaled(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    bgra_stride_crop_to_rgba_scaled(src, src_w, src_h, 0, 0, src_w, src_h, stride, dst_w, dst_h)
}

#[allow(clippy::too_many_arguments)]
pub fn bgra_stride_crop_to_rgba_scaled(
    src: &[u8],
    buf_w: u32,
    buf_h: u32,
    crop_x: u32,
    crop_y: u32,
    vis_w: u32,
    vis_h: u32,
    stride: i32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    let bw = buf_w.max(1) as usize;
    let bh = buf_h.max(1) as usize;
    let cx = (crop_x as usize).min(bw.saturating_sub(1));
    let cy = (crop_y as usize).min(bh.saturating_sub(1));
    let vw = (vis_w.max(1) as usize).min(bw.saturating_sub(cx)).max(1);
    let vh = (vis_h.max(1) as usize).min(bh.saturating_sub(cy)).max(1);
    let dw = dst_w.max(1) as usize;
    let dh = dst_h.max(1) as usize;
    let abs_stride = stride.unsigned_abs() as usize;
    let row_bytes = abs_stride.max(bw * 4);
    let bottom_up = stride < 0;

    let mut out = vec![0u8; dw * dh * 4];
    let safe_bh = (src.len() / row_bytes.max(1)).min(bh);
    if safe_bh == 0 {
        return out;
    }

    if cx == 0
        && cy == 0
        && vw == dw
        && vh == dh
        && bw == dw
        && !bottom_up
        && row_bytes == bw * 4
        && src.len() >= dw * dh * 4
    {
        // Fast 1:1 BGRA -> RGBA swap with opaque alpha (also crops trailing macroblock rows cleanly).
        for (dst_px, src_px) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            dst_px[0] = src_px[2];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[0];
            dst_px[3] = 255;
        }
        return out;
    }

    for dy in 0..dh {
        let sy_logical = cy + ((dy as u64 * vh as u64) / dh as u64) as usize;
        let sy = if bottom_up {
            safe_bh
                .saturating_sub(1)
                .saturating_sub(sy_logical.min(safe_bh - 1))
        } else {
            sy_logical.min(safe_bh - 1)
        };
        let row_off = sy * row_bytes;
        let dst_row = &mut out[dy * dw * 4..(dy + 1) * dw * 4];
        for dx in 0..dw {
            let sx = cx + ((dx as u64 * vw as u64) / dw as u64) as usize;
            let px_off = row_off + sx.min(bw - 1) * 4;
            if px_off + 3 < src.len() {
                let d = dx * 4;
                dst_row[d] = src[px_off + 2];
                dst_row[d + 1] = src[px_off + 1];
                dst_row[d + 2] = src[px_off];
                dst_row[d + 3] = 255;
            }
        }
    }
    out
}

/// Extracts a representative preview frame (`ImageHandle` + `Arc<BackgroundPixels>`) from a video
/// file using native Windows Media Foundation with automatic `ffmpeg` fallback.
pub fn extract_video_preview(
    path: &Path,
    generation: u64,
) -> Result<(ImageHandle, Arc<BackgroundPixels>), String> {
    #[cfg(target_os = "windows")]
    let mf_err = match mf_backend::extract_preview(path, generation) {
        Ok(res) => return Ok(res),
        Err(err) => Some(err),
    };
    #[cfg(not(target_os = "windows"))]
    let mf_err: Option<String> = None;

    match ffmpeg_extract_preview(path, generation) {
        Ok(res) => Ok(res),
        Err(ff_err) => {
            if let Some(mf) = mf_err {
                Err(format!("Video decode failed (MF: {mf}; ffmpeg: {ff_err})"))
            } else {
                Err(format!("Video decode failed: {ff_err}"))
            }
        }
    }
}

#[derive(Debug)]
struct VideoControl {
    playing: bool,
    stop: bool,
}

struct VideoSharedState {
    control: Mutex<VideoControl>,
    wake: Condvar,
    latest_frame: RwLock<Option<Arc<BackgroundPixels>>>,
    active_ffmpeg: Mutex<Option<Child>>,
}

fn kill_active_ffmpeg(shared: &VideoSharedState) {
    if let Ok(mut guard) = shared.active_ffmpeg.lock()
        && let Some(mut child) = guard.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Live streaming background video player backed by a single bounded background decoder thread.
///
/// Switching videos or pausing/hiding the window cleanly halts decoding so idle CPU stays at 0%.
pub struct VideoBackdropPlayer {
    active_media_id: Option<String>,
    shared: Option<Arc<VideoSharedState>>,
    worker: Option<JoinHandle<()>>,
}

impl Default for VideoBackdropPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoBackdropPlayer {
    pub fn new() -> Self {
        Self {
            active_media_id: None,
            shared: None,
            worker: None,
        }
    }

    pub fn active_media_id(&self) -> Option<&str> {
        self.active_media_id.as_deref()
    }

    /// Ensures the player is streaming `path` for `media_id` and matches the desired `playing` state.
    pub fn sync_source(
        &mut self,
        media_id: &str,
        path: PathBuf,
        initial_frame: Option<Arc<BackgroundPixels>>,
        playing: bool,
    ) {
        if self.active_media_id.as_deref() == Some(media_id) && self.shared.is_some() {
            self.set_playing(playing);
            return;
        }

        self.stop();

        let shared = Arc::new(VideoSharedState {
            control: Mutex::new(VideoControl {
                playing,
                stop: false,
            }),
            wake: Condvar::new(),
            latest_frame: RwLock::new(initial_frame),
            active_ffmpeg: Mutex::new(None),
        });
        let worker_shared = shared.clone();
        let handle = thread::Builder::new()
            .name("sona-video-backdrop".to_owned())
            .spawn(move || run_video_worker(path, worker_shared))
            .ok();

        self.active_media_id = Some(media_id.to_owned());
        self.shared = Some(shared);
        self.worker = handle;
    }

    /// Pauses or resumes the active video decoder thread (0% CPU while paused).
    pub fn set_playing(&self, playing: bool) {
        let Some(shared) = &self.shared else {
            return;
        };
        let mut changed_to_paused = false;
        if let Ok(mut ctrl) = shared.control.lock()
            && ctrl.playing != playing
        {
            ctrl.playing = playing;
            changed_to_paused = !playing;
            shared.wake.notify_all();
        }
        if changed_to_paused {
            kill_active_ffmpeg(shared);
        }
    }

    /// Returns the most recently decoded RGBA8 video frame (`O(1)` `Arc` clone).
    pub fn latest_frame(&self) -> Option<Arc<BackgroundPixels>> {
        let shared = self.shared.as_ref()?;
        shared.latest_frame.read().ok()?.clone()
    }

    /// Stops any active video worker thread cleanly and releases frame memory.
    pub fn stop(&mut self) {
        self.active_media_id = None;
        if let Some(shared) = self.shared.take() {
            if let Ok(mut ctrl) = shared.control.lock() {
                ctrl.stop = true;
                ctrl.playing = false;
                shared.wake.notify_all();
            }
            kill_active_ffmpeg(&shared);
            if let Ok(mut slot) = shared.latest_frame.write() {
                *slot = None;
            }
        }
        if let Some(handle) = self.worker.take() {
            // Detach or join briefly without blocking the UI thread if an OS decoder is closing.
            let _ = thread::spawn(move || {
                let _ = handle.join();
            });
        }
    }
}

impl Drop for VideoBackdropPlayer {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.take() {
            if let Ok(mut ctrl) = shared.control.lock() {
                ctrl.stop = true;
                ctrl.playing = false;
                shared.wake.notify_all();
            }
            kill_active_ffmpeg(&shared);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Waits while paused; returns `false` if stop was requested.
fn wait_until_playing(shared: &VideoSharedState) -> bool {
    let Ok(mut ctrl) = shared.control.lock() else {
        return false;
    };
    while !ctrl.stop && !ctrl.playing {
        match shared.wake.wait(ctrl) {
            Ok(guard) => ctrl = guard,
            Err(_) => return false,
        }
    }
    !ctrl.stop
}

/// Interruptible sleep until `dur` elapses, playback pauses, or stop is requested.
/// Returns `true` if still actively playing, `false` if paused or stopped.
fn sleep_interruptible(shared: &VideoSharedState, dur: Duration) -> bool {
    if dur.is_zero() {
        return shared.control.lock().is_ok_and(|c| !c.stop && c.playing);
    }
    let Ok(mut ctrl) = shared.control.lock() else {
        return false;
    };
    let deadline = Instant::now() + dur;
    while !ctrl.stop && ctrl.playing {
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        let rem = deadline.saturating_duration_since(now);
        match shared.wake.wait_timeout(ctrl, rem) {
            Ok((guard, _)) => ctrl = guard,
            Err(_) => return false,
        }
    }
    false
}

fn should_continue(shared: &VideoSharedState) -> (bool, bool) {
    match shared.control.lock() {
        Ok(c) => (!c.stop, c.playing),
        Err(_) => (false, false),
    }
}

fn publish_frame(shared: &VideoSharedState, width: u32, height: u32, rgba: Vec<u8>) {
    let frame = Arc::new(BackgroundPixels {
        generation: next_frame_generation(),
        width,
        height,
        rgba,
    });
    if let Ok(mut slot) = shared.latest_frame.write() {
        *slot = Some(frame);
    }
}

fn run_video_worker(path: PathBuf, shared: Arc<VideoSharedState>) {
    if !wait_until_playing(&shared) {
        return;
    }

    #[cfg(target_os = "windows")]
    {
        match mf_backend::stream_loop(&path, &shared) {
            Ok(()) => return,
            Err(err) => {
                tracing::debug!(
                    path = %path.display(),
                    error = %err,
                    "Media Foundation video decode unavailable for clip; trying ffmpeg fallback"
                );
            }
        }
    }

    if let Err(err) = ffmpeg_stream_loop(&path, &shared) {
        tracing::warn!(
            path = %path.display(),
            error = %err,
            "Video backdrop playback failed on both native MF and ffmpeg"
        );
    }
}

// ============================================================================
// Tier 1: Native Windows Media Foundation Hardware-Accelerated Decoder
// ============================================================================

#[cfg(target_os = "windows")]
mod mf_backend {
    use super::*;
    use windows::Win32::Media::MediaFoundation::{
        IMF2DBuffer, IMFAttributes, IMFMediaType, IMFSourceReader, MF_MT_DEFAULT_STRIDE,
        MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_GEOMETRIC_APERTURE, MF_MT_MAJOR_TYPE,
        MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
        MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
        MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFCreateAttributes, MFCreateMediaType,
        MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
        MFVideoFormat_RGB32,
    };
    use windows::Win32::System::Com::StructuredStorage::{
        PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::Variant::VT_I8;
    use windows::core::{GUID, HSTRING, Interface};

    struct MfSession {
        com_initialized: bool,
        mf_started: bool,
    }

    impl MfSession {
        fn init() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            // S_OK (0) or S_FALSE (1) mean we must pair with CoUninitialize; RPC_E_CHANGED_MODE means COM is already active on this thread.
            let com_initialized = hr.is_ok();
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }
                .map_err(|e| format!("MFStartup failed: {e}"))?;
            Ok(Self {
                com_initialized,
                mf_started: true,
            })
        }
    }

    impl Drop for MfSession {
        fn drop(&mut self) {
            if self.mf_started {
                let _ = unsafe { MFShutdown() };
            }
            if self.com_initialized {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct VideoMeta {
        src_w: u32,
        src_h: u32,
        crop_x: u32,
        crop_y: u32,
        vis_w: u32,
        vis_h: u32,
        dst_w: u32,
        dst_h: u32,
        stride: i32,
        frame_dur_ms: u64,
    }

    /// Reads an `MFVideoArea` (16 bytes: OffsetX[4], OffsetY[4], SIZE{cx: i32, cy: i32}[8]).
    fn read_video_aperture(media_type: &IMFMediaType, key: &GUID) -> Option<(u32, u32, u32, u32)> {
        let mut blob = [0u8; 16];
        let mut len = 0u32;
        unsafe { media_type.GetBlob(key, &mut blob, Some(&mut len)) }.ok()?;
        if len < 16 {
            return None;
        }
        let ox = i16::from_le_bytes([blob[2], blob[3]]).max(0) as u32;
        let oy = i16::from_le_bytes([blob[6], blob[7]]).max(0) as u32;
        let cx = i32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]);
        let cy = i32::from_le_bytes([blob[12], blob[13], blob[14], blob[15]]);
        if cx > 1 && cy > 1 {
            Some((ox, oy, cx as u32, cy as u32))
        } else {
            None
        }
    }

    fn query_video_meta(reader: &IMFSourceReader) -> Result<VideoMeta, String> {
        let stream_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let media_type: IMFMediaType = unsafe { reader.GetCurrentMediaType(stream_idx) }
            .map_err(|e| format!("GetCurrentMediaType failed: {e}"))?;
        let packed_size = unsafe { media_type.GetUINT64(&MF_MT_FRAME_SIZE) }
            .map_err(|e| format!("MF_MT_FRAME_SIZE missing: {e}"))?;
        let src_w = ((packed_size >> 32) as u32).max(2);
        let src_h = ((packed_size & 0xFFFF_FFFF) as u32).max(2);

        // H.264/HEVC decoders often pad `MF_MT_FRAME_SIZE` up to 16px macroblock multiples (e.g., 1080 -> 1088, 180 -> 192).
        // Respect the display aperture (or native container dimensions) so macroblock padding bars never appear!
        let (crop_x, crop_y, vis_w, vis_h) =
            read_video_aperture(&media_type, &MF_MT_MINIMUM_DISPLAY_APERTURE)
                .or_else(|| read_video_aperture(&media_type, &MF_MT_GEOMETRIC_APERTURE))
                .or_else(|| {
                    let native = unsafe { reader.GetNativeMediaType(stream_idx, 0) }.ok()?;
                    read_video_aperture(&native, &MF_MT_MINIMUM_DISPLAY_APERTURE)
                        .or_else(|| read_video_aperture(&native, &MF_MT_GEOMETRIC_APERTURE))
                        .or_else(|| {
                            let np = unsafe { native.GetUINT64(&MF_MT_FRAME_SIZE) }.ok()?;
                            let nw = (np >> 32) as u32;
                            let nh = (np & 0xFFFF_FFFF) as u32;
                            if nw >= 2 && nh >= 2 && nw <= src_w && nh <= src_h {
                                Some((0, 0, nw, nh))
                            } else {
                                None
                            }
                        })
                })
                .unwrap_or((0, 0, src_w, src_h));
        let vis_w = vis_w.min(src_w.saturating_sub(crop_x)).max(2);
        let vis_h = vis_h.min(src_h.saturating_sub(crop_y)).max(2);

        let stride = unsafe { media_type.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
            .map(|v| v as i32)
            .unwrap_or((src_w * 4) as i32);

        let frame_dur_ms = unsafe { media_type.GetUINT64(&MF_MT_FRAME_RATE) }
            .ok()
            .and_then(|packed_fps| {
                let num = (packed_fps >> 32) as u64;
                let den = packed_fps & 0xFFFF_FFFF;
                if num > 0 && den > 0 {
                    Some(((den * 1000) / num).clamp(16, 200))
                } else {
                    None
                }
            })
            .unwrap_or(33);

        let (dst_w, dst_h) = fit_video_dimensions(vis_w, vis_h);
        Ok(VideoMeta {
            src_w,
            src_h,
            crop_x,
            crop_y,
            vis_w,
            vis_h,
            dst_w,
            dst_h,
            stride,
            frame_dur_ms,
        })
    }

    fn open_reader(path: &Path) -> Result<(IMFSourceReader, VideoMeta), String> {
        let mut attrs: Option<IMFAttributes> = None;
        unsafe { MFCreateAttributes(&mut attrs, 2) }
            .map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
        if let Some(ref a) = attrs {
            let _ = unsafe { a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) };
            let _ = unsafe { a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1) };
        }

        let url = HSTRING::from(path.as_os_str());
        let reader = unsafe { MFCreateSourceReaderFromURL(&url, attrs.as_ref()) }
            .map_err(|e| format!("MFCreateSourceReaderFromURL failed: {e}"))?;

        let all_streams = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
        let first_video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let _ = unsafe { reader.SetStreamSelection(all_streams, false) };
        unsafe { reader.SetStreamSelection(first_video, true) }
            .map_err(|e| format!("No video stream: {e}"))?;

        let out_type =
            unsafe { MFCreateMediaType() }.map_err(|e| format!("MFCreateMediaType failed: {e}"))?;
        unsafe { out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video) }
            .map_err(|e| format!("SetGUID(major) failed: {e}"))?;
        unsafe { out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32) }
            .map_err(|e| format!("SetGUID(RGB32) failed: {e}"))?;
        unsafe { reader.SetCurrentMediaType(first_video, None, &out_type) }
            .map_err(|e| format!("SetCurrentMediaType(RGB32) failed: {e}"))?;

        let meta = query_video_meta(&reader)?;
        Ok((reader, meta))
    }

    fn propvariant_i64(val: i64) -> PROPVARIANT {
        PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_I8,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { hVal: val },
                }),
            },
        }
    }

    fn decode_sample_to_rgba(
        sample: &windows::Win32::Media::MediaFoundation::IMFSample,
        meta: &VideoMeta,
    ) -> Option<Vec<u8>> {
        let buffer = unsafe { sample.ConvertToContiguousBuffer() }.ok()?;

        // Prefer IMF2DBuffer::Lock2D so hardware decoders report exact row pitch (including negative bottom-up stride).
        if let Ok(buf2d) = buffer.cast::<IMF2DBuffer>() {
            let mut scanline0: *mut u8 = std::ptr::null_mut();
            let mut pitch: i32 = 0;
            if unsafe { buf2d.Lock2D(&mut scanline0, &mut pitch) }.is_ok()
                && !scanline0.is_null()
                && pitch != 0
            {
                let abs_pitch = pitch.unsigned_abs() as usize;
                let total_bytes = abs_pitch.saturating_mul(meta.src_h as usize);
                let base_ptr = if pitch < 0 {
                    // For negative pitch, scanline0 points to the top-most row in memory (highest address),
                    // so the contiguous slice starts `(src_h - 1) * abs_pitch` bytes earlier.
                    unsafe {
                        scanline0
                            .sub(abs_pitch.saturating_mul(meta.src_h.saturating_sub(1) as usize))
                    }
                } else {
                    scanline0
                };
                let slice = unsafe { std::slice::from_raw_parts(base_ptr, total_bytes) };
                let rgba = bgra_stride_crop_to_rgba_scaled(
                    slice,
                    meta.src_w,
                    meta.src_h,
                    meta.crop_x,
                    meta.crop_y,
                    meta.vis_w,
                    meta.vis_h,
                    pitch,
                    meta.dst_w,
                    meta.dst_h,
                );
                let _ = unsafe { buf2d.Unlock2D() };
                return Some(rgba);
            }
        }

        let mut data_ptr: *mut u8 = std::ptr::null_mut();
        let mut cur_len: u32 = 0;
        unsafe { buffer.Lock(&mut data_ptr, None, Some(&mut cur_len)) }.ok()?;
        let out = if !data_ptr.is_null() && cur_len > 0 {
            let slice = unsafe { std::slice::from_raw_parts(data_ptr, cur_len as usize) };
            Some(bgra_stride_crop_to_rgba_scaled(
                slice,
                meta.src_w,
                meta.src_h,
                meta.crop_x,
                meta.crop_y,
                meta.vis_w,
                meta.vis_h,
                meta.stride,
                meta.dst_w,
                meta.dst_h,
            ))
        } else {
            None
        };
        let _ = unsafe { buffer.Unlock() };
        out
    }

    pub fn extract_preview(
        path: &Path,
        generation: u64,
    ) -> Result<(ImageHandle, Arc<BackgroundPixels>), String> {
        let _session = MfSession::init()?;
        let (reader, mut meta) = open_reader(path)?;
        let first_video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

        // Read up to 6 frames so fade-from-black intros produce a representative thumbnail.
        let mut fallback_rgba: Option<(u32, u32, Vec<u8>)> = None;
        for attempt in 0..8 {
            let mut flags = 0u32;
            let mut sample = None;
            unsafe {
                reader.ReadSample(
                    first_video,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample),
                )
            }
            .map_err(|e| format!("ReadSample failed: {e}"))?;

            if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0
                && let Ok(updated) = query_video_meta(&reader)
            {
                meta = updated;
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
            }
            if let Some(smp) = sample
                && let Some(rgba) = decode_sample_to_rgba(&smp, &meta)
            {
                // Check rough brightness on a sparse sample to skip solid black frame 0 if possible.
                let sum: u64 = rgba
                    .chunks_exact(4)
                    .step_by(97)
                    .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
                    .sum();
                let count = (rgba.len() / 4 / 97).max(1) as u64;
                let avg_luma = sum / (count * 3);
                fallback_rgba = Some((meta.dst_w, meta.dst_h, rgba));
                if avg_luma > 10 || attempt >= 5 {
                    break;
                }
            }
        }

        let (w, h, rgba) =
            fallback_rgba.ok_or_else(|| "No decodable video frames found.".to_owned())?;
        let handle = ImageHandle::from_rgba(w, h, rgba.clone());
        let pixels = Arc::new(BackgroundPixels {
            generation,
            width: w,
            height: h,
            rgba,
        });
        Ok((handle, pixels))
    }

    pub fn stream_loop(path: &Path, shared: &VideoSharedState) -> Result<(), String> {
        let _session = MfSession::init()?;
        let (reader, mut meta) = open_reader(path)?;
        let first_video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

        let mut origin = Instant::now();
        let mut first_pts_100ns: Option<i64> = None;
        let mut last_emit = Instant::now() - Duration::from_millis(MIN_FRAME_INTERVAL_MS);

        loop {
            let (keep_going, playing) = should_continue(shared);
            if !keep_going {
                return Ok(());
            }
            if !playing {
                if !wait_until_playing(shared) {
                    return Ok(());
                }
                // Reset wall-clock alignment cleanly on resume so we don't fast-forward after pause.
                origin = Instant::now();
                first_pts_100ns = None;
                continue;
            }

            let mut flags = 0u32;
            let mut timestamp_100ns = 0i64;
            let mut sample = None;
            if let Err(err) = unsafe {
                reader.ReadSample(
                    first_video,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp_100ns),
                    Some(&mut sample),
                )
            } {
                return Err(format!("ReadSample stream error: {err}"));
            }

            if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0
                && let Ok(updated) = query_video_meta(&reader)
            {
                meta = updated;
            }

            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                // Guard against malformed 0-frame clips spinning at 100% CPU on immediate EOF.
                if first_pts_100ns.is_none() {
                    if !sleep_interruptible(shared, Duration::from_millis(250)) {
                        continue;
                    }
                    return Err("Video stream hit EOF without producing any frames".to_owned());
                }
                // Seamless infinite loop back to t = 0.
                let pos_zero = propvariant_i64(0);
                let zero_guid = GUID::zeroed();
                if unsafe { reader.SetCurrentPosition(&zero_guid, &pos_zero) }.is_err() {
                    return Ok(());
                }
                origin = Instant::now();
                first_pts_100ns = None;
                continue;
            }

            let Some(smp) = sample else {
                if !sleep_interruptible(shared, Duration::from_millis(16)) {
                    continue;
                }
                continue;
            };

            // Pace against presentation timestamp (100-ns ticks) so 24/30/60 FPS videos play at true speed.
            let base_pts = *first_pts_100ns.get_or_insert(timestamp_100ns);
            let rel_ms = ((timestamp_100ns - base_pts).max(0) / 10_000) as u64;
            let target_at = origin + Duration::from_millis(rel_ms);
            let now = Instant::now();
            if target_at > now {
                let wait = (target_at - now).min(Duration::from_millis(250));
                if !sleep_interruptible(shared, wait) {
                    continue;
                }
            }

            // Cap GPU frame emission to ~30 FPS so 60 FPS videos stay effortless on CPU/GPU.
            let emit_now = Instant::now();
            if emit_now.duration_since(last_emit).as_millis() < u128::from(MIN_FRAME_INTERVAL_MS) {
                continue;
            }

            if let Some(rgba) = decode_sample_to_rgba(&smp, &meta) {
                publish_frame(shared, meta.dst_w, meta.dst_h, rgba);
                last_emit = emit_now;
            } else {
                let _ = sleep_interruptible(shared, Duration::from_millis(meta.frame_dur_ms));
            }
        }
    }
}

// ============================================================================
// Tier 2: Automatic `ffmpeg` Fallback (WebM VP8/VP9/AV1 / non-MF codecs)
// ============================================================================

fn find_ffmpeg_executable() -> Option<PathBuf> {
    if let Some(paths) = crate::storage::config::SonaPaths::default_root() {
        let local = paths.bin_dir().join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        if local.is_file() {
            return Some(local);
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = Command::new("where.exe")
            .arg("ffmpeg.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            && out.status.success()
        {
            let first = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            if let Some(p) = first
                && p.is_file()
            {
                return Some(p);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(out) = Command::new("which").arg("ffmpeg").output()
            && out.status.success()
        {
            let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn configure_hidden(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

fn ffmpeg_extract_preview(
    path: &Path,
    generation: u64,
) -> Result<(ImageHandle, Arc<BackgroundPixels>), String> {
    let ffmpeg = find_ffmpeg_executable()
        .ok_or_else(|| "ffmpeg not found for fallback video decoding.".to_owned())?;

    let vf = format!(
        "scale='min({MAX_VIDEO_WIDTH},iw)':'min({MAX_VIDEO_HEIGHT},ih)':force_original_aspect_ratio=decrease,scale=trunc(iw/2)*2:trunc(ih/2)*2"
    );

    for seek in [Some("0.15"), None] {
        let mut cmd = Command::new(&ffmpeg);
        configure_hidden(&mut cmd);
        cmd.arg("-hide_banner").arg("-loglevel").arg("error");
        if let Some(ss) = seek {
            cmd.arg("-ss").arg(ss);
        }
        cmd.arg("-i")
            .arg(path)
            .arg("-an")
            .arg("-frames:v")
            .arg("1")
            .arg("-vf")
            .arg(&vf)
            .arg("-f")
            .arg("image2pipe")
            .arg("-vcodec")
            .arg("png")
            .arg("pipe:1");

        if let Ok(out) = cmd.output()
            && out.status.success()
            && !out.stdout.is_empty()
            && let Ok(img) = image::load_from_memory(&out.stdout)
        {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let raw = rgba.into_raw();
            let handle = ImageHandle::from_rgba(w, h, raw.clone());
            let pixels = Arc::new(BackgroundPixels {
                generation,
                width: w,
                height: h,
                rgba: raw,
            });
            return Ok((handle, pixels));
        }
    }

    Err("ffmpeg could not extract a video frame.".to_owned())
}

fn ffmpeg_stream_loop(path: &Path, shared: &VideoSharedState) -> Result<(), String> {
    let ffmpeg = find_ffmpeg_executable()
        .ok_or_else(|| "ffmpeg not found for fallback video playback.".to_owned())?;

    // Determine exact scaled even dimensions from preview extraction.
    let (_, probe) = ffmpeg_extract_preview(path, next_frame_generation())?;
    let (w, h) = (probe.width.max(2), probe.height.max(2));
    let frame_bytes = (w as usize) * (h as usize) * 4;
    if let Ok(mut slot) = shared.latest_frame.write()
        && slot.is_none()
    {
        *slot = Some(probe);
    }

    let vf = format!("scale={w}:{h},fps=30");
    let frame_interval = Duration::from_millis(33);

    let mut consecutive_empty_runs: u32 = 0;
    let mut read_buf = vec![0u8; frame_bytes];

    loop {
        if !wait_until_playing(shared) {
            return Ok(());
        }

        let mut cmd = Command::new(&ffmpeg);
        configure_hidden(&mut cmd);
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-stream_loop",
            "-1",
            "-re",
            "-i",
        ])
        .arg(path)
        .args([
            "-an", "-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn ffmpeg: {e}"))?;
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("ffmpeg stdout pipe missing.".to_owned());
        };
        if let Ok(mut slot) = shared.active_ffmpeg.lock() {
            *slot = Some(child);
        }

        let mut last_emit = Instant::now() - frame_interval;
        let mut frames_in_run: u64 = 0;
        loop {
            let (keep_going, playing) = should_continue(shared);
            if !keep_going {
                kill_active_ffmpeg(shared);
                return Ok(());
            }
            if !playing {
                // Kill ffmpeg while paused so background CPU drops to 0.0%; restarts smoothly on resume.
                break;
            }

            if stdout.read_exact(&mut read_buf).is_err() {
                break;
            }
            frames_in_run += 1;

            let now = Instant::now();
            if now.duration_since(last_emit) >= Duration::from_millis(MIN_FRAME_INTERVAL_MS) {
                publish_frame(shared, w, h, read_buf.clone());
                last_emit = now;
            }
        }
        kill_active_ffmpeg(shared);

        let (keep_going, playing) = should_continue(shared);
        if !keep_going {
            return Ok(());
        }
        if playing {
            if frames_in_run == 0 {
                consecutive_empty_runs = consecutive_empty_runs.saturating_add(1);
                if consecutive_empty_runs >= 5 {
                    return Err(
                        "ffmpeg exited repeatedly without producing video frames".to_owned()
                    );
                }
                let backoff = Duration::from_millis(250 * (1u64 << consecutive_empty_runs.min(4)));
                let _ = sleep_interruptible(shared, backoff);
            } else {
                consecutive_empty_runs = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_video_containers_by_magic_bytes() {
        assert_eq!(
            detect_video_format(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00"),
            Some("mp4")
        );
        assert_eq!(
            detect_video_format(b"\x00\x00\x00\x14ftypqt  \x20\x05\x03\x00"),
            Some("mov")
        );
        assert_eq!(
            detect_video_format(b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01\x42\x82\x84webm"),
            Some("webm")
        );
        assert_eq!(
            detect_video_format(b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01\x42\x82\x88matroska"),
            Some("mkv")
        );
        assert_eq!(
            detect_video_format(b"RIFF\x10\x00\x00\x00AVI LIST"),
            Some("avi")
        );
        assert_eq!(
            detect_video_format(&[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0, 0, 0, 0]),
            Some("wmv")
        );
        assert_eq!(detect_video_format(b"not a video file at all"), None);
    }

    #[test]
    fn fits_dimensions_preserving_aspect_and_even_alignment() {
        assert_eq!(fit_video_dimensions(1920, 1080), (1280, 720));
        assert_eq!(fit_video_dimensions(3840, 2160), (1280, 720));
        assert_eq!(fit_video_dimensions(800, 600), (800, 600));
        let (pw, ph) = fit_video_dimensions(1080, 1920);
        assert!(pw <= MAX_VIDEO_WIDTH && ph <= MAX_VIDEO_HEIGHT);
        assert_eq!(pw % 2, 0);
        assert_eq!(ph % 2, 0);
    }

    #[test]
    fn bgra_stride_conversion_handles_top_down_and_bottom_up() {
        // 2x2 BGRA buffer: top row pure blue (B=255,G=0,R=0,X=0), bottom row pure red (B=0,G=0,R=255,X=0)
        let src = vec![
            255, 0, 0, 0, 255, 0, 0, 0, // row 0: blue
            0, 0, 255, 0, 0, 0, 255, 0, // row 1: red
        ];
        let top_down = bgra_stride_to_rgba_scaled(&src, 2, 2, 8, 2, 2);
        assert_eq!(&top_down[0..4], &[0, 0, 255, 255]); // top is blue RGBA
        assert_eq!(&top_down[8..12], &[255, 0, 0, 255]); // bottom is red RGBA

        let bottom_up = bgra_stride_to_rgba_scaled(&src, 2, 2, -8, 2, 2);
        assert_eq!(&bottom_up[0..4], &[255, 0, 0, 255]); // flipped: top is red RGBA
        assert_eq!(&bottom_up[8..12], &[0, 0, 255, 255]); // bottom is blue RGBA
    }

    #[test]
    fn decodes_real_mp4_preview_and_streams_frames() {
        let Some(ffmpeg) = find_ffmpeg_executable() else {
            return;
        };
        let tmp = std::env::temp_dir().join(format!("sona_video_e2e_{}.mp4", std::process::id()));
        let status = Command::new(&ffmpeg)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=0xE86420:s=320x180:d=0.6:r=24",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .arg(&tmp)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            let _ = std::fs::remove_file(&tmp);
            return;
        }

        // 1. Verify preview extraction & accurate RGBA channel ordering (not BGR-swapped)
        let (_handle, bg) = extract_video_preview(&tmp, 777).expect("extract_video_preview failed");
        assert_eq!((bg.width, bg.height), (320, 180));
        assert_eq!(bg.rgba.len(), 320 * 180 * 4);
        let mid = (90 * 320 + 160) * 4;
        let (r, g, b, a) = (
            bg.rgba[mid],
            bg.rgba[mid + 1],
            bg.rgba[mid + 2],
            bg.rgba[mid + 3],
        );
        assert!(
            r > 180 && (60..=145).contains(&g) && b < 70 && a == 255,
            "unexpected center RGBA ({r}, {g}, {b}, {a}) — possible BGRA channel swap"
        );

        // 2. Verify live looping background player streams multiple distinct frames & stops cleanly
        let mut player = VideoBackdropPlayer::new();
        player.sync_source("e2e-mp4", tmp.clone(), Some(bg), true);
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut seen_gens = std::collections::HashSet::new();
        while Instant::now() < deadline && seen_gens.len() < 4 {
            if let Some(frame) = player.latest_frame() {
                assert_eq!((frame.width, frame.height), (320, 180));
                seen_gens.insert(frame.generation);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            seen_gens.len() >= 4,
            "expected >=4 streamed video frames, got {}",
            seen_gens.len()
        );
        player.set_playing(false);
        assert_eq!(player.active_media_id(), Some("e2e-mp4"));
        player.stop();
        assert!(player.active_media_id().is_none());
        assert!(player.latest_frame().is_none());

        for _ in 0..10 {
            if std::fs::remove_file(&tmp).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
