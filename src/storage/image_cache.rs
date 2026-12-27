use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::image::Handle as ImageHandle;
use lru::LruCache;
use reqwest::Client;
use thiserror::Error;

/// Maximum pixel dimension for decoded cover art kept in RAM to keep memory usage under 60 MB.
const MAX_COVER_DIMENSION: u32 = 320;
/// Downscaled dimension used for generating the blurred fullscreen lyrics backdrop.
const BLUR_BACKDROP_DIMENSION: u32 = 128;
/// Gaussian blur sigma applied to the downscaled backdrop image.
const BLUR_BACKDROP_SIGMA: f32 = 14.0;
/// Maximum HTTP image download size (8 MiB) to guard against malformed responses.
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// Default in-memory LRU capacity (128 decoded covers ≈ 20–40 MB worst-case).
pub const DEFAULT_MEMORY_CACHE_CAPACITY: usize = 128;

#[derive(Debug, Error)]
pub enum ImageCacheError {
    #[error("Empty image URL")]
    EmptyUrl,
    #[error("Image download failed: {0}")]
    Http(String),
    #[error("Image payload exceeded size limit")]
    TooLarge,
    #[error("Image decode failed: {0}")]
    Decode(String),
}

struct ImageCacheInner {
    cache_dir: Option<PathBuf>,
    blurred_dir: Option<PathBuf>,
    memory: Mutex<LruCache<String, ImageHandle>>,
    blurred: Mutex<LruCache<String, ImageHandle>>,
    accents: Mutex<LruCache<String, [f32; 3]>>,
    in_flight: Mutex<HashSet<String>>,
    blurred_in_flight: Mutex<HashSet<String>>,
    failed_urls: Mutex<HashSet<String>>,
    http: Client,
}

/// Two-tier async album art cache:
/// - **L1 (RAM):** Bounded `LruCache` of pre-decoded RGBA `iced::widget::image::Handle`s.
/// - **L2 (Disk):** Compact compressed image bytes in `%APPDATA%\Sona\cache\artwork\`.
///
/// All network I/O, disk I/O, and image decoding happen strictly off the UI thread.
#[derive(Clone)]
pub struct ImageCache {
    inner: Arc<ImageCacheInner>,
}

impl std::fmt::Debug for ImageCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageCache")
            .field("cache_dir", &self.inner.cache_dir)
            .field("memory_len", &self.memory_len())
            .finish()
    }
}

