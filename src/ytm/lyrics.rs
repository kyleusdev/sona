use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::Duration;

use lru::LruCache;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::storage::image_cache::fnv1a_64;

const LRCLIB_GET_URL: &str = "https://lrclib.net/api/get";
const LRCLIB_SEARCH_URL: &str = "https://lrclib.net/api/search";
const LRCLIB_USER_AGENT: &str = "sona-desktop/0.1.0 (https://github.com/sona-player)";

/// Maximum number of parsed lyrics kept in RAM (LRU-evicted).
pub const DEFAULT_LYRICS_RAM_CAPACITY: usize = 64;

/// A single timestamped lyric line parsed from standard LRC format (`[mm:ss.xx]` / `[mm:ss.xxx]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub timestamp_ms: u64,
    pub text: String,
}

impl LyricLine {
    pub fn as_duration(&self) -> Duration {
        Duration::from_millis(self.timestamp_ms)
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
    /// Returns the index of the currently active synced lyric line at `position`.
    pub fn active_line_index(&self, position: Duration) -> Option<usize> {
        let Self::Synced(lines) = self else {
            return None;
        };
        if lines.is_empty() {
            return None;
        }
        // Small 150ms lookahead makes lyric highlights align tightly with vocal onset.
        let effective_ms = position.as_millis() as u64 + 150;
        let idx = lines.partition_point(|line| line.timestamp_ms <= effective_ms);
        idx.checked_sub(1)
    }
}

/// Bounded two-tier lyrics cache:
/// - **L1 (RAM):** `LruCache<String, LyricsData>` capped at `capacity` entries (default 64).
/// - **L2 (Disk):** `%APPDATA%\Sona\cache\lyrics\{hash}.json` (read/written off the UI thread).
#[derive(Debug)]
pub struct LyricsCache {
    memory: LruCache<String, LyricsData>,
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
        self.memory.peek(track_id)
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
        self.memory.put(track_id, data);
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

pub fn disk_path_in_dir(dir: &std::path::Path, track_id: &str) -> PathBuf {
    dir.join(format!("{:016x}.json", fnv1a_64(track_id.as_bytes())))
}

/// Checks the on-disk lyrics cache first (off-thread) before querying LRCLIB, and persists
/// valid results atomically to `%APPDATA%\Sona\cache\lyrics\`.
pub async fn fetch_or_load_lyrics(
    disk_dir: Option<PathBuf>,
    track_id: String,
    artist: String,
    title: String,
    album: Option<String>,
    duration_secs: Option<u64>,
    force_refresh: bool,
) -> Result<LyricsData, String> {
    let disk_path = disk_dir.as_deref().map(|d| disk_path_in_dir(d, &track_id));

    if !force_refresh
        && let Some(ref path) = disk_path
        && let Ok(bytes) = tokio::fs::read(path).await
        && let Ok(cached) = serde_json::from_slice::<LyricsData>(&bytes)
    {
        return Ok(cached);
    }

    let data = fetch_lyrics(artist, title, album, duration_secs).await?;

    if let Some(ref path) = disk_path
        && let Ok(json) = serde_json::to_vec(&data)
    {
        let tmp = path.with_extension("json.tmp");
        if tokio::fs::write(&tmp, &json).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, path).await;
        }
    }

