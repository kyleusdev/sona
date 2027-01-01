use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lru::LruCache;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::storage::image_cache::fnv1a_64;
pub use crate::ytm::lyrics_parser::{
    LyricLine, LyricWord, LyricsMetadata, LyricsSource, ParsedLrc, parse_lrc_document,
    parse_lrc_shifted, parse_timestamp_ms,
};
pub use crate::ytm::lyrics_sync::{
    LyricsSyncEngine, LyricsSyncSnapshot, MAX_USER_OFFSET_MS, MIN_USER_OFFSET_MS, OFFSET_STEP_MS,
    WordHighlightState,
};

const LRCLIB_GET_URL: &str = "https://lrclib.net/api/get";
const LRCLIB_SEARCH_URL: &str = "https://lrclib.net/api/search";
const LRCLIB_USER_AGENT: &str = concat!(
    "sona-desktop/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/kyleusdev/sona)"
);

/// Maximum number of parsed lyrics kept in RAM (LRU-evicted).
pub const DEFAULT_LYRICS_RAM_CAPACITY: usize = 64;

/// Maximum local `.lrc` file size accepted (2 MiB) to guard against accidental huge binary files.
const MAX_LOCAL_LRC_BYTES: usize = 2 * 1024 * 1024;

/// Disk cache schema version. Entries written before v3 used unverified LRCLIB fuzzy search and
/// are refreshed once automatically through Musixmatch + strict verification (while user-loaded
/// and local sidecar `.lrc` files are always preserved).
pub const CURRENT_LYRICS_CACHE_VERSION: u8 = 3;

/// High-level synchronization capability classification displayed in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsSyncMode {
    /// Enhanced LRC with real word-level timestamps.
    WordSynced,
    /// Standard LRC with line-level timestamps.
    LineSynced,
    /// Plain unsynchronized lyrics text.
    Unsynced,
    /// Instrumental track (no vocals).
    Instrumental,
    /// No lyrics available.
    NotFound,
}

impl LyricsSyncMode {
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::WordSynced => "Караоке · по словам",
            Self::LineSynced => "Синхронизированный текст",
            Self::Unsynced => "Без синхронизации",
            Self::Instrumental => "Инструментальный трек",
            Self::NotFound => "Текст не найден",
        }
    }

    pub fn is_synced(self) -> bool {
        matches!(self, Self::WordSynced | Self::LineSynced)
    }
}

/// Cached lyrics payload for a track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum LyricsData {
    Synced(Vec<LyricLine>),
    Plain(Vec<String>),
    Instrumental,
    NotFound,
}

impl LyricsData {
    /// Returns `true` when real Enhanced LRC word timestamps exist on at least one line.
    pub fn has_word_sync(&self) -> bool {
        matches!(self, Self::Synced(lines) if lines.iter().any(LyricLine::has_word_sync))
    }

    /// Returns the explicit synchronization mode so UI always distinguishes synced vs plain lyrics.
    pub fn sync_mode(&self) -> LyricsSyncMode {
        match self {
            Self::Synced(lines) if lines.iter().any(LyricLine::has_word_sync) => {
                LyricsSyncMode::WordSynced
            }
            Self::Synced(lines) if !lines.is_empty() => LyricsSyncMode::LineSynced,
            Self::Synced(_) | Self::NotFound => LyricsSyncMode::NotFound,
            Self::Plain(_) => LyricsSyncMode::Unsynced,
            Self::Instrumental => LyricsSyncMode::Instrumental,
        }
    }

    /// Evaluates active line, active word, and progress strictly from real playback `position`.
    pub fn evaluate(
        &self,
        position: Duration,
        lrc_offset_ms: i64,
        user_offset_ms: i64,
        playback_speed: f32,
        track_duration: Option<Duration>,
    ) -> LyricsSyncSnapshot {
        let Self::Synced(lines) = self else {
            return LyricsSyncSnapshot {
                effective_ms: position.as_millis() as i64,
                playback_speed,
                ..Default::default()
            };
        };
        LyricsSyncEngine::evaluate(
            lines,
            position,
            lrc_offset_ms,
            user_offset_ms,
            playback_speed,
            track_duration,
        )
    }

    /// Returns the index of the currently active synced lyric line at `position` (zero extra offset).
    pub fn active_line_index(&self, position: Duration) -> Option<usize> {
        self.evaluate(position, 0, 0, 1.0, None).active_line
    }
}

/// Complete cached lyrics record pairing parsed payload with LRC offset, manual user offset,
/// and provenance (`Musixmatch`, `LRCLIB`, local sidecar `.lrc`, or user-loaded `.lrc`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricsEntry {
    pub data: LyricsData,
    #[serde(default)]
    pub lrc_offset_ms: i64,
    #[serde(default)]
    pub user_offset_ms: i64,
    #[serde(default)]
    pub source: LyricsSource,
    #[serde(default)]
    pub schema_version: u8,
}

