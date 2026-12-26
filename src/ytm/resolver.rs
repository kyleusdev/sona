use std::collections::HashMap;
use std::io::ErrorKind;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime};

use lru::LruCache;
use thiserror::Error;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{Mutex, Notify, Semaphore};

use crate::storage::config::SonaPaths;
use crate::ytm::client::YtmClient;
use crate::ytm::models::TrackSource;

/// User-Agent matching RustyPipe's iOS InnerTube client for fast direct audio downloads.
const FAST_DOWNLOAD_USER_AGENT: &str =
    "com.google.ios.youtube/19.29.1 (iPhone16,2; U; CPU iOS 17_5_1 like Mac OS X;)";

/// Default TTL for resolved signed YouTube stream URLs (YouTube URLs typically expire in ~6 hours).
pub const STREAM_URL_TTL: Duration = Duration::from_secs(4 * 60 * 60);

/// Hard upper bound on cached stream URLs in RAM (LRU-evicted) to prevent unbounded memory growth.
pub const MAX_STREAM_CACHE_ENTRIES: usize = 256;

/// Bounded disk cache limits for `%APPDATA%\Sona\cache\audio\`.
const MAX_AUDIO_CACHE_FILES: usize = 60;
const MAX_AUDIO_CACHE_BYTES: u64 = 250 * 1024 * 1024;

/// Maximum wall-clock duration to wait for a single `yt-dlp` URL resolution subprocess.
pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(25);

/// Maximum wall-clock duration to wait for `yt-dlp` audio download into local cache.
const AUDIO_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum wall-clock duration to wait for `yt-dlp --flat-playlist --dump-json`.
const PLAYLIST_FETCH_TIMEOUT: Duration = Duration::from_secs(45);

/// Maximum wait for `yt-dlp --version` health probe.
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Windows process creation flag that suppresses console window flashes when spawning subprocesses.
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Error, Clone)]
pub enum ResolveError {
    #[error(
        "yt-dlp executable '{binary}' was not found. Install yt-dlp or set its path in Settings."
    )]
    YtDlpNotFound { binary: String },
    #[error("Invalid empty video ID")]
    InvalidVideoId,
    #[error("yt-dlp timed out after {seconds}s while resolving video {video_id}")]
    Timeout { video_id: String, seconds: u64 },
    #[error("yt-dlp failed with exit code {code:?}: {stderr}")]
    ProcessFailed { code: Option<i32>, stderr: String },
    #[error("Failed to spawn yt-dlp: {0}")]
    Spawn(String),
    #[error("yt-dlp returned no valid audio stream URL for video {video_id}")]
    EmptyUrl { video_id: String },
    #[error("Local audio file is unavailable or was moved: {path}")]
    LocalFileMissing { path: String },
}

#[derive(Debug, Clone)]
struct CachedStream {
    url: String,
    resolved_at: Instant,
    ttl: Duration,
}

impl CachedStream {
    fn is_fresh(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.resolved_at) < self.ttl
    }
}

struct ResolverInner {
    custom_yt_dlp_path: RwLock<Option<String>>,
    ttl: Duration,
    cache: RwLock<LruCache<String, CachedStream>>,
    /// Single-flight deduplication table so concurrent resolve + prefetch calls for the same
    /// video ID share a single `yt-dlp` subprocess or fast download.
    inflight: Mutex<HashMap<String, Arc<Notify>>>,
    /// Caps concurrent background prefetches to 3 so eager lookahead stays lightweight.
    prefetch_sem: Arc<Semaphore>,
    /// Optional pure-Rust RustyPipe client for sub-second YouTube audio stream resolution
    /// (~150-500 ms vs ~9s for yt-dlp). Falls back to yt-dlp automatically if unavailable or 403.
    ytm_client: RwLock<Option<YtmClient>>,
    http_client: reqwest::Client,
}

/// Isolated background `yt-dlp` audio URL resolver with 4-hour in-memory TTL caching,
/// `CREATE_NO_WINDOW` process isolation on Windows, and single-flight deduplication.
#[derive(Clone)]
pub struct StreamResolver {
    inner: Arc<ResolverInner>,
}

