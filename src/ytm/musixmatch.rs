use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::ytm::lyrics::{
    CURRENT_LYRICS_CACHE_VERSION, LyricsData, LyricsEntry, LyricsSource, clean_track_title,
    extract_artist_credits, extract_featured_artists_from_title, split_artist_title,
    verify_lyrics_match,
};
use crate::ytm::lyrics_parser::{LyricLine, LyricWord, parse_lrc_document};

const MXM_BASE_URL: &str = "https://apic-appmobile.musixmatch.com/ws/1.1";
const MXM_APP_ID: &str = "mac-ios-v2.0";
const MXM_USER_AGENT: &str = "Musixmatch/20240101 CFNetwork/1490.0.4 Darwin/23.2.0";

/// Reuse cached anonymous mobile token for 18 hours before refreshing.
const TOKEN_TTL_SECS: u64 = 18 * 60 * 60;

/// Minimum wait between `token.get` attempts so Musixmatch never rate-limits rapid track skips.
const TOKEN_FETCH_COOLDOWN: Duration = Duration::from_secs(20);

const TOKEN_FILE_NAME: &str = "mxm_token.json";

#[derive(Debug, Default)]
struct TokenCacheState {
    token: Option<String>,
    fetched_unix_secs: u64,
    last_attempt: Option<Instant>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedToken {
    token: String,
    fetched_unix_secs: u64,
}

static TOKEN_STATE: OnceLock<Mutex<TokenCacheState>> = OnceLock::new();

fn token_mutex() -> &'static Mutex<TokenCacheState> {
    TOKEN_STATE.get_or_init(|| Mutex::new(TokenCacheState::default()))
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_valid_mxm_token(token: &str) -> bool {
    let trimmed = token.trim();
    trimmed.len() >= 16 && !trimmed.bytes().all(|b| b == b'0')
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(MXM_USER_AGENT)
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| format!("Musixmatch HTTP client error: {e}"))
}

async fn get_or_refresh_token(
    http: &Client,
    disk_dir: Option<&Path>,
    force_refresh: bool,
) -> Result<String, String> {
    let mut state = token_mutex().lock().await;
    let now_unix = unix_now_secs();

    if !force_refresh {
        if let Some(ref tok) = state.token
            && is_valid_mxm_token(tok)
            && now_unix.saturating_sub(state.fetched_unix_secs) < TOKEN_TTL_SECS
        {
            return Ok(tok.clone());
        }

        // Try loading persisted token from disk cache before making a network `token.get` call.
        if state.token.is_none()
            && let Some(dir) = disk_dir
        {
            let path = dir.join(TOKEN_FILE_NAME);
            if let Ok(bytes) = tokio::fs::read(&path).await
                && let Ok(saved) = serde_json::from_slice::<PersistedToken>(&bytes)
                && is_valid_mxm_token(&saved.token)
                && now_unix.saturating_sub(saved.fetched_unix_secs) < TOKEN_TTL_SECS
            {
                state.token = Some(saved.token.clone());
                state.fetched_unix_secs = saved.fetched_unix_secs;
                return Ok(saved.token);
            }
        }
    }

    if let Some(last) = state.last_attempt
        && last.elapsed() < TOKEN_FETCH_COOLDOWN
    {
        if !force_refresh
            && let Some(ref tok) = state.token
            && is_valid_mxm_token(tok)
        {
            return Ok(tok.clone());
        }
        return Err("Musixmatch token refresh cooling down".to_owned());
    }

    state.last_attempt = Some(Instant::now());

    let url = format!("{MXM_BASE_URL}/token.get?app_id={MXM_APP_ID}&format=json");
    let resp = http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Musixmatch token request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Musixmatch token HTTP {}", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Musixmatch token read error: {e}"))?;
    let payload: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("Musixmatch token JSON error: {e}"))?;
    let status_code = payload
        .pointer("/message/header/status_code")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    if status_code != 200 {
        return Err(format!("Musixmatch token status {status_code}"));
    }

    let token = payload
        .pointer("/message/body/user_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|t| is_valid_mxm_token(t))
        .ok_or_else(|| "Musixmatch returned invalid or placeholder token".to_owned())?
        .to_owned();

    state.token = Some(token.clone());
    state.fetched_unix_secs = now_unix;

    if let Some(dir) = disk_dir {
        let _ = tokio::fs::create_dir_all(dir).await;
        let path: PathBuf = dir.join(TOKEN_FILE_NAME);
        let saved = PersistedToken {
            token: token.clone(),
            fetched_unix_secs: now_unix,
        };
        if let Ok(json) = serde_json::to_vec(&saved) {
            let tmp = path.with_extension("json.tmp");
            if tokio::fs::write(&tmp, &json).await.is_ok()
                && tokio::fs::rename(&tmp, &path).await.is_err()
            {
                let _ = tokio::fs::remove_file(&path).await;
                let _ = tokio::fs::rename(&tmp, &path).await;
            }
        }
    }

    Ok(token)
}