impl LyricsEntry {
    pub fn from_data(data: LyricsData, source: LyricsSource) -> Self {
        Self {
            data,
            lrc_offset_ms: 0,
            user_offset_ms: 0,
            source,
            schema_version: CURRENT_LYRICS_CACHE_VERSION,
        }
    }

    pub fn from_parsed_lrc(doc: ParsedLrc, source: LyricsSource) -> Option<Self> {
        if !doc.lines.is_empty() {
            return Some(Self {
                data: LyricsData::Synced(doc.lines),
                lrc_offset_ms: doc.metadata.lrc_offset_ms,
                user_offset_ms: 0,
                source,
                schema_version: CURRENT_LYRICS_CACHE_VERSION,
            });
        }
        if doc.plain_lines.iter().any(|l| !l.trim().is_empty()) {
            return Some(Self {
                data: LyricsData::Plain(doc.plain_lines),
                lrc_offset_ms: 0,
                user_offset_ms: 0,
                source,
                schema_version: CURRENT_LYRICS_CACHE_VERSION,
            });
        }
        None
    }

    pub fn sync_mode(&self) -> LyricsSyncMode {
        self.data.sync_mode()
    }

    pub fn total_offset_ms(&self) -> i64 {
        self.lrc_offset_ms.saturating_add(self.user_offset_ms)
    }

    pub fn evaluate(
        &self,
        position: Duration,
        playback_speed: f32,
        track_duration: Option<Duration>,
    ) -> LyricsSyncSnapshot {
        self.data.evaluate(
            position,
            self.lrc_offset_ms,
            self.user_offset_ms,
            playback_speed,
            track_duration,
        )
    }
}

/// Backwards-compatible disk serialization envelope so legacy V1 `LyricsData` cache files load cleanly.
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum CachedLyricsDisk {
    V2(LyricsEntry),
    V1(LyricsData),
}

impl CachedLyricsDisk {
    fn into_entry(self) -> LyricsEntry {
        match self {
            Self::V2(entry) => entry,
            Self::V1(data) => LyricsEntry::from_data(data, LyricsSource::LrcLib),
        }
    }
}

/// Bounded two-tier lyrics cache:
/// - **L1 (RAM):** `LruCache<String, LyricsEntry>` capped at `capacity` entries (default 64).
/// - **L2 (Disk):** `%APPDATA%\Sona\cache\lyrics\{hash}.json` (read/written off the UI thread).
#[derive(Debug)]
pub struct LyricsCache {
    memory: LruCache<String, LyricsEntry>,
    disk_dir: Option<PathBuf>,
}

impl LyricsCache {
    pub fn new(disk_dir: Option<PathBuf>, capacity: usize) -> Self {
        if let Some(ref dir) = disk_dir {
            let _ = std::fs::create_dir_all(dir);
        }
        let cap = NonZeroUsize::new(capacity.max(8)).unwrap_or(NonZeroUsize::MIN);
        Self {
            memory: LruCache::new(cap),
            disk_dir,
        }
    }

    pub fn peek(&self, track_id: &str) -> Option<&LyricsData> {
        self.memory.peek(track_id).map(|e| &e.data)
    }

    pub fn peek_entry(&self, track_id: &str) -> Option<&LyricsEntry> {
        self.memory.peek(track_id)
    }

    pub fn peek_entry_mut(&mut self, track_id: &str) -> Option<&mut LyricsEntry> {
        self.memory.peek_mut(track_id)
    }

    pub fn contains(&self, track_id: &str) -> bool {
        self.memory.contains(track_id)
    }

    pub fn len(&self) -> usize {
        self.memory.len()
    }

    pub fn is_empty(&self) -> bool {
        self.memory.is_empty()
    }

    pub fn insert(&mut self, track_id: String, data: LyricsData) {
        self.memory
            .put(track_id, LyricsEntry::from_data(data, LyricsSource::LrcLib));
    }

    pub fn insert_entry(&mut self, track_id: String, entry: LyricsEntry) {
        self.memory.put(track_id, entry);
    }

    /// Updates the manual offset for `track_id` in RAM and persists it asynchronously to disk cache.
    pub fn set_user_offset(&mut self, track_id: &str, offset_ms: i64) -> Option<i64> {
        let clamped = LyricsSyncEngine::clamp_offset_ms(offset_ms);
        let entry = self.memory.peek_mut(track_id)?;
        entry.user_offset_ms = clamped;
        let cloned = entry.clone();
        if let Some(path) = self.disk_path_for(track_id) {
            tokio::spawn(async move {
                persist_entry_to_disk(&path, &cloned).await;
            });
        }
        Some(clamped)
    }

    pub fn remove(&mut self, track_id: &str) {
        self.memory.pop(track_id);
        if let Some(path) = self.disk_path_for(track_id) {
            tokio::spawn(async move {
                let _ = tokio::fs::remove_file(path).await;
            });
        }
    }

    pub fn disk_dir(&self) -> Option<PathBuf> {
        self.disk_dir.clone()
    }

    pub fn disk_path_for(&self, track_id: &str) -> Option<PathBuf> {
        let dir = self.disk_dir.as_ref()?;
        Some(disk_path_in_dir(dir, track_id))
    }
}