impl std::fmt::Debug for StreamResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamResolver")
            .field("binary", &self.yt_dlp_binary())
            .field("ttl_secs", &self.inner.ttl.as_secs())
            .field("cached_entries", &self.cached_count())
            .finish()
    }
}

impl Default for StreamResolver {
    fn default() -> Self {
        Self::new(None)
    }
}

impl StreamResolver {
    pub fn new(custom_yt_dlp_path: Option<String>) -> Self {
        Self::with_ttl(custom_yt_dlp_path, STREAM_URL_TTL)
    }

    pub fn with_ttl(custom_yt_dlp_path: Option<String>, ttl: Duration) -> Self {
        let normalized = normalize_custom_path(custom_yt_dlp_path);
        let cap = NonZeroUsize::new(MAX_STREAM_CACHE_ENTRIES).unwrap_or(NonZeroUsize::MIN);
        let http_client = reqwest::Client::builder()
            .user_agent(FAST_DOWNLOAD_USER_AGENT)
            .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default();
        Self {
            inner: Arc::new(ResolverInner {
                custom_yt_dlp_path: RwLock::new(normalized),
                ttl,
                cache: RwLock::new(LruCache::new(cap)),
                inflight: Mutex::new(HashMap::new()),
                prefetch_sem: Arc::new(Semaphore::new(3)),
                ytm_client: RwLock::new(None),
                http_client,
            }),
        }
    }

    /// Attaches the shared [`YtmClient`] to enable sub-second pure-Rust YouTube audio resolution
    /// before falling back to `yt-dlp`.
    pub fn set_ytm_client(&self, client: YtmClient) {
        if let Ok(mut guard) = self.inner.ytm_client.write() {
            *guard = Some(client);
        }
    }

    /// Returns the configured `yt-dlp` executable path or `"yt-dlp"` if using `PATH`.
    pub fn yt_dlp_binary(&self) -> String {
        self.inner
            .custom_yt_dlp_path
            .read()
            .ok()
            .and_then(|guard| guard.clone())
            .unwrap_or_else(|| "yt-dlp".to_owned())
    }

    /// Updates the custom `yt-dlp` executable path dynamically (e.g., from Settings).
    pub fn set_custom_path(&self, path: Option<String>) {
        if let Ok(mut guard) = self.inner.custom_yt_dlp_path.write() {
            *guard = normalize_custom_path(path);
        }
    }

    /// Returns a fresh cached URL without spawning any subprocess, if present.
    pub fn get_cached(&self, video_id: &str) -> Option<String> {
        let key = video_id.trim();
        let now = Instant::now();
        let guard = self.inner.cache.read().ok()?;
        guard
            .peek(key)
            .filter(|entry| entry.is_fresh(now))
            .map(|entry| entry.url.clone())
    }

    /// Inserts a URL directly into the bounded LRU TTL cache.
    pub fn insert_cached(&self, video_id: impl Into<String>, url: impl Into<String>) {
        let key = video_id.into().trim().to_owned();
        if key.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.inner.cache.write() {
            guard.put(
                key,
                CachedStream {
                    url: url.into(),
                    resolved_at: Instant::now(),
                    ttl: self.inner.ttl,
                },
            );
        }
    }

    /// Evicts a cached URL (e.g., if the audio engine encounters HTTP 403/410 on an expired link).
    pub fn invalidate(&self, video_id: &str) {
        if let Ok(mut guard) = self.inner.cache.write() {
            guard.pop(video_id.trim());
        }
    }

    /// Removes all expired cache entries.
    pub fn prune_expired(&self) {
        let now = Instant::now();
        if let Ok(mut guard) = self.inner.cache.write() {
            let expired: Vec<String> = guard
                .iter()
                .filter(|(_, entry)| !entry.is_fresh(now))
                .map(|(k, _)| k.clone())
                .collect();
            for k in expired {
                guard.pop(&k);
            }
        }
    }

    /// Clears the entire URL cache.
    pub fn clear_cache(&self) {
        if let Ok(mut guard) = self.inner.cache.write() {
            guard.clear();
        }
    }