    Ok(data)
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
    let artist_clean = primary_artist_name(&artist);
    let title_trimmed = title.trim();
    if title_trimmed.is_empty() {
        return Ok(LyricsData::NotFound);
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

    // 1. Primary exact lookup with album when available: /api/get
    if album_clean.is_some()
        && let Some(data) = query_get(
            &http,
            &artist_clean,
            title_trimmed,
            album_clean.as_deref(),
            duration_secs,
        )
        .await?
    {
        return Ok(data);
    }

    // 2. Exact lookup without album constraint
    if let Some(data) = query_get(&http, &artist_clean, title_trimmed, None, duration_secs).await? {
        return Ok(data);
    }

    // 3. Retry /api/get with cleaned YouTube Music title suffixes stripped
    let cleaned_title = clean_track_title(title_trimmed);
    if cleaned_title != title_trimmed
        && let Some(data) =
            query_get(&http, &artist_clean, &cleaned_title, None, duration_secs).await?
    {
        return Ok(data);
    }

    // 4. Fallback search: /api/search?q={artist} {title}
    let query = if artist_clean.is_empty() {
        cleaned_title.clone()
    } else {
        format!("{artist_clean} {cleaned_title}")
    };
    if let Some(data) =
        query_search(&http, &query, &artist_clean, &cleaned_title, duration_secs).await?
    {
        return Ok(data);
    }

    Ok(LyricsData::NotFound)
}

async fn query_get(
    http: &Client,
    artist: &str,
    title: &str,
    album: Option<&str>,
    duration_secs: Option<u64>,
) -> Result<Option<LyricsData>, String> {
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

    Ok(record_to_lyrics(&record))
}

async fn query_search(
    http: &Client,
    query: &str,
    target_artist: &str,
    target_title: &str,
    target_duration: Option<u64>,
) -> Result<Option<LyricsData>, String> {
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

    let target_title_norm = normalize_cmp(target_title);
    let target_artist_norm = normalize_cmp(target_artist);

    let best = records
        .into_iter()
        .filter_map(|rec| {
            let lyrics = record_to_lyrics(&rec)?;
            let mut score: i64 = 0;

            // Strongly prefer synced lyrics over plain lyrics.
            if matches!(lyrics, LyricsData::Synced(_)) {
                score += 100;
            }

            if let Some(ref tn) = rec.track_name {
                let tn_norm = normalize_cmp(tn);
                if tn_norm == target_title_norm {
                    score += 50;
                } else if tn_norm.contains(&target_title_norm)
                    || target_title_norm.contains(&tn_norm)
                {
                    score += 20;
                }
            }

            if let Some(ref an) = rec.artist_name {
                let an_norm = normalize_cmp(an);
                if an_norm == target_artist_norm {
                    score += 35;
                } else if !target_artist_norm.is_empty()
                    && (an_norm.contains(&target_artist_norm)
                        || target_artist_norm.contains(&an_norm))
                {
                    score += 15;
                }
            }

            if let (Some(target_d), Some(rec_d)) = (target_duration, rec.duration) {
                let diff = (rec_d.round() as i64 - target_d as i64).abs();
                if diff <= 3 {
                    score += 40;
                } else if diff <= 8 {
                    score += 20;
                } else if diff > 25 {
                    score -= 40;
                }
            }

            Some((score, lyrics))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, lyrics)| lyrics);

    Ok(best)
}

fn record_to_lyrics(record: &LrcLibRecord) -> Option<LyricsData> {
    if record.instrumental {
        return Some(LyricsData::Instrumental);
    }

    if let Some(ref synced) = record.synced_lyrics {
        let parsed = parse_lrc(synced);
        if !parsed.is_empty() {
            return Some(LyricsData::Synced(parsed));
        }
    }

    if let Some(ref plain) = record.plain_lyrics {
        let lines: Vec<String> = plain.lines().map(str::trim).map(str::to_owned).collect();
        if lines.iter().any(|l| !l.is_empty()) {
            return Some(LyricsData::Plain(lines));
        }
    }

    None
}

/// Parses standard LRC format (`[mm:ss.xx]`, `[mm:ss.xxx]`, multi-timestamp lines, optional
/// `[offset:ms]`, Unicode text) into a chronologically sorted, deduplicated `Vec<LyricLine>`.
pub fn parse_lrc(input: &str) -> Vec<LyricLine> {
    let mut offset_ms: i64 = 0;
    let mut raw_entries: Vec<(i64, String)> = Vec::new();

    for line in input.lines() {
        let mut rest = line.trim();
        if rest.is_empty() {
            continue;
        }

        let mut timestamps: Vec<i64> = Vec::new();

        while rest.starts_with('[') {
            let Some(end_bracket) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..end_bracket];
            if let Some(ms) = parse_lrc_timestamp_ms(tag) {
                timestamps.push(ms);
                rest = &rest[end_bracket + 1..];
            } else if let Some(val) = tag
                .strip_prefix("offset:")
                .or_else(|| tag.strip_prefix("OFFSET:"))
            {
                if let Ok(parsed) = val.trim().parse::<i64>() {
                    offset_ms = parsed;
                }
                rest = &rest[end_bracket + 1..];
            } else {
                if timestamps.is_empty() {
                    rest = "";
                }
                break;
            }
        }

        if timestamps.is_empty() {
            continue;
        }

        let text = rest.trim().to_owned();
        if text.is_empty() {
            continue;
        }

        for ts_ms in timestamps {
            raw_entries.push((ts_ms, text.clone()));
        }
    }

    let mut parsed: Vec<LyricLine> = raw_entries
        .into_iter()
        .map(|(ms, text)| {
            let shifted = (ms - offset_ms).max(0) as u64;
            LyricLine {
                timestamp_ms: shifted,
                text,
            }
        })
        .collect();

    parsed.sort_by_key(|l| l.timestamp_ms);
    parsed.dedup_by(|a, b| a.timestamp_ms == b.timestamp_ms && a.text == b.text);
    parsed
}

fn parse_lrc_timestamp_ms(tag: &str) -> Option<i64> {
    let (min_str, sec_part) = tag.split_once(':')?;
    let mins: i64 = min_str.trim().parse().ok()?;
    if mins < 0 {
        return None;
    }

    let (sec_str, frac_ms) = if let Some((s, frac)) = sec_part.split_once('.') {
        let digits: String = frac.chars().take_while(|c| c.is_ascii_digit()).collect();
        let ms = match digits.len() {
            0 => 0,
            1 => digits.parse::<i64>().ok()? * 100,
            2 => digits.parse::<i64>().ok()? * 10,
            _ => digits[..3].parse::<i64>().ok()?,
        };
        (s, ms)
    } else {
        (sec_part, 0)
    };

    let secs: i64 = sec_str.trim().parse().ok()?;
    if !(0..60).contains(&secs) {
        return None;
    }

    Some((mins * 60 + secs) * 1000 + frac_ms)
}

fn primary_artist_name(artist: &str) -> String {
    let trimmed = artist.trim();
    if trimmed.eq_ignore_ascii_case("Unknown Artist") {
        return String::new();
    }
    trimmed
        .split([',', '&'])
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_owned()
}

/// Strips noisy YouTube Music title annotations like `(Official Video)` or `[Lyrics]` for fallback lookup.
pub fn clean_track_title(title: &str) -> String {
    let mut result = title.trim().to_owned();
    let lower_patterns = [
        "(official video)",
        "(official music video)",
        "(official audio)",
        "(official lyric video)",
        "(lyric video)",
        "(lyrics)",
        "[official video]",
        "[official audio]",
        "[lyrics]",
        "(audio)",
        "(hd)",
        "(hq)",
    ];

    loop {
        let lower = result.to_lowercase();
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
}