pub fn disk_path_in_dir(dir: &Path, track_id: &str) -> PathBuf {
    dir.join(format!("{:016x}.json", fnv1a_64(track_id.as_bytes())))
}

async fn persist_entry_to_disk(path: &Path, entry: &LyricsEntry) {
    if let Ok(json) = serde_json::to_vec(entry) {
        let tmp = path.with_extension("json.tmp");
        if tokio::fs::write(&tmp, &json).await.is_ok()
            && tokio::fs::rename(&tmp, path).await.is_err()
        {
            let _ = tokio::fs::remove_file(path).await;
            let _ = tokio::fs::rename(&tmp, path).await;
        }
    }
}

/// Reads and parses a user-selected local `.lrc` (or plain `.txt`) file off-thread and caches
/// it atomically as the active lyrics for `track_id`.
pub async fn load_local_lrc_file(
    path: PathBuf,
    disk_dir: Option<PathBuf>,
    track_id: String,
) -> Result<LyricsEntry, String> {
    let trimmed_path = path.to_string_lossy().trim().trim_matches('"').to_owned();
    let normalized = PathBuf::from(&trimmed_path);

    let meta = tokio::fs::metadata(&normalized)
        .await
        .map_err(|e| format!("Не удалось открыть файл {}: {e}", normalized.display()))?;
    if !meta.is_file() {
        return Err(format!("Путь не является файлом: {}", normalized.display()));
    }
    if meta.len() as usize > MAX_LOCAL_LRC_BYTES {
        return Err("Файл слишком большой для текста песни (макс. 2 МБ)".to_owned());
    }

    let bytes = tokio::fs::read(&normalized)
        .await
        .map_err(|e| format!("Ошибка чтения файла: {e}"))?;
    let content = decode_text_lossy(&bytes);
    let file_name = normalized
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("local.lrc")
        .to_owned();

    let parsed = parse_lrc_document(&content);
    let entry = LyricsEntry::from_parsed_lrc(parsed, LyricsSource::UserFile(file_name))
        .ok_or_else(|| "Файл не содержит текста песни".to_owned())?;

    if let Some(dir) = disk_dir {
        let cache_path = disk_path_in_dir(&dir, &track_id);
        persist_entry_to_disk(&cache_path, &entry).await;
    }

    Ok(entry)
}

/// Discovers and parses a sibling `.lrc` file next to a local audio track (e.g. `track.flac` -> `track.lrc`).
async fn try_load_sidecar_lrc(local_audio_path: &Path) -> Option<LyricsEntry> {
    let lrc_path = local_audio_path.with_extension("lrc");
    let meta = tokio::fs::metadata(&lrc_path).await.ok()?;
    if !meta.is_file() || meta.len() as usize > MAX_LOCAL_LRC_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(&lrc_path).await.ok()?;
    let content = decode_text_lossy(&bytes);
    let parsed = parse_lrc_document(&content);
    let name = lrc_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sidecar.lrc")
        .to_owned();
    LyricsEntry::from_parsed_lrc(parsed, LyricsSource::LocalSidecar(name))
}