    /// Number of currently cached entries (including not-yet-pruned entries).
    pub fn cached_count(&self) -> usize {
        self.inner.cache.read().map(|g| g.len()).unwrap_or(0)
    }

    /// Probes whether `yt-dlp` is executable and returns its version string.
    pub async fn check_available(&self) -> Result<String, ResolveError> {
        let binary = self.yt_dlp_binary();
        let mut cmd = build_hidden_command(&binary);
        cmd.arg("--version");

        let child = cmd.spawn().map_err(|err| map_spawn_error(err, &binary))?;
        let output = tokio::time::timeout(VERSION_PROBE_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| ResolveError::Timeout {
                video_id: "--version".to_owned(),
                seconds: VERSION_PROBE_TIMEOUT.as_secs(),
            })?
            .map_err(|err| ResolveError::Spawn(err.to_string()))?;

        if !output.status.success() {
            return Err(ResolveError::ProcessFailed {
                code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }

        let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Ok(version)
    }

    /// Resolves a direct audio stream URL for `video_id`, serving from the 4-hour in-memory TTL
    /// cache when fresh and coalescing concurrent requests for the same track.
    pub async fn resolve(&self, video_id: &str) -> Result<String, ResolveError> {
        let key = video_id.trim();
        if key.is_empty() {
            return Err(ResolveError::InvalidVideoId);
        }

        // Fast path: check fresh cache entry.
        if let Some(url) = self.get_cached(key) {
            tracing::debug!(video_id = key, "Stream URL served from TTL cache");
            return Ok(url);
        }

        // Single-flight check: if another task is already resolving this video_id, wait for it.
        let waiter = {
            let mut inflight = self.inner.inflight.lock().await;
            if let Some(existing) = inflight.get(key) {
                Some(Arc::clone(existing))
            } else {
                inflight.insert(key.to_owned(), Arc::new(Notify::new()));
                None
            }
        };

        if let Some(notify) = waiter {
            notify.notified().await;
            if let Some(url) = self.get_cached(key) {
                return Ok(url);
            }
            // Previous leader failed; fall through to perform our own attempt.
            return self.resolve_uncached(key).await;
        }

        // We are the leader for `key`. Ensure the inflight entry is always cleaned up and waiters notified.
        struct InflightGuard<'a> {
            resolver: &'a StreamResolver,
            key: String,
        }

        impl Drop for InflightGuard<'_> {
            fn drop(&mut self) {
                let inner = Arc::clone(&self.resolver.inner);
                let key = self.key.clone();
                // Notify waiters even if this future was cancelled.
                if let Ok(mut guard) = inner.inflight.try_lock() {
                    if let Some(notify) = guard.remove(&key) {
                        notify.notify_waiters();
                    }
                } else {
                    tokio::spawn(async move {
                        let mut guard = inner.inflight.lock().await;
                        if let Some(notify) = guard.remove(&key) {
                            notify.notify_waiters();
                        }
                    });
                }
            }
        }

        let _guard = InflightGuard {
            resolver: self,
            key: key.to_owned(),
        };

        let result = self.resolve_uncached(key).await;
        if let Ok(ref url) = result {
            self.prune_expired();
            self.insert_cached(key, url.clone());
        }
        result
    }

    /// Resolves a playable local audio file (via bounded `yt-dlp` disk cache) or verifies an
    /// existing local file path for any [`TrackSource`].
    ///
    /// Downloading the native Opus/M4A audio directly through `yt-dlp` into `%APPDATA%\Sona\cache\audio\`
    /// avoids YouTube's strict `googlevideo.com` 403 session/hotlink rejections, eliminates mid-track
    /// stalls, enables instant 0 ms seeking, and makes prefetched/replayed tracks start immediately.
    pub async fn resolve_source(&self, source: &TrackSource) -> Result<String, ResolveError> {
        match source {
            TrackSource::YouTubeMusic { video_id } => self.resolve_to_cached_file(video_id).await,
            TrackSource::SoundCloud { url } => self.resolve_to_cached_file(url).await,
            TrackSource::LocalFile { path } => {
                if Path::new(path).is_file() {
                    Ok(path.clone())
                } else {
                    Err(ResolveError::LocalFileMissing { path: path.clone() })
                }
            }
        }
    }

