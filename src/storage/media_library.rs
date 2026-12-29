use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iced::widget::image::Handle as ImageHandle;
use image::AnimationDecoder;
use serde::{Deserialize, Serialize};

use crate::storage::config::Language;
use crate::ui::shaders::glass::BackgroundPixels;

/// Hard download / import cap for appearance media assets (10 MB).
pub const MAX_MEDIA_BYTES: usize = 10 * 1024 * 1024;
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

/// Persisted metadata entry for one image or GIF in the user's customization Media Library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: String,
    pub label: String,
    /// Strictly single-segment filename stored inside `%APPDATA%\Sona\media\`.
    pub filename: String,
    pub is_gif: bool,
    pub added_at: u64,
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
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, path).is_err() {
                let _ = std::fs::remove_file(path);
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    pub fn save_in_background(&self) {
        let clone = self.clone();
        if let Some(path) =
            crate::storage::config::SonaPaths::default_root().map(|p| p.media_library_file())
        {
            std::thread::spawn(move || clone.save_to(&path));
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

/// Pre-decoded media asset in RAM with bounded frame count and dimensions.
#[derive(Debug, Clone)]
pub struct DecodedMediaAsset {
    pub id: String,
    pub preview_handle: ImageHandle,
    pub frames: Vec<DecodedMediaFrame>,
    pub total_duration_ms: u64,
}

impl DecodedMediaAsset {
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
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

/// Downloads an HTTP/HTTPS image or GIF with strict 10 MB limit and magic-byte validation,
/// OR loads a local file, saving it safely inside `media_dir` and pre-decoding frames off-thread.
pub async fn ingest_media_source(
    source: String,
    media_dir: PathBuf,
    generation_base: u64,
) -> Result<(MediaItem, DecodedMediaAsset), String> {
    let trimmed = source.trim().trim_matches('"').to_owned();
    if trimmed.is_empty() {
        return Err("Empty path or URL.".to_owned());
    }

    let (bytes, raw_label) = if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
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
            && len as usize > MAX_MEDIA_BYTES
        {
            return Err("Remote media exceeds 10 MB limit.".to_owned());
        }
        let mut buf = Vec::with_capacity(64 * 1024);
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Download error: {e}"))?
        {
            if buf.len().saturating_add(chunk.len()) > MAX_MEDIA_BYTES {
                return Err("Remote media exceeds 10 MB limit.".to_owned());
            }
            buf.extend_from_slice(&chunk);
        }
        let label = trimmed
            .rsplit('/')
            .next()
            .unwrap_or("media")
            .split('?')
            .next()
            .unwrap_or("media")
            .chars()
            .take(28)
            .collect::<String>();
        (buf, label)
    } else {
        let path = PathBuf::from(&trimmed);
        let meta = std::fs::metadata(&path).map_err(|e| format!("File not found: {e}"))?;
        if meta.len() as usize > MAX_MEDIA_BYTES {
            return Err("Local media file exceeds 10 MB limit.".to_owned());
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("Read error: {e}"))?;
        let label = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("media")
            .chars()
            .take(28)
            .collect::<String>();
        (bytes, label)
    };

    tokio::task::spawn_blocking(move || {
        let (ext, is_gif) = detect_media_format(&bytes)
            .ok_or_else(|| "Unsupported format (only PNG, JPG, WebP, GIF allowed).".to_owned())?;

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

        std::fs::create_dir_all(&media_dir)
            .map_err(|e| format!("Failed to create media dir: {e}"))?;
        std::fs::write(media_dir.join(&filename), &bytes)
            .map_err(|e| format!("Failed to save media: {e}"))?;

        let asset = decode_media_bytes(&id, &bytes, is_gif, generation_base)?;
        let item = MediaItem {
            id,
            label: if raw_label.is_empty() {
                "Media".to_owned()
            } else {
                raw_label
            },
            filename,
            is_gif,
            added_at: now_secs,
        };
        Ok((item, asset))
    })
    .await
    .map_err(|e| format!("Media decode task failed: {e}"))?
}

/// Decodes a stored media file from `%APPDATA%\Sona\media\` into bounded RGBA8 handles & pixels.
pub fn decode_stored_media_item(
    item: &MediaItem,
    media_dir: &Path,
    generation_base: u64,
) -> Option<DecodedMediaAsset> {
    if !is_safe_filename(&item.filename) {
        return None;
    }
    let bytes = std::fs::read(media_dir.join(&item.filename)).ok()?;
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
        let raw_frames = decoder
            .into_frames()
            .collect_frames()
            .map_err(|e| format!("GIF frame decode error: {e}"))?;
        if raw_frames.is_empty() {
            return Err("GIF contains no frames.".to_owned());
        }
        let step = (raw_frames.len() / MAX_GIF_FRAMES).max(1);
        let mut frames = Vec::with_capacity(raw_frames.len().min(MAX_GIF_FRAMES));
        let mut total_ms = 0u64;

        for (i, frame) in raw_frames.into_iter().enumerate() {
            if i % step != 0 || frames.len() >= MAX_GIF_FRAMES {
                continue;
            }
            let delay_dur: Duration = frame.delay().into();
            let raw_ms = delay_dur.as_millis() as u32;
            let delay_ms = (if raw_ms < 20 { 100 } else { raw_ms }).saturating_mul(step as u32);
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

        let preview_handle = frames[0].handle.clone();
        return Ok(DecodedMediaAsset {
            id: id.to_owned(),
            preview_handle,
            frames,
            total_duration_ms: total_ms,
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