fn decode_text_lossy(bytes: &[u8]) -> String {
    // Handle UTF-16 LE / BE BOM gracefully for Windows-created LRC files.
    if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Checks local sidecar `.lrc`, then verified on-disk cache, then **Musixmatch** (word-level
/// RichSync -> line-level LRC subtitles -> plain), and finally **LRCLIB** with strict
/// artist + title + duration verification so wrong songs are never displayed.
#[allow(clippy::too_many_arguments)]
pub async fn fetch_or_load_lyrics_entry(
    disk_dir: Option<PathBuf>,
    track_id: String,
    artist: String,
    title: String,
    album: Option<String>,
    duration_secs: Option<u64>,
    local_audio_path: Option<PathBuf>,
    force_refresh: bool,
) -> Result<LyricsEntry, String> {
    let disk_path = disk_dir.as_deref().map(|d| disk_path_in_dir(d, &track_id));

    // 1. Check disk cache first unless forcing a refresh. Always preserve user-imported & local
    // sidecar .lrc files; automatically re-validate legacy (< v3) unverified LRCLIB cache entries.
    if !force_refresh
        && let Some(ref path) = disk_path
        && let Ok(bytes) = tokio::fs::read(path).await
        && let Ok(cached) = serde_json::from_slice::<CachedLyricsDisk>(&bytes)
    {
        let entry = cached.into_entry();
        let is_user_local = matches!(
            entry.source,
            LyricsSource::UserFile(_) | LyricsSource::LocalSidecar(_)
        );
        let is_verified = entry.schema_version >= CURRENT_LYRICS_CACHE_VERSION;
        if !matches!(entry.data, LyricsData::NotFound) && (is_user_local || is_verified) {
            return Ok(entry);
        }
    }

    // 2. For local audio files, check for a sibling `.lrc` sidecar file before touching the network.
    if let Some(ref audio_path) = local_audio_path
        && let Some(sidecar) = try_load_sidecar_lrc(audio_path).await
    {
        if let Some(ref path) = disk_path {
            persist_entry_to_disk(path, &sidecar).await;
        }
        return Ok(sidecar);
    }

    // 3. Primary remote provider: Musixmatch (RichSync word karaoke -> Subtitles LRC -> Plain),
    // strictly verified against track title, artist credits, and duration.
    let mut best_plain: Option<LyricsEntry> = None;
    match crate::ytm::musixmatch::fetch_lyrics_entry(
        disk_dir.as_deref(),
        &artist,
        &title,
        duration_secs,
    )
    .await
    {
        Ok(Some(entry)) => {
            if entry.sync_mode().is_synced() || matches!(entry.data, LyricsData::Instrumental) {
                if let Some(ref path) = disk_path {
                    persist_entry_to_disk(path, &entry).await;
                }
                return Ok(entry);
            }
            best_plain = Some(entry);
        }
        Ok(None) => {}
        Err(err) => {
            tracing::debug!(error = %err, "Musixmatch lookup unavailable; falling back to LRCLIB");
        }
    }

    // 4. Fallback provider: LRCLIB with identical strict artist + title + duration verification.
    let lrc_entry = match fetch_lyrics_entry(artist, title, album, duration_secs).await {
        Ok(entry) => entry,
        Err(err) => {
            if let Some(plain) = best_plain {
                if let Some(ref path) = disk_path {
                    persist_entry_to_disk(path, &plain).await;
                }
                return Ok(plain);
            }
            return Err(err);
        }
    };

    let chosen = if lrc_entry.sync_mode().is_synced()
        || matches!(lrc_entry.data, LyricsData::Instrumental)
    {
        lrc_entry
    } else if let Some(mxm_plain) = best_plain {
        mxm_plain
    } else {
        lrc_entry
    };

    // Cache successful matches on disk (avoid permanently caching transient NotFound results).
    if !matches!(chosen.data, LyricsData::NotFound)
        && let Some(ref path) = disk_path
    {
        persist_entry_to_disk(path, &chosen).await;
    }

    Ok(chosen)
}

/// Legacy compatibility wrapper returning `LyricsData`.
pub async fn fetch_or_load_lyrics(
    disk_dir: Option<PathBuf>,
    track_id: String,
    artist: String,
    title: String,
    album: Option<String>,
    duration_secs: Option<u64>,
    force_refresh: bool,
) -> Result<LyricsData, String> {
    fetch_or_load_lyrics_entry(
        disk_dir,
        track_id,
        artist,
        title,
        album,
        duration_secs,
        None,
        force_refresh,
    )
    .await
    .map(|e| e.data)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibRecord {
    #[serde(default)]
    track_name: Option<String>,
    #[serde(default)]
    artist_name: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    synced_lyrics: Option<String>,
}

/// Fetches synced (or fallback plain) lyrics asynchronously from the keyless LRCLIB API.
pub async fn fetch_lyrics(
    artist: String,
    title: String,
    album: Option<String>,
    duration_secs: Option<u64>,
) -> Result<LyricsData, String> {
    fetch_lyrics_entry(artist, title, album, duration_secs)
        .await
        .map(|e| e.data)
}

/// Fetches a full `LyricsEntry` (preserving `[offset:]` metadata and word timestamps) from LRCLIB
/// using cascading exact, cleaned, `"Artist - Title"` split, and scored search fallbacks.
pub async fn fetch_lyrics_entry(
    artist: String,
    title: String,
    album: Option<String>,
    duration_secs: Option<u64>,
) -> Result<LyricsEntry, String> {
    let artist_clean = primary_artist_name(&artist);
    let title_trimmed = title.trim();
    if title_trimmed.is_empty() {
        return Ok(LyricsEntry::from_data(
            LyricsData::NotFound,
            LyricsSource::LrcLib,
        ));
    }
    let album_clean = album
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_owned);

    let http = Client::builder()
        .user_agent(LRCLIB_USER_AGENT)
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut allowed_artists = extract_artist_credits(&artist);
    for feat_artist in extract_featured_artists_from_title(title_trimmed) {
        if !allowed_artists
            .iter()
            .any(|a| a.eq_ignore_ascii_case(&feat_artist))
        {
            allowed_artists.push(feat_artist);
        }
    }
    let cleaned_title = clean_track_title(title_trimmed);
    if let Some((ref split_a, _)) = split_artist_title(&cleaned_title) {
        for credit in extract_artist_credits(split_a) {
            if !allowed_artists
                .iter()
                .any(|a| a.eq_ignore_ascii_case(&credit))
            {
                allowed_artists.push(credit);
            }
        }
    }

    let mut plain_fallback: Option<LyricsEntry> = None;

    // 1. Primary exact lookup with album when available: /api/get
    if album_clean.is_some()
        && let Some(entry) = query_get(
            &http,
            &artist_clean,
            title_trimmed,
            album_clean.as_deref(),
            duration_secs,
            &allowed_artists,
        )
        .await?
    {
        if entry.sync_mode().is_synced() || matches!(entry.data, LyricsData::Instrumental) {
            return Ok(entry);
        }
        plain_fallback.get_or_insert(entry);
    }

    // 2. Exact lookup without album constraint
    if let Some(entry) = query_get(
        &http,
        &artist_clean,
        title_trimmed,
        None,
        duration_secs,
        &allowed_artists,
    )
    .await?
    {
        if entry.sync_mode().is_synced() || matches!(entry.data, LyricsData::Instrumental) {
            return Ok(entry);
        }
        plain_fallback.get_or_insert(entry);
    }

    // 3. Retry /api/get with cleaned YouTube Music title suffixes stripped
    if cleaned_title != title_trimmed
        && let Some(entry) = query_get(
            &http,
            &artist_clean,
            &cleaned_title,
            None,
            duration_secs,
            &allowed_artists,
        )
        .await?
    {
        if entry.sync_mode().is_synced() || matches!(entry.data, LyricsData::Instrumental) {
            return Ok(entry);
        }
        plain_fallback.get_or_insert(entry);
    }

    // 4. Split `"Artist - Title"` inside YouTube video titles when present (e.g. VEVO/Topic uploads)
    if let Some((split_artist, split_title)) = split_artist_title(&cleaned_title) {
        let split_artist_clean = primary_artist_name(&split_artist);
        if !split_artist_clean.is_empty()
            && !split_title.is_empty()
            && let Some(entry) = query_get(
                &http,
                &split_artist_clean,
                &split_title,
                None,
                duration_secs,
                &allowed_artists,
            )
            .await?
        {
            if entry.sync_mode().is_synced() || matches!(entry.data, LyricsData::Instrumental) {
                return Ok(entry);
            }
            plain_fallback.get_or_insert(entry);
        }
    }

    // 5. Fallback strictly-verified search: /api/search?q={artist} {title}
    // Note: we NEVER run an unverified title-only search because LRCLIB returns unrelated tracks
    // with similar words (e.g. matching "tectonic" to "Like sonic").
    let query = if artist_clean.is_empty() {
        cleaned_title.clone()
    } else {
        format!("{artist_clean} {cleaned_title}")
    };
    if let Some(entry) = query_search(
        &http,
        &query,
        &allowed_artists,
        &cleaned_title,
        duration_secs,
    )
    .await?
        && (entry.sync_mode().is_synced() || plain_fallback.is_none())
    {
        return Ok(entry);
    }

    Ok(plain_fallback
        .unwrap_or_else(|| LyricsEntry::from_data(LyricsData::NotFound, LyricsSource::LrcLib)))
}

async fn query_get(
    http: &Client,
    artist: &str,
    title: &str,
    album: Option<&str>,
    duration_secs: Option<u64>,
    allowed_artists: &[String],
) -> Result<Option<LyricsEntry>, String> {
    let mut params: Vec<(&str, String)> = vec![
        ("artist_name", artist.to_owned()),
        ("track_name", title.to_owned()),
    ];
    if let Some(alb) = album {
        params.push(("album_name", alb.to_owned()));
    }
    if let Some(dur) = duration_secs.filter(|&d| d > 0) {
        params.push(("duration", dur.to_string()));
    }

    let url = reqwest::Url::parse_with_params(LRCLIB_GET_URL, &params)
        .map_err(|e| format!("Invalid LRCLIB URL: {e}"))?;

    let resp = http
        .get(url)
        .send()
        .await
        .map_err(|e| format!("LRCLIB request failed: {e}"))?;

    if resp.status().as_u16() == 404 || !resp.status().is_success() {
        return Ok(None);
    }

    let body = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read LRCLIB response: {e}"))?;

    let record: LrcLibRecord =
        serde_json::from_slice(&body).map_err(|e| format!("Invalid LRCLIB response: {e}"))?;

    if let (Some(rec_artist), Some(rec_title)) = (&record.artist_name, &record.track_name) {
        let rec_dur = record
            .duration
            .filter(|d| *d > 0.0)
            .map(|d| d.round() as u64);
        if verify_lyrics_match(
            allowed_artists,
            title,
            duration_secs,
            rec_artist,
            rec_title,
            rec_dur,
        )
        .is_none()
        {
            return Ok(None);
        }
    }

    Ok(record_to_entry(&record))
}

async fn query_search(
    http: &Client,
    query: &str,
    allowed_artists: &[String],
    target_title: &str,
    target_duration: Option<u64>,
) -> Result<Option<LyricsEntry>, String> {
    let url = reqwest::Url::parse_with_params(LRCLIB_SEARCH_URL, &[("q", query)])
        .map_err(|e| format!("Invalid LRCLIB search URL: {e}"))?;

    let resp = http
        .get(url)
        .send()
        .await
        .map_err(|e| format!("LRCLIB search failed: {e}"))?;

    if !resp.status().is_success() {
        return Ok(None);
    }

    let body = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read LRCLIB search response: {e}"))?;

    let records: Vec<LrcLibRecord> = serde_json::from_slice(&body)
        .map_err(|e| format!("Invalid LRCLIB search response: {e}"))?;

    let best = records
        .into_iter()
        .filter_map(|rec| {
            let rec_title = rec.track_name.as_deref()?;
            let rec_artist = rec.artist_name.as_deref().unwrap_or("");
            let rec_dur = rec.duration.filter(|d| *d > 0.0).map(|d| d.round() as u64);
            let match_score = verify_lyrics_match(
                allowed_artists,
                target_title,
                target_duration,
                rec_artist,
                rec_title,
                rec_dur,
            )?;

            let entry = record_to_entry(&rec)?;
            let sync_bonus: i64 = match entry.sync_mode() {
                LyricsSyncMode::WordSynced => 60,
                LyricsSyncMode::LineSynced => 40,
                LyricsSyncMode::Unsynced => 0,
                LyricsSyncMode::Instrumental => 10,
                LyricsSyncMode::NotFound => return None,
            };

            Some((match_score + sync_bonus, entry))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, entry)| entry);

    Ok(best)
}

fn record_to_entry(record: &LrcLibRecord) -> Option<LyricsEntry> {
    if record.instrumental {
        return Some(LyricsEntry::from_data(
            LyricsData::Instrumental,
            LyricsSource::LrcLib,
        ));
    }

    if let Some(ref synced) = record.synced_lyrics {
        let doc = parse_lrc_document(synced);
        if !doc.lines.is_empty() {
            return Some(LyricsEntry {
                data: LyricsData::Synced(doc.lines),
                lrc_offset_ms: doc.metadata.lrc_offset_ms,
                user_offset_ms: 0,
                source: LyricsSource::LrcLib,
                schema_version: CURRENT_LYRICS_CACHE_VERSION,
            });
        }
    }

    if let Some(ref plain) = record.plain_lyrics {
        let lines: Vec<String> = plain.lines().map(str::trim).map(str::to_owned).collect();
        if lines.iter().any(|l| !l.is_empty()) {
            return Some(LyricsEntry::from_data(
                LyricsData::Plain(lines),
                LyricsSource::LrcLib,
            ));
        }
    }

    None
}

/// Parses standard (and enhanced) LRC format into chronologically sorted, offset-shifted lines.
///
/// For dynamic offset adjustment, prefer [`parse_lrc_document`] paired with [`LyricsSyncEngine`].
pub fn parse_lrc(input: &str) -> Vec<LyricLine> {
    parse_lrc_shifted(input)
}

fn primary_artist_name(artist: &str) -> String {
    let trimmed = artist.trim();
    if trimmed.eq_ignore_ascii_case("Unknown Artist") {
        return String::new();
    }
    let without_topic = trimmed
        .strip_suffix(" - Topic")
        .or_else(|| trimmed.strip_suffix(" – Topic"))
        .unwrap_or(trimmed);
    without_topic
        .split([',', '&'])
        .next()
        .unwrap_or(without_topic)
        .trim()
        .to_owned()
}

pub(crate) fn split_artist_title(title: &str) -> Option<(String, String)> {
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = title.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                return Some((l.to_owned(), r.to_owned()));
            }
        }
    }
    None
}

