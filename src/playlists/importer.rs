use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use futures::Stream;
use reqwest::Client;
use serde_json::Value;
use tokio::sync::{Semaphore, mpsc};

use crate::playlists::store::{
    PlaylistOrigin, SyncStatus, SyncedPlaylist, new_playlist_id, now_unix_secs,
};
use crate::ytm::client::{DEFAULT_PLAYLIST_TRACK_LIMIT, YtmClient};
use crate::ytm::models::{ArtistRef, LikeStatus, SearchTab, Thumbnail, Track, TrackSource};
use crate::ytm::resolver::StreamResolver;

/// Maximum concurrent Spotify -> YouTube Music / SoundCloud track matching tasks.
pub const MATCH_CONCURRENCY: usize = 4;
/// Default minimum confidence score for accepting a YouTube Music match.
pub const DEFAULT_MATCH_CONFIDENCE: f32 = 0.55;
/// Bounded channel capacity for streaming import progress events to the UI.
const IMPORT_EVENT_CHANNEL_CAP: usize = 64;
const SPOTIFY_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    YouTubeMusic,
    SoundCloud,
    Spotify,
}

impl LinkKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::YouTubeMusic => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
            Self::Spotify => "Spotify",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::YouTubeMusic => "YTM",
            Self::SoundCloud => "SC",
            Self::Spotify => "SP",
        }
    }
}

/// Auto-detects the playlist platform from a pasted URL with strict host & scheme validation.
pub fn detect_link_kind(url: &str) -> Option<LinkKind> {
    let trimmed = url.trim();
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let path_lower = parsed.path().to_ascii_lowercase();
    let query_lower = parsed.query().unwrap_or_default().to_ascii_lowercase();

    if host == "open.spotify.com" && path_lower.contains("/playlist/") {
        Some(LinkKind::Spotify)
    } else if host == "soundcloud.com" || host.ends_with(".soundcloud.com") {
        Some(LinkKind::SoundCloud)
    } else if (host == "music.youtube.com" || host == "youtube.com" || host == "www.youtube.com")
        && (query_lower.contains("list=") || path_lower.contains("/playlist"))
    {
        Some(LinkKind::YouTubeMusic)
    } else {
        None
    }
}

#[derive(Debug, Clone)]
pub enum ImportEvent {
    Progress {
        stage: String,
        done: usize,
        total: usize,
    },
    Cancelled,
    Finished(Result<Box<SyncedPlaylist>, String>),
}

pub struct ImportRequest {
    pub url: String,
    /// Existing playlist when re-syncing (keeps ID and matched-track cache).
    pub existing: Option<SyncedPlaylist>,
    pub client: Option<YtmClient>,
    pub resolver: StreamResolver,
    /// Configurable confidence threshold (`0.25..=0.90`, default `0.55`).
    pub match_confidence: f32,
    /// Cooperative cancellation flag toggled by the UI Cancel button.
    pub cancel: Arc<AtomicBool>,
}

/// Starts an import / re-sync on a Tokio task and returns a bounded stream of live progress events.
pub fn start_import(req: ImportRequest) -> impl Stream<Item = ImportEvent> + Send + 'static {
    let (tx, rx) = mpsc::channel::<ImportEvent>(IMPORT_EVENT_CHANNEL_CAP);
    let cancel = Arc::clone(&req.cancel);
    tokio::spawn(async move {
        let result = run_import(req, &tx).await;
        if cancel.load(Ordering::Acquire) {
            let _ = tx.send(ImportEvent::Cancelled).await;
        } else {
            let _ = tx.send(ImportEvent::Finished(result.map(Box::new))).await;
        }
    });

    futures::stream::unfold(Some(rx), |state| async move {
        let mut rx = state?;
        let event = rx.recv().await?;
        let terminal = matches!(event, ImportEvent::Finished(_) | ImportEvent::Cancelled);
        Some((event, if terminal { None } else { Some(rx) }))
    })
}

fn progress(tx: &mpsc::Sender<ImportEvent>, stage: impl Into<String>, done: usize, total: usize) {
    let _ = tx.try_send(ImportEvent::Progress {
        stage: stage.into(),
        done,
        total,
    });
}