    /// Fire-and-forget background prefetch for the next track's remote [`TrackSource`].
    pub fn prefetch_source(&self, source: TrackSource) {
        match source {
            TrackSource::YouTubeMusic { video_id } => self.prefetch_cached_file(video_id),
            TrackSource::SoundCloud { url } => self.prefetch_cached_file(url),
            TrackSource::LocalFile { .. } => {}
        }
    }

    /// Removes any cached audio file on disk for `key` (called if decoding fails).
    pub fn remove_cached_audio_file(&self, key: &str) {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return;
        }
        let stem = cache_file_stem(trimmed);
        let dir = audio_cache_dir();
        for ext in AUDIO_CACHE_EXTS {
            let path = dir.join(format!("{stem}.{ext}"));
            let _ = std::fs::remove_file(path);
        }
    }

    fn prefetch_cached_file(&self, key: String) {
        let trimmed = key.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        if find_existing_cached_audio(&audio_cache_dir(), &cache_file_stem(&trimmed)).is_some() {
            return;
        }

        let resolver = self.clone();
        let sem = Arc::clone(&self.inner.prefetch_sem);
        tokio::spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else {
                return;
            };
            if find_existing_cached_audio(&audio_cache_dir(), &cache_file_stem(&trimmed)).is_some()
            {
                return;
            }
            tracing::debug!(key = %trimmed, "Prefetching upcoming track audio into disk cache");
            if let Err(err) = resolver.resolve_to_cached_file(&trimmed).await {
                tracing::warn!(key = %trimmed, error = %err, "Background audio prefetch failed");
            }
        });
    }

    async fn resolve_to_cached_file(&self, raw_key: &str) -> Result<String, ResolveError> {
        let key = raw_key.trim();
        if key.is_empty() {
            return Err(ResolveError::InvalidVideoId);
        }

        let cache_dir = audio_cache_dir();
        let stem = cache_file_stem(key);

        if let Some(existing) = find_existing_cached_audio(&cache_dir, &stem) {
            tracing::debug!(key, path = %existing.display(), "Serving track from audio disk cache");
            return Ok(existing.to_string_lossy().into_owned());
        }

        let inflight_key = format!("file:{stem}");
        let waiter = {
            let mut inflight = self.inner.inflight.lock().await;
            if let Some(existing) = inflight.get(&inflight_key) {
                Some(Arc::clone(existing))
            } else {
                inflight.insert(inflight_key.clone(), Arc::new(Notify::new()));
                None
            }
        };

        if let Some(notify) = waiter {
            notify.notified().await;
            if let Some(existing) = find_existing_cached_audio(&cache_dir, &stem) {
                return Ok(existing.to_string_lossy().into_owned());
            }
        }

        struct FileInflightGuard<'a> {
            resolver: &'a StreamResolver,
            key: String,
        }
        impl Drop for FileInflightGuard<'_> {
            fn drop(&mut self) {
                let inner = Arc::clone(&self.resolver.inner);
                let key = self.key.clone();
                if let Ok(mut guard) = inner.inflight.try_lock() {
                    if let Some(notify) = guard.remove(&key) {
                        notify.notify_waiters();
                    }
                } else {
                    tokio::spawn(async move {
                        let mut guard = inner.inflight.lock().await;
                        if let Some(notify) = guard.remove(&key) {
                            notify.notify_waiters();
                        }
                    });
                }
            }
        }

        let _guard = FileInflightGuard {
            resolver: self,
            key: inflight_key,
        };

        let _ = tokio::fs::create_dir_all(&cache_dir).await;

        // Fast path (~150-500ms pure Rust): resolve via RustyPipe native player API and stream
        // directly into the bounded audio cache without spawning Python / yt-dlp / Deno.
        if !key.starts_with("http://")
            && !key.starts_with("https://")
            && let Some(ytm) = self.inner.ytm_client.read().ok().and_then(|g| g.clone())
        {
            match self
                .try_fast_rustypipe_download(&ytm, key, &cache_dir, &stem)
                .await
            {
                Ok(path) => {
                    let prune_dir = cache_dir.clone();
                    let keep_path = path.clone();
                    tokio::task::spawn_blocking(move || {
                        prune_audio_cache_dir(&prune_dir, &keep_path);
                    });
                    return Ok(path.to_string_lossy().into_owned());
                }
                Err(err) => {
                    tracing::debug!(
                        video_id = key,
                        reason = %err,
                        "Fast RustyPipe audio path unavailable; falling back to yt-dlp"
                    );
                }
            }
        }

        let binary = self.yt_dlp_binary();
        let target_url = video_target_url(key);
        let output_template = cache_dir.join(format!("{stem}.%(ext)s"));

        tracing::debug!(key, %binary, "Downloading audio via yt-dlp into bounded cache");

        let mut cmd = build_hidden_command(&binary);
        cmd.args([
            "-4",
            "--no-config",
            "-f",
            "bestaudio[ext=webm]/bestaudio[ext=m4a]/bestaudio[ext=opus]/bestaudio[ext=mp3]/bestaudio",
            "--no-playlist",
            "--no-warnings",
            "--print",
            "after_move:filepath",
            "-o",
        ])
        .arg(&output_template)
        .arg("--")
        .arg(&target_url);

        let child = cmd.spawn().map_err(|err| map_spawn_error(err, &binary))?;
        let output = tokio::time::timeout(AUDIO_DOWNLOAD_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| ResolveError::Timeout {
                video_id: key.to_owned(),
                seconds: AUDIO_DOWNLOAD_TIMEOUT.as_secs(),
            })?
            .map_err(|err| ResolveError::Spawn(err.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(ResolveError::ProcessFailed {
                code: output.status.code(),
                stderr,
            });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let printed_path = stdout
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_file());

        let final_path = printed_path
            .or_else(|| find_existing_cached_audio(&cache_dir, &stem))
            .ok_or_else(|| ResolveError::EmptyUrl {
                video_id: key.to_owned(),
            })?;

        let prune_dir = cache_dir.clone();
        let keep_path = final_path.clone();
        tokio::task::spawn_blocking(move || {
            prune_audio_cache_dir(&prune_dir, &keep_path);
        });

        Ok(final_path.to_string_lossy().into_owned())
    }

    async fn try_fast_rustypipe_download(
        &self,
        ytm: &YtmClient,
        video_id: &str,
        cache_dir: &Path,
        stem: &str,
    ) -> Result<PathBuf, String> {
        const CHUNK_BYTES: u64 = 1_572_864; // 1.5 MiB Range chunks avoid YouTube's non-Range 403s

        let (url, ext, expected_size) = ytm
            .resolve_fast_audio_stream(video_id)
            .await
            .map_err(|e| e.to_string())?;

        let part_path = cache_dir.join(format!("{stem}.{ext}.part"));
        let final_path = cache_dir.join(format!("{stem}.{ext}"));

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("create cache file failed: {e}"))?;

        let mut offset: u64 = 0;
        let mut known_total: Option<u64> = (expected_size > 0).then_some(expected_size);

        loop {
            let range_end = match known_total {
                Some(total) if offset >= total => break,
                Some(total) => (offset.saturating_add(CHUNK_BYTES).saturating_sub(1))
                    .min(total.saturating_sub(1)),
                None => offset.saturating_add(CHUNK_BYTES).saturating_sub(1),
            };

            let range_hdr = format!("bytes={offset}-{range_end}");
            let mut resp = self
                .inner
                .http_client
                .get(&url)
                .header(reqwest::header::RANGE, range_hdr)
                .send()
                .await
                .map_err(|e| {
                    let _ = std::fs::remove_file(&part_path);
                    format!("fast Range GET failed: {e}")
                })?;

            let status = resp.status();
            if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 {
                break;
            }
            if !status.is_success() {
                drop(file);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!("HTTP {}", status.as_u16()));
            }

            if known_total.is_none()
                && let Some(cr) = resp
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                && let Some((_, total_str)) = cr.rsplit_once('/')
                && let Ok(parsed_total) = total_str.trim().parse::<u64>()
                && parsed_total > 0
            {
                known_total = Some(parsed_total);
            }

            let mut chunk_written: u64 = 0;
            while let Some(chunk) = resp.chunk().await.map_err(|e| {
                let _ = std::fs::remove_file(&part_path);
                format!("stream read failed: {e}")
            })? {
                file.write_all(&chunk).await.map_err(|e| {
                    let _ = std::fs::remove_file(&part_path);
                    format!("cache write failed: {e}")
                })?;
                chunk_written = chunk_written.saturating_add(chunk.len() as u64);
            }

            offset = offset.saturating_add(chunk_written);

            // Plain 200 OK delivered the entire body in one response.
            if status == reqwest::StatusCode::OK || chunk_written == 0 {
                break;
            }
            if let Some(total) = known_total
                && offset >= total
            {
                break;
            }
            if chunk_written < CHUNK_BYTES && known_total.is_none() {
                break;
            }
        }

        file.flush()
            .await
            .map_err(|e| format!("cache flush failed: {e}"))?;
        drop(file);

        if offset < 1024 {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err("downloaded audio file too small".to_owned());
        }

        tokio::fs::rename(&part_path, &final_path)
            .await
            .map_err(|e| {
                let _ = std::fs::remove_file(&part_path);
                format!("atomic cache rename failed: {e}")
            })?;

        tracing::info!(
            video_id,
            bytes = offset,
            path = %final_path.display(),
            "Downloaded audio via fast RustyPipe Range path"
        );
        Ok(final_path)
    }

    /// Fetches a remote playlist's flat metadata entries via `yt-dlp --flat-playlist --dump-json`
    /// (`CREATE_NO_WINDOW` on Windows) — used for SoundCloud sets and playlists.
    pub async fn fetch_flat_playlist_json(
        &self,
        url: &str,
    ) -> Result<Vec<serde_json::Value>, ResolveError> {
        let target = url.trim();
        if target.is_empty() {
            return Err(ResolveError::InvalidVideoId);
        }
        let binary = self.yt_dlp_binary();
        let mut cmd = build_hidden_command(&binary);
        cmd.args(["--flat-playlist", "--dump-json", "--no-warnings", "--"])
            .arg(target);

        let child = cmd.spawn().map_err(|err| map_spawn_error(err, &binary))?;
        let output = tokio::time::timeout(PLAYLIST_FETCH_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| ResolveError::Timeout {
                video_id: target.to_owned(),
                seconds: PLAYLIST_FETCH_TIMEOUT.as_secs(),
            })?
            .map_err(|err| ResolveError::Spawn(err.to_string()))?;

        if !output.status.success() {
            return Err(ResolveError::ProcessFailed {
                code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut entries = Vec::new();
        for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
                entries.push(val);
            }
        }
        Ok(entries)
    }

    /// Searches SoundCloud for a single top matching track via `yt-dlp --dump-json scsearch1:<query>`
    /// (`CREATE_NO_WINDOW` on Windows) — used as fallback matcher for Spotify tracks.
    pub async fn search_soundcloud_first(
        &self,
        query: &str,
    ) -> Result<Option<serde_json::Value>, ResolveError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let binary = self.yt_dlp_binary();
        let search_arg = format!("scsearch1:{trimmed}");
        let mut cmd = build_hidden_command(&binary);
        cmd.args(["--dump-json", "--no-playlist", "--no-warnings", "--"])
            .arg(&search_arg);

        let child = cmd.spawn().map_err(|err| map_spawn_error(err, &binary))?;
        let output = tokio::time::timeout(RESOLVE_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| ResolveError::Timeout {
                video_id: search_arg,
                seconds: RESOLVE_TIMEOUT.as_secs(),
            })?
            .map_err(|err| ResolveError::Spawn(err.to_string()))?;

        if !output.status.success() {
            return Ok(None);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
                return Ok(Some(val));
            }
        }
        Ok(None)
    }

    /// Spawns a fire-and-forget background task to warm the TTL cache for the next queued track
    /// (called when playback crosses 70% progress).
    pub fn prefetch(&self, video_id: String) {
        let key = video_id.trim().to_owned();
        if key.is_empty() || self.get_cached(&key).is_some() {
            return;
        }

        let resolver = self.clone();
        tokio::spawn(async move {
            tracing::debug!(video_id = %key, "Prefetching next track audio stream URL");
            if let Err(err) = resolver.resolve(&key).await {
                tracing::warn!(video_id = %key, error = %err, "Background track prefetch failed");
            }
        });
    }

    async fn resolve_uncached(&self, video_id: &str) -> Result<String, ResolveError> {
        let binary = self.yt_dlp_binary();
        let target_url = video_target_url(video_id);

        tracing::debug!(video_id, %binary, "Resolving direct audio stream via yt-dlp");

        let mut cmd = build_hidden_command(&binary);
        cmd.args([
            "-4",
            "-f",
            "bestaudio",
            "--get-url",
            "--no-playlist",
            "--no-warnings",
            "--",
        ])
        .arg(&target_url);

        let child = cmd.spawn().map_err(|err| map_spawn_error(err, &binary))?;

        let output = tokio::time::timeout(RESOLVE_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| ResolveError::Timeout {
                video_id: video_id.to_owned(),
                seconds: RESOLVE_TIMEOUT.as_secs(),
            })?
            .map_err(|err| ResolveError::Spawn(err.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(ResolveError::ProcessFailed {
                code: output.status.code(),
                stderr,
            });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let url = extract_stream_url(&stdout).ok_or_else(|| ResolveError::EmptyUrl {
            video_id: video_id.to_owned(),
        })?;

        Ok(url.to_owned())
    }
}

/// Normalizes a YouTube video ID or URL into a safe `music.youtube.com` watch URL.
///
/// Using a full URL (combined with `--` before the argument) prevents `yt-dlp` from rejecting
/// bare video IDs or misinterpreting IDs starting with `-` as CLI flags.
pub fn video_target_url(video_id: &str) -> String {
    let trimmed = video_id.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.to_owned()
    } else {
        format!("https://music.youtube.com/watch?v={trimmed}")
    }
}

