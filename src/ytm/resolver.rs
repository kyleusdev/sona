use std::collections::HashMap;
use std::io::ErrorKind;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lru::LruCache;
use thiserror::Error;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{Mutex, Notify, Semaphore};

use crate::storage::config::{
    DEFAULT_AUDIO_CACHE_MAX_FILES, DEFAULT_AUDIO_CACHE_MAX_MB, MAX_AUDIO_CACHE_FILES,
    MAX_AUDIO_CACHE_MB, MIN_AUDIO_CACHE_FILES, MIN_AUDIO_CACHE_MB, SonaPaths,
};
use crate::ytm::client::YtmClient;
use crate::ytm::models::TrackSource;

/// Official standalone Windows `yt-dlp` binary URL for zero-config managed installation.
#[cfg(target_os = "windows")]
const YT_DLP_DOWNLOAD_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";

/// GitHub Releases API endpoint used to detect newer `yt-dlp` versions without re-downloading.
const YT_DLP_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";

/// Minimum interval between automatic background `yt-dlp` update checks (24 hours).
const YT_DLP_UPDATE_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Official standalone Windows x64 QuickJS-NG binary (~1.9 MB) used by `yt-dlp` for YouTube
/// JavaScript `n`-challenge solving when neither `deno` nor `node` is installed on the machine.
#[cfg(target_os = "windows")]
const QJS_DOWNLOAD_URL: &str =
    "https://github.com/quickjs-ng/quickjs/releases/latest/download/qjs-windows-x86_64.exe";

#[cfg(target_os = "windows")]
const YT_DLP_EXE_NAME: &str = "yt-dlp.exe";
#[cfg(not(target_os = "windows"))]
const YT_DLP_EXE_NAME: &str = "yt-dlp";

#[cfg(target_os = "windows")]
const QJS_EXE_NAME: &str = "qjs.exe";
#[cfg(not(target_os = "windows"))]
const QJS_EXE_NAME: &str = "qjs";

/// Default TTL for resolved signed YouTube stream URLs (YouTube URLs typically expire in ~6 hours).
pub const STREAM_URL_TTL: Duration = Duration::from_secs(4 * 60 * 60);

/// Hard upper bound on cached stream URLs in RAM (LRU-evicted) to prevent unbounded memory growth.
pub const MAX_STREAM_CACHE_ENTRIES: usize = 256;

/// Snapshot of on-disk `%APPDATA%\Sona\cache\audio\` usage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioCacheStats {
    pub file_count: usize,
    pub total_bytes: u64,
}

/// Result of a `yt-dlp` update check / self-update cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YtDlpUpdateOutcome {
    /// Already running the latest published release.
    UpToDate(String),
    /// Checked recently (< 24h); skipped network probe.
    Throttled(String),
    /// Downloaded and verified a newer managed `yt-dlp` binary.
    Updated {
        previous: Option<String>,
        current: String,
    },
    /// User configured a custom `yt-dlp` path, so managed auto-update was skipped.
    SkippedCustomPath(String),
}

/// Maximum wall-clock duration to wait for a single `yt-dlp` URL resolution subprocess.
pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(35);

/// Maximum wall-clock duration to wait for `yt-dlp` audio download into local cache.
const AUDIO_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(75);

/// Fast no-JS `yt-dlp` download timeout (`--no-js-runtimes --extractor-args youtube:skip=hls`).
/// Typically completes in 2.4–3.5s (avoiding `tv_samsung` 4–5s ad sleeps and slow QuickJS solving).
const FAST_NOJS_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(14);

/// Circuit-breaker cooldown if Stage 1 fast no-JS `yt-dlp` fails 3 consecutive tracks in a row.
const FAST_NOJS_FAILURE_COOLDOWN: Duration = Duration::from_secs(10 * 60);
const FAST_NOJS_MAX_CONSECUTIVE_FAILURES: usize = 3;

/// Stage 0 pure-Rust InnerTube `VISIONOS` direct audio fast path (~350–650 ms full track vs 8–11s
/// for `yt-dlp` with `tv_samsung` 4–5s ad-wait sleeps and PyInstaller cold starts).
const VISIONOS_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const VISIONOS_CLIENT_NAME: &str = "VISIONOS";
const VISIONOS_CLIENT_NAME_HEADER: &str = "101";
const VISIONOS_CLIENT_VERSION: &str = "1.02";
const DIRECT_VISITOR_DATA_TTL: Duration = Duration::from_secs(30 * 60);
const DIRECT_PLAYER_TIMEOUT: Duration = Duration::from_secs(6);
const DIRECT_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(14);
const DIRECT_CHUNK_BYTES: u64 = 1_536 * 1024;
const DIRECT_FAST_FAILURE_COOLDOWN: Duration = Duration::from_secs(10 * 60);
const DIRECT_FAST_MAX_CONSECUTIVE_FAILURES: usize = 3;

/// Maximum wall-clock duration to wait for `yt-dlp --flat-playlist --dump-json`.
const PLAYLIST_FETCH_TIMEOUT: Duration = Duration::from_secs(45);