#[derive(Debug, Clone)]
struct MxmTrackCandidate {
    track_id: i64,
    track_name: String,
    artist_name: String,
    track_length: Option<u64>,
    has_richsync: bool,
    has_subtitles: bool,
    has_lyrics: bool,
    instrumental: bool,
}

fn parse_mxm_track(val: &serde_json::Value) -> Option<MxmTrackCandidate> {
    let track_id = val.get("track_id").and_then(|v| v.as_i64())?;
    if track_id <= 0 {
        return None;
    }
    let track_name = val
        .get("track_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_owned();
    let artist_name = val
        .get("artist_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_owned();
    if track_name.is_empty() {
        return None;
    }
    let track_length = val
        .get("track_length")
        .and_then(|v| v.as_u64())
        .filter(|&d| d > 0);
    let flag = |key: &str| {
        val.get(key)
            .and_then(|v| v.as_i64().or_else(|| v.as_bool().map(i64::from)))
            .unwrap_or(0)
            != 0
    };
    Some(MxmTrackCandidate {
        track_id,
        track_name,
        artist_name,
        track_length,
        has_richsync: flag("has_richsync"),
        has_subtitles: flag("has_subtitles"),
        has_lyrics: flag("has_lyrics"),
        instrumental: flag("instrumental"),
    })
}

/// Fetches synced (word-level RichSync preferred, then line-level LRC subtitles, then plain text)
/// lyrics from Musixmatch with strict artist + title + duration verification.
pub async fn fetch_lyrics_entry(
    disk_dir: Option<&Path>,
    artist: &str,
    title: &str,
    duration_secs: Option<u64>,
) -> Result<Option<LyricsEntry>, String> {
    let cleaned_title = clean_track_title(title);
    if cleaned_title.is_empty() {
        return Ok(None);
    }

    let http = build_http_client()?;
    let mut token = get_or_refresh_token(&http, disk_dir, false).await?;

    // Build ordered (artist_query, title_query, allowed_artists) lookup variants.
    let mut allowed_artists = extract_artist_credits(artist);
    for feat_artist in extract_featured_artists_from_title(title) {
        if !allowed_artists
            .iter()
            .any(|a| a.eq_ignore_ascii_case(&feat_artist))
        {
            allowed_artists.push(feat_artist);
        }
    }
    let mut query_pairs: Vec<(String, String)> = Vec::new();

    if let Some((split_a, split_t)) = split_artist_title(&cleaned_title) {
        for credit in extract_artist_credits(&split_a) {
            if !allowed_artists
                .iter()
                .any(|a| a.eq_ignore_ascii_case(&credit))
            {
                allowed_artists.push(credit);
            }
        }
        query_pairs.push((split_a, clean_track_title(&split_t)));
    }

    if let Some(primary) = allowed_artists.first() {
        query_pairs.push((primary.clone(), cleaned_title.clone()));
    } else {
        query_pairs.push((String::new(), cleaned_title.clone()));
    }

    // If track has multiple featured/co-artists (e.g. "itzice, k1n1ch"), also try the full string.
    if allowed_artists.len() > 1 {
        let joined = allowed_artists.join(" ");
        if !query_pairs
            .iter()
            .any(|(a, t)| a == &joined && t == &cleaned_title)
        {
            query_pairs.push((joined, cleaned_title.clone()));
        }
    }

    let mut matched: Option<(i64, MxmTrackCandidate)> = None;

    for (q_artist, q_title) in &query_pairs {
        match matcher_track_get(&http, &token, q_artist, q_title, duration_secs).await {
            Ok(Some(cand)) => {
                if let Some(score) = verify_lyrics_match(
                    &allowed_artists,
                    q_title,
                    duration_secs,
                    &cand.artist_name,
                    &cand.track_name,
                    cand.track_length,
                ) {
                    let sync_bonus = if cand.has_richsync {
                        60
                    } else if cand.has_subtitles {
                        40
                    } else {
                        0
                    };
                    let total = score + sync_bonus;
                    if matched.as_ref().is_none_or(|(best, _)| total > *best) {
                        matched = Some((total, cand));
                    }
                    if matched
                        .as_ref()
                        .is_some_and(|(_, c)| c.has_richsync || c.has_subtitles)
                    {
                        break;
                    }
                }
            }
            Ok(None) => {}
            Err(MxmCallError::Unauthorized) => {
                // Retry once with a fresh token if cached token expired.
                token = get_or_refresh_token(&http, disk_dir, true).await?;
                if let Ok(Some(cand)) =
                    matcher_track_get(&http, &token, q_artist, q_title, duration_secs).await
                    && let Some(score) = verify_lyrics_match(
                        &allowed_artists,
                        q_title,
                        duration_secs,
                        &cand.artist_name,
                        &cand.track_name,
                        cand.track_length,
                    )
                {
                    matched = Some((score, cand));
                    break;
                }
            }
            Err(MxmCallError::Other(err)) => {
                tracing::debug!(error = %err, "Musixmatch matcher.track.get failed");
            }
        }
    }

    // Fallback to `track.search` (strictly scored & verified against artist + title + duration).
    if matched
        .as_ref()
        .is_none_or(|(_, c)| !c.has_richsync && !c.has_subtitles)
        && let Some((q_artist, q_title)) = query_pairs.first()
        && let Ok(candidates) = search_tracks(&http, &token, q_artist, q_title).await
    {
        for cand in candidates {
            if let Some(score) = verify_lyrics_match(
                &allowed_artists,
                q_title,
                duration_secs,
                &cand.artist_name,
                &cand.track_name,
                cand.track_length,
            ) {
                let sync_bonus = if cand.has_richsync {
                    60
                } else if cand.has_subtitles {
                    40
                } else if cand.has_lyrics {
                    5
                } else {
                    -50
                };
                let total = score + sync_bonus;
                if matched.as_ref().is_none_or(|(best, _)| total > *best) {
                    matched = Some((total, cand));
                }
            }
        }
    }

    let Some((_, track)) = matched else {
        return Ok(None);
    };

    if track.instrumental && !track.has_richsync && !track.has_subtitles && !track.has_lyrics {
        return Ok(Some(LyricsEntry {
            data: LyricsData::Instrumental,
            lrc_offset_ms: 0,
            user_offset_ms: 0,
            source: LyricsSource::Musixmatch,
            schema_version: CURRENT_LYRICS_CACHE_VERSION,
        }));
    }

    // 1. Prefer genuine word-by-word RichSync karaoke timestamps when available!
    if track.has_richsync
        && let Ok(Some(lines)) = fetch_richsync(&http, &token, track.track_id).await
        && !lines.is_empty()
    {
        return Ok(Some(LyricsEntry {
            data: LyricsData::Synced(lines),
            lrc_offset_ms: 0,
            user_offset_ms: 0,
            source: LyricsSource::Musixmatch,
            schema_version: CURRENT_LYRICS_CACHE_VERSION,
        }));
    }

    // 2. Fallback to line-synchronized LRC subtitles.
    if track.has_subtitles
        && let Ok(Some(lrc_body)) = fetch_subtitle_lrc(&http, &token, track.track_id).await
    {
        let parsed = parse_lrc_document(&lrc_body);
        if !parsed.lines.is_empty() {
            return Ok(Some(LyricsEntry {
                data: LyricsData::Synced(parsed.lines),
                lrc_offset_ms: parsed.metadata.lrc_offset_ms,
                user_offset_ms: 0,
                source: LyricsSource::Musixmatch,
                schema_version: CURRENT_LYRICS_CACHE_VERSION,
            }));
        }
    }

    // 3. Fallback to plain unsynchronized lyrics.
    if track.has_lyrics
        && let Ok(Some(plain_lines)) = fetch_plain_lyrics(&http, &token, track.track_id).await
        && !plain_lines.is_empty()
    {
        return Ok(Some(LyricsEntry {
            data: LyricsData::Plain(plain_lines),
            lrc_offset_ms: 0,
            user_offset_ms: 0,
            source: LyricsSource::Musixmatch,
            schema_version: CURRENT_LYRICS_CACHE_VERSION,
        }));
    }

    Ok(None)
}

enum MxmCallError {
    Unauthorized,
    Other(String),
}

async fn mxm_get_json(
    http: &Client,
    endpoint: &str,
    params: &[(&str, String)],
) -> Result<serde_json::Value, MxmCallError> {
    let base = format!("{MXM_BASE_URL}/{endpoint}");
    let url = reqwest::Url::parse_with_params(&base, params)
        .map_err(|e| MxmCallError::Other(e.to_string()))?;

    let resp = http
        .get(url)
        .send()
        .await
        .map_err(|e| MxmCallError::Other(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(MxmCallError::Other(format!("HTTP {}", resp.status())));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| MxmCallError::Other(e.to_string()))?;
    let val: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| MxmCallError::Other(e.to_string()))?;
    let status_code = val
        .pointer("/message/header/status_code")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    match status_code {
        200 => Ok(val),
        401 | 402 => Err(MxmCallError::Unauthorized),
        404 => Ok(serde_json::Value::Null),
        other => Err(MxmCallError::Other(format!("status_code {other}"))),
    }
}

async fn matcher_track_get(
    http: &Client,
    token: &str,
    artist: &str,
    title: &str,
    duration_secs: Option<u64>,
) -> Result<Option<MxmTrackCandidate>, MxmCallError> {
    let mut params = vec![
        ("format", "json".to_owned()),
        ("app_id", MXM_APP_ID.to_owned()),
        ("usertoken", token.to_owned()),
        ("q_track", title.to_owned()),
    ];
    if !artist.trim().is_empty() {
        params.push(("q_artist", artist.to_owned()));
    }
    if let Some(dur) = duration_secs.filter(|&d| d > 0) {
        params.push(("f_subtitle_length", dur.to_string()));
        params.push(("f_subtitle_length_max_deviation", "10".to_owned()));
    }

    let val = mxm_get_json(http, "matcher.track.get", &params).await?;
    Ok(val.pointer("/message/body/track").and_then(parse_mxm_track))
}

async fn search_tracks(
    http: &Client,
    token: &str,
    artist: &str,
    title: &str,
) -> Result<Vec<MxmTrackCandidate>, MxmCallError> {
    let mut params = vec![
        ("format", "json".to_owned()),
        ("app_id", MXM_APP_ID.to_owned()),
        ("usertoken", token.to_owned()),
        ("q_track", title.to_owned()),
        ("page_size", "8".to_owned()),
        ("s_track_rating", "desc".to_owned()),
    ];
    if !artist.trim().is_empty() {
        params.push(("q_artist", artist.to_owned()));
    }

    let val = mxm_get_json(http, "track.search", &params).await?;
    let mut out = Vec::new();
    if let Some(arr) = val
        .pointer("/message/body/track_list")
        .and_then(|v| v.as_array())
    {
        for item in arr {
            if let Some(track) = item.get("track").and_then(parse_mxm_track) {
                out.push(track);
            }
        }
    }
    Ok(out)
}

async fn fetch_richsync(
    http: &Client,
    token: &str,
    track_id: i64,
) -> Result<Option<Vec<LyricLine>>, MxmCallError> {
    let params = vec![
        ("format", "json".to_owned()),
        ("app_id", MXM_APP_ID.to_owned()),
        ("usertoken", token.to_owned()),
        ("track_id", track_id.to_string()),
    ];
    let val = mxm_get_json(http, "track.richsync.get", &params).await?;
    let Some(body) = val
        .pointer("/message/body/richsync/richsync_body")
        .and_then(|v| v.as_str())
    else {
        return Ok(None);
    };
    let lines = parse_musixmatch_richsync(body);
    Ok((!lines.is_empty()).then_some(lines))
}

async fn fetch_subtitle_lrc(
    http: &Client,
    token: &str,
    track_id: i64,
) -> Result<Option<String>, MxmCallError> {
    let params = vec![
        ("format", "json".to_owned()),
        ("app_id", MXM_APP_ID.to_owned()),
        ("usertoken", token.to_owned()),
        ("track_id", track_id.to_string()),
        ("subtitle_format", "lrc".to_owned()),
    ];
    let val = mxm_get_json(http, "track.subtitle.get", &params).await?;
    let body = val
        .pointer("/message/body/subtitle/subtitle_body")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok(body)
}

async fn fetch_plain_lyrics(
    http: &Client,
    token: &str,
    track_id: i64,
) -> Result<Option<Vec<String>>, MxmCallError> {
    let params = vec![
        ("format", "json".to_owned()),
        ("app_id", MXM_APP_ID.to_owned()),
        ("usertoken", token.to_owned()),
        ("track_id", track_id.to_string()),
    ];
    let val = mxm_get_json(http, "track.lyrics.get", &params).await?;
    let Some(body) = val
        .pointer("/message/body/lyrics/lyrics_body")
        .and_then(|v| v.as_str())
    else {
        return Ok(None);
    };
    let lines = clean_musixmatch_plain_lyrics(body);
    Ok((!lines.is_empty()).then_some(lines))
}

#[derive(Debug, Deserialize)]
struct RichSyncLine {
    ts: f64,
    #[serde(default)]
    te: f64,
    #[serde(default)]
    l: Vec<RichSyncToken>,
    #[serde(default)]
    x: String,
}

#[derive(Debug, Deserialize)]
struct RichSyncToken {
    c: String,
    #[serde(default)]
    o: f64,
}

/// Parses Musixmatch `richsync_body` JSON directly into native word-synchronized [`LyricLine`]s.
///
/// Merges whitespace-only tokens (`{"c": " ", "o": ...}`) onto the preceding word while setting
/// that word's explicit `end_ms` to the whitespace gap timestamp for crisp karaoke timing.
pub fn parse_musixmatch_richsync(raw_json: &str) -> Vec<LyricLine> {
    let Ok(items) = serde_json::from_str::<Vec<RichSyncLine>>(raw_json) else {
        return Vec::new();
    };

    let mut lines: Vec<LyricLine> = Vec::with_capacity(items.len());

    for item in items {
        if !item.ts.is_finite() || item.ts < 0.0 {
            continue;
        }
        let line_start_ms = (item.ts * 1000.0).round() as u64;
        let line_end_ms =
            (item.te.is_finite() && item.te > item.ts).then(|| (item.te * 1000.0).round() as u64);

        let text = item.x.trim().to_owned();
        if text.is_empty() {
            // Instrumental break marker: cap previous line's end_ms cleanly.
            if let Some(prev) = lines.last_mut()
                && prev.end_ms.is_none()
                && line_start_ms > prev.timestamp_ms
            {
                prev.end_ms = Some(line_start_ms);
            }
            continue;
        }

        let mut words: Vec<LyricWord> = Vec::with_capacity(item.l.len());
        let mut last_start_ms = line_start_ms;

        for tok in item.l {
            let offset_secs = if tok.o.is_finite() && tok.o >= 0.0 {
                tok.o
            } else {
                0.0
            };
            let tok_ms = ((item.ts + offset_secs) * 1000.0)
                .round()
                .max(last_start_ms as f64) as u64;

            if tok.c.chars().all(char::is_whitespace) {
                if let Some(prev) = words.last_mut() {
                    prev.text.push_str(&tok.c);
                    if prev.end_ms.is_none() && tok_ms > prev.start_ms {
                        prev.end_ms = Some(tok_ms);
                    }
                }
                continue;
            }

            if let Some(prev) = words.last_mut()
                && prev.end_ms.is_none()
                && tok_ms > prev.start_ms
            {
                prev.end_ms = Some(tok_ms);
            }
            last_start_ms = tok_ms;
            words.push(LyricWord {
                start_ms: tok_ms,
                end_ms: None,
                text: tok.c,
            });
        }

        if let Some(last) = words.last_mut()
            && last.end_ms.is_none()
            && let Some(end) = line_end_ms
            && end > last.start_ms
        {
            last.end_ms = Some(end);
        }

        lines.push(LyricLine {
            timestamp_ms: line_start_ms,
            end_ms: line_end_ms,
            text,
            words,
        });
    }

    lines.sort_by_key(|l| l.timestamp_ms);
    lines
}

/// Strips Musixmatch's trailing non-commercial watermark lines from plain lyrics responses
/// without truncating legitimate parenthesized lyrics like `(Ooh)` or `(Chorus)`.
pub fn clean_musixmatch_plain_lyrics(body: &str) -> Vec<String> {
    let raw_lines: Vec<&str> = body.lines().collect();
    let has_commercial_notice = raw_lines
        .iter()
        .any(|l| l.contains("This Lyrics is NOT for Commercial use"));

    let mut lines: Vec<String> = Vec::new();
    for (idx, raw) in raw_lines.iter().enumerate() {
        let trimmed = raw.trim();
        let is_numeric_footer_id = trimmed.len() >= 8
            && trimmed.starts_with('(')
            && trimmed.ends_with(')')
            && trimmed[1..trimmed.len() - 1]
                .bytes()
                .all(|b| b.is_ascii_digit());
        let is_trailing_ellipsis = has_commercial_notice
            && trimmed == "..."
            && raw_lines[idx + 1..]
                .iter()
                .any(|l| l.contains("This Lyrics is NOT for Commercial use"));

        if trimmed.contains("This Lyrics is NOT for Commercial use")
            || is_numeric_footer_id
            || is_trailing_ellipsis
        {
            break;
        }
        lines.push(trimmed.to_owned());
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_musixmatch_richsync_word_timings() {
        let sample = r#"[
            {"ts":13.542,"te":14.264,"l":[{"c":"Yeah","o":0}],"x":"Yeah"},
            {"ts":27.369,"te":28.18,"l":[{"c":"I've","o":0},{"c":" ","o":0.278},{"c":"been","o":0.333},{"c":" ","o":0.477},{"c":"tryna","o":0.521},{"c":" ","o":0.6879},{"c":"call","o":0.733}],"x":"I've been tryna call"}
        ]"#;

        let lines = parse_musixmatch_richsync(sample);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].timestamp_ms, 13_542);
        assert_eq!(lines[0].end_ms, Some(14_264));
        assert_eq!(lines[0].words.len(), 1);
        assert_eq!(lines[0].words[0].text, "Yeah");

        assert_eq!(lines[1].timestamp_ms, 27_369);
        assert_eq!(lines[1].words.len(), 4);
        assert_eq!(lines[1].words[0].text, "I've ");
        assert_eq!(lines[1].words[0].start_ms, 27_369);
        assert_eq!(lines[1].words[0].end_ms, Some(27_647));
        assert_eq!(lines[1].words[1].text, "been ");
        assert_eq!(lines[1].words[1].start_ms, 27_702);
        assert_eq!(lines[1].words[3].text, "call");
        assert_eq!(lines[1].words[3].start_ms, 28_102);
        assert_eq!(lines[1].words[3].end_ms, Some(28_180));
    }

    #[test]
    fn rejects_zero_placeholder_tokens() {
        assert!(!is_valid_mxm_token(
            "00000000000000000000000000000000000000000000000000000000"
        ));
        assert!(!is_valid_mxm_token("short"));
        assert!(is_valid_mxm_token(
            "261227ecf7ad5ac0d6992bb3f135ed670f850b4ac5fab57b04e399"
        ));
    }

    #[test]
    fn strips_musixmatch_commercial_notice() {
        let raw = "Line one\nLine two\n...\n******* This Lyrics is NOT for Commercial use *******\n(1409624414045)";
        let cleaned = clean_musixmatch_plain_lyrics(raw);
        assert_eq!(cleaned, vec!["Line one", "Line two"]);
    }
}