impl ImageCache {
    pub fn new(base_cache_dir: Option<PathBuf>, max_memory_entries: usize) -> Self {
        let images_dir = base_cache_dir.as_ref().map(|d| d.join("artwork"));
        let blurred_dir = base_cache_dir.map(|d| d.join("blurred"));
        if let Some(ref dir) = images_dir
            && let Err(err) = std::fs::create_dir_all(dir)
        {
            tracing::warn!(error = %err, path = %dir.display(), "Could not create image cache dir");
        }
        if let Some(ref dir) = blurred_dir
            && let Err(err) = std::fs::create_dir_all(dir)
        {
            tracing::warn!(error = %err, path = %dir.display(), "Could not create blurred cache dir");
        }

        let cap = NonZeroUsize::new(max_memory_entries.max(8)).unwrap_or(NonZeroUsize::MIN);
        let blur_cap = NonZeroUsize::new(16).unwrap_or(NonZeroUsize::MIN);
        let http = Client::builder()
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            inner: Arc::new(ImageCacheInner {
                cache_dir: images_dir,
                blurred_dir,
                memory: Mutex::new(LruCache::new(cap)),
                blurred: Mutex::new(LruCache::new(blur_cap)),
                accents: Mutex::new(LruCache::new(cap)),
                in_flight: Mutex::new(HashSet::new()),
                blurred_in_flight: Mutex::new(HashSet::new()),
                failed_urls: Mutex::new(HashSet::new()),
                http,
            }),
        }
    }

    pub fn cache_dir(&self) -> Option<&PathBuf> {
        self.inner.cache_dir.as_ref()
    }

    pub fn memory_len(&self) -> usize {
        self.inner.memory.lock().map(|g| g.len()).unwrap_or(0)
    }

    /// Non-blocking L1 memory cache lookup safe to call inside Iced `view()`.
    pub fn peek(&self, url: &str) -> Option<ImageHandle> {
        let guard = self.inner.memory.lock().ok()?;
        guard.peek(url).cloned()
    }

    /// Non-blocking lookup of the extracted dominant vibrant RGB accent (`0.0..=1.0`) for a cover URL.
    pub fn peek_accent(&self, url: &str) -> Option<[f32; 3]> {
        let guard = self.inner.accents.lock().ok()?;
        guard.peek(url).copied()
    }

    /// Inserts a pre-built handle directly into the L1 LRU cache.
    pub fn insert_memory(&self, url: String, handle: ImageHandle) {
        if let Ok(mut guard) = self.inner.memory.lock() {
            guard.put(url, handle);
        }
    }

    /// Non-blocking check whether `url` is currently being downloaded/decoded off-thread.
    pub fn is_loading(&self, url: &str) -> bool {
        self.inner
            .in_flight
            .lock()
            .map(|g| g.contains(url))
            .unwrap_or(false)
    }

    /// Non-blocking check whether `url` failed to download or decode so UI shows clean fallback.
    pub fn is_failed(&self, url: &str) -> bool {
        self.inner
            .failed_urls
            .lock()
            .map(|g| g.contains(url))
            .unwrap_or(false)
    }

    /// Records a failed fetch attempt (bounded to 256 entries so memory never grows unbounded).
    pub fn mark_failed(&self, url: &str) {
        if let Ok(mut guard) = self.inner.failed_urls.lock() {
            if guard.len() >= 256 {
                guard.clear();
            }
            guard.insert(url.to_owned());
        }
    }

    /// Marks `url` as in-flight if not already cached, failed, or currently being fetched.
    /// Returns `true` when the caller should spawn an async fetch task.
    pub fn claim_fetch(&self, url: &str) -> bool {
        if url.trim().is_empty() || self.peek(url).is_some() || self.is_failed(url) {
            return false;
        }
        if let Ok(mut guard) = self.inner.in_flight.lock() {
            guard.insert(url.to_owned())
        } else {
            false
        }
    }

    /// Releases an in-flight claim after completion or failure.
    pub fn release_fetch(&self, url: &str) {
        if let Ok(mut guard) = self.inner.in_flight.lock() {
            guard.remove(url);
        }
    }

    /// Fetches, caches on disk, and decodes cover art off the UI thread, returning a ready-to-render
    /// RGBA `iced::widget::image::Handle`.
    pub async fn fetch(&self, url: String) -> Result<ImageHandle, ImageCacheError> {
        let key = url.trim().to_owned();
        if key.is_empty() {
            return Err(ImageCacheError::EmptyUrl);
        }

        // L1: Memory LRU hit.
        if let Ok(mut guard) = self.inner.memory.lock()
            && let Some(handle) = guard.get(&key)
        {
            return Ok(handle.clone());
        }

        // L2: Disk cache hit.
        let disk_path = self.disk_path_for(&key);
        let raw_bytes = if let Some(ref path) = disk_path {
            match tokio::fs::read(path).await {
                Ok(bytes) if !bytes.is_empty() => Some(bytes),
                _ => None,
            }
        } else {
            None
        };

        let bytes = match raw_bytes {
            Some(bytes) => bytes,
            None => {
                let resp = self
                    .inner
                    .http
                    .get(&key)
                    .send()
                    .await
                    .map_err(|err| ImageCacheError::Http(err.to_string()))?;

                if !resp.status().is_success() {
                    return Err(ImageCacheError::Http(format!("HTTP {}", resp.status())));
                }

                let downloaded = resp
                    .bytes()
                    .await
                    .map_err(|err| ImageCacheError::Http(err.to_string()))?;

                if downloaded.len() > MAX_IMAGE_BYTES {
                    return Err(ImageCacheError::TooLarge);
                }

                let vec_bytes = downloaded.to_vec();

                // Persist to L2 disk cache best-effort (never fail playback/UI on disk cache error).
                if let Some(ref path) = disk_path {
                    let tmp_path = path.with_extension("tmp");
                    if tokio::fs::write(&tmp_path, &vec_bytes).await.is_ok() {
                        let _ = tokio::fs::rename(&tmp_path, path).await;
                    }
                }

                vec_bytes
            }
        };

        // Decode & downscale on Tokio's blocking thread pool so the UI thread never decodes images.
        let (width, height, rgba, accent) =
            tokio::task::spawn_blocking(move || decode_and_resize(&bytes))
                .await
                .map_err(|err| ImageCacheError::Decode(err.to_string()))??;

        let handle = ImageHandle::from_rgba(width, height, rgba);
        if let Ok(mut guard) = self.inner.accents.lock() {
            guard.put(key.clone(), accent);
        }
        self.insert_memory(key, handle.clone());
        Ok(handle)
    }

    /// Non-blocking L1 lookup for a pre-blurred backdrop image safe to call in Iced `view()`.
    pub fn peek_blurred(&self, url: &str) -> Option<ImageHandle> {
        let guard = self.inner.blurred.lock().ok()?;
        guard.peek(url).cloned()
    }

    /// Marks `url` as in-flight for blurred backdrop generation if not already cached.
    pub fn claim_blurred(&self, url: &str) -> bool {
        if url.trim().is_empty() || self.peek_blurred(url).is_some() {
            return false;
        }
        if let Ok(mut guard) = self.inner.blurred_in_flight.lock() {
            guard.insert(url.to_owned())
        } else {
            false
        }
    }

    /// Releases an in-flight blurred backdrop claim after completion or failure.
    pub fn release_blurred(&self, url: &str) {
        if let Ok(mut guard) = self.inner.blurred_in_flight.lock() {
            guard.remove(url);
        }
    }

    /// Generates and caches a `128x128` heavily Gaussian-blurred backdrop handle on a blocking
    /// Tokio worker thread (never blocks the UI thread), with L2 disk caching in `cache/blurred/`
    /// so expensive Gaussian blurs are never recomputed across sessions.
    pub async fn fetch_blurred(&self, url: String) -> Result<ImageHandle, ImageCacheError> {
        let key = url.trim().to_owned();
        if key.is_empty() {
            return Err(ImageCacheError::EmptyUrl);
        }

        // L1: Memory LRU hit
        if let Ok(mut guard) = self.inner.blurred.lock()
            && let Some(handle) = guard.get(&key)
        {
            return Ok(handle.clone());
        }

        // L2: Pre-blurred disk cache hit (8-byte header [w:u32, h:u32] + raw RGBA pixels)
        let blur_disk_path = self.blurred_disk_path_for(&key);
        if let Some(ref path) = blur_disk_path
            && let Ok(cached_bytes) = tokio::fs::read(path).await
            && let Some((w, h, rgba)) = decode_blurred_disk_blob(&cached_bytes)
        {
            let handle = ImageHandle::from_rgba(w, h, rgba);
            if let Ok(mut guard) = self.inner.blurred.lock() {
                guard.put(key, handle.clone());
            }
            return Ok(handle);
        }

        let bytes = self.load_raw_bytes(&key).await?;
        let (width, height, rgba) = tokio::task::spawn_blocking(move || decode_and_blur(&bytes))
            .await
            .map_err(|err| ImageCacheError::Decode(err.to_string()))??;

        // Persist pre-blurred RGBA blob atomically to L2 disk cache off the UI thread.
        if let Some(ref path) = blur_disk_path {
            let blob = encode_blurred_disk_blob(width, height, &rgba);
            let tmp_path = path.with_extension("blur.tmp");
            if tokio::fs::write(&tmp_path, &blob).await.is_ok() {
                let _ = tokio::fs::rename(&tmp_path, path).await;
            }
        }

        let handle = ImageHandle::from_rgba(width, height, rgba);
        if let Ok(mut guard) = self.inner.blurred.lock() {
            guard.put(key, handle.clone());
        }
        Ok(handle)
    }

    async fn load_raw_bytes(&self, key: &str) -> Result<Vec<u8>, ImageCacheError> {
        let disk_path = self.disk_path_for(key);
        if let Some(ref path) = disk_path
            && let Ok(bytes) = tokio::fs::read(path).await
            && !bytes.is_empty()
        {
            return Ok(bytes);
        }

        let resp = self
            .inner
            .http
            .get(key)
            .send()
            .await
            .map_err(|err| ImageCacheError::Http(err.to_string()))?;

        if !resp.status().is_success() {
            return Err(ImageCacheError::Http(format!("HTTP {}", resp.status())));
        }

        let downloaded = resp
            .bytes()
            .await
            .map_err(|err| ImageCacheError::Http(err.to_string()))?;

        if downloaded.len() > MAX_IMAGE_BYTES {
            return Err(ImageCacheError::TooLarge);
        }

        let vec_bytes = downloaded.to_vec();
        if let Some(ref path) = disk_path {
            let tmp_path = path.with_extension("tmp");
            if tokio::fs::write(&tmp_path, &vec_bytes).await.is_ok() {
                let _ = tokio::fs::rename(&tmp_path, path).await;
            }
        }

        Ok(vec_bytes)
    }

    /// Clears both in-memory LRU and on-disk cached images.
    pub async fn clear_all(&self) -> usize {
        if let Ok(mut guard) = self.inner.memory.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.inner.blurred.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.inner.accents.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.inner.in_flight.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.inner.blurred_in_flight.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.inner.failed_urls.lock() {
            guard.clear();
        }

        let mut removed = 0usize;
        for dir in [self.inner.cache_dir.clone(), self.inner.blurred_dir.clone()]
            .into_iter()
            .flatten()
        {
            if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
                while let Ok(Some(entry)) = entries.next_entry().await {
                    if tokio::fs::remove_file(entry.path()).await.is_ok() {
                        removed += 1;
                    }
                }
            }
        }
        removed
    }

    pub fn disk_path_for(&self, url: &str) -> Option<PathBuf> {
        let dir = self.inner.cache_dir.as_ref()?;
        Some(dir.join(format!("{:016x}.img", fnv1a_64(url.as_bytes()))))
    }

    pub fn blurred_disk_path_for(&self, url: &str) -> Option<PathBuf> {
        let dir = self.inner.blurred_dir.as_ref()?;
        Some(dir.join(format!("{:016x}.blur", fnv1a_64(url.as_bytes()))))
    }
}