/// Splits a multi-artist credit string (e.g. `"itzice, k1n1ch"` or `"Daft Punk feat. Julian"`)
/// into normalized individual artist names for strict candidate matching.
pub(crate) fn extract_artist_credits(artist: &str) -> Vec<String> {
    let trimmed = artist.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Unknown Artist") {
        return Vec::new();
    }
    let without_topic = trimmed
        .strip_suffix(" - Topic")
        .or_else(|| trimmed.strip_suffix(" – Topic"))
        .unwrap_or(trimmed);

    let mut credits: Vec<String> = Vec::new();
    for raw_part in without_topic.split([',', '&', ';', '·', '/']) {
        let mut part = raw_part.trim();
        for sep in [" feat. ", " ft. ", " feat ", " ft ", " x ", " X "] {
            if let Some((left, right)) = part.split_once(sep) {
                let l = left.trim();
                let r = right.trim();
                if !l.is_empty() && !credits.iter().any(|c| c.eq_ignore_ascii_case(l)) {
                    credits.push(l.to_owned());
                }
                part = r;
            }
        }
        let cleaned = part.trim_end_matches("VEVO").trim();
        if !cleaned.is_empty() && !credits.iter().any(|c| c.eq_ignore_ascii_case(cleaned)) {
            credits.push(cleaned.to_owned());
        }
    }
    credits
}

