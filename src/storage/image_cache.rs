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
/// Default in-memory LRU capacity (64 decoded covers ≈ 10–20 MB worst-case).
pub const DEFAULT_MEMORY_CACHE_CAPACITY: usize = 64;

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
    memory: Mutex<LruCache<String, ImageHandle>>,
    blurred: Mutex<LruCache<String, ImageHandle>>,
    in_flight: Mutex<HashSet<String>>,
    blurred_in_flight: Mutex<HashSet<String>>,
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
        let images_dir = base_cache_dir.map(|d| d.join("artwork"));
        if let Some(ref dir) = images_dir
            && let Err(err) = std::fs::create_dir_all(dir)
        {
            tracing::warn!(error = %err, path = %dir.display(), "Could not create image cache dir");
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
                memory: Mutex::new(LruCache::new(cap)),
                blurred: Mutex::new(LruCache::new(blur_cap)),
                in_flight: Mutex::new(HashSet::new()),
                blurred_in_flight: Mutex::new(HashSet::new()),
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

    /// Inserts a pre-built handle directly into the L1 LRU cache.
    pub fn insert_memory(&self, url: String, handle: ImageHandle) {
        if let Ok(mut guard) = self.inner.memory.lock() {
            guard.put(url, handle);
        }
    }

    /// Marks `url` as in-flight if not already cached or currently being fetched.
    /// Returns `true` when the caller should spawn an async fetch task.
    pub fn claim_fetch(&self, url: &str) -> bool {
        if url.trim().is_empty() || self.peek(url).is_some() {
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
        let (width, height, rgba) = tokio::task::spawn_blocking(move || decode_and_resize(&bytes))
            .await
            .map_err(|err| ImageCacheError::Decode(err.to_string()))??;

        let handle = ImageHandle::from_rgba(width, height, rgba);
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
    /// Tokio worker thread (never blocks the UI thread).
    pub async fn fetch_blurred(&self, url: String) -> Result<ImageHandle, ImageCacheError> {
        let key = url.trim().to_owned();
        if key.is_empty() {
            return Err(ImageCacheError::EmptyUrl);
        }

        if let Ok(mut guard) = self.inner.blurred.lock()
            && let Some(handle) = guard.get(&key)
        {
            return Ok(handle.clone());
        }

        let bytes = self.load_raw_bytes(&key).await?;
        let (width, height, rgba) = tokio::task::spawn_blocking(move || decode_and_blur(&bytes))
            .await
            .map_err(|err| ImageCacheError::Decode(err.to_string()))??;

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
        if let Ok(mut guard) = self.inner.in_flight.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.inner.blurred_in_flight.lock() {
            guard.clear();
        }

        let Some(dir) = self.inner.cache_dir.clone() else {
            return 0;
        };

        let mut removed = 0usize;
        if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                if tokio::fs::remove_file(entry.path()).await.is_ok() {
                    removed += 1;
                }
            }
        }
        removed
    }

    pub fn disk_path_for(&self, url: &str) -> Option<PathBuf> {
        let dir = self.inner.cache_dir.as_ref()?;
        Some(dir.join(format!("{:016x}.img", fnv1a_64(url.as_bytes()))))
    }
}

fn decode_and_resize(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ImageCacheError> {
    let img =
        image::load_from_memory(bytes).map_err(|err| ImageCacheError::Decode(err.to_string()))?;

    let resized = if img.width() > MAX_COVER_DIMENSION || img.height() > MAX_COVER_DIMENSION {
        img.thumbnail(MAX_COVER_DIMENSION, MAX_COVER_DIMENSION)
    } else {
        img
    };

    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((w, h, rgba.into_raw()))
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