/// Maximum wait for `yt-dlp --version` health probe.
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(8);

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
    #[error("Track resolution cancelled because another track was selected")]
    Cancelled,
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
    /// Strictly serializes background prefetches to 1 worker at a time so `up_next[0]` downloads
    /// at full speed without 3-way `yt-dlp.exe` PyInstaller / CPU / bandwidth contention.
    prefetch_sem: Arc<Semaphore>,
    /// Monotonically incremented whenever a new foreground playback request starts so obsolete
    /// foreground `yt-dlp` subprocesses are terminated immediately (`kill_on_drop(true)`).
    foreground_epoch: AtomicU64,
    /// Number of currently executing foreground track resolutions. Background prefetches pause
    /// until this returns to 0 so foreground skips always get 100% CPU and network priority.
    foreground_active: AtomicUsize,
    /// Notifies superseded foreground tasks immediately on skip.
    foreground_changed: Notify,
    /// Notifies waiting background prefetch workers once foreground resolution finishes.
    foreground_idle: Notify,
    /// Monotonically incremented whenever a new prefetch batch is scheduled or an unrelated
    /// background prefetch must yield to an urgent foreground track skip.
    prefetch_epoch: AtomicU64,
    /// Notifies superseded background prefetch tasks immediately.
    prefetch_changed: Notify,
    /// Tracks the cache stem currently being downloaded by background prefetch so skipping to
    /// that exact upcoming track reuses the in-progress download instead of cancelling it.
    active_prefetch_stem: RwLock<Option<String>>,
    prefetch_plan: RwLock<(u64, Vec<String>)>,
    /// Monotonic nonce for isolated `.dl_{nonce}` temp files so cancelled downloads never leave
    /// corrupt artifacts in the audio cache.
    temp_file_nonce: AtomicU64,
    /// Optional attached [`YtmClient`] reference (retained for API compatibility).
    ytm_client: RwLock<Option<YtmClient>>,
    /// Pooled IPv4 HTTP/2 client for Stage 0 direct InnerTube player + chunked Range audio downloads.
    http_client: reqwest::Client,
    /// Cached YouTube `visitorData` token (fetched once per 30 min from `sw.js_data`).
    visitor_data: Mutex<Option<(String, Instant)>>,
    /// Consecutive Stage 0 direct InnerTube failures; trips `direct_fast_disabled_until` at 3 in a row.
    direct_fast_consecutive_failures: AtomicUsize,
    /// Circuit-breaker timestamp: while in the future, bypass Stage 0 directly to `yt-dlp`.
    direct_fast_disabled_until: RwLock<Option<Instant>>,
    /// Consecutive Stage 1 fast no-JS failures; trips `fast_nojs_disabled_until` at 3 in a row.
    fast_nojs_consecutive_failures: AtomicUsize,
    /// Circuit-breaker timestamp: while in the future, bypass Stage 1 directly to full JS `yt-dlp`.
    fast_nojs_disabled_until: RwLock<Option<Instant>>,
    /// When enabled (desktop app mode), automatically downloads managed `yt-dlp.exe` and `qjs.exe`
    /// into `%APPDATA%\Sona\bin\` if not already installed on the machine.
    auto_bootstrap: AtomicBool,
    /// When enabled, checks for newer `yt-dlp` releases periodically and auto-heals once per
    /// session if YouTube breaks an outdated extractor.
    auto_update_yt_dlp: AtomicBool,
    /// Guards reactive extractor-failure self-update so it runs at most once per app session.
    session_auto_healed: AtomicBool,
    /// When enabled and `%APPDATA%\Sona\data\ytm_cookies.txt` exists, forwards `--cookies` to
    /// `yt-dlp` on YouTube tracks to unlock 256 kbps AAC/Opus streams for YTM Premium accounts.
    use_ytm_cookies: AtomicBool,
    /// Auto-set when the signed-in Google account returns standard (non-256k) streams so free
    /// signed-in accounts keep using the sub-second Stage 0 pure-Rust InnerTube fast path.
    account_non_premium: AtomicBool,
    /// Configurable bounded audio disk cache limits (`%APPDATA%\Sona\cache\audio\`).
    audio_cache_max_files: AtomicUsize,
    audio_cache_max_bytes: AtomicU64,
    /// Serializes concurrent auto-bootstrap / auto-update downloads so playback waits cleanly.
    bootstrap_lock: Mutex<()>,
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
            .user_agent(VISIONOS_USER_AGENT)
            .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
            .connect_timeout(Duration::from_secs(6))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_default();
        Self {
            inner: Arc::new(ResolverInner {
                custom_yt_dlp_path: RwLock::new(normalized),
                ttl,
                cache: RwLock::new(LruCache::new(cap)),
                inflight: Mutex::new(HashMap::new()),
                prefetch_sem: Arc::new(Semaphore::new(1)),
                foreground_epoch: AtomicU64::new(0),
                foreground_active: AtomicUsize::new(0),
                foreground_changed: Notify::new(),
                foreground_idle: Notify::new(),
                prefetch_epoch: AtomicU64::new(0),
                prefetch_changed: Notify::new(),
                active_prefetch_stem: RwLock::new(None),
                prefetch_plan: RwLock::default(),
                temp_file_nonce: AtomicU64::new(1),
                ytm_client: RwLock::new(None),
                http_client,
                visitor_data: Mutex::new(None),
                direct_fast_consecutive_failures: AtomicUsize::new(0),
                direct_fast_disabled_until: RwLock::new(None),
                fast_nojs_consecutive_failures: AtomicUsize::new(0),
                fast_nojs_disabled_until: RwLock::new(None),
                auto_bootstrap: AtomicBool::new(false),
                auto_update_yt_dlp: AtomicBool::new(true),
                session_auto_healed: AtomicBool::new(false),
                use_ytm_cookies: AtomicBool::new(true),
                account_non_premium: AtomicBool::new(false),
                audio_cache_max_files: AtomicUsize::new(DEFAULT_AUDIO_CACHE_MAX_FILES),
                audio_cache_max_bytes: AtomicU64::new(DEFAULT_AUDIO_CACHE_MAX_MB * 1024 * 1024),
                bootstrap_lock: Mutex::new(()),
            }),
        }
    }

    /// Enables automatic downloading of managed `yt-dlp.exe` + QuickJS (`qjs.exe`) into
    /// `%APPDATA%\Sona\bin\` when no local installation is found.
    pub fn set_auto_bootstrap(&self, enabled: bool) {
        self.inner.auto_bootstrap.store(enabled, Ordering::Release);
    }

    /// Enables or disables automatic periodic + reactive `yt-dlp` updates.
    pub fn set_auto_update_yt_dlp(&self, enabled: bool) {
        self.inner
            .auto_update_yt_dlp
            .store(enabled, Ordering::Release);
    }

    /// Configures bounded LRU disk limits for `%APPDATA%\Sona\cache\audio\`.
    pub fn set_audio_cache_limits(&self, max_files: usize, max_mb: u64) {
        let clamped_files = max_files.clamp(MIN_AUDIO_CACHE_FILES, MAX_AUDIO_CACHE_FILES);
        let clamped_mb = max_mb.clamp(MIN_AUDIO_CACHE_MB, MAX_AUDIO_CACHE_MB);
        self.inner
            .audio_cache_max_files
            .store(clamped_files, Ordering::Release);
        self.inner
            .audio_cache_max_bytes
            .store(clamped_mb.saturating_mul(1024 * 1024), Ordering::Release);
    }

    /// Returns currently active `(max_files, max_bytes)` disk cache limits.
    pub fn audio_cache_limits(&self) -> (usize, u64) {
        (
            self.inner.audio_cache_max_files.load(Ordering::Acquire),
            self.inner.audio_cache_max_bytes.load(Ordering::Acquire),
        )
    }

    /// Measures current file count and total size in `%APPDATA%\Sona\cache\audio\`.
    pub fn audio_cache_stats() -> AudioCacheStats {
        measure_audio_cache_dir(&audio_cache_dir())
    }

    /// Clears all completed cached audio files on disk and returns how many were removed.
    pub fn clear_audio_cache() -> usize {
        clear_audio_cache_dir(&audio_cache_dir())
    }

    /// Immediately enforces the currently configured audio disk cache limits.
    pub fn prune_audio_cache_now(&self) {
        let (max_files, max_bytes) = self.audio_cache_limits();
        prune_audio_cache_dir_with_limits(&audio_cache_dir(), None, max_files, max_bytes);
    }

    /// Enables or disables forwarding saved `ytm_cookies.txt` to `yt-dlp` for 256 kbps Premium streams.
    pub fn set_use_ytm_cookies(&self, enabled: bool) {
        self.inner.use_ytm_cookies.store(enabled, Ordering::Release);
        if enabled {
            self.inner
                .account_non_premium
                .store(false, Ordering::Release);
        }
    }

    fn active_ytm_cookies_path(&self) -> Option<PathBuf> {
        if !self.inner.use_ytm_cookies.load(Ordering::Acquire)
            || self.inner.account_non_premium.load(Ordering::Acquire)
        {
            return None;
        }
        let path = SonaPaths::default_root()?.ytm_cookies_file();
        std::fs::metadata(&path)
            .is_ok_and(|m| m.is_file() && m.len() > 32)
            .then_some(path)
    }

    /// Attaches the shared [`YtmClient`] to enable sub-second pure-Rust YouTube audio resolution
    /// before falling back to `yt-dlp`.
    pub fn set_ytm_client(&self, client: YtmClient) {
        if let Ok(mut guard) = self.inner.ytm_client.write() {
            *guard = Some(client);
        }
    }

    /// Returns the configured `yt-dlp` executable path, or searches:
    /// 1. Next to `sona.exe` (for portable folders/zips)
    /// 2. Managed `%APPDATA%\Sona\bin\yt-dlp.exe`
    /// 3. System `PATH` (falling back to `"yt-dlp"` if not yet installed)
    pub fn yt_dlp_binary(&self) -> String {
        if let Some(custom) = self
            .inner
            .custom_yt_dlp_path
            .read()
            .ok()
            .and_then(|guard| guard.clone())
        {
            return custom;
        }
        if let Some(found) = discover_yt_dlp_binary() {
            return found.to_string_lossy().into_owned();
        }
        "yt-dlp".to_owned()
    }

    /// Returns `true` when the user explicitly configured a custom `yt-dlp` binary path.
    pub fn has_custom_path(&self) -> bool {
        self.inner
            .custom_yt_dlp_path
            .read()
            .ok()
            .is_some_and(|g| g.is_some())
    }

    /// Ensures `yt-dlp` (and a JavaScript runtime for YouTube `n`-challenge solving) are available,
    /// downloading official standalone Windows binaries into `%APPDATA%\Sona\bin\` when absent.
    ///
    /// Returns the verified `yt-dlp` version string (e.g. `"2026.12.12"`).
    pub async fn ensure_managed_tools(&self, force_download: bool) -> Result<String, ResolveError> {
        if self.has_custom_path() && !force_download {
            return self.check_available().await;
        }

        let _lock = self.inner.bootstrap_lock.lock().await;

        let need_yt_dlp = force_download || discover_yt_dlp_binary().is_none();
        if need_yt_dlp {
            download_managed_yt_dlp().await?;
        }

        let need_js_runtime = force_download || detect_js_runtime().is_none();
        if need_js_runtime && let Err(err) = download_managed_qjs().await {
            tracing::warn!(
                error = %err,
                "Could not download QuickJS runtime; some YouTube tracks may require deno/node"
            );
        }

        if need_yt_dlp {
            write_yt_dlp_last_check_now();
        }

        self.check_available().await
    }

    /// Checks GitHub Releases (`yt-dlp/yt-dlp`) for a newer version than the currently active
    /// `yt-dlp` binary and atomically updates `%APPDATA%\Sona\bin\yt-dlp.exe` when available.
    ///
    /// - When `force == false`, skips the network check if already checked within the last 24h
    ///   or when the user configured a custom `yt-dlp` binary path.
    /// - When `force == true`, always checks GitHub and updates if a newer version exists
    ///   (or installs managed `yt-dlp.exe` if missing).
    pub async fn check_and_update_yt_dlp(
        &self,
        force: bool,
    ) -> Result<YtDlpUpdateOutcome, ResolveError> {
        if self.has_custom_path() && !force {
            let ver = self.check_available().await?;
            return Ok(YtDlpUpdateOutcome::SkippedCustomPath(ver));
        }

        let current_ver = self.check_available().await.ok();
        let has_binary = discover_yt_dlp_binary().is_some();

        if !force
            && has_binary
            && let Some(ref cur) = current_ver
            && !yt_dlp_check_is_due(YT_DLP_UPDATE_CHECK_INTERVAL_SECS)
        {
            return Ok(YtDlpUpdateOutcome::Throttled(cur.clone()));
        }

        let latest_tag = fetch_latest_yt_dlp_tag().await?;
        write_yt_dlp_last_check_now();

        let needs_download = match (&current_ver, has_binary) {
            (Some(cur), true) => is_newer_yt_dlp_version(cur, &latest_tag),
            _ => true,
        };

        if !needs_download {
            return Ok(YtDlpUpdateOutcome::UpToDate(
                current_ver.unwrap_or(latest_tag),
            ));
        }

        let _lock = self.inner.bootstrap_lock.lock().await;
        tracing::info!(
            previous = ?current_ver,
            latest = %latest_tag,
            "Updating managed yt-dlp.exe to latest release"
        );
        download_managed_yt_dlp().await?;
        if detect_js_runtime().is_none()
            && let Err(err) = download_managed_qjs().await
        {
            tracing::warn!(error = %err, "Could not download QuickJS runtime during yt-dlp update");
        }
        write_yt_dlp_last_check_now();

        let verified = self.check_available().await?;
        Ok(YtDlpUpdateOutcome::Updated {
            previous: current_ver,
            current: verified,
        })
    }

    /// Ensures at least `yt-dlp` is ready before starting Stage 1 fast no-JS playback so first-run
    /// playback does not block waiting for optional `qjs.exe` downloads.
    async fn ensure_yt_dlp_if_bootstrapping(&self) {
        if !self.inner.auto_bootstrap.load(Ordering::Acquire) || self.has_custom_path() {
            return;
        }
        if discover_yt_dlp_binary().is_some() {
            return;
        }
        if let Err(err) = self.ensure_managed_tools(false).await {
            tracing::warn!(error = %err, "Automatic yt-dlp bootstrap did not complete");
        }
    }

    /// Waits for or triggers managed tool bootstrap (including JS runtime) before invoking
    /// Stage 2 full JS-challenge `yt-dlp`.
    async fn ensure_tools_if_bootstrapping(&self) {
        if !self.inner.auto_bootstrap.load(Ordering::Acquire) || self.has_custom_path() {
            return;
        }
        if discover_yt_dlp_binary().is_some() && detect_js_runtime().is_some() {
            return;
        }
        if let Err(err) = self.ensure_managed_tools(false).await {
            tracing::warn!(error = %err, "Automatic yt-dlp bootstrap did not complete");
        }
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
                Some(Arc::clone(existing).notified_owned())
            } else {
                inflight.insert(key.to_owned(), Arc::new(Notify::new()));
                None
            }
        };

        if let Some(notify) = waiter {
            notify.await;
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

    /// Marks a new foreground playback resolution as active, immediately cancelling any obsolete
    /// foreground `yt-dlp` subprocess AND cancelling any background prefetch that is downloading a
    /// *different* track (while preserving an in-progress prefetch if it matches the exact track
    /// the user just skipped to).
    pub fn begin_foreground_resolve_for(&self, source: &TrackSource) -> u64 {
        let epoch = self
            .inner
            .foreground_epoch
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        self.inner.foreground_changed.notify_waiters();

        let target_stem = source_cache_key(source).map(cache_file_stem);
        let active_bg_matches = self
            .inner
            .active_prefetch_stem
            .read()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|bg| target_stem.as_deref() == Some(bg.as_str()));

        // Only abort background prefetch when user jumped to a different track; if they skipped
        // straight to the track already being prefetched, let foreground inherit that progress!
        if !active_bg_matches {
            self.inner.prefetch_epoch.fetch_add(1, Ordering::AcqRel);
            self.inner.prefetch_changed.notify_waiters();
        }
        epoch
    }

    /// Cancels any currently running foreground audio resolution (e.g. when playback is stopped).
    pub fn cancel_foreground(&self) {
        self.inner.foreground_epoch.fetch_add(1, Ordering::AcqRel);
        self.inner.foreground_changed.notify_waiters();
    }

    /// Current foreground resolution epoch (useful for deterministic testing).
    pub fn current_foreground_epoch(&self) -> u64 {
        self.inner.foreground_epoch.load(Ordering::Acquire)
    }

    /// Resolves a playable local audio file (via bounded `yt-dlp` disk cache) or verifies an
    /// existing local file path for any [`TrackSource`].
    pub async fn resolve_source(&self, source: &TrackSource) -> Result<String, ResolveError> {
        let epoch = self.begin_foreground_resolve_for(source);
        self.resolve_source_for_playback(source, epoch).await
    }

    /// Foreground playback resolution bound to a specific `epoch` returned by
    /// [`Self::begin_foreground_resolve_for`]. Immediately aborts and terminates its child
    /// `yt-dlp` subprocess if the user skips to another track before completion.
    pub async fn resolve_source_for_playback(
        &self,
        source: &TrackSource,
        epoch: u64,
    ) -> Result<String, ResolveError> {
        if self.inner.foreground_epoch.load(Ordering::Acquire) != epoch {
            return Err(ResolveError::Cancelled);
        }

        struct ForegroundActiveGuard<'a> {
            inner: &'a ResolverInner,
        }
        impl Drop for ForegroundActiveGuard<'_> {
            fn drop(&mut self) {
                if self.inner.foreground_active.fetch_sub(1, Ordering::AcqRel) == 1 {
                    self.inner.foreground_idle.notify_waiters();
                }
            }
        }

        self.inner.foreground_active.fetch_add(1, Ordering::AcqRel);
        let _fg_guard = ForegroundActiveGuard { inner: &self.inner };

        match source {
            TrackSource::YouTubeMusic { video_id } => {
                self.resolve_to_cached_file_inner(video_id, ResolveRole::Foreground(epoch))
                    .await
            }
            TrackSource::SoundCloud { url } => {
                self.resolve_to_cached_file_inner(url, ResolveRole::Foreground(epoch))
                    .await
            }
            TrackSource::LocalFile { path } => {
                if Path::new(path).is_file() {
                    Ok(path.clone())
                } else {
                    Err(ResolveError::LocalFileMissing { path: path.clone() })
                }
            }
        }
    }

    /// Synchronously checks whether `source` is already playable locally (existing local file or
    /// warm disk cache hit), touching its modified timestamp for true LRU retention.
    ///
    /// Eliminates async round-trips and loading spinner flashes when switching to prefetched tracks!
    pub fn peek_cached_file(&self, source: &TrackSource) -> Option<PathBuf> {
        match source {
            TrackSource::LocalFile { path } => {
                let p = PathBuf::from(path);
                p.is_file().then_some(p)
            }
            TrackSource::YouTubeMusic { video_id } => {
                let stem = cache_file_stem(video_id);
                let found = find_existing_cached_audio(&audio_cache_dir(), &stem)?;
                touch_file_mtime(&found);
                Some(found)
            }
            TrackSource::SoundCloud { url } => {
                let stem = cache_file_stem(url);
                let found = find_existing_cached_audio(&audio_cache_dir(), &stem)?;
                touch_file_mtime(&found);
                Some(found)
            }
        }
    }

    /// Sweeps any orphaned `.dl_*` / `.part` temporary download files left behind after crashes,
    /// plus leftover `.old` managed helper binaries from previous live `yt-dlp` updates.
    pub fn cleanup_orphan_temp_files() {
        let dir = audio_cache_dir();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_temp = path.extension().and_then(|e| e.to_str()) == Some("part")
                    || path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.contains(".dl_"));
                if is_temp {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        let bin_dir = managed_bin_dir();
        for name in [
            format!("{YT_DLP_EXE_NAME}.old"),
            format!("{QJS_EXE_NAME}.old"),
        ] {
            let old = bin_dir.join(name);
            if old.exists() {
                let _ = std::fs::remove_file(old);
            }
        }
    }

    /// Fire-and-forget background prefetch for a single remote [`TrackSource`].
    pub fn prefetch_source(&self, source: TrackSource) {
        self.prefetch_queue(vec![source]);
    }

    /// Silently pre-warms a single candidate track (e.g. Track #1 of My Wave or an opened
    /// playlist) when playback is idle so the very first Play click starts instantaneously.
    pub fn prewarm_idle_track(&self, source: TrackSource) {
        if self.inner.foreground_active.load(Ordering::Acquire) > 0 {
            return;
        }
        if self.peek_cached_file(&source).is_some() {
            return;
        }
        self.prefetch_queue(vec![source]);
    }

    /// Pre-warms YouTube's `visitorData` token once at startup so the very first playback request
    /// skips the initial ~150 ms metadata fetch and connects immediately.
    pub async fn warm_visitor_data(&self) {
        let _ = self.get_or_fetch_visitor_data(false).await;
    }

    /// Schedules a strictly sequential, foreground-yielding background prefetch queue AND returns
    /// a one-shot receiver that resolves with the cached [`PathBuf`] of the **head track**
    /// (`sources[0]`) as soon as it becomes ready on disk (enabling immediate `AudioCommand::PrepareNext`!).
    pub fn prefetch_queue_and_notify_head(
        &self,
        sources: Vec<TrackSource>,
    ) -> tokio::sync::oneshot::Receiver<Option<PathBuf>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let Some(first_src) = sources.first().cloned() else {
            let _ = tx.send(None);
            return rx;
        };

        // Instant zero-cost path when the head track is already cached or local!
        if let Some(existing) = self.peek_cached_file(&first_src) {
            let _ = tx.send(Some(existing));
            if sources.len() > 1 {
                self.prefetch_queue(sources[1..].to_vec());
            }
            return rx;
        }

        self.prefetch_queue_inner(sources, Some(tx));
        rx
    }

    /// Schedules a strictly sequential, foreground-yielding background prefetch queue.
    ///
    /// Cancels any previous stale prefetch batch, waits until no foreground resolve is active,
    /// and downloads upcoming tracks **one at a time in exact queue order** (`up_next[0]` first,
    /// then `up_next[1]`), eliminating multi-process `yt-dlp.exe` startup/bandwidth storms.
    pub fn prefetch_queue(&self, sources: Vec<TrackSource>) {
        self.prefetch_queue_inner(sources, None);
    }

    fn prefetch_queue_inner(
        &self,
        sources: Vec<TrackSource>,
        mut head_notify: Option<tokio::sync::oneshot::Sender<Option<PathBuf>>>,
    ) {
        let mut keys: Vec<String> = Vec::with_capacity(sources.len());
        for src in sources {
            let Some(raw) = source_cache_key(&src) else {
                continue;
            };
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !keys.iter().any(|k| k == trimmed) {
                keys.push(trimmed.to_owned());
            }
        }
        let mut plan = self
            .inner
            .prefetch_plan
            .write()
            .unwrap_or_else(|p| p.into_inner());
        if !keys.is_empty()
            && plan.0 == self.inner.prefetch_epoch.load(Ordering::Acquire)
            && plan.1.starts_with(&keys)
        {
            drop(plan);
            if let Some(tx) = head_notify {
                // Head track is already scheduled in the active batch; wait for its completion!
                let resolver = self.clone();
                let head_key = keys[0].clone();
                let active_epoch = self.inner.prefetch_epoch.load(Ordering::Acquire);
                tokio::spawn(async move {
                    let stem = cache_file_stem(&head_key);
                    let inflight_key = format!("file:{stem}");
                    loop {
                        if let Some(found) = find_existing_cached_audio(&audio_cache_dir(), &stem) {
                            let _ = tx.send(Some(found));
                            return;
                        }
                        if resolver.inner.prefetch_epoch.load(Ordering::Acquire) != active_epoch {
                            let _ = tx.send(None);
                            return;
                        }
                        let waiter = {
                            let inflight = resolver.inner.inflight.lock().await;
                            inflight
                                .get(&inflight_key)
                                .map(|n| Arc::clone(n).notified_owned())
                        };
                        match waiter {
                            Some(n) => {
                                tokio::select! {
                                    _ = n => {}
                                    _ = resolver.inner.prefetch_changed.notified() => {}
                                }
                            }
                            None => {
                                tokio::select! {
                                    _ = tokio::time::sleep(Duration::from_millis(120)) => {}
                                    _ = resolver.inner.prefetch_changed.notified() => {}
                                }
                            }
                        }
                    }
                });
            }
            return;
        }

        let batch_epoch = self
            .inner
            .prefetch_epoch
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        self.inner.prefetch_changed.notify_waiters();
        *plan = (batch_epoch, keys.clone());
        drop(plan);
        if keys.is_empty() {
            if let Some(tx) = head_notify {
                let _ = tx.send(None);
            }
            return;
        }

        let resolver = self.clone();
        tokio::spawn(async move {
            for (idx, key) in keys.into_iter().enumerate() {
                if resolver.inner.prefetch_epoch.load(Ordering::Acquire) != batch_epoch {
                    return;
                }

                // Always yield to active foreground track resolves before acquiring the prefetch slot.
                while resolver.inner.foreground_active.load(Ordering::Acquire) > 0 {
                    let fg_wait = resolver.inner.foreground_idle.notified();
                    let cancel_wait = resolver.inner.prefetch_changed.notified();
                    if resolver.inner.foreground_active.load(Ordering::Acquire) == 0 {
                        break;
                    }
                    tokio::select! {
                        _ = fg_wait => {}
                        _ = cancel_wait => {
                            if resolver.inner.prefetch_epoch.load(Ordering::Acquire) != batch_epoch {
                                return;
                            }
                        }
                    }
                }

                if resolver.inner.prefetch_epoch.load(Ordering::Acquire) != batch_epoch {
                    return;
                }

                let stem = cache_file_stem(&key);
                if let Some(existing) = find_existing_cached_audio(&audio_cache_dir(), &stem) {
                    if idx == 0
                        && let Some(tx) = head_notify.take()
                    {
                        let _ = tx.send(Some(existing));
                    }
                    continue;
                }

                let permit = tokio::select! {
                    res = resolver.inner.prefetch_sem.clone().acquire_owned() => match res {
                        Ok(p) => p,
                        Err(_) => return,
                    },
                    _ = resolver.inner.prefetch_changed.notified() => {
                        if resolver.inner.prefetch_epoch.load(Ordering::Acquire) != batch_epoch {
                            return;
                        }
                        continue;
                    }
                };

                if resolver.inner.prefetch_epoch.load(Ordering::Acquire) != batch_epoch {
                    drop(permit);
                    return;
                }

                if let Some(existing) = find_existing_cached_audio(&audio_cache_dir(), &stem) {
                    if idx == 0
                        && let Some(tx) = head_notify.take()
                    {
                        let _ = tx.send(Some(existing));
                    }
                    drop(permit);
                    continue;
                }

                struct ActivePrefetchGuard<'a> {
                    inner: &'a ResolverInner,
                }
                impl Drop for ActivePrefetchGuard<'_> {
                    fn drop(&mut self) {
                        if let Ok(mut g) = self.inner.active_prefetch_stem.write() {
                            *g = None;
                        }
                    }
                }

                if let Ok(mut g) = resolver.inner.active_prefetch_stem.write() {
                    *g = Some(stem);
                }
                let _bg_guard = ActivePrefetchGuard {
                    inner: &resolver.inner,
                };

                tracing::debug!(key = %key, "Prefetching upcoming track audio sequentially");
                match resolver
                    .resolve_to_cached_file_inner(&key, ResolveRole::Prefetch(batch_epoch))
                    .await
                {
                    Ok(path) => {
                        if idx == 0
                            && let Some(tx) = head_notify.take()
                        {
                            let _ = tx.send(Some(PathBuf::from(path)));
                        }
                    }
                    Err(ResolveError::Cancelled) => {
                        drop(_bg_guard);
                        drop(permit);
                        return;
                    }
                    Err(err) => {
                        if idx == 0
                            && let Some(tx) = head_notify.take()
                        {
                            let _ = tx.send(None);
                        }
                        tracing::warn!(key = %key, error = %err, "Background audio prefetch failed");
                    }
                }
                drop(_bg_guard);
                drop(permit);
            }
            let mut plan = resolver
                .inner
                .prefetch_plan
                .write()
                .unwrap_or_else(|p| p.into_inner());
            if plan.0 == batch_epoch {
                plan.1.clear();
            }
        });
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

    fn is_cancelled(&self, role: ResolveRole) -> bool {
        match role {
            ResolveRole::Foreground(epoch) => {
                self.inner.foreground_epoch.load(Ordering::Acquire) != epoch
            }
            ResolveRole::Prefetch(epoch) => {
                self.inner.prefetch_epoch.load(Ordering::Acquire) != epoch
            }
        }
    }

    async fn wait_cancelled(&self, role: ResolveRole) {
        loop {
            let notified = match role {
                ResolveRole::Foreground(_) => self.inner.foreground_changed.notified(),
                ResolveRole::Prefetch(_) => self.inner.prefetch_changed.notified(),
            };
            if self.is_cancelled(role) {
                return;
            }
            notified.await;
            if self.is_cancelled(role) {
                return;
            }
        }
    }

    fn direct_fast_is_cooled_down(&self) -> bool {
        self.inner
            .direct_fast_disabled_until
            .read()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|until| Instant::now() < until)
    }

    fn record_direct_fast_success(&self) {
        self.inner
            .direct_fast_consecutive_failures
            .store(0, Ordering::Release);
    }

    fn record_direct_fast_failure(&self, reason: &str) {
        let count = self
            .inner
            .direct_fast_consecutive_failures
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        if count >= DIRECT_FAST_MAX_CONSECUTIVE_FAILURES
            && let Ok(mut guard) = self.inner.direct_fast_disabled_until.write()
        {
            *guard = Some(Instant::now() + DIRECT_FAST_FAILURE_COOLDOWN);
            self.inner
                .direct_fast_consecutive_failures
                .store(0, Ordering::Release);
            tracing::info!(
                cooldown_secs = DIRECT_FAST_FAILURE_COOLDOWN.as_secs(),
                reason,
                "Direct InnerTube fast path failed 3x consecutively; falling back to yt-dlp for cooldown"
            );
        }
    }

    async fn get_or_fetch_visitor_data(&self, force_refresh: bool) -> Option<String> {
        let mut guard = self.inner.visitor_data.lock().await;
        if !force_refresh
            && let Some((ref vd, fetched_at)) = *guard
            && fetched_at.elapsed() < DIRECT_VISITOR_DATA_TTL
        {
            return Some(vd.clone());
        }

        let resp = tokio::time::timeout(
            Duration::from_secs(5),
            self.inner
                .http_client
                .get("https://www.youtube.com/sw.js_data")
                .header("Cookie", "PREF=hl=en&tz=UTC; SOCS=CAI")
                .send(),
        )
        .await
        .ok()?
        .ok()?;
        if !resp.status().is_success() {
            return guard.as_ref().map(|(vd, _)| vd.clone());
        }
        let body = tokio::time::timeout(Duration::from_secs(5), resp.text())
            .await
            .ok()?
            .ok()?;
        if let Some(vd) = extract_visitor_data(&body) {
            *guard = Some((vd.clone(), Instant::now()));
            return Some(vd);
        }
        guard.as_ref().map(|(vd, _)| vd.clone())
    }

    /// Stage 0 (~350–650 ms pure Rust): resolves direct `itag 251` (Opus 48 kHz) / `itag 140`
    /// (AAC M4A) via YouTube InnerTube `VISIONOS` client and downloads in 1.5 MiB IPv4 HTTP/2
    /// `Range` chunks directly into the bounded audio cache — zero Python/PyInstaller startup and
    /// zero `tv_samsung` 4–5s ad-wait sleeps.
    async fn try_direct_innertube_download(
        &self,
        video_id: &str,
        cache_dir: &Path,
        stem: &str,
        role: ResolveRole,
    ) -> Result<PathBuf, DirectFastError> {
        if self.is_cancelled(role) {
            return Err(DirectFastError::Cancelled);
        }

        let started = Instant::now();
        let visitor_data = tokio::select! {
            vd = self.get_or_fetch_visitor_data(false) => vd,
            _ = self.wait_cancelled(role) => return Err(DirectFastError::Cancelled),
        };

        let payload = serde_json::json!({
            "context": {
                "client": {
                    "clientName": VISIONOS_CLIENT_NAME,
                    "clientVersion": VISIONOS_CLIENT_VERSION,
                    "deviceMake": "Apple",
                    "deviceModel": "RealityDevice17,1",
                    "userAgent": VISIONOS_USER_AGENT,
                    "osName": "visionOS",
                    "osVersion": "26.5.23O471",
                    "hl": "en",
                    "timeZone": "UTC",
                    "utcOffsetMinutes": 0
                }
            },
            "videoId": video_id,
            "playbackContext": {
                "contentPlaybackContext": {
                    "html5Preference": "HTML5_PREF_WANTS"
                }
            },
            "contentCheckOk": true,
            "racyCheckOk": true
        });

        let mut req = self
            .inner
            .http_client
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("Content-Type", "application/json")
            .header("X-Youtube-Client-Name", VISIONOS_CLIENT_NAME_HEADER)
            .header("X-Youtube-Client-Version", VISIONOS_CLIENT_VERSION)
            .header("Origin", "https://www.youtube.com")
            .body(payload.to_string());
        if let Some(ref vd) = visitor_data {
            req = req.header("X-Goog-Visitor-Id", vd);
        }

        let resp = tokio::select! {
            res = tokio::time::timeout(DIRECT_PLAYER_TIMEOUT, req.send()) => {
                res.map_err(|_| DirectFastError::Transient("player API timeout".to_owned()))?
                    .map_err(|e| DirectFastError::Transient(format!("player API request failed: {e}")))?
            }
            _ = self.wait_cancelled(role) => return Err(DirectFastError::Cancelled),
        };

        if !resp.status().is_success() {
            return Err(DirectFastError::Transient(format!(
                "player API HTTP {}",
                resp.status()
            )));
        }

        let body_text = tokio::select! {
            res = tokio::time::timeout(DIRECT_PLAYER_TIMEOUT, resp.text()) => {
                res.map_err(|_| DirectFastError::Transient("player API body timeout".to_owned()))?
                    .map_err(|e| DirectFastError::Transient(format!("player API body read failed: {e}")))?
            }
            _ = self.wait_cancelled(role) => return Err(DirectFastError::Cancelled),
        };

        let json: serde_json::Value = serde_json::from_str(&body_text)
            .map_err(|e| DirectFastError::Transient(format!("player API invalid JSON: {e}")))?;

        let status = json
            .get("playabilityStatus")
            .and_then(|p| p.get("status"))
            .and_then(|s| s.as_str())
            .unwrap_or("");
        if matches!(
            status,
            "LOGIN_REQUIRED" | "AGE_CHECK_REQUIRED" | "UNPLAYABLE" | "CONTENT_CHECK_REQUIRED"
        ) {
            let reason = json
                .get("playabilityStatus")
                .and_then(|p| p.get("reason"))
                .and_then(|r| r.as_str())
                .unwrap_or(status);
            return Err(DirectFastError::NeedsFullYtDlp(format!(
                "{status}: {reason}"
            )));
        }

        let formats = json
            .get("streamingData")
            .and_then(|s| s.get("adaptiveFormats"))
            .and_then(|a| a.as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let candidates = select_best_direct_audio_formats(formats);
        if candidates.is_empty() {
            return Err(DirectFastError::NeedsFullYtDlp(
                "no direct audio streams in VISIONOS player response".to_owned(),
            ));
        }

        let mut last_err = String::from("no downloadable audio candidate");
        for candidate in candidates.into_iter().take(2) {
            if self.is_cancelled(role) {
                return Err(DirectFastError::Cancelled);
            }
            match self
                .download_direct_candidate(&candidate, cache_dir, stem, role)
                .await
            {
                Ok(final_path) => {
                    tracing::info!(
                        video_id,
                        itag = candidate.itag,
                        ext = candidate.ext,
                        elapsed_ms = started.elapsed().as_millis() as u64,
                        "Resolved & cached track via fast native InnerTube path"
                    );
                    return Ok(final_path);
                }
                Err(DirectFastError::Cancelled) => return Err(DirectFastError::Cancelled),
                Err(DirectFastError::NeedsFullYtDlp(r)) => {
                    return Err(DirectFastError::NeedsFullYtDlp(r));
                }
                Err(DirectFastError::Transient(r)) => {
                    last_err = r;
                }
            }
        }

        Err(DirectFastError::Transient(last_err))
    }

    async fn download_direct_candidate(
        &self,
        candidate: &DirectAudioCandidate,
        cache_dir: &Path,
        stem: &str,
        role: ResolveRole,
    ) -> Result<PathBuf, DirectFastError> {
        let nonce = self.inner.temp_file_nonce.fetch_add(1, Ordering::Relaxed);
        let temp_prefix = format!("{stem}.dl_{nonce}");
        let temp_path = cache_dir.join(format!("{temp_prefix}.{}", candidate.ext));

        let mut temp_cleanup = TempDownloadCleanup {
            dir: cache_dir.to_path_buf(),
            prefix: format!("{temp_prefix}."),
            armed: true,
        };

        let mut file = tokio::fs::File::create(&temp_path)
            .await
            .map_err(|e| DirectFastError::Transient(format!("temp file create failed: {e}")))?;

        let deadline = Instant::now() + DIRECT_DOWNLOAD_TIMEOUT;
        let expected_len = candidate.content_length;
        let mut pos: u64 = 0;
        let mut checked_header = false;

        loop {
            if self.is_cancelled(role) {
                return Err(DirectFastError::Cancelled);
            }
            if let Some(total) = expected_len
                && pos >= total
            {
                break;
            }
            let remaining_time = deadline.saturating_duration_since(Instant::now());
            if remaining_time.is_zero() {
                return Err(DirectFastError::Transient(
                    "direct audio download timeout".to_owned(),
                ));
            }

            let end = match expected_len {
                Some(total) => pos
                    .saturating_add(DIRECT_CHUNK_BYTES)
                    .saturating_sub(1)
                    .min(total.saturating_sub(1)),
                None => pos.saturating_add(DIRECT_CHUNK_BYTES).saturating_sub(1),
            };

            let req = self
                .inner
                .http_client
                .get(&candidate.url)
                .header("Range", format!("bytes={pos}-{end}"));

            let mut resp = tokio::select! {
                res = tokio::time::timeout(remaining_time, req.send()) => {
                    res.map_err(|_| DirectFastError::Transient("chunk request timeout".to_owned()))?
                        .map_err(|e| DirectFastError::Transient(format!("chunk request failed: {e}")))?
                }
                _ = self.wait_cancelled(role) => return Err(DirectFastError::Cancelled),
            };

            let status = resp.status();
            if status.as_u16() == 416 && pos > 1024 {
                break;
            }
            if !status.is_success() {
                return Err(DirectFastError::Transient(format!(
                    "googlevideo HTTP {status} at offset {pos}"
                )));
            }

            let mut chunk_written: u64 = 0;
            let mut header_probe: Vec<u8> = Vec::with_capacity(16);
            loop {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    return Err(DirectFastError::Transient(
                        "chunk stream read timeout".to_owned(),
                    ));
                }
                let next_bytes = tokio::select! {
                    res = tokio::time::timeout(rem, resp.chunk()) => {
                        res.map_err(|_| DirectFastError::Transient("chunk body timeout".to_owned()))?
                            .map_err(|e| DirectFastError::Transient(format!("chunk read failed: {e}")))?
                    }
                    _ = self.wait_cancelled(role) => return Err(DirectFastError::Cancelled),
                };
                let Some(bytes) = next_bytes else {
                    break;
                };
                if bytes.is_empty() {
                    continue;
                }
                if !checked_header {
                    let need = 16usize.saturating_sub(header_probe.len());
                    if need > 0 {
                        header_probe.extend_from_slice(&bytes[..bytes.len().min(need)]);
                    }
                    if header_probe.len() >= 12 {
                        checked_header = true;
                        if !is_plausible_audio_header(&header_probe) {
                            return Err(DirectFastError::Transient(
                                "unexpected non-audio payload header".to_owned(),
                            ));
                        }
                    }
                }
                file.write_all(&bytes).await.map_err(|e| {
                    DirectFastError::Transient(format!("audio cache write failed: {e}"))
                })?;
                chunk_written = chunk_written.saturating_add(bytes.len() as u64);
            }
            if !checked_header && !header_probe.is_empty() {
                checked_header = true;
                if !is_plausible_audio_header(&header_probe) {
                    return Err(DirectFastError::Transient(
                        "unexpected non-audio payload header".to_owned(),
                    ));
                }
            }

            if chunk_written == 0 {
                break;
            }
            pos = pos.saturating_add(chunk_written);

            if expected_len.is_none() && chunk_written < DIRECT_CHUNK_BYTES {
                break;
            }
        }

        file.flush()
            .await
            .map_err(|e| DirectFastError::Transient(format!("audio cache flush failed: {e}")))?;
        drop(file);

        if pos <= 1024 || expected_len.is_some_and(|total| pos < total) {
            return Err(DirectFastError::Transient(format!(
                "incomplete audio download ({pos}/{expected_len:?} bytes)"
            )));
        }

        let final_path = cache_dir.join(format!("{stem}.{}", candidate.ext));
        if temp_path != final_path
            && let Err(rename_err) = tokio::fs::rename(&temp_path, &final_path).await
        {
            let _ = tokio::fs::remove_file(&final_path).await;
            tokio::fs::rename(&temp_path, &final_path)
                .await
                .map_err(|err| {
                    DirectFastError::Transient(format!(
                        "atomic audio cache rename failed ({rename_err}; retry: {err})"
                    ))
                })?;
        }
        temp_cleanup.armed = false;

        let prune_dir = cache_dir.to_path_buf();
        let keep_path = final_path.clone();
        let (max_files, max_bytes) = self.audio_cache_limits();
        tokio::task::spawn_blocking(move || {
            prune_audio_cache_dir_with_limits(&prune_dir, Some(&keep_path), max_files, max_bytes);
        });

        Ok(final_path)
    }

    fn fast_nojs_is_cooled_down(&self) -> bool {
        self.inner
            .fast_nojs_disabled_until
            .read()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|until| Instant::now() < until)
    }

    fn record_fast_nojs_success(&self) {
        self.inner
            .fast_nojs_consecutive_failures
            .store(0, Ordering::Release);
    }

    fn record_fast_nojs_failure(&self, reason: &str) {
        let count = self
            .inner
            .fast_nojs_consecutive_failures
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        if count >= FAST_NOJS_MAX_CONSECUTIVE_FAILURES
            && let Ok(mut guard) = self.inner.fast_nojs_disabled_until.write()
        {
            *guard = Some(Instant::now() + FAST_NOJS_FAILURE_COOLDOWN);
            self.inner
                .fast_nojs_consecutive_failures
                .store(0, Ordering::Release);
            tracing::info!(
                cooldown_secs = FAST_NOJS_FAILURE_COOLDOWN.as_secs(),
                reason,
                "Fast no-JS yt-dlp path failed 3x consecutively; falling back directly to JS-runtime path for cooldown"
            );
        }
    }

    async fn resolve_to_cached_file_inner(
        &self,
        raw_key: &str,
        role: ResolveRole,
    ) -> Result<String, ResolveError> {
        let key = raw_key.trim();
        if key.is_empty() {
            return Err(ResolveError::InvalidVideoId);
        }
        if (key.starts_with("http://") || key.starts_with("https://"))
            && !is_allowed_remote_media_url(key)
        {
            tracing::warn!(
                key,
                "Blocked disallowed remote URL before yt-dlp invocation"
            );
            return Err(ResolveError::InvalidVideoId);
        }
        if self.is_cancelled(role) {
            return Err(ResolveError::Cancelled);
        }

        let cache_dir = audio_cache_dir();
        let stem = cache_file_stem(key);

        if let Some(existing) = find_existing_cached_audio(&cache_dir, &stem) {
            touch_file_mtime(&existing);
            tracing::debug!(key, path = %existing.display(), "Serving track from audio disk cache");
            return Ok(existing.to_string_lossy().into_owned());
        }

        let inflight_key = format!("file:{stem}");
        loop {
            let waiter = {
                let mut inflight = self.inner.inflight.lock().await;
                if let Some(existing) = inflight.get(&inflight_key) {
                    Some(Arc::clone(existing).notified_owned())
                } else {
                    inflight.insert(inflight_key.clone(), Arc::new(Notify::new()));
                    None
                }
            };

            let Some(notify) = waiter else {
                break;
            };
            tokio::select! {
                _ = notify => {}
                _ = self.wait_cancelled(role) => return Err(ResolveError::Cancelled),
            }
            if let Some(existing) = find_existing_cached_audio(&cache_dir, &stem) {
                return Ok(existing.to_string_lossy().into_owned());
            }
            if self.is_cancelled(role) {
                return Err(ResolveError::Cancelled);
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

        let is_youtube = !key.starts_with("http://") && !key.starts_with("https://");
        let ytm_cookies = if is_youtube {
            self.active_ytm_cookies_path()
        } else {
            None
        };

        // Premium 256 kbps path: when the user signed in with YouTube Music cookies and enabled
        // Premium cookies, query authenticated `yt-dlp` (with JS runtime + HLS skipped for speed)
        // so `itag 774` (256k Opus) / `itag 141` (256k AAC) are selected whenever available.
        // If cookies expired or fail, fall through transparently to the fast unauthenticated path.
        if let Some(ref cookies_path) = ytm_cookies {
            self.ensure_tools_if_bootstrapping().await;
            if self.is_cancelled(role) {
                return Err(ResolveError::Cancelled);
            }
            match self
                .run_yt_dlp_download(key, &cache_dir, &stem, role, false, Some(cookies_path))
                .await
            {
                Ok(final_path) => return Ok(final_path.to_string_lossy().into_owned()),
                Err(ResolveError::Cancelled) => return Err(ResolveError::Cancelled),
                Err(err) => {
                    tracing::warn!(
                        key,
                        reason = %err,
                        "Authenticated yt-dlp download failed; retrying without cookies"
                    );
                }
            }
        }

        // Stage 0 (Native Pure-Rust InnerTube `VISIONOS` Path, ~350–650 ms full download):
        // Avoids spawning PyInstaller `yt-dlp.exe` (1.1–1.8s), skips webpage fetch (0.8s), and
        // bypasses `tv_samsung`'s 4–5s ad-wait sleep. Falls back cleanly to `yt-dlp` on age-gated,
        // challenge-only, or CDN-blocked tracks.
        let mut skip_stage1_nojs = false;
        if is_youtube && !self.direct_fast_is_cooled_down() {
            match self
                .try_direct_innertube_download(key, &cache_dir, &stem, role)
                .await
            {
                Ok(final_path) => {
                    self.record_direct_fast_success();
                    return Ok(final_path.to_string_lossy().into_owned());
                }
                Err(DirectFastError::Cancelled) => return Err(ResolveError::Cancelled),
                Err(DirectFastError::NeedsFullYtDlp(reason)) => {
                    // Age-gated / signature-only track: skip Stage 1 `--no-js-runtimes` too
                    // (which would waste ~2.5s failing on the same no-JS client) and go straight
                    // to Stage 2 full JS `yt-dlp`.
                    skip_stage1_nojs = true;
                    tracing::debug!(
                        key,
                        %reason,
                        "Track requires JS challenge or auth; proceeding directly to full yt-dlp"
                    );
                }
                Err(DirectFastError::Transient(reason)) => {
                    tracing::debug!(
                        key,
                        %reason,
                        "Native InnerTube fast path unavailable; falling back to yt-dlp"
                    );
                    self.record_direct_fast_failure(&reason);
                }
            }
        }

        if self.is_cancelled(role) {
            return Err(ResolveError::Cancelled);
        }

        // Stage 1 (Fast YouTube Path, ~2.4–3.5s vs ~10–15s):
        // Passing `--no-js-runtimes --extractor-args youtube:skip=hls` bypasses `tv_samsung`'s
        // 4–5s ad-wait sleep, skips 1.5–6s JS challenge execution (especially slow QuickJS on
        // machines without Deno), and skips HLS manifest downloads while still fetching full-quality
        // 160 kbps Opus WebM / 130 kbps AAC M4A audio.
        if is_youtube && !skip_stage1_nojs && !self.fast_nojs_is_cooled_down() {
            self.ensure_yt_dlp_if_bootstrapping().await;
            if self.is_cancelled(role) {
                return Err(ResolveError::Cancelled);
            }
            match self
                .run_yt_dlp_download(key, &cache_dir, &stem, role, true, None)
                .await
            {
                Ok(final_path) => {
                    self.record_fast_nojs_success();
                    return Ok(final_path.to_string_lossy().into_owned());
                }
                Err(ResolveError::Cancelled) => return Err(ResolveError::Cancelled),
                Err(err) => {
                    tracing::debug!(
                        key,
                        reason = %err,
                        "Fast no-JS yt-dlp path did not resolve track; falling back to full JS-runtime path"
                    );
                    self.record_fast_nojs_failure(&err.to_string());
                }
            }
        }

        if self.is_cancelled(role) {
            return Err(ResolveError::Cancelled);
        }

        // Stage 2 (Universal Fallback with JS runtime for age-gated / challenge-gated / SoundCloud tracks).
        self.ensure_tools_if_bootstrapping().await;
        if self.is_cancelled(role) {
            return Err(ResolveError::Cancelled);
        }

        match self
            .run_yt_dlp_download(key, &cache_dir, &stem, role, false, None)
            .await
        {
            Ok(final_path) => Ok(final_path.to_string_lossy().into_owned()),
            Err(ResolveError::ProcessFailed { code, stderr })
                if is_youtube
                    && is_yt_dlp_extractor_breakage(&stderr)
                    && self.inner.auto_update_yt_dlp.load(Ordering::Acquire)
                    && !self.has_custom_path()
                    && !self.inner.session_auto_healed.swap(true, Ordering::AcqRel) =>
            {
                tracing::warn!(
                    key,
                    stderr = %stderr,
                    "YouTube extractor error detected; updating yt-dlp automatically and retrying once"
                );
                if let Ok(YtDlpUpdateOutcome::Updated { current, .. }) =
                    self.check_and_update_yt_dlp(true).await
                {
                    tracing::info!(
                        version = %current,
                        "Auto-updated yt-dlp after extractor failure; retrying track download"
                    );
                    if self.is_cancelled(role) {
                        return Err(ResolveError::Cancelled);
                    }
                    let retried = self
                        .run_yt_dlp_download(key, &cache_dir, &stem, role, false, None)
                        .await?;
                    return Ok(retried.to_string_lossy().into_owned());
                }
                Err(ResolveError::ProcessFailed { code, stderr })
            }
            Err(err) => Err(err),
        }
    }

    async fn run_yt_dlp_download(
        &self,
        key: &str,
        cache_dir: &Path,
        stem: &str,
        role: ResolveRole,
        fast_nojs: bool,
        cookies_path: Option<&Path>,
    ) -> Result<PathBuf, ResolveError> {
        let binary = self.yt_dlp_binary();
        let target_url = video_target_url(key);
        let nonce = self.inner.temp_file_nonce.fetch_add(1, Ordering::Relaxed);
        let temp_prefix = format!("{stem}.dl_{nonce}");
        let output_template = cache_dir.join(format!("{temp_prefix}.%(ext)s"));

        let mut temp_cleanup = TempDownloadCleanup {
            dir: cache_dir.to_path_buf(),
            prefix: format!("{temp_prefix}."),
            armed: true,
        };

        tracing::debug!(
            key,
            %binary,
            ?role,
            fast_nojs,
            "Downloading audio via yt-dlp into bounded cache"
        );

        let mut cmd = build_hidden_command(&binary);
        cmd.args(["-4", "--no-config", "--no-part", "--no-mtime"]);
        if let Some(cookies) = cookies_path {
            cmd.arg("--cookies").arg(cookies);
        }
        if fast_nojs {
            cmd.args(["--no-js-runtimes", "--extractor-args", "youtube:skip=hls"]);
        } else {
            apply_yt_dlp_js_runtime(&mut cmd);
            if !key.starts_with("http://") && !key.starts_with("https://") {
                cmd.args(["--extractor-args", "youtube:skip=hls"]);
            }
        }
        // Prefer 256 kbps Premium streams (Opus 774 / AAC 141) first, then highest-quality
        // 48 kHz Opus (itag 251), before falling back to standard M4A/MP3 containers.
        cmd.args([
            "-f",
            "bestaudio[abr>=220]/bestaudio[acodec^=opus]/bestaudio[ext=webm]/bestaudio[ext=m4a]/bestaudio[ext=opus]/bestaudio[ext=mp3]/bestaudio",
            "--no-playlist",
            "--no-warnings",
        ]);
        if cookies_path.is_some() {
            cmd.args(["--print", "sona_fmt:%(format_id)s"]);
        }
        cmd.args(["--print", "after_move:filepath", "-o"])
            .arg(&output_template)
            .arg("--")
            .arg(&target_url);

        let timeout = if fast_nojs {
            FAST_NOJS_DOWNLOAD_TIMEOUT
        } else {
            AUDIO_DOWNLOAD_TIMEOUT
        };

        let child = cmd.spawn().map_err(|err| map_spawn_error(err, &binary))?;
        // `build_hidden_command` sets `.kill_on_drop(true)`, so cancelling `wait_with_output`
        // inside `select!` terminates the superseded `yt-dlp.exe` child process immediately.
        let output = tokio::select! {
            res = tokio::time::timeout(timeout, child.wait_with_output()) => {
                res.map_err(|_| ResolveError::Timeout {
                    video_id: key.to_owned(),
                    seconds: timeout.as_secs(),
                })?
                .map_err(|err| ResolveError::Spawn(err.to_string()))?
            }
            _ = self.wait_cancelled(role) => {
                tracing::debug!(key, ?role, fast_nojs, "Cancelled superseded yt-dlp download");
                return Err(ResolveError::Cancelled);
            }
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(ResolveError::ProcessFailed {
                code: output.status.code(),
                stderr,
            });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        if cookies_path.is_some()
            && let Some(fmt_line) = stdout
                .lines()
                .map(str::trim)
                .find_map(|l| l.strip_prefix("sona_fmt:"))
        {
            let fmt_id = fmt_line.trim();
            let is_premium_stream = matches!(fmt_id, "774" | "141");
            if !is_premium_stream {
                self.inner
                    .account_non_premium
                    .store(true, Ordering::Release);
                tracing::info!(
                    format_id = fmt_id,
                    "Signed-in account returned standard bitrate; enabling sub-second native InnerTube fast path"
                );
            }
        }
        let downloaded_path = stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("sona_fmt:"))
            .next_back()
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| find_existing_cached_audio(cache_dir, &temp_prefix))
            .ok_or_else(|| ResolveError::EmptyUrl {
                video_id: key.to_owned(),
            })?;

        let ext = downloaded_path
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
            .unwrap_or("webm");
        let final_path = cache_dir.join(format!("{stem}.{ext}"));

        if downloaded_path != final_path
            && let Err(rename_err) = tokio::fs::rename(&downloaded_path, &final_path).await
        {
            let _ = tokio::fs::remove_file(&final_path).await;
            tokio::fs::rename(&downloaded_path, &final_path)
                .await
                .map_err(|err| {
                    ResolveError::Spawn(format!(
                        "atomic audio cache rename failed ({rename_err}; retry: {err})"
                    ))
                })?;
        }
        temp_cleanup.armed = false;

        let prune_dir = cache_dir.to_path_buf();
        let keep_path = final_path.clone();
        let (max_files, max_bytes) = self.audio_cache_limits();
        tokio::task::spawn_blocking(move || {
            prune_audio_cache_dir_with_limits(&prune_dir, Some(&keep_path), max_files, max_bytes);
        });

        Ok(final_path)
    }

    /// Fetches a remote playlist's flat metadata entries via `yt-dlp --flat-playlist --dump-json`
    /// (`CREATE_NO_WINDOW` on Windows) — used for SoundCloud sets and playlists.
    pub async fn fetch_flat_playlist_json(
        &self,
        url: &str,
    ) -> Result<Vec<serde_json::Value>, ResolveError> {
        let target = url.trim();
        if target.is_empty() || !is_allowed_remote_media_url(target) {
            return Err(ResolveError::InvalidVideoId);
        }
        self.ensure_tools_if_bootstrapping().await;
        let binary = self.yt_dlp_binary();
        let mut cmd = build_hidden_command(&binary);
        cmd.args([
            "--no-config",
            "--flat-playlist",
            "--dump-json",
            "--no-warnings",
            "--",
        ])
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
        self.ensure_tools_if_bootstrapping().await;
        let binary = self.yt_dlp_binary();
        let search_arg = format!("scsearch1:{trimmed}");
        let mut cmd = build_hidden_command(&binary);
        cmd.args([
            "--no-config",
            "--dump-json",
            "--no-playlist",
            "--no-warnings",
            "--",
        ])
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
        self.ensure_tools_if_bootstrapping().await;
        let binary = self.yt_dlp_binary();
        let target_url = video_target_url(video_id);

        tracing::debug!(video_id, %binary, "Resolving direct audio stream via yt-dlp");

        let mut cmd = build_hidden_command(&binary);
        cmd.args(["-4", "--no-config"]);
        if !video_id.starts_with("http://")
            && !video_id.starts_with("https://")
            && let Some(cookies) = self.active_ytm_cookies_path()
        {
            cmd.arg("--cookies").arg(cookies);
        }
        apply_yt_dlp_js_runtime(&mut cmd);
        cmd.args([
            "-f",
            "bestaudio[abr>=220]/bestaudio[acodec^=opus]/bestaudio[ext=webm]/bestaudio[ext=m4a]/bestaudio",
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

/// Returns `true` only for safe public `https://` SoundCloud URLs (prevents SSRF via `yt-dlp`).
pub fn is_allowed_soundcloud_url(raw: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    host == "soundcloud.com" || host.ends_with(".soundcloud.com")
}

/// Returns `true` only for safe public `https://` YouTube or SoundCloud media URLs.
pub fn is_allowed_remote_media_url(raw: &str) -> bool {
    if is_allowed_soundcloud_url(raw) {
        return true;
    }
    let Ok(parsed) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    host == "youtube.com" || host.ends_with(".youtube.com") || host == "youtu.be"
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

#[derive(Debug, Clone, Copy)]
enum ResolveRole {
    Foreground(u64),
    Prefetch(u64),
}

enum DirectFastError {
    Cancelled,
    NeedsFullYtDlp(String),
    Transient(String),
}

/// Candidate direct audio stream parsed from an InnerTube `streamingData.adaptiveFormats` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectAudioCandidate {
    pub itag: u64,
    pub url: String,
    pub ext: &'static str,
    pub bitrate: u64,
    pub content_length: Option<u64>,
    pub is_opus: bool,
}

/// Extracts YouTube's `visitorData` token (`"Cgt..."`, `"Cgs..."`, etc.) from a `sw.js_data` payload.
pub fn extract_visitor_data(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = raw[search_from..].find("\"Cg") {
        let start = search_from + rel + 1; // points to 'C'
        if let Some(end_rel) = raw[start..].find('"') {
            let token = &raw[start..start + end_rel];
            if token.len() >= 16
                && token.len() <= 1024
                && token.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'%' | b'=' | b'.')
                })
            {
                return Some(token.to_owned());
            }
            search_from = start + end_rel + 1;
        } else {
            break;
        }
        if search_from >= bytes.len() {
            break;
        }
    }
    None
}

/// Filters and ranks direct audio streams from an InnerTube `adaptiveFormats` array:
/// prefers Opus (`itag 251` 48 kHz WebM / `itag 774`) over AAC (`itag 140` M4A), highest bitrate first.
pub fn select_best_direct_audio_formats(
    formats: &[serde_json::Value],
) -> Vec<DirectAudioCandidate> {
    let mut out = Vec::new();
    for fmt in formats {
        let Some(mime) = fmt.get("mimeType").and_then(|v| v.as_str()) else {
            continue;
        };
        if !mime.starts_with("audio/") {
            continue;
        }
        let Some(url) = fmt
            .get("url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        else {
            continue;
        };
        let itag = fmt.get("itag").and_then(|v| v.as_u64()).unwrap_or(0);
        let bitrate = fmt
            .get("averageBitrate")
            .or_else(|| fmt.get("bitrate"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let content_length = fmt.get("contentLength").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
        });
        let lower_mime = mime.to_ascii_lowercase();
        let is_opus = lower_mime.contains("opus");
        let ext = if lower_mime.starts_with("audio/webm") {
            "webm"
        } else if lower_mime.starts_with("audio/mp4") {
            "m4a"
        } else if lower_mime.starts_with("audio/ogg") {
            "ogg"
        } else if is_opus {
            "webm"
        } else {
            "m4a"
        };
        out.push(DirectAudioCandidate {
            itag,
            url: url.to_owned(),
            ext,
            bitrate,
            content_length,
            is_opus,
        });
    }
    out.sort_by(|a, b| {
        b.is_opus
            .cmp(&a.is_opus)
            .then_with(|| b.bitrate.cmp(&a.bitrate))
    });
    out
}

/// Validates that the leading bytes of a downloaded stream look like an audio container
/// (WebM/Matroska EBML, MP4/M4A `ftyp`, Ogg, FLAC, MP3/ID3, or ADTS AAC) rather than an HTML
/// error/consent page.
fn is_plausible_audio_header(head: &[u8]) -> bool {
    if head.len() < 4 {
        return false;
    }
    // Matroska / WebM EBML header (`0x1A 0x45 0xDF 0xA3`)
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return true;
    }
    // ISO BMFF / M4A / MP4 (`xxxx ftyp` or `xxxx styp` or `xxxx moof`)
    if head.len() >= 8 && matches!(&head[4..8], b"ftyp" | b"styp" | b"moof" | b"sidx" | b"free") {
        return true;
    }
    // Ogg / FLAC / ID3 / RIFF
    if head.starts_with(b"OggS")
        || head.starts_with(b"fLaC")
        || head.starts_with(b"ID3")
        || head.starts_with(b"RIFF")
    {
        return true;
    }
    // MPEG / ADTS frame sync (`0xFF 0xE0` mask)
    if head[0] == 0xFF && (head[1] & 0xE0) == 0xE0 {
        return true;
    }
    // Reject obvious HTML / JSON / plain-text responses
    let trimmed = head
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(16)
        .collect::<Vec<_>>();
    !(trimmed.starts_with(b"<") || trimmed.starts_with(b"{"))
}

