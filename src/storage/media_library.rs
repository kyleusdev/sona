use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iced::widget::image::Handle as ImageHandle;
use image::AnimationDecoder;
use serde::{Deserialize, Serialize};

use crate::storage::config::Language;
use crate::storage::video_player;
use crate::ui::shaders::glass::BackgroundPixels;

/// Hard download / import cap for appearance image & GIF assets (10 MB).
pub const MAX_MEDIA_BYTES: usize = 10 * 1024 * 1024;
/// Hard download / import cap for background video clips (150 MB).
pub const MAX_VIDEO_BYTES: usize = 150 * 1024 * 1024;
/// Maximum animated GIF frames decoded into RAM to bound memory usage.
pub const MAX_GIF_FRAMES: usize = 60;
/// Maximum decoded dimension for GIF frames (preserves smooth RAM footprint).
pub const MAX_GIF_DIMENSION: u32 = 640;
/// Maximum decoded dimension for static images.
pub const MAX_STATIC_DIMENSION: u32 = 1920;

/// Visual slots where a Media Library item (image or GIF) can be assigned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaSlot {
    Background,
    Cover,
    Visualizer,
    Particles,
    Cursor,
}

impl MediaSlot {
    pub const ALL: [Self; 5] = [
        Self::Background,
        Self::Cover,
        Self::Visualizer,
        Self::Particles,
        Self::Cursor,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Background => 0,
            Self::Cover => 1,
            Self::Visualizer => 2,
            Self::Particles => 3,
            Self::Cursor => 4,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Background, Language::Ru) => "На фон",
            (Self::Cover, Language::Ru) => "На обложку",
            (Self::Visualizer, Language::Ru) => "На визуализатор",
            (Self::Particles, Language::Ru) => "На частицы",
            (Self::Cursor, Language::Ru) => "На курсор",
            (Self::Background, Language::En) => "Background",
            (Self::Cover, Language::En) => "Cover Art",
            (Self::Visualizer, Language::En) => "Visualizer",
            (Self::Particles, Language::En) => "Particles",
            (Self::Cursor, Language::En) => "Cursor",
        }
    }

    pub fn slot_name(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Background, Language::Ru) => "Фон",
            (Self::Cover, Language::Ru) => "Обложка",
            (Self::Visualizer, Language::Ru) => "Визуализатор",
            (Self::Particles, Language::Ru) => "Частицы",
            (Self::Cursor, Language::Ru) => "Курсор",
            (Self::Background, Language::En) => "Background",
            (Self::Cover, Language::En) => "Cover",
            (Self::Visualizer, Language::En) => "Visualizer",
            (Self::Particles, Language::En) => "Particles",
            (Self::Cursor, Language::En) => "Cursor",
        }
    }
}

/// Persisted metadata entry for one image, GIF, or video in the user's customization Media Library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: String,
    pub label: String,
    /// Strictly single-segment filename stored inside `%APPDATA%\Sona\media\`.
    pub filename: String,
    pub is_gif: bool,
    #[serde(default)]
    pub is_video: bool,
    pub added_at: u64,
}

impl MediaItem {
    /// Short monospace badge shown in UI cards (`IMG` / `GIF` / `VID`).
    pub fn kind_badge(&self) -> &'static str {
        if self.is_video {
            "VID"
        } else if self.is_gif {
            "GIF"
        } else {
            "IMG"
        }
    }
}

/// Persistent Media Library manifest (`%APPDATA%\Sona\data\media_library.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaLibraryStore {
    pub items: Vec<MediaItem>,
    pub assignments: HashMap<MediaSlot, String>,
}