fn encode_blurred_disk_blob(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(rgba);
    out
}

fn decode_blurred_disk_blob(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.len() < 8 {
        return None;
    }
    let width = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    let height = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if width == 0 || height == 0 || width > 512 || height > 512 || bytes.len() != 8 + expected {
        return None;
    }
    Some((width, height, bytes[8..].to_vec()))
}

fn decode_and_resize(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>, [f32; 3]), ImageCacheError> {
    let img =
        image::load_from_memory(bytes).map_err(|err| ImageCacheError::Decode(err.to_string()))?;

    let resized = if img.width() > MAX_COVER_DIMENSION || img.height() > MAX_COVER_DIMENSION {
        img.thumbnail(MAX_COVER_DIMENSION, MAX_COVER_DIMENSION)
    } else {
        img
    };

    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    let raw = rgba.into_raw();
    let accent = extract_dominant_accent(&raw);
    Ok((w, h, raw, accent))
}

/// Extracts a pleasant, luminous dominant RGB accent from RGBA cover art pixels.
/// Favors saturated mid-tones and lifts dark/desaturated covers toward luminous orchid-lavender
/// so the UI ambient glow always looks refined on dark obsidian glass.
fn extract_dominant_accent(rgba: &[u8]) -> [f32; 3] {
    let mut sum_r = 0.0_f64;
    let mut sum_g = 0.0_f64;
    let mut sum_b = 0.0_f64;
    let mut total_w = 0.0_f64;

    // Sample every 16th pixel for negligible CPU overhead (~4k samples on a 320x320 cover).
    for px in rgba.as_chunks::<4>().0.iter().step_by(16) {
        if px[3] < 128 {
            continue;
        }
        let r = f64::from(px[0]) / 255.0;
        let g = f64::from(px[1]) / 255.0;
        let b = f64::from(px[2]) / 255.0;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let lum = 0.5 * (max_c + min_c);
        let sat = if max_c > 0.01 {
            (max_c - min_c) / max_c
        } else {
            0.0
        };
        if lum < 0.08 || lum > 0.94 {
            continue;
        }
        // Strongly weight colorful mid-tone pixels over neutral blacks/whites.
        let w = 0.05 + sat * sat * 2.5 * (1.0 - (lum - 0.52).abs());
        sum_r += r * w;
        sum_g += g * w;
        sum_b += b * w;
        total_w += w;
    }

    // Default neutral monochrome platinum when cover is grayscale/empty.
    let fallback = [0.88_f32, 0.88_f32, 0.91_f32];
    if total_w < 0.5 {
        return fallback;
    }

    let mut r = (sum_r / total_w) as f32;
    let mut g = (sum_g / total_w) as f32;
    let mut b = (sum_b / total_w) as f32;

    // Normalize brightness into a glowing pastel-luminous window (`0.68..0.88` max channel)
    // and gently blend with orchid-lavender if the cover is nearly grayscale.
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let sat = if max_c > 0.01 {
        (max_c - min_c) / max_c
    } else {
        0.0
    };
    if sat < 0.16 {
        let blend = 0.65;
        r = r * (1.0 - blend) + fallback[0] * blend;
        g = g * (1.0 - blend) + fallback[1] * blend;
        b = b * (1.0 - blend) + fallback[2] * blend;
    }
    let peak = r.max(g).max(b).max(0.01);
    let target_peak = 0.86_f32;
    let scale = (target_peak / peak).clamp(0.75, 1.85);
    [
        (r * scale).clamp(0.28, 0.96),
        (g * scale).clamp(0.26, 0.94),
        (b * scale).clamp(0.32, 0.98),
    ]
}

fn decode_and_blur(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ImageCacheError> {
    let img =
        image::load_from_memory(bytes).map_err(|err| ImageCacheError::Decode(err.to_string()))?;

    let small = img.resize_to_fill(
        BLUR_BACKDROP_DIMENSION,
        BLUR_BACKDROP_DIMENSION,
        image::imageops::FilterType::Triangle,
    );
    let blurred = image::imageops::blur(&small.to_rgba8(), BLUR_BACKDROP_SIGMA);
    let (w, h) = blurred.dimensions();
    Ok((w, h, blurred.into_raw()))
}

/// Deterministic 64-bit FNV-1a hash for stable disk cache filenames across restarts.
pub fn fnv1a_64(data: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}