/// Clean up any partial/temp download files if a download task is cancelled or fails mid-flight.
struct TempDownloadCleanup {
    dir: PathBuf,
    prefix: String,
    armed: bool,
}

impl Drop for TempDownloadCleanup {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str()
                    && name.starts_with(&self.prefix)
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

fn source_cache_key(source: &TrackSource) -> Option<&str> {
    match source {
        TrackSource::YouTubeMusic { video_id } => Some(video_id.as_str()),
        TrackSource::SoundCloud { url } => Some(url.as_str()),
        TrackSource::LocalFile { .. } => None,
    }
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

/// Refreshes a cached file's modification timestamp on cache hit so disk eviction follows true
/// LRU instead of FIFO (keeps frequently played favorite tracks warm).
fn touch_file_mtime(path: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn is_temp_audio_cache_entry(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("part")
        || path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains(".dl_"))
}

pub fn measure_audio_cache_dir(dir: &Path) -> AudioCacheStats {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return AudioCacheStats::default();
    };
    let mut stats = AudioCacheStats::default();
    for entry in entries.flatten() {
        let path = entry.path();
        if is_temp_audio_cache_entry(&path) {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            stats.file_count += 1;
            stats.total_bytes = stats.total_bytes.saturating_add(meta.len());
        }
    }
    stats
}

pub fn clear_audio_cache_dir(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if is_temp_audio_cache_entry(&path) {
            continue;
        }
        if path.is_file() && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn prune_audio_cache_dir_with_limits(
    dir: &Path,
    keep: Option<&Path>,
    max_files: usize,
    max_bytes: u64,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        if is_temp_audio_cache_entry(&path) {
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

    if files.len() <= max_files && total_bytes <= max_bytes {
        return;
    }

    files.sort_by_key(|(_, _, modified)| *modified);
    let mut remaining_files = files.len();
    for (path, len, _) in files {
        if remaining_files <= max_files && total_bytes <= max_bytes {
            break;
        }
        if keep.is_some_and(|k| path == k) {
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

/// Directory storing Sona-managed runtime helper binaries (`%APPDATA%\Sona\bin\`).
pub fn managed_bin_dir() -> PathBuf {
    SonaPaths::default_root()
        .map(|p| p.bin_dir())
        .unwrap_or_else(|| std::env::temp_dir().join("sona-bin"))
}

fn managed_yt_dlp_path() -> PathBuf {
    managed_bin_dir().join(YT_DLP_EXE_NAME)
}

fn managed_qjs_path() -> PathBuf {
    managed_bin_dir().join(QJS_EXE_NAME)
}

fn sibling_exe_path(file_name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let candidate = exe.parent()?.join(file_name);
    is_nonempty_binary(&candidate).then_some(candidate)
}

fn is_nonempty_binary(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() >= 64 * 1024)
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    let candidates: Vec<String> = {
        #[cfg(target_os = "windows")]
        {
            if name.contains('.') {
                vec![name.to_owned()]
            } else {
                vec![format!("{name}.exe"), name.to_owned()]
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            vec![name.to_owned()]
        }
    };

    for dir in std::env::split_paths(&path_env) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for file in &candidates {
            let full = dir.join(file);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

/// Discovers an existing `yt-dlp` binary without relying exclusively on system `PATH`:
/// 1. Adjacent to `sona.exe`
/// 2. Managed `%APPDATA%\Sona\bin\yt-dlp.exe`
/// 3. System `PATH`
pub fn discover_yt_dlp_binary() -> Option<PathBuf> {
    if let Some(p) = sibling_exe_path(YT_DLP_EXE_NAME) {
        return Some(p);
    }
    let managed = managed_yt_dlp_path();
    if is_nonempty_binary(&managed) {
        return Some(managed);
    }
    find_in_path("yt-dlp")
}

/// Discovers a JavaScript runtime supported by `yt-dlp --js-runtimes` for solving YouTube's
/// `n`-challenge (`deno`, `node`, `quickjs`, or `bun`).
pub fn detect_js_runtime() -> Option<(&'static str, PathBuf)> {
    #[cfg(target_os = "windows")]
    const DENO_EXE: &str = "deno.exe";
    #[cfg(not(target_os = "windows"))]
    const DENO_EXE: &str = "deno";

    if let Some(p) = sibling_exe_path(DENO_EXE)
        .or_else(|| {
            let m = managed_bin_dir().join(DENO_EXE);
            is_nonempty_binary(&m).then_some(m)
        })
        .or_else(|| find_in_path("deno"))
    {
        return Some(("deno", p));
    }

    if let Some(p) = find_in_path("node") {
        return Some(("node", p));
    }

    if let Some(p) = sibling_exe_path(QJS_EXE_NAME)
        .or_else(|| {
            let m = managed_qjs_path();
            is_nonempty_binary(&m).then_some(m)
        })
        .or_else(|| find_in_path("qjs"))
    {
        return Some(("quickjs", p));
    }

    if let Some(p) = find_in_path("bun") {
        return Some(("bun", p));
    }

    None
}

fn apply_yt_dlp_js_runtime(cmd: &mut Command) {
    if let Some((runtime, path)) = detect_js_runtime() {
        cmd.args(["--js-runtimes", &format!("{runtime}:{}", path.display())]);
    }
}

#[cfg(target_os = "windows")]
async fn download_managed_yt_dlp() -> Result<PathBuf, ResolveError> {
    const YT_DLP_SHA256_URL: &str =
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
    let dest = managed_yt_dlp_path();
    tracing::info!(
        url = YT_DLP_DOWNLOAD_URL,
        dest = %dest.display(),
        "Downloading managed yt-dlp.exe for zero-config playback"
    );
    let expected_sha = fetch_expected_sha256(YT_DLP_SHA256_URL, "yt-dlp.exe")
        .await
        .map_err(ResolveError::Spawn)?;
    download_binary_atomic(
        YT_DLP_DOWNLOAD_URL,
        &dest,
        1024 * 1024,
        Some(expected_sha.as_str()),
    )
    .await
    .map_err(ResolveError::Spawn)?;
    Ok(dest)
}

#[cfg(target_os = "windows")]
async fn fetch_expected_sha256(sums_url: &str, asset_name: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("sona-desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("failed to build checksum HTTP client: {e}"))?;
    let resp = client
        .get(sums_url)
        .send()
        .await
        .map_err(|e| format!("failed downloading checksums ({sums_url}): {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "checksum request returned HTTP {} ({sums_url})",
            resp.status()
        ));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("failed reading checksum manifest: {e}"))?;
    crate::updater::parse_sha256_for_asset(&text, asset_name)
        .ok_or_else(|| format!("SHA2-256SUMS did not list {asset_name}"))
}

#[cfg(not(target_os = "windows"))]
async fn download_managed_yt_dlp() -> Result<PathBuf, ResolveError> {
    Err(ResolveError::YtDlpNotFound {
        binary: "yt-dlp".to_owned(),
    })
}

#[cfg(target_os = "windows")]
async fn download_managed_qjs() -> Result<PathBuf, ResolveError> {
    let dest = managed_qjs_path();
    tracing::info!(
        url = QJS_DOWNLOAD_URL,
        dest = %dest.display(),
        "Downloading managed QuickJS runtime (qjs.exe) for YouTube JS challenge support"
    );
    download_binary_atomic(QJS_DOWNLOAD_URL, &dest, 200 * 1024, None)
        .await
        .map_err(ResolveError::Spawn)?;
    Ok(dest)
}

#[cfg(not(target_os = "windows"))]
async fn download_managed_qjs() -> Result<PathBuf, ResolveError> {
    Err(ResolveError::Spawn(
        "Automatic QuickJS bootstrap is only supported on Windows.".to_owned(),
    ))
}

#[cfg(target_os = "windows")]
async fn download_binary_atomic(
    url: &str,
    dest: &Path,
    min_bytes: u64,
    expected_sha256: Option<&str>,
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }

    let client = reqwest::Client::builder()
        .user_agent(concat!("sona-desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| format!("failed to build download HTTP client: {e}"))?;

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("download request failed ({url}): {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("download returned HTTP {} ({url})", resp.status()));
    }
    let expected_len = resp.content_length().unwrap_or(0);

    let part_path = dest.with_extension("exe.part");
    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|e| format!("failed to create temp file {}: {e}", part_path.display()))?;

    let mut written: u64 = 0;

    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        let _ = std::fs::remove_file(&part_path);
        format!("download stream interrupted: {e}")
    })? {
        file.write_all(&chunk).await.map_err(|e| {
            let _ = std::fs::remove_file(&part_path);
            format!("failed writing temp file: {e}")
        })?;
        written = written.saturating_add(chunk.len() as u64);
    }

    file.flush()
        .await
        .map_err(|e| format!("failed flushing temp file: {e}"))?;
    drop(file);

    if expected_len > 0 && written != expected_len {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(format!(
            "truncated binary download ({written} of {expected_len} bytes)"
        ));
    }

    if let Err(err) = crate::updater::validate_windows_pe_file(&part_path, min_bytes) {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(err.to_string());
    }

    if let Some(expected) = expected_sha256 {
        let part_clone = part_path.clone();
        let actual = tokio::task::spawn_blocking(move || crate::updater::sha256_file(&part_clone))
            .await
            .map_err(|e| format!("SHA-256 worker panicked: {e}"))?
            .map_err(|e| e.to_string())?;
        if actual != expected {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(format!(
                "SHA-256 mismatch for downloaded binary (expected {expected}, got {actual})"
            ));
        }
    }

    if let Err(rename_err) = tokio::fs::rename(&part_path, dest).await {
        // On Windows, a running yt-dlp.exe cannot be deleted directly, but it CAN be renamed to
        // `.old` so the newly downloaded binary can take its place immediately without downtime.
        let old_path = PathBuf::from(format!("{}.old", dest.display()));
        let _ = tokio::fs::remove_file(&old_path).await;
        if dest.exists() && tokio::fs::rename(dest, &old_path).await.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        tokio::fs::rename(&part_path, dest).await.map_err(|e| {
            let _ = std::fs::remove_file(&part_path);
            format!(
                "failed moving {} into place (first error: {rename_err}; second: {e})",
                dest.display()
            )
        })?;
    }

    tracing::info!(
        path = %dest.display(),
        bytes = written,
        "Installed managed runtime helper binary"
    );
    Ok(())
}

/// Compares dot-separated date/numeric `yt-dlp` version strings (e.g. `"2026.12.20"` vs `"2026.11.05"`,
/// or `"2026.12.20.1"` vs `"2026.12.20"`). Returns `true` strictly when `latest > current`.
pub fn is_newer_yt_dlp_version(current: &str, latest: &str) -> bool {
    let parse_parts = |raw: &str| -> Vec<u64> {
        raw.trim()
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let cur = parse_parts(current);
    let lat = parse_parts(latest);
    if cur.is_empty() || lat.is_empty() {
        return false;
    }
    let len = cur.len().max(lat.len());
    for i in 0..len {
        let c = *cur.get(i).unwrap_or(&0);
        let l = *lat.get(i).unwrap_or(&0);
        if l != c {
            return l > c;
        }
    }
    false
}

/// Returns `true` when `yt-dlp` stderr matches typical YouTube extractor breakage patterns
/// that are resolved by updating `yt-dlp` to the latest release.
pub fn is_yt_dlp_extractor_breakage(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "unable to extract",
        "signature extraction failed",
        "nsig extraction failed",
        "n challenge",
        "http error 403",
        "requested format is not available",
        "only images are available",
        "sabr",
        "po token",
        "failed to extract any player response",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

fn yt_dlp_last_check_marker_path() -> PathBuf {
    managed_bin_dir().join(".yt_dlp_last_check")
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn yt_dlp_check_is_due(interval_secs: u64) -> bool {
    let marker = yt_dlp_last_check_marker_path();
    let Ok(raw) = std::fs::read_to_string(&marker) else {
        return true;
    };
    let Ok(last) = raw.trim().parse::<u64>() else {
        return true;
    };
    now_unix_secs().saturating_sub(last) >= interval_secs
}

fn write_yt_dlp_last_check_now() {
    let marker = yt_dlp_last_check_marker_path();
    if let Some(parent) = marker.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(marker, now_unix_secs().to_string());
}

async fn fetch_latest_yt_dlp_tag() -> Result<String, ResolveError> {
    #[derive(serde::Deserialize)]
    struct LatestRelease {
        tag_name: String,
    }

    let client = reqwest::Client::builder()
        .user_agent(format!("sona-desktop/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| ResolveError::Spawn(format!("HTTP client init failed: {e}")))?;

    let resp = client
        .get(YT_DLP_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| ResolveError::Spawn(format!("yt-dlp release check failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(ResolveError::Spawn(format!(
            "yt-dlp release check returned HTTP {}",
            resp.status()
        )));
    }

    let body = resp
        .text()
        .await
        .map_err(|e| ResolveError::Spawn(format!("yt-dlp release body read failed: {e}")))?;
    let parsed: LatestRelease = serde_json::from_str(&body)
        .map_err(|e| ResolveError::Spawn(format!("yt-dlp release JSON parse failed: {e}")))?;

    let clean = parsed.tag_name.trim().trim_start_matches(['v', 'V']);
    if clean.is_empty() {
        return Err(ResolveError::Spawn(
            "yt-dlp release returned empty tag".to_owned(),
        ));
    }
    Ok(clean.to_owned())
}