impl MediaLibraryStore {
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut parsed: Self = serde_json::from_str(&raw).unwrap_or_default();
        // Sanitize filenames against traversal on load.
        parsed.items.retain(|it| is_safe_filename(&it.filename));
        let valid_ids: std::collections::HashSet<&str> =
            parsed.items.iter().map(|i| i.id.as_str()).collect();
        parsed
            .assignments
            .retain(|_, id| valid_ids.contains(id.as_str()));
        parsed
    }

    pub fn save_to(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string_pretty(self)
            && let Err(err) =
                crate::storage::atomic::write_atomic_with_backup(path, json.as_bytes())
        {
            tracing::warn!(error = %err, path = %path.display(), "Failed to persist media_library.json");
        }
    }

    pub fn save_in_background(&self) {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicU64, Ordering};

        static MEDIA_SAVE_LOCK: Mutex<()> = Mutex::new(());
        static MEDIA_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

        let clone = self.clone();
        if let Some(path) =
            crate::storage::config::SonaPaths::default_root().map(|p| p.media_library_file())
        {
            let sequence = MEDIA_SAVE_SEQ
                .fetch_add(1, Ordering::SeqCst)
                .wrapping_add(1);
            tokio::task::spawn_blocking(move || {
                let Ok(json) = serde_json::to_string_pretty(&clone) else {
                    return;
                };
                if let Err(err) = crate::storage::atomic::write_atomic_serialized(
                    &MEDIA_SAVE_LOCK,
                    &MEDIA_SAVE_SEQ,
                    sequence,
                    &path,
                    json.as_bytes(),
                ) {
                    tracing::warn!(error = %err, "Failed to persist media_library.json");
                }
            });
        }
    }

    pub fn item_for_slot(&self, slot: MediaSlot) -> Option<&MediaItem> {
        let id = self.assignments.get(&slot)?;
        self.items.iter().find(|it| &it.id == id)
    }

    pub fn remove_item(&mut self, id: &str, media_dir: Option<&Path>) {
        if let Some(pos) = self.items.iter().position(|it| it.id == id) {
            let item = self.items.remove(pos);
            if let Some(dir) = media_dir
                && is_safe_filename(&item.filename)
            {
                let _ = std::fs::remove_file(dir.join(&item.filename));
            }
        }
        self.assignments.retain(|_, assigned_id| assigned_id != id);
    }
}

/// One pre-decoded frame of an animated GIF (or static image).
#[derive(Debug, Clone)]
pub struct DecodedMediaFrame {
    pub handle: ImageHandle,
    pub pixels: Arc<BackgroundPixels>,
    pub delay_ms: u32,
}

/// Pre-decoded media asset in RAM with bounded frame count and dimensions (or a live streaming
/// background video file path + preview frame).
#[derive(Debug, Clone)]
pub struct DecodedMediaAsset {
    pub id: String,
    pub preview_handle: ImageHandle,
    pub frames: Vec<DecodedMediaFrame>,
    pub total_duration_ms: u64,
    pub video_path: Option<PathBuf>,
}

impl DecodedMediaAsset {
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1 || self.video_path.is_some()
    }

    pub fn is_video(&self) -> bool {
        self.video_path.is_some()
    }

    /// Selects the active frame at `elapsed_ms` (wrapping cleanly over `total_duration_ms`).
    pub fn frame_at(&self, elapsed_ms: u64) -> Option<&DecodedMediaFrame> {
        if self.frames.is_empty() {
            return None;
        }
        if self.frames.len() == 1 || self.total_duration_ms == 0 {
            return self.frames.first();
        }
        let mut cursor = elapsed_ms % self.total_duration_ms;
        for f in &self.frames {
            let d = u64::from(f.delay_ms.max(20));
            if cursor < d {
                return Some(f);
            }
            cursor -= d;
        }
        self.frames.last()
    }
}

/// Checks whether `name` is a safe single-segment filename without directory traversal.
pub fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains(':')
}

/// Validates image format strictly by magic bytes, returning `(extension, is_gif)`.
pub fn detect_media_format(bytes: &[u8]) -> Option<(&'static str, bool)> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(("gif", true));
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(("png", false));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(("jpg", false));
    }
    if &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", false));
    }
    None
}

/// Media container classification detected strictly from header magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Gif,
    Video,
}

