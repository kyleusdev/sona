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
    collages: Mutex<LruCache<u64, ImageHandle>>,
    backdrop_cover: Mutex<Option<(String, Arc<crate::ui::shaders::glass::BackgroundPixels>)>>,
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
        let collage_cap = NonZeroUsize::new(24).unwrap_or(NonZeroUsize::MIN);
        let http = Client::builder()
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_else(|_| Client::new());

        // Bounded startup LRU pruning for L2 artwork & blurred disk caches so long-term daily use
        // never grows `%APPDATA%\Sona\cache\` without bound.
        if let Some(dir) = images_dir.clone() {
            let _ = std::thread::Builder::new()
                .name("sona-art-prune".to_owned())
                .spawn(move || prune_disk_cache_dir(&dir, 3_000, 200 * 1024 * 1024));
        }
        if let Some(dir) = blurred_dir.clone() {
            let _ = std::thread::Builder::new()
                .name("sona-blur-prune".to_owned())
                .spawn(move || prune_disk_cache_dir(&dir, 1_000, 64 * 1024 * 1024));
        }

        Self {
            inner: Arc::new(ImageCacheInner {
                cache_dir: images_dir,
                blurred_dir,
                memory: Mutex::new(LruCache::new(cap)),
                blurred: Mutex::new(LruCache::new(blur_cap)),
                collages: Mutex::new(LruCache::new(collage_cap)),
                backdrop_cover: Mutex::new(None),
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

    /// Returns cached RGBA `BackgroundPixels` for a cover art URL so Glass mode can feed the
    /// live track cover directly through the GPU Dual-Kawase blur shader with zero per-frame copy.
    pub fn peek_backdrop_pixels(
        &self,
        url: &str,
    ) -> Option<Arc<crate::ui::shaders::glass::BackgroundPixels>> {
        if let Ok(guard) = self.inner.backdrop_cover.lock()
            && let Some((cached_url, px)) = guard.as_ref()
            && cached_url == url
        {
            return Some(px.clone());
        }
        let handle = self.peek(url)?;
        let ImageHandle::Rgba {
            width,
            height,
            pixels,
            ..
        } = handle
        else {
            return None;
        };
        if width == 0 || height == 0 {
            return None;
        }
        let generation = fnv1a_64(url.as_bytes()) | 0x8000_0000_0000_0000;
        let bg = Arc::new(crate::ui::shaders::glass::BackgroundPixels {
            generation,
            width,
            height,
            rgba: pixels.to_vec(),
        });
        if let Ok(mut guard) = self.inner.backdrop_cover.lock() {
            *guard = Some((url.to_owned(), bg.clone()));
        }
        Some(bg)
    }

    /// Builds (and caches in RAM) a single composite `320×200` RGBA collage card combining up to
    /// 4 vertical cover strips, Dotify's circular halftone dot-matrix raster, and a smooth
    /// anti-aliased SDF rounded-rectangle outer alpha mask (zero inner-strip rounding seams and
    /// zero dots poking past rounded corners).
    pub fn get_or_build_collage(
        &self,
        urls: &[&str],
        seed_variant: usize,
        is_light: bool,
        corner_radius_px: f32,
    ) -> ImageHandle {
        const W: u32 = 320;
        const H: u32 = 200;
        const STRIPS: usize = 4;

        let mut handles: [Option<ImageHandle>; STRIPS] = [None, None, None, None];
        let mut key: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |k: &mut u64, v: u64| {
            *k ^= v;
            *k = k.wrapping_mul(0x0100_0000_01b3);
        };
        mix(&mut key, seed_variant as u64);
        mix(&mut key, u64::from(is_light));
        mix(&mut key, (corner_radius_px.round() as u32) as u64);

        if let Ok(guard) = self.inner.memory.lock() {
            for (i, slot) in handles.iter_mut().enumerate().take(STRIPS) {
                if let Some(&u) = urls.get(i) {
                    if let Some(h) = guard.peek(u) {
                        mix(&mut key, fnv1a_64(u.as_bytes()));
                        *slot = Some(h.clone());
                    } else {
                        mix(&mut key, 0x100 + i as u64);
                    }
                } else {
                    mix(&mut key, 0x200 + i as u64);
                }
            }
        }

        if let Ok(mut cache) = self.inner.collages.lock()
            && let Some(cached) = cache.get(&key)
        {
            return cached.clone();
        }

        let fallback_tints: [[f32; 3]; 4] = [
            [0.14, 0.14, 0.17],
            [0.18, 0.16, 0.22],
            [0.14, 0.18, 0.20],
            [0.20, 0.15, 0.17],
        ];

        let mut rgba = vec![0u8; (W * H * 4) as usize];
        let strip_w = W / STRIPS as u32;
        // Scale logical corner radius cleanly into 320x200 pixel space (~1.35x).
        let rad = (corner_radius_px * 1.35).clamp(0.0, 44.0);
        let half_w = W as f32 * 0.5;
        let half_h = H as f32 * 0.5;
        let cell = 7.0_f32;

        // Pre-extract raw RGBA slice references for each strip.
        let strip_srcs: [Option<(u32, u32, &[u8])>; STRIPS] = std::array::from_fn(|i| {
            handles[i].as_ref().and_then(|h| match h {
                ImageHandle::Rgba {
                    width,
                    height,
                    pixels,
                    ..
                } if *width > 0 && *height > 0 => Some((*width, *height, pixels.as_ref())),
                _ => None,
            })
        });

        for y in 0..H {
            let py = y as f32 + 0.5;
            let ny = py / H as f32;
            let dy_cell = ((py % cell) - cell * 0.5) / (cell * 0.5);

            for x in 0..W {
                let px = x as f32 + 0.5;
                let nx = px / W as f32;

                // Smooth SDF rounded-rectangle outer mask (anti-aliased 1.2px edge).
                let qx = (px - half_w).abs() - (half_w - rad);
                let qy = (py - half_h).abs() - (half_h - rad);
                let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
                let mask_alpha = (0.5 - dist * 0.85).clamp(0.0, 1.0);
                if mask_alpha <= 0.002 {
                    continue;
                }

                let strip_idx = ((x / strip_w) as usize).min(STRIPS - 1);
                let local_x = x - (strip_idx as u32) * strip_w;

                // Sample cover strip with true ContentFit::Cover center crop.
                let (mut r, mut g, mut b) = if let Some((sw, sh, src)) = strip_srcs[strip_idx] {
                    let scale = (strip_w as f32 / sw as f32).max(H as f32 / sh as f32);
                    let scaled_w = sw as f32 * scale;
                    let scaled_h = sh as f32 * scale;
                    let sx = ((local_x as f32 + (scaled_w - strip_w as f32) * 0.5) / scale)
                        .clamp(0.0, (sw - 1) as f32) as u32;
                    let sy = ((y as f32 + (scaled_h - H as f32) * 0.5) / scale)
                        .clamp(0.0, (sh - 1) as f32) as u32;
                    let off = ((sy * sw + sx) * 4) as usize;
                    if off + 2 < src.len() {
                        (
                            f32::from(src[off]) / 255.0,
                            f32::from(src[off + 1]) / 255.0,
                            f32::from(src[off + 2]) / 255.0,
                        )
                    } else {
                        (0.14, 0.14, 0.16)
                    }
                } else {
                    let tint = fallback_tints[(strip_idx + seed_variant) % fallback_tints.len()];
                    if is_light {
                        (
                            0.84 - tint[0] * 0.4,
                            0.84 - tint[1] * 0.4,
                            0.87 - tint[2] * 0.4,
                        )
                    } else {
                        (tint[0], tint[1], tint[2])
                    }
                };

                // Dotify dot-matrix halftone raster: crisp circular dots over dark matrix grid,
                // modulated gently by luminance & edge vignette for organic depth.
                let dx_cell = ((px % cell) - cell * 0.5) / (cell * 0.5);
                let cell_r = dx_cell.hypot(dy_cell);
                let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let edge_fade = (1.0 - (nx - 0.5).abs() * 0.48) * (1.0 - (ny - 0.45).abs() * 0.34);
                let wave = ((nx * 4.4 + seed_variant as f32 * 1.25).sin()
                    * (ny * 3.7 + seed_variant as f32 * 0.65).cos())
                    * 0.08;
                let dot_radius = (0.64 + lum * 0.26 + edge_fade * 0.10 + wave).clamp(0.45, 0.96);
                // Smooth circular aperture inside each dot cell (1.0 inside circle, dark outside).
                let inside = ((dot_radius - cell_r) / 0.22 + 0.5).clamp(0.0, 1.0);
                let grid_strength = if is_light { 0.32 } else { 0.52 };
                let factor = 1.0 - grid_strength * (1.0 - inside);
                r *= factor;
                g *= factor;
                b *= factor;

                // Subtle 1px divider between vertical strips.
                if strip_idx > 0 && local_x == 0 {
                    r *= 0.62;
                    g *= 0.62;
                    b *= 0.62;
                }

                // Subtle inner hairline border along the rounded perimeter.
                if dist > -1.35 && dist <= 0.0 {
                    let rim = if is_light { 0.0 } else { 1.0 };
                    let blend = 0.10 * ((dist + 1.35) / 1.35).clamp(0.0, 1.0);
                    r = r * (1.0 - blend) + rim * blend;
                    g = g * (1.0 - blend) + rim * blend;
                    b = b * (1.0 - blend) + rim * blend;
                }

                let idx = ((y * W + x) * 4) as usize;
                rgba[idx] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[idx + 1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[idx + 2] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[idx + 3] = (mask_alpha * 255.0).round() as u8;
            }
        }

        let handle = ImageHandle::from_rgba(W, H, rgba);
        if let Ok(mut cache) = self.inner.collages.lock() {
            cache.put(key, handle.clone());
        }
        handle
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

        // L2 + Network (unified bounded reader with pre-allocation cap & unique temp writes).
        let bytes = self.load_raw_bytes(&key).await?;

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
            let nonce = fnv1a_64(&blob) ^ u64::from(std::process::id());
            let tmp_path = path.with_extension(format!("blur.{nonce:x}.tmp"));
            if tokio::fs::write(&tmp_path, &blob).await.is_ok()
                && tokio::fs::rename(&tmp_path, path).await.is_err()
            {
                let _ = tokio::fs::remove_file(&tmp_path).await;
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

        let mut resp = self
            .inner
            .http
            .get(key)
            .send()
            .await
            .map_err(|err| ImageCacheError::Http(err.to_string()))?;

        if !resp.status().is_success() {
            return Err(ImageCacheError::Http(format!("HTTP {}", resp.status())));
        }

        if resp
            .content_length()
            .is_some_and(|len| len > MAX_IMAGE_BYTES as u64)
        {
            return Err(ImageCacheError::TooLarge);
        }

        let initial_cap = resp
            .content_length()
            .map(|n| (n as usize).min(MAX_IMAGE_BYTES))
            .unwrap_or(16 * 1024);
        let mut vec_bytes = Vec::with_capacity(initial_cap);
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|err| ImageCacheError::Http(err.to_string()))?
        {
            if vec_bytes.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
                return Err(ImageCacheError::TooLarge);
            }
            vec_bytes.extend_from_slice(&chunk);
        }

        if let Some(ref path) = disk_path {
            let nonce = fnv1a_64(&vec_bytes) ^ u64::from(std::process::id());
            let tmp_path = path.with_extension(format!("{nonce:x}.tmp"));
            if tokio::fs::write(&tmp_path, &vec_bytes).await.is_ok()
                && tokio::fs::rename(&tmp_path, path).await.is_err()
            {
                let _ = tokio::fs::remove_file(&tmp_path).await;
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
        if let Ok(mut guard) = self.inner.collages.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.inner.backdrop_cover.lock() {
            *guard = None;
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
    crate::storage::atomic::fnv1a_64(data)
}

fn prune_disk_cache_dir(dir: &std::path::Path, max_files: usize, max_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        // Clean up any stale `.tmp` files from interrupted previous sessions.
        if path.extension().and_then(|e| e.to_str()) == Some("tmp") {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let len = meta.len();
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(len);
            files.push((path, len, modified));
        }
    }

    if files.len() <= max_files && total_bytes <= max_bytes {
        return;
    }

    files.sort_by_key(|(_, _, ts)| *ts);
    let mut remaining_files = files.len();
    for (path, len, _) in files {
        if remaining_files <= max_files && total_bytes <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            remaining_files = remaining_files.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}