/// Strictly verifies whether a remote lyrics candidate (from Musixmatch or LRCLIB) genuinely
/// matches the currently playing track.
///
/// Returns `Some(score)` for high-confidence matches and `None` to reject mismatched songs
/// (for instance, preventing `"tectonic"` by `"itzice, k1n1ch"` from matching `"Like sonic"`).
pub fn verify_lyrics_match(
    allowed_artists: &[String],
    target_title: &str,
    target_duration_secs: Option<u64>,
    candidate_artist: &str,
    candidate_title: &str,
    candidate_duration_secs: Option<u64>,
) -> Option<i64> {
    let target_title_clean = clean_track_title(target_title);
    let cand_title_clean = clean_track_title(candidate_title);
    let target_t = normalize_cmp(&target_title_clean);
    let cand_t = normalize_cmp(&cand_title_clean);
    if target_t.is_empty() || cand_t.is_empty() {
        return None;
    }

    // 1. Mandatory Title Match Verification
    let exact_title = cand_t == target_t;
    let title_score: i64 = if exact_title {
        100
    } else {
        let t_words: Vec<&str> = target_t.split_whitespace().collect();
        let c_words: Vec<&str> = cand_t.split_whitespace().collect();
        if t_words.is_empty() || c_words.is_empty() {
            return None;
        }
        let matched_t = t_words.iter().filter(|w| c_words.contains(w)).count();
        let matched_c = c_words.iter().filter(|w| t_words.contains(w)).count();
        let recall = matched_t as f32 / t_words.len() as f32;
        let precision = matched_c as f32 / c_words.len() as f32;

        if t_words.len() == 1 {
            // Single-word titles (e.g. "tectonic") must match that exact whole word and must not
            // match an unrelated multi-word title.
            if matched_t == 1 && c_words.len() <= 3 {
                55
            } else {
                return None;
            }
        } else if recall >= 0.75 && precision >= 0.60 {
            70
        } else {
            return None;
        }
    };

    // 2. Mandatory Artist Match Verification whenever target artist credits are known
    let mut exact_artist = false;
    let artist_score: i64 = if !allowed_artists.is_empty() {
        let cand_credits = extract_artist_credits(candidate_artist);
        let cand_full = normalize_cmp(candidate_artist);
        let mut best_artist: Option<i64> = None;

        for target_a_raw in allowed_artists {
            let target_a = normalize_cmp(target_a_raw);
            if target_a.is_empty() {
                continue;
            }
            if cand_full == target_a {
                exact_artist = true;
                best_artist = Some(best_artist.unwrap_or(0).max(80));
                continue;
            }
            for cand_a_raw in &cand_credits {
                let cand_a = normalize_cmp(cand_a_raw);
                if cand_a.is_empty() {
                    continue;
                }
                if cand_a == target_a {
                    exact_artist = true;
                    best_artist = Some(best_artist.unwrap_or(0).max(75));
                } else {
                    let ta_words: Vec<&str> = target_a.split_whitespace().collect();
                    let ca_words: Vec<&str> = cand_a.split_whitespace().collect();
                    let overlap = ta_words.iter().filter(|w| ca_words.contains(w)).count();
                    if overlap > 0 && (overlap as f32 / ta_words.len().max(1) as f32) >= 0.65 {
                        best_artist = Some(best_artist.unwrap_or(0).max(45));
                    }
                }
            }
        }

        // Strict rejection: never display another artist's lyrics!
        best_artist?
    } else {
        0
    };

    // 3. Duration Deviation Guard (reject wrong remixes / unrelated tracks)
    let duration_score: i64 = match (
        target_duration_secs.filter(|&d| d > 0),
        candidate_duration_secs.filter(|&d| d > 0),
    ) {
        (Some(td), Some(cd)) => {
            let diff = (td as i64 - cd as i64).abs();
            if diff <= 3 {
                45
            } else if diff <= 8 {
                25
            } else if diff <= 15 {
                5
            } else if diff <= 22 && exact_title && exact_artist {
                -15
            } else {
                return None;
            }
        }
        _ => 0,
    };

    Some(title_score + artist_score + duration_score)
}