/// Validates image, GIF, or video format strictly by magic bytes.
pub fn detect_media_kind(bytes: &[u8]) -> Option<(&'static str, MediaKind)> {
    if let Some((ext, is_gif)) = detect_media_format(bytes) {
        return Some((
            ext,
            if is_gif {
                MediaKind::Gif
            } else {
                MediaKind::Image
            },
        ));
    }
    if let Some(ext) = video_player::detect_video_format(bytes) {
        return Some((ext, MediaKind::Video));
    }
    None
}

/// Downloads an HTTP/HTTPS image, GIF, or video with strict size cap and magic-byte validation,
/// OR loads a local file, saving it safely inside `media_dir` and pre-decoding preview/frames off-thread.
pub async fn ingest_media_source(
    source: String,
    media_dir: PathBuf,
    generation_base: u64,
) -> Result<(MediaItem, DecodedMediaAsset), String> {
    let trimmed = source.trim().trim_matches('"').to_owned();
    if trimmed.is_empty() {
        return Err("Empty path or URL.".to_owned());
    }

    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| format!("HTTP client error: {e}"))?;
        let mut resp = client
            .get(&trimmed)
            .send()
            .await
            .map_err(|e| format!("Download failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status()));
        }
        if let Some(len) = resp.content_length()
            && len as usize > MAX_VIDEO_BYTES
        {
            return Err("Remote media exceeds 150 MB limit.".to_owned());
        }
        let mut buf = Vec::with_capacity(64 * 1024);
        let mut detected: Option<(&'static str, MediaKind)> = None;
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Download error: {e}"))?
        {
            buf.extend_from_slice(&chunk);
            if detected.is_none() && buf.len() >= 12 {
                detected = detect_media_kind(&buf);
            }
            let cap = match detected {
                Some((_, MediaKind::Video)) => MAX_VIDEO_BYTES,
                _ if buf.len() >= 96 => MAX_MEDIA_BYTES,
                _ => MAX_VIDEO_BYTES,
            };
            if buf.len() > cap {
                return Err(if cap == MAX_VIDEO_BYTES {
                    "Remote video exceeds 150 MB limit.".to_owned()
                } else {
                    "Remote image/GIF exceeds 10 MB limit.".to_owned()
                });
            }
        }
        let raw_label = trimmed
            .rsplit('/')
            .next()
            .unwrap_or("media")
            .split('?')
            .next()
            .unwrap_or("media")
            .chars()
            .take(28)
            .collect::<String>();

        return tokio::task::spawn_blocking(move || {
            let (ext, kind) = detect_media_kind(&buf).ok_or_else(|| {
                "Unsupported format (only PNG, JPG, WebP, GIF, MP4, WebM, MOV, MKV, AVI, WMV allowed)."
                    .to_owned()
            })?;
            if kind != MediaKind::Video && buf.len() > MAX_MEDIA_BYTES {
                return Err("Remote image/GIF exceeds 10 MB limit.".to_owned());
            }
            finalize_ingested_bytes(buf, raw_label, ext, kind, media_dir, generation_base)
        })
        .await
        .map_err(|e| format!("Media decode task failed: {e}"))?;
    }

    // Local file path: inspect header first so large video files copy directly without buffering in RAM.
    let path = PathBuf::from(&trimmed);
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let meta = std::fs::metadata(&path).map_err(|e| format!("File not found: {e}"))?;
        let file_len = meta.len() as usize;
        if file_len < 12 {
            return Err("File is empty or too small.".to_owned());
        }
        let mut header = [0u8; 96];
        let mut f = std::fs::File::open(&path).map_err(|e| format!("Read error: {e}"))?;
        let read_n = f
            .read(&mut header)
            .map_err(|e| format!("Read error: {e}"))?;
        drop(f);

        let (ext, kind) = detect_media_kind(&header[..read_n]).ok_or_else(|| {
            "Unsupported format (only PNG, JPG, WebP, GIF, MP4, WebM, MOV, MKV, AVI, WMV allowed)."
                .to_owned()
        })?;

        let label = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("media")
            .chars()
            .take(28)
            .collect::<String>();

        if kind == MediaKind::Video {
            if file_len > MAX_VIDEO_BYTES {
                return Err("Local video file exceeds 150 MB limit.".to_owned());
            }
            let (id, filename, now_secs) = new_media_id(ext);
            std::fs::create_dir_all(&media_dir)
                .map_err(|e| format!("Failed to create media dir: {e}"))?;
            let dest = media_dir.join(&filename);
            std::fs::copy(&path, &dest).map_err(|e| format!("Failed to save video: {e}"))?;
            let asset = match decode_video_asset(&id, dest.clone(), generation_base) {
                Ok(a) => a,
                Err(err) => {
                    let _ = std::fs::remove_file(&dest);
                    return Err(err);
                }
            };
            let item = MediaItem {
                id,
                label: if label.is_empty() {
                    "Video".to_owned()
                } else {
                    label
                },
                filename,
                is_gif: false,
                is_video: true,
                added_at: now_secs,
            };
            return Ok((item, asset));
        }

        if file_len > MAX_MEDIA_BYTES {
            return Err("Local image/GIF file exceeds 10 MB limit.".to_owned());
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("Read error: {e}"))?;
        finalize_ingested_bytes(bytes, label, ext, kind, media_dir, generation_base)
    })
    .await
    .map_err(|e| format!("Media decode task failed: {e}"))?
}