async fn run_import(
    req: ImportRequest,
    tx: &mpsc::Sender<ImportEvent>,
) -> Result<SyncedPlaylist, String> {
    let url = req.url.trim().to_owned();
    let kind = detect_link_kind(&url)
        .ok_or_else(|| "Paste a YouTube Music, SoundCloud, or Spotify playlist link.".to_owned())?;

    let existing_cache = req
        .existing
        .as_ref()
        .map(|p| p.source_cache.clone())
        .unwrap_or_default();
    let confidence = req.match_confidence.clamp(0.25, 0.90);

    if req.cancel.load(Ordering::Acquire) {
        return Err("Import cancelled.".to_owned());
    }

    let (name, cover_url, origin, tracks, unresolved_tracks, source_cache) = match kind {
        LinkKind::YouTubeMusic => {
            let list_id = query_param(&url, "list").ok_or_else(|| {
                "That YouTube link has no playlist (list=...) parameter.".to_owned()
            })?;
            let client = req
                .client
                .ok_or_else(|| "YouTube Music client is not ready.".to_owned())?;
            progress(tx, "Fetching YouTube Music playlist...", 0, 0);
            let pl = client
                .get_playlist(&list_id, DEFAULT_PLAYLIST_TRACK_LIMIT)
                .await
                .map_err(|e| e.to_string())?;
            let cover = pl.best_thumbnail_url().map(str::to_owned);
            (
                pl.title,
                cover,
                PlaylistOrigin::YouTubeMusic { url: url.clone() },
                pl.tracks,
                Vec::new(),
                HashMap::new(),
            )
        }
        LinkKind::SoundCloud => {
            progress(tx, "Fetching SoundCloud playlist...", 0, 0);
            let entries = req
                .resolver
                .fetch_flat_playlist_json(&url)
                .await
                .map_err(|e| e.to_string())?;
            if entries.is_empty() {
                return Err("SoundCloud returned no tracks for that link.".to_owned());
            }
            let name = entries
                .iter()
                .find_map(|e| {
                    e.get("playlist_title")
                        .or_else(|| e.get("playlist"))
                        .and_then(Value::as_str)
                })
                .map(str::to_owned)
                .unwrap_or_else(|| last_path_segment(&url));
            let tracks: Vec<Track> = entries.iter().filter_map(track_from_sc_json).collect();
            let cover = tracks
                .first()
                .and_then(|t| t.best_thumbnail_url())
                .map(str::to_owned);
            (
                name,
                cover,
                PlaylistOrigin::SoundCloud { url: url.clone() },
                tracks,
                Vec::new(),
                HashMap::new(),
            )
        }
        LinkKind::Spotify => {
            progress(tx, "Reading Spotify playlist...", 0, 0);
            let (name, cover, entries) = fetch_spotify_playlist(&url).await?;
            if entries.is_empty() {
                return Err("Spotify returned no tracks for that playlist.".to_owned());
            }
            let total = entries.len();
            progress(tx, format!("Matching 0 / {total} tracks..."), 0, total);
            let (tracks, unresolved, cache) = match_entries(
                entries,
                existing_cache,
                req.client,
                req.resolver,
                confidence,
                Arc::clone(&req.cancel),
                tx,
            )
            .await;
            (
                name,
                cover,
                PlaylistOrigin::Spotify { url: url.clone() },
                tracks,
                unresolved,
                cache,
            )
        }
    };

    if req.cancel.load(Ordering::Acquire) {
        return Err("Import cancelled.".to_owned());
    }

    if tracks.is_empty() {
        return Err("No playable tracks were found for that playlist.".to_owned());
    }

    let now = now_unix_secs();
    let sync_status = if unresolved_tracks.is_empty() {
        SyncStatus::Synced
    } else {
        SyncStatus::Partial {
            unmatched: unresolved_tracks.len(),
        }
    };

    let (id, created_at) = match req.existing {
        Some(prev) => (
            prev.id,
            if prev.created_at > 0 {
                prev.created_at
            } else {
                now
            },
        ),
        None => (new_playlist_id(), now),
    };

    Ok(SyncedPlaylist {
        id,
        name,
        cover_url,
        origin,
        tracks,
        created_at,
        last_synced_at: Some(now),
        sync_status,
        unresolved_tracks,
        source_cache,
    })
}