/// Extracts featured artists from parenthesized/bracketed title clauses like `(feat. Daft Punk)`
/// or `[ft. Artist]` so strict artist matching recognizes legitimate credits.
pub(crate) fn extract_featured_artists_from_title(title: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut rest = title;
        while let Some(start) = rest.find(open) {
            let after_open = &rest[start + open.len_utf8()..];
            let Some(end) = after_open.find(close) else {
                break;
            };
            let inside = after_open[..end].trim();
            let lower = inside.to_ascii_lowercase();
            for prefix in ["feat. ", "ft. ", "feat ", "ft ", "with "] {
                if lower.starts_with(prefix) {
                    let artists_part = inside[prefix.len()..].trim();
                    for credit in extract_artist_credits(artists_part) {
                        if !out.iter().any(|a: &String| a.eq_ignore_ascii_case(&credit)) {
                            out.push(credit);
                        }
                    }
                    break;
                }
            }
            rest = &after_open[end + close.len_utf8()..];
        }
    }
    out
}

/// Strips noisy YouTube Music title annotations like `(Official Video)`, `[Lyrics]`,
/// or `(feat. Artist)` for fallback lookup without stripping tempo/version markers like `(slowed)`.
pub fn clean_track_title(title: &str) -> String {
    let mut result = title.trim().to_owned();
    let lower_patterns = [
        "(official video)",
        "(official music video)",
        "(official audio)",
        "(official lyric video)",
        "(official visualizer)",
        "(lyric video)",
        "(lyrics)",
        "[official video]",
        "[official music video]",
        "[official audio]",
        "[lyrics]",
        "(audio)",
        "(visualizer)",
        "(hd)",
        "(hq)",
        "(4k)",
        "(remastered)",
        "(explicit)",
        "[explicit]",
        "(clean)",
        "[clean]",
        "(radio edit)",
        "(single version)",
        "(album version)",
    ];

    loop {
        let lower = result.to_ascii_lowercase();
        let mut stripped = false;
        for pat in lower_patterns {
            if let Some(pos) = lower.find(pat) {
                let end = pos + pat.len();
                result.replace_range(pos..end, "");
                result = result.trim().to_owned();
                stripped = true;
                break;
            }
        }
        if !stripped {
            // Strip parenthesized/bracketed `(feat. ...)` / `(ft. ...)` / `(with ...)` / `(prod. ...)`
            // clauses while keeping the base song title intact.
            for (open, close) in [('(', ')'), ('[', ']')] {
                let lower_now = result.to_lowercase();
                for prefix in ["feat.", "ft.", "feat ", "ft ", "with ", "prod."] {
                    let needle = format!("{open}{prefix}");
                    if let Some(start) = lower_now.find(&needle)
                        && let Some(rel_end) = result[start..].find(close)
                    {
                        let end = start + rel_end + close.len_utf8();
                        let candidate = format!("{}{}", &result[..start], &result[end..])
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ");
                        if !candidate.is_empty() {
                            result = candidate;
                            stripped = true;
                            break;
                        }
                    }
                }
                if stripped {
                    break;
                }
            }
        }
        if !stripped {
            break;
        }
    }

    result
}