fn new_media_id(ext: &str) -> (String, String, u64) {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let id = format!("m_{now_secs:x}_{nanos:x}");
    let filename = format!("{id}.{ext}");
    (id, filename, now_secs)
}

fn finalize_ingested_bytes(
    bytes: Vec<u8>,
    raw_label: String,
    ext: &str,
    kind: MediaKind,
    media_dir: PathBuf,
    generation_base: u64,
) -> Result<(MediaItem, DecodedMediaAsset), String> {
    let (id, filename, now_secs) = new_media_id(ext);
    std::fs::create_dir_all(&media_dir).map_err(|e| format!("Failed to create media dir: {e}"))?;
    let dest = media_dir.join(&filename);
    std::fs::write(&dest, &bytes).map_err(|e| format!("Failed to save media: {e}"))?;

    let asset_res = match kind {
        MediaKind::Video => decode_video_asset(&id, dest.clone(), generation_base),
        MediaKind::Gif => decode_media_bytes(&id, &bytes, true, generation_base),
        MediaKind::Image => decode_media_bytes(&id, &bytes, false, generation_base),
    };
    let asset = match asset_res {
        Ok(a) => a,
        Err(err) => {
            let _ = std::fs::remove_file(&dest);
            return Err(err);
        }
    };

    let item = MediaItem {
        id,
        label: if raw_label.is_empty() {
            if kind == MediaKind::Video {
                "Video".to_owned()
            } else {
                "Media".to_owned()
            }
        } else {
            raw_label
        },
        filename,
        is_gif: kind == MediaKind::Gif,
        is_video: kind == MediaKind::Video,
        added_at: now_secs,
    };
    Ok((item, asset))
}

fn decode_video_asset(
    id: &str,
    path: PathBuf,
    generation_base: u64,
) -> Result<DecodedMediaAsset, String> {
    let (preview_handle, pixels) =
        video_player::extract_video_preview(&path, generation_base.wrapping_add(1))?;
    Ok(DecodedMediaAsset {
        id: id.to_owned(),
        preview_handle: preview_handle.clone(),
        frames: vec![DecodedMediaFrame {
            handle: preview_handle,
            pixels,
            delay_ms: 33,
        }],
        total_duration_ms: 33,
        video_path: Some(path),
    })
}

/// Decodes a stored media file from `%APPDATA%\Sona\media\` into bounded RGBA8 handles & pixels
/// (or preview thumbnail + streaming path for stored videos).
pub fn decode_stored_media_item(
    item: &MediaItem,
    media_dir: &Path,
    generation_base: u64,
) -> Option<DecodedMediaAsset> {
    if !is_safe_filename(&item.filename) {
        return None;
    }
    let full_path = media_dir.join(&item.filename);
    if item.is_video || video_player::is_video_extension(&full_path) {
        return decode_video_asset(&item.id, full_path, generation_base).ok();
    }
    let bytes = std::fs::read(&full_path).ok()?;
    decode_media_bytes(&item.id, &bytes, item.is_gif, generation_base).ok()
}