// ============================================================================
// Spotify (public embed metadata, no Premium / API key required)
// ============================================================================

#[derive(Debug, Clone)]
struct SpotifyEntry {
    title: String,
    artist: String,
    duration_secs: Option<u64>,
}

pub fn spotify_playlist_id(url: &str) -> Option<String> {
    let idx = url.find("/playlist/")? + "/playlist/".len();
    let id: String = url[idx..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    (!id.is_empty()).then_some(id)
}

async fn fetch_spotify_playlist(
    url: &str,
) -> Result<(String, Option<String>, Vec<SpotifyEntry>), String> {
    let id = spotify_playlist_id(url).ok_or_else(|| "Invalid Spotify playlist link.".to_owned())?;
    let client = Client::builder()
        .user_agent(SPOTIFY_UA)
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let embed = format!("https://open.spotify.com/embed/playlist/{id}");
    let resp = client
        .get(&embed)
        .send()
        .await
        .map_err(|e| format!("Could not reach Spotify: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Spotify returned HTTP {} (is the playlist public?)",
            resp.status()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading Spotify page: {e}"))?;
    let html = String::from_utf8_lossy(&bytes);
    parse_spotify_embed(&html)
}

fn parse_spotify_embed(html: &str) -> Result<(String, Option<String>, Vec<SpotifyEntry>), String> {
    let marker = html
        .find("id=\"__NEXT_DATA__\"")
        .ok_or_else(|| "Spotify page format was not recognized.".to_owned())?;
    let after = &html[marker..];
    let start = after
        .find('>')
        .ok_or_else(|| "Spotify page format was not recognized.".to_owned())?
        + 1;
    let end = after[start..]
        .find("</script>")
        .ok_or_else(|| "Spotify page format was not recognized.".to_owned())?;
    let json: Value = serde_json::from_str(&after[start..start + end])
        .map_err(|e| format!("Could not parse Spotify metadata: {e}"))?;

    let entity = json
        .pointer("/props/pageProps/state/data/entity")
        .ok_or_else(|| "Spotify playlist metadata is unavailable.".to_owned())?;

    let name = entity
        .get("name")
        .or_else(|| entity.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Spotify Playlist")
        .to_owned();

    let cover = entity
        .pointer("/coverArt/sources")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|s| s.get("url"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let entries = entity
        .get("trackList")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|t| {
                    let title = t.get("title")?.as_str()?.trim().to_owned();
                    if title.is_empty() {
                        return None;
                    }
                    let artist = t
                        .get("subtitle")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .replace('\u{a0}', " ")
                        .trim()
                        .to_owned();
                    let duration_secs = t
                        .get("duration")
                        .and_then(Value::as_u64)
                        .map(|ms| ms / 1000);
                    Some(SpotifyEntry {
                        title,
                        artist,
                        duration_secs,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok((name, cover, entries))
}

// ============================================================================
// Bounded-concurrency background matcher
// ============================================================================

fn entry_key(title: &str, artist: &str) -> String {
    format!("{}|{}", tokens(title).join(" "), tokens(artist).join(" "))
}

async fn match_entries(
    entries: Vec<SpotifyEntry>,
    cache: HashMap<String, Track>,
    client: Option<YtmClient>,
    resolver: StreamResolver,
    confidence: f32,
    cancel: Arc<AtomicBool>,
    tx: &mpsc::Sender<ImportEvent>,
) -> (Vec<Track>, Vec<String>, HashMap<String, Track>) {
    let total = entries.len();
    let sem = Arc::new(Semaphore::new(MATCH_CONCURRENCY));
    let counter = Arc::new(AtomicUsize::new(0));
    let cache = Arc::new(cache);

    let futures = entries.into_iter().map(|entry| {
        let sem = Arc::clone(&sem);
        let counter = Arc::clone(&counter);
        let cache = Arc::clone(&cache);
        let cancel = Arc::clone(&cancel);
        let client = client.clone();
        let resolver = resolver.clone();
        let tx = tx.clone();
        async move {
            let key = entry_key(&entry.title, &entry.artist);
            let label = if entry.artist.is_empty() {
                entry.title.clone()
            } else {
                format!("{} — {}", entry.artist, entry.title)
            };
            if cancel.load(Ordering::Acquire) {
                return (key, label, None);
            }
            let result = if let Some(hit) = cache.get(&key) {
                Some(hit.clone())
            } else {
                let _permit = sem.acquire().await.ok();
                if cancel.load(Ordering::Acquire) {
                    return (key, label, None);
                }
                match_one(&entry, client.as_ref(), &resolver, confidence).await
            };
            let done = counter.fetch_add(1, Ordering::SeqCst) + 1;
            progress(
                &tx,
                format!("Matching {done} / {total} tracks..."),
                done,
                total,
            );
            (key, label, result)
        }
    });

    let results = futures::future::join_all(futures).await;

    let mut tracks = Vec::with_capacity(results.len());
    let mut unresolved = Vec::new();
    let mut new_cache = HashMap::new();
    for (key, label, maybe_track) in results {
        if let Some(track) = maybe_track {
            new_cache.insert(key, track.clone());
            tracks.push(track);
        } else {
            unresolved.push(label);
        }
    }
    (tracks, unresolved, new_cache)
}

async fn match_one(
    entry: &SpotifyEntry,
    client: Option<&YtmClient>,
    resolver: &StreamResolver,
    confidence: f32,
) -> Option<Track> {
    let query = format!("{} {}", entry.artist, entry.title)
        .trim()
        .to_owned();
    let sc_threshold = (confidence - 0.10).max(0.30);

    if let Some(client) = client
        && let Ok(results) = client.search(&query, SearchTab::Songs).await
    {
        let best = results
            .songs
            .into_iter()
            .map(|t| {
                let s = score_candidate(entry, &t.title, &t.artist_display(), t.duration_secs);
                (s, t)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((score, track)) = best
            && score >= confidence
        {
            return Some(track);
        }
    }

    if let Ok(Some(json)) = resolver.search_soundcloud_first(&query).await
        && let Some(track) = track_from_sc_json(&json)
    {
        let score = score_candidate(
            entry,
            &track.title,
            &track.artist_display(),
            track.duration_secs,
        );
        if score >= sc_threshold {
            return Some(track);
        }
    }
    None
}

const STOP_TOKENS: &[&str] = &[
    "feat",
    "ft",
    "featuring",
    "remastered",
    "remaster",
    "version",
    "official",
    "audio",
    "video",
    "lyrics",
    "lyric",
    "hd",
    "hq",
    "the",
];

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && !STOP_TOKENS.contains(t))
        .map(str::to_owned)
        .collect()
}

/// Scores a candidate against a Spotify entry on title overlap, artist overlap and duration.
fn score_candidate(
    target: &SpotifyEntry,
    cand_title: &str,
    cand_artist: &str,
    cand_duration: Option<u64>,
) -> f32 {
    let t_tokens: HashSet<String> = tokens(&target.title).into_iter().collect();
    let c_tokens: HashSet<String> = tokens(cand_title).into_iter().collect();
    let title_score = if t_tokens.is_empty() || c_tokens.is_empty() {
        0.0
    } else {
        let inter = t_tokens.intersection(&c_tokens).count() as f32;
        let union = t_tokens.union(&c_tokens).count() as f32;
        inter / union
    };

    let a_tokens = tokens(&target.artist);
    let haystack: HashSet<String> = tokens(cand_artist)
        .into_iter()
        .chain(tokens(cand_title))
        .collect();
    let artist_score = if a_tokens.is_empty() {
        0.5
    } else {
        let hits = a_tokens.iter().filter(|t| haystack.contains(*t)).count() as f32;
        hits / a_tokens.len() as f32
    };

    let duration_score = match (target.duration_secs, cand_duration) {
        (Some(a), Some(b)) => {
            let diff = a.abs_diff(b);
            if diff <= 3 {
                0.15
            } else if diff <= 8 {
                0.08
            } else if diff > 25 {
                -0.2
            } else {
                0.0
            }
        }
        _ => 0.0,
    };

    title_score * 0.6 + artist_score * 0.25 + duration_score
}

// ============================================================================
// Helpers
// ============================================================================

/// Builds a playable [`Track`] from a `yt-dlp --dump-json` SoundCloud entry.
pub fn track_from_sc_json(v: &Value) -> Option<Track> {
    let url = v
        .get("webpage_url")
        .or_else(|| v.get("original_url"))
        .or_else(|| v.get("url"))
        .and_then(Value::as_str)?
        .trim()
        .to_owned();
    if !url.starts_with("http") {
        return None;
    }
    let title = v.get("title").and_then(Value::as_str)?.trim().to_owned();
    let artist = v
        .get("artist")
        .or_else(|| v.get("uploader"))
        .and_then(Value::as_str)
        .unwrap_or("Unknown Artist")
        .to_owned();
    let duration_secs = v
        .get("duration")
        .and_then(Value::as_f64)
        .map(|d| d.max(0.0).round() as u64);
    let thumb = v
        .get("thumbnail")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            v.get("thumbnails")
                .and_then(Value::as_array)
                .and_then(|a| a.last())
                .and_then(|t| t.get("url"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        });

    Some(Track {
        id: url.clone(),
        title,
        artists: vec![ArtistRef {
            id: None,
            name: artist,
        }],
        album: None,
        duration_secs,
        thumbnails: thumb
            .map(|url| {
                vec![Thumbnail {
                    url,
                    width: 500,
                    height: 500,
                }]
            })
            .unwrap_or_default(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: v
            .get("genres")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(v.get("genre").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(12)
            .map(str::to_lowercase)
            .collect(),
        source: TrackSource::SoundCloud { url },
    })
}

fn query_param(url: &str, key: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    parsed
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
}

fn last_path_segment(url: &str) -> String {
    url.trim_end_matches('/')
        .rsplit('/')
        .next()
        .map(|s| s.replace(['-', '_'], " "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SoundCloud Playlist".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_links() {
        assert_eq!(
            detect_link_kind("https://music.youtube.com/playlist?list=PL123"),
            Some(LinkKind::YouTubeMusic)
        );
        assert_eq!(
            detect_link_kind("https://soundcloud.com/user/sets/mix"),
            Some(LinkKind::SoundCloud)
        );
        assert_eq!(
            detect_link_kind("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=x"),
            Some(LinkKind::Spotify)
        );
        assert_eq!(detect_link_kind("https://example.com/foo"), None);
        assert_eq!(
            spotify_playlist_id("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=x"),
            Some("37i9dQZF1DXcBWIGoYBM5M".to_owned())
        );
        assert_eq!(
            query_param("https://music.youtube.com/playlist?list=PL123&x=1", "list"),
            Some("PL123".to_owned())
        );
    }

    #[test]
    fn parses_spotify_embed_next_data() {
        let html = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Road Trip","coverArt":{"sources":[{"url":"small"},{"url":"big"}]},"trackList":[{"title":"Nightcall","subtitle":"Kavinsky","duration":258000},{"title":"","subtitle":"x"}]}}}}}}</script></html>"#;
        let (name, cover, entries) = parse_spotify_embed(html).expect("parses");
        assert_eq!(name, "Road Trip");
        assert_eq!(cover.as_deref(), Some("big"));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].artist, "Kavinsky");
        assert_eq!(entries[0].duration_secs, Some(258));
    }

    #[test]
    fn scoring_prefers_correct_title_artist_and_duration() {
        let entry = SpotifyEntry {
            title: "Nightcall".to_owned(),
            artist: "Kavinsky".to_owned(),
            duration_secs: Some(258),
        };
        let good = score_candidate(&entry, "Nightcall", "Kavinsky", Some(257));
        let wrong = score_candidate(&entry, "Nightcall (Cover)", "Random Guy", Some(400));
        assert!(good >= DEFAULT_MATCH_CONFIDENCE, "good={good}");
        assert!(wrong < good);
    }
}