fn normalize_cmp(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_unicode_duplicates_and_multi_timestamp_lrc() {
        let sample = "\
[ar:Daft Punk]
[ti:Instant Crush]
[offset:500]
[00:12.50]I didn't want to be the one to forget
[00:12.50]I didn't want to be the one to forget
[00:16.250]Привет мир — 日本語
[00:20.00][01:05.10]And we will never be alone again
[invalid:tag] ignored
[99:99.00] invalid seconds
[00:25.00]
";
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].timestamp_ms, 12_000);
        assert_eq!(lines[0].text, "I didn't want to be the one to forget");
        assert_eq!(lines[1].timestamp_ms, 15_750);
        assert_eq!(lines[1].text, "Привет мир — 日本語");
        assert_eq!(lines[2].timestamp_ms, 19_500);
        assert_eq!(lines[2].end_ms, Some(24_500));
        assert_eq!(lines[3].timestamp_ms, 64_600);

        let data = LyricsData::Synced(lines);
        assert_eq!(data.active_line_index(Duration::from_secs(0)), None);
        assert_eq!(
            data.active_line_index(Duration::from_millis(12_000)),
            Some(0)
        );
        assert_eq!(
            data.active_line_index(Duration::from_millis(16_000)),
            Some(1)
        );
        // Between 24.5s and 64.6s is an instrumental break marked by `[00:25.00]`.
        assert_eq!(data.active_line_index(Duration::from_millis(30_000)), None);
        assert_eq!(data.active_line_index(Duration::from_secs(70)), Some(3));
    }

    #[test]
    fn lyrics_cache_is_lru_bounded() {
        let mut cache = LyricsCache::new(None, 8);
        for i in 0..16 {
            cache.insert(format!("track_{i}"), LyricsData::Instrumental);
        }
        assert_eq!(cache.len(), 8);
        assert!(!cache.contains("track_0"));
        assert!(cache.contains("track_15"));
    }

    #[test]
    fn strips_youtube_title_noise() {
        assert_eq!(
            clean_track_title("Instant Crush (Official Video)"),
            "Instant Crush"
        );
        assert_eq!(clean_track_title("Nightcall [Official Audio]"), "Nightcall");
    }

    #[test]
    fn disk_cache_loads_legacy_v1_and_v2_entries() {
        let v1_json = br#"{"kind":"plain","data":["Hello","World"]}"#;
        let loaded_v1: CachedLyricsDisk = serde_json::from_slice(v1_json).expect("v1 parse");
        let entry = loaded_v1.into_entry();
        assert_eq!(entry.sync_mode(), LyricsSyncMode::Unsynced);
        assert_eq!(entry.user_offset_ms, 0);

        let v2 = LyricsEntry {
            data: LyricsData::Synced(
                parse_lrc_document("[00:01.00]<00:01.00>Hi <00:01.50>there").lines,
            ),
            lrc_offset_ms: 120,
            user_offset_ms: -200,
            source: LyricsSource::UserFile("custom.lrc".to_owned()),
            schema_version: CURRENT_LYRICS_CACHE_VERSION,
        };
        let v2_bytes = serde_json::to_vec(&v2).expect("v2 serialize");
        let loaded_v2: CachedLyricsDisk = serde_json::from_slice(&v2_bytes).expect("v2 parse");
        let roundtrip = loaded_v2.into_entry();
        assert_eq!(roundtrip, v2);
        assert_eq!(roundtrip.sync_mode(), LyricsSyncMode::WordSynced);
    }
}