pub fn decode_media_bytes(
    id: &str,
    bytes: &[u8],
    is_gif: bool,
    generation_base: u64,
) -> Result<DecodedMediaAsset, String> {
    if is_gif {
        let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
            .map_err(|e| format!("Invalid GIF: {e}"))?;
        let mut frames = Vec::with_capacity(MAX_GIF_FRAMES);
        let mut total_ms = 0u64;

        // Stream GIF frames lazily and stop strictly at MAX_GIF_FRAMES so large high-res GIFs
        // never decompress hundreds of full-size frames into RAM at once.
        for frame_res in decoder.into_frames() {
            if frames.len() >= MAX_GIF_FRAMES {
                break;
            }
            let frame = frame_res.map_err(|e| format!("GIF frame decode error: {e}"))?;
            let delay_dur: Duration = frame.delay().into();
            let raw_ms = delay_dur.as_millis() as u32;
            let delay_ms = if raw_ms < 20 { 100 } else { raw_ms };
            let dyn_img = image::DynamicImage::ImageRgba8(frame.into_buffer());
            let resized =
                if dyn_img.width() > MAX_GIF_DIMENSION || dyn_img.height() > MAX_GIF_DIMENSION {
                    dyn_img.resize(
                        MAX_GIF_DIMENSION,
                        MAX_GIF_DIMENSION,
                        image::imageops::FilterType::Triangle,
                    )
                } else {
                    dyn_img
                };
            let rgba = resized.to_rgba8();
            let (w, h) = rgba.dimensions();
            let raw = rgba.into_raw();
            let handle = ImageHandle::from_rgba(w, h, raw.clone());
            let pixels = Arc::new(BackgroundPixels {
                generation: generation_base.wrapping_add(frames.len() as u64 + 1),
                width: w,
                height: h,
                rgba: raw,
            });
            total_ms = total_ms.saturating_add(u64::from(delay_ms));
            frames.push(DecodedMediaFrame {
                handle,
                pixels,
                delay_ms,
            });
        }
        if frames.is_empty() {
            return Err("GIF contains no frames.".to_owned());
        }

        let preview_handle = frames[0].handle.clone();
        return Ok(DecodedMediaAsset {
            id: id.to_owned(),
            preview_handle,
            frames,
            total_duration_ms: total_ms,
            video_path: None,
        });
    }

    let dyn_img = image::load_from_memory(bytes).map_err(|e| format!("Invalid image file: {e}"))?;
    let resized =
        if dyn_img.width() > MAX_STATIC_DIMENSION || dyn_img.height() > MAX_STATIC_DIMENSION {
            dyn_img.resize(
                MAX_STATIC_DIMENSION,
                MAX_STATIC_DIMENSION,
                image::imageops::FilterType::Triangle,
            )
        } else {
            dyn_img
        };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    let raw = rgba.into_raw();
    let handle = ImageHandle::from_rgba(w, h, raw.clone());
    let pixels = Arc::new(BackgroundPixels {
        generation: generation_base.wrapping_add(1),
        width: w,
        height: h,
        rgba: raw,
    });
    Ok(DecodedMediaAsset {
        id: id.to_owned(),
        preview_handle: handle.clone(),
        frames: vec![DecodedMediaFrame {
            handle,
            pixels,
            delay_ms: 1000,
        }],
        total_duration_ms: 1000,
        video_path: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_magic_detection_and_filename_safety() {
        assert_eq!(
            detect_media_format(b"GIF89a\x01\x00\x01\x00\x00\x00"),
            Some(("gif", true))
        );
        assert_eq!(
            detect_media_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0]),
            Some(("png", false))
        );
        assert_eq!(detect_media_format(b"#!/bin/sh\nrm -rf /"), None);
        assert!(is_safe_filename("m_1234.gif"));
        assert!(!is_safe_filename("../secret.png"));
        assert!(!is_safe_filename("C:\\evil.gif"));
    }
}