fn extract_stream_url(stdout: &str) -> Option<&str> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("https://") || line.starts_with("http://"))
}

fn normalize_custom_path(path: Option<String>) -> Option<String> {
    path.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty())
}

fn build_hidden_command(binary: &str) -> Command {
    let mut cmd = Command::new(binary);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd
}

const AUDIO_CACHE_EXTS: &[&str] = &["webm", "m4a", "opus", "ogg", "mp3", "mp4", "aac", "flac"];

fn audio_cache_dir() -> PathBuf {
    SonaPaths::default_root()
        .map(|p| p.audio_cache_dir())
        .unwrap_or_else(|| std::env::temp_dir().join("sona-audio-cache"))
}

fn cache_file_stem(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.len() <= 32
        && !trimmed.is_empty()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return format!("ytm_{trimmed}");
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in trimmed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("src_{hash:016x}")
}

fn find_existing_cached_audio(dir: &Path, stem: &str) -> Option<PathBuf> {
    for ext in AUDIO_CACHE_EXTS {
        let candidate = dir.join(format!("{stem}.{ext}"));
        if let Ok(meta) = std::fs::metadata(&candidate)
            && meta.is_file()
            && meta.len() > 1024
        {
            return Some(candidate);
        }
    }
    None
}

fn prune_audio_cache_dir(dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("part") {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            let len = meta.len();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(len);
            files.push((path, len, modified));
        }
    }

    if files.len() <= MAX_AUDIO_CACHE_FILES && total_bytes <= MAX_AUDIO_CACHE_BYTES {
        return;
    }

    files.sort_by_key(|(_, _, modified)| *modified);
    let mut remaining_files = files.len();
    for (path, len, _) in files {
        if remaining_files <= MAX_AUDIO_CACHE_FILES && total_bytes <= MAX_AUDIO_CACHE_BYTES {
            break;
        }
        if path == keep {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            remaining_files = remaining_files.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

fn map_spawn_error(err: std::io::Error, binary: &str) -> ResolveError {
    if err.kind() == ErrorKind::NotFound {
        ResolveError::YtDlpNotFound {
            binary: binary.to_owned(),
        }
    } else {
        ResolveError::Spawn(err.to_string())
    }
}
