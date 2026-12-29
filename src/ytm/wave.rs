use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::client::{WaveLanguageFilter, WaveMixMode, WaveSeedPool, ytm_video_id};
use super::models::{LikeStatus, Track};
use crate::storage::config::SonaPaths;

const PROFILE_VERSION: u32 = 2;
const MAX_RECENT_LISTENS: usize = 400;
const MAX_TRACK_STATS: usize = 2_000;
const MAX_ARTIST_STATS: usize = 800;
const MAX_ALBUM_STATS: usize = 600;
const MAX_GENRE_STATS: usize = 200;
const MAX_ARTIST_GRAPH_NODES: usize = 600;
const MAX_ARTIST_GRAPH_EDGES: usize = 16;
const MAX_COOCCURRENCE_NODES: usize = 500;
const MAX_COOCCURRENCE_EDGES: usize = 14;
const MAX_RECENT_EXPOSURES: usize = 240;

/// Short-term preference half-life (captures emerging genres, new artists, recent obsession).
const SHORT_TERM_HALF_LIFE_DAYS: f32 = 3.5;
/// Long-term evergreen preference half-life (captures deep musical identity & nostalgia).
const LONG_TERM_HALF_LIFE_DAYS: f32 = 45.0;
/// Exposure cooldown half-life in hours so recently served wave tracks naturally cycle back later.
const EXPOSURE_COOLDOWN_HOURS: f32 = 18.0;

static PROFILE_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);
static PROFILE_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Listening outcome classified from actual heard playback time (excluding pauses and loading).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListenOutcome {
    Complete,
    Partial,
    MidSkip,
    EarlySkip,
}

/// A bounded local listening event, kept separate from Previous-button navigation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listen {
    pub track: Track,
    pub at: i64,
    pub weight: i8,
    #[serde(default)]
    pub heard_secs: u32,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub repeated: bool,
}

/// Live active-playback observer that accumulates only *actual playing* duration (excluding
/// loading/buffering and paused intervals) so skips vs completions are measured accurately.
pub struct Observation {
    pub track: Track,
    heard: Duration,
    playing_since: Option<Instant>,
    repeated: bool,
}

impl Observation {
    pub fn new(track: Track) -> Self {
        Self {
            track,
            heard: Duration::ZERO,
            playing_since: None,
            repeated: false,
        }
    }

    pub fn mark_repeated(&mut self) {
        self.repeated = true;
    }

    pub fn playing(&mut self, playing: bool, now: Instant) {
        if let Some(start) = self.playing_since.take() {
            self.heard += now.saturating_duration_since(start);
        }
        self.playing_since = playing.then_some(now);
    }

    pub fn heard_secs(&self, now: Instant) -> f32 {
        let extra = self
            .playing_since
            .map(|start| now.saturating_duration_since(start))
            .unwrap_or(Duration::ZERO);
        (self.heard + extra).as_secs_f32()
    }

    pub fn finish(mut self, now: Instant, at: i64, natural_end: bool) -> Option<Listen> {
        self.playing(false, now);
        let secs = self.heard.as_secs_f32();
        let fraction = self
            .track
            .duration_secs
            .filter(|&d| d > 0)
            .map(|d| (secs / d as f32).clamp(0.0, 1.5))
            .unwrap_or(0.0);

        let (weight, completed) = if secs < 1.0 {
            return None;
        } else if fraction >= 0.75 || (natural_end && secs >= 25.0) {
            (if self.repeated { 5 } else { 4 }, true)
        } else if secs >= 35.0 || fraction >= 0.42 {
            (2, false)
        } else if secs < 15.0 && !natural_end {
            (-4, false)
        } else if fraction > 0.0 && fraction < 0.30 && !natural_end {
            (-2, false)
        } else {
            return None;
        };

        Some(Listen {
            track: self.track,
            at,
            weight,
            heard_secs: secs.round() as u32,
            completed,
            repeated: self.repeated,
        })
    }
}

/// Time-of-day bucket (0=Night 00-06, 1=Morning 06-12, 2=Afternoon 12-18, 3=Evening 18-24).
pub fn time_bucket_from_unix_secs(unix_secs: i64) -> usize {
    let hour = ((unix_secs.rem_euclid(86_400)) / 3600) as usize;
    match hour {
        0..=5 => 0,
        6..=11 => 1,
        12..=17 => 2,
        _ => 3,
    }
}

/// Aggregated multi-horizon statistics for a single track.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackStats {
    pub play_count: u32,
    pub complete_count: u32,
    pub skip_count: u32,
    pub repeat_count: u32,
    pub short_score: f32,
    pub long_score: f32,
    pub last_updated_at: i64,
    pub last_played_at: i64,
    pub first_played_at: i64,
    pub time_buckets: [f32; 4],
    pub disliked: bool,
    pub playlist_adds: u16,
}

impl TrackStats {
    fn decayed_scores(&self, now: i64) -> (f32, f32) {
        if self.last_updated_at <= 0 {
            return (self.short_score, self.long_score);
        }
        let days = now.saturating_sub(self.last_updated_at).max(0) as f32 / 86_400.0;
        let short = self.short_score * (-days / SHORT_TERM_HALF_LIFE_DAYS).exp2();
        let long = self.long_score * (-days / LONG_TERM_HALF_LIFE_DAYS).exp2();
        (short, long)
    }

    fn apply_signal(&mut self, delta: f32, now: i64, bucket: usize) {
        let (s, l) = self.decayed_scores(now);
        self.short_score = (s + delta).clamp(-25.0, 40.0);
        self.long_score = (l + delta * 0.85).clamp(-25.0, 60.0);
        self.last_updated_at = now;
        if delta > 0.0 {
            self.time_buckets[bucket] = (self.time_buckets[bucket] * 0.92 + delta).min(30.0);
        } else {
            self.time_buckets[bucket] = (self.time_buckets[bucket] + delta * 0.35).max(-10.0);
        }
    }
}

/// Aggregated multi-horizon statistics for an artist (keyed by normalized lowercase artist name).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistStats {
    pub display_name: String,
    pub artist_id: Option<String>,
    pub play_count: u32,
    pub complete_count: u32,
    pub skip_count: u32,
    pub consecutive_skips: u16,
    pub short_score: f32,
    pub long_score: f32,
    pub last_updated_at: i64,
    pub last_played_at: i64,
    pub time_buckets: [f32; 4],
    pub genres: Vec<String>,
    pub saved: bool,
}

impl ArtistStats {
    pub fn decayed_scores(&self, now: i64) -> (f32, f32) {
        if self.last_updated_at <= 0 {
            return (self.short_score, self.long_score);
        }
        let days = now.saturating_sub(self.last_updated_at).max(0) as f32 / 86_400.0;
        let short = self.short_score * (-days / SHORT_TERM_HALF_LIFE_DAYS).exp2();
        let long = self.long_score * (-days / LONG_TERM_HALF_LIFE_DAYS).exp2();
        (short, long)
    }

    fn apply_signal(&mut self, delta: f32, now: i64, bucket: usize) {
        let (s, l) = self.decayed_scores(now);
        self.short_score = (s + delta).clamp(-30.0, 60.0);
        self.long_score = (l + delta * 0.85).clamp(-30.0, 100.0);
        self.last_updated_at = now;
        if delta > 0.0 {
            self.time_buckets[bucket] = (self.time_buckets[bucket] * 0.94 + delta).min(40.0);
        }
    }

    pub fn completion_rate(&self) -> f32 {
        let total = self.complete_count + self.skip_count;
        if total == 0 {
            0.65
        } else {
            self.complete_count as f32 / total as f32
        }
    }

    /// Rising taste-shift velocity: positive when user recently began listening to this artist
    /// much more than their historical baseline.
    pub fn momentum(&self, now: i64) -> f32 {
        let (short, long) = self.decayed_scores(now);
        if short <= 1.0 {
            return 0.0;
        }
        (short - long * 0.45).max(0.0)
    }
}

/// Aggregated multi-horizon statistics for an album.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumStats {
    pub short_score: f32,
    pub long_score: f32,
    pub last_updated_at: i64,
    pub saved: bool,
}

impl AlbumStats {
    fn decayed(&self, now: i64) -> f32 {
        if self.last_updated_at <= 0 {
            return self.short_score * 0.5 + self.long_score * 0.5;
        }
        let days = now.saturating_sub(self.last_updated_at).max(0) as f32 / 86_400.0;
        let s = self.short_score * (-days / SHORT_TERM_HALF_LIFE_DAYS).exp2();
        let l = self.long_score * (-days / LONG_TERM_HALF_LIFE_DAYS).exp2();
        s * 0.55 + l * 0.45 + if self.saved { 3.5 } else { 0.0 }
    }

    fn apply_signal(&mut self, delta: f32, now: i64) {
        let days = if self.last_updated_at > 0 {
            now.saturating_sub(self.last_updated_at).max(0) as f32 / 86_400.0
        } else {
            0.0
        };
        let s = self.short_score * (-days / SHORT_TERM_HALF_LIFE_DAYS).exp2();
        let l = self.long_score * (-days / LONG_TERM_HALF_LIFE_DAYS).exp2();
        self.short_score = (s + delta).clamp(-20.0, 40.0);
        self.long_score = (l + delta * 0.85).clamp(-20.0, 60.0);
        self.last_updated_at = now;
    }
}

/// Aggregated multi-horizon statistics for a genre or subgenre token.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GenreStats {
    pub short_score: f32,
    pub long_score: f32,
    pub skip_count: u32,
    pub complete_count: u32,
    pub last_updated_at: i64,
    pub time_buckets: [f32; 4],
}

impl GenreStats {
    pub fn decayed_scores(&self, now: i64) -> (f32, f32) {
        if self.last_updated_at <= 0 {
            return (self.short_score, self.long_score);
        }
        let days = now.saturating_sub(self.last_updated_at).max(0) as f32 / 86_400.0;
        let short = self.short_score * (-days / SHORT_TERM_HALF_LIFE_DAYS).exp2();
        let long = self.long_score * (-days / LONG_TERM_HALF_LIFE_DAYS).exp2();
        (short, long)
    }

    fn apply_signal(&mut self, delta: f32, now: i64, bucket: usize) {
        let (s, l) = self.decayed_scores(now);
        self.short_score = (s + delta).clamp(-25.0, 50.0);
        self.long_score = (l + delta * 0.85).clamp(-25.0, 90.0);
        self.last_updated_at = now;
        if delta > 0.0 {
            self.time_buckets[bucket] = (self.time_buckets[bucket] * 0.94 + delta).min(40.0);
        }
    }

    pub fn momentum(&self, now: i64) -> f32 {
        let (short, long) = self.decayed_scores(now);
        if short <= 0.8 {
            return 0.0;
        }
        (short - long * 0.45).max(0.0)
    }
}

/// Weighted edge in the artist similarity or track co-occurrence graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub target: String,
    pub weight: f32,
}

/// Persistent exposure record preventing wave refreshes from repeating recently served tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExposureRecord {
    pub track_id: String,
    pub canonical_key: String,
    pub at: i64,
}

/// Durable, bounded personal taste profile saved atomically to `%APPDATA%\Sona\data\taste_profile.json`
/// independently of `continue_where_left_off`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TasteProfile {
    pub version: u32,
    pub tracks: HashMap<String, TrackStats>,
    pub artists: HashMap<String, ArtistStats>,
    pub albums: HashMap<String, AlbumStats>,
    pub genres: HashMap<String, GenreStats>,
    /// Weighted artist-to-artist similarity & collaboration graph (artist_key -> top-K neighbors).
    pub artist_graph: HashMap<String, Vec<GraphEdge>>,
    /// Weighted item-to-item collaborative co-occurrence graph (track_id -> top-K neighbors).
    pub track_cooccurrence: HashMap<String, Vec<GraphEdge>>,
    /// Chronological bounded listen log for seed selection and detailed sequence analysis.
    pub listens: Vec<Listen>,
    /// Recently served wave tracks with timestamps so refreshes keep rotating cleanly.
    pub recent_exposures: Vec<ExposureRecord>,
    /// Last completed track ID (used to construct positive sequential transition edges).
    pub last_completed_track_id: Option<String>,
    pub last_completed_artist: Option<String>,
}

impl Default for TasteProfile {
    fn default() -> Self {
        Self {
            version: PROFILE_VERSION,
            tracks: HashMap::new(),
            artists: HashMap::new(),
            albums: HashMap::new(),
            genres: HashMap::new(),
            artist_graph: HashMap::new(),
            track_cooccurrence: HashMap::new(),
            listens: Vec::new(),
            recent_exposures: Vec::new(),
            last_completed_track_id: None,
            last_completed_artist: None,
        }
    }
}

/// Ephemeral real-time session context that adapts immediately within the active listening session
/// (e.g. consecutive skips cool that direction immediately; recent completions steer energy/artists).
#[derive(Debug, Clone, Default)]
pub struct SessionContext {
    pub recent_track_ids: Vec<String>,
    pub recent_canonical_keys: Vec<String>,
    pub skipped_artists: HashMap<String, f32>,
    pub skipped_genres: HashMap<String, f32>,
    pub skipped_tracks: HashSet<String>,
    pub positive_artists: HashMap<String, f32>,
    pub positive_genres: HashMap<String, f32>,
    pub consecutive_skips: u32,
    pub last_played_track: Option<Track>,
}

impl SessionContext {
    pub fn record_play_started(&mut self, track: &Track) {
        self.last_played_track = Some(track.clone());
        if !self.recent_track_ids.iter().any(|id| id == &track.id) {
            self.recent_track_ids.push(track.id.clone());
            if self.recent_track_ids.len() > 64 {
                self.recent_track_ids.remove(0);
            }
        }
        let key = canonical_song_key(track);
        if !self.recent_canonical_keys.iter().any(|k| k == &key) {
            self.recent_canonical_keys.push(key);
            if self.recent_canonical_keys.len() > 64 {
                self.recent_canonical_keys.remove(0);
            }
        }
    }

    pub fn record_listen(&mut self, listen: &Listen, inferred_genres: &[String]) {
        let artists = normalized_artists(&listen.track);
        if listen.weight > 0 {
            self.consecutive_skips = 0;
            let boost = if listen.completed { 2.4 } else { 1.1 };
            for a in &artists {
                *self.positive_artists.entry(a.clone()).or_default() += boost;
                if let Some(neg) = self.skipped_artists.get_mut(a) {
                    *neg = (*neg * 0.4).max(0.0);
                }
            }
            for g in listen
                .track
                .genres
                .iter()
                .map(|s| normalize_token(s))
                .chain(inferred_genres.iter().cloned())
            {
                if !g.is_empty() {
                    *self.positive_genres.entry(g.clone()).or_default() += boost * 0.7;
                }
            }
        } else if listen.weight < 0 {
            self.consecutive_skips = self.consecutive_skips.saturating_add(1);
            let streak_mult = 1.0 + (self.consecutive_skips.min(4) as f32) * 0.35;
            let penalty = (listen.weight.unsigned_abs() as f32 * 0.75) * streak_mult;
            self.skipped_tracks.insert(listen.track.id.clone());
            for a in &artists {
                *self.skipped_artists.entry(a.clone()).or_default() += penalty;
            }
            for g in listen
                .track
                .genres
                .iter()
                .map(|s| normalize_token(s))
                .chain(inferred_genres.iter().cloned())
            {
                if !g.is_empty() {
                    *self.skipped_genres.entry(g).or_default() += penalty * 0.55;
                }
            }
        }
    }

    pub fn record_dislike(&mut self, track: &Track, inferred_genres: &[String]) {
        self.skipped_tracks.insert(track.id.clone());
        for a in normalized_artists(track) {
            *self.skipped_artists.entry(a).or_default() += 8.0;
        }
        for g in track
            .genres
            .iter()
            .map(|s| normalize_token(s))
            .chain(inferred_genres.iter().cloned())
        {
            if !g.is_empty() {
                *self.skipped_genres.entry(g).or_default() += 3.5;
            }
        }
    }

    pub fn record_like(&mut self, track: &Track, liked: bool, inferred_genres: &[String]) {
        let artists = normalized_artists(track);
        if liked {
            self.skipped_tracks.remove(&track.id);
            for a in &artists {
                *self.positive_artists.entry(a.clone()).or_default() += 3.5;
                self.skipped_artists.remove(a);
            }
            for g in track
                .genres
                .iter()
                .map(|s| normalize_token(s))
                .chain(inferred_genres.iter().cloned())
            {
                if !g.is_empty() {
                    *self.positive_genres.entry(g).or_default() += 2.0;
                }
            }
        } else {
            for a in &artists {
                *self.skipped_artists.entry(a.clone()).or_default() += 1.5;
            }
        }
    }
}

/// Candidate origin & provenance metadata so the ranker can compute multi-seed collaborative
/// consensus, mood alignment, and discovery classification accurately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateOrigin {
    /// From personalized YouTube Music track radio seeded by one of the user's seed tracks.
    SeedRadio { seed_idx: u8 },
    /// From YouTube Music `music_related` tracks for a seed.
    SeedRelated { seed_idx: u8 },
    /// From a 1-hop related/similar artist's top tracks or artist radio (true artist discovery!).
    ArtistDiscovery,
    /// From a genre/mood playlist or genre exploration search.
    GenreOrMood,
    /// Familiar anchor from user's own likes/playlists/library/throwbacks.
    FamiliarAnchor,
    /// Local or SoundCloud library candidate.
    LibraryPool,
}

#[derive(Debug, Clone)]
pub struct CandidateBatch {
    pub origin: CandidateOrigin,
    pub seed_artist: Option<String>,
    pub inferred_genres: Vec<String>,
    pub tracks: Vec<Track>,
}

/// Multi-cluster seed slot selected for generating the Personal Wave.
#[derive(Debug, Clone)]
pub struct SelectedSeed {
    pub track: Track,
    pub role: SeedRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedRole {
    SessionMomentum,
    EvergreenFavorite,
    ExplorationOrThrowback,
    CollaborativeOrPlaylist,
}

impl TasteProfile {
    pub fn load_or_default() -> Self {
        let Some(path) = SonaPaths::default_root().map(|p| p.taste_profile_file()) else {
            return Self::default();
        };
        Self::load_from(&path).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        self.write_snapshot(
            path,
            PROFILE_SAVE_SEQ
                .fetch_add(1, Ordering::SeqCst)
                .wrapping_add(1),
        )
    }

    fn write_snapshot(&self, path: &Path, seq: u64) -> anyhow::Result<()> {
        let _lock = PROFILE_WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        if PROFILE_SAVE_SEQ.load(Ordering::SeqCst) != seq {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        if let Err(err) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(path);
            std::fs::rename(&tmp, path).map_err(|e| anyhow::anyhow!("{err}; {e}"))?;
        }
        Ok(())
    }

    pub fn save_in_background(&self) {
        let Some(path) = SonaPaths::default_root().map(|p| p.taste_profile_file()) else {
            return;
        };
        let snapshot = self.clone();
        let seq = PROFILE_SAVE_SEQ
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        tokio::task::spawn_blocking(move || {
            if let Err(err) = snapshot.write_snapshot(&path, seq) {
                tracing::debug!(error = %err, "Failed to persist taste_profile.json");
            }
        });
    }

    /// Migrates legacy `PlaybackSession.listens` into `TasteProfile` once if the profile is empty.
    pub fn bootstrap_from_legacy_listens(&mut self, listens: &[Listen]) {
        if !self.listens.is_empty() || listens.is_empty() {
            return;
        }
        for listen in listens {
            self.record_listen(listen.clone());
        }
    }

    /// Inferred genres for a track (explicit track genres + genres learned for its artists).
    pub fn genres_for_track(&self, track: &Track) -> Vec<String> {
        let mut out = Vec::new();
        for g in &track.genres {
            let norm = normalize_token(g);
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
            }
        }
        for a in normalized_artists(track) {
            if let Some(st) = self.artists.get(&a) {
                for g in &st.genres {
                    if !out.contains(g) {
                        out.push(g.clone());
                    }
                }
            }
        }
        out
    }

    /// Records a finished track listen, updating multi-horizon scores, repeat counts,
    /// skip streaks, time-of-day histograms, and sequential collaborative edges.
    pub fn record_listen(&mut self, listen: Listen) {
        let now = listen.at;
        let bucket = time_bucket_from_unix_secs(now);
        let weight = f32::from(listen.weight);

        // Resurgence detection: playing a once-loved track again after >= 21 quiet days!
        let resurgence_bonus = self
            .tracks
            .get(&listen.track.id)
            .filter(|st| {
                weight > 0.0
                    && st.long_score >= 2.5
                    && st.last_played_at > 0
                    && now.saturating_sub(st.last_played_at) >= 21 * 86_400
            })
            .map(|_| 2.5)
            .unwrap_or(0.0);

        let repeat_same_day = self.tracks.get(&listen.track.id).is_some_and(|st| {
            weight > 0.0 && st.last_played_at > 0 && now.saturating_sub(st.last_played_at) <= 86_400
        });

        let effective_delta = weight
            + resurgence_bonus
            + if listen.repeated || repeat_same_day {
                1.5
            } else {
                0.0
            };

        // 1. Track stats
        let t_stats = self.tracks.entry(listen.track.id.clone()).or_default();
        if t_stats.first_played_at == 0 {
            t_stats.first_played_at = now;
        }
        t_stats.last_played_at = now;
        t_stats.play_count = t_stats.play_count.saturating_add(1);
        if listen.completed {
            t_stats.complete_count = t_stats.complete_count.saturating_add(1);
            t_stats.disliked = false;
        } else if listen.weight < 0 {
            t_stats.skip_count = t_stats.skip_count.saturating_add(1);
        }
        if listen.repeated || repeat_same_day {
            t_stats.repeat_count = t_stats.repeat_count.saturating_add(1);
        }
        t_stats.apply_signal(effective_delta, now, bucket);

        // 2. Artist stats + multi-artist collaboration edges
        let artist_keys = normalized_artists(&listen.track);
        let inferred_genres = self.genres_for_track(&listen.track);
        for (idx, a_key) in artist_keys.iter().enumerate() {
            let display = listen
                .track
                .artists
                .get(idx)
                .map(|a| a.name.trim().to_owned())
                .unwrap_or_else(|| a_key.clone());
            let a_id = listen.track.artists.get(idx).and_then(|a| a.id.clone());
            let a_stats = self.artists.entry(a_key.clone()).or_default();
            if a_stats.display_name.is_empty() {
                a_stats.display_name = display;
            }
            if a_stats.artist_id.is_none() && a_id.is_some() {
                a_stats.artist_id = a_id;
            }
            a_stats.last_played_at = now;
            a_stats.play_count = a_stats.play_count.saturating_add(1);
            if listen.completed {
                a_stats.complete_count = a_stats.complete_count.saturating_add(1);
                a_stats.consecutive_skips = 0;
            } else if listen.weight <= -3 {
                a_stats.skip_count = a_stats.skip_count.saturating_add(1);
                a_stats.consecutive_skips = a_stats.consecutive_skips.saturating_add(1);
            } else if listen.weight > 0 {
                a_stats.consecutive_skips = 0;
            }
            // Featured artists get slightly softer signal than primary artist.
            let artist_mult = if idx == 0 { 1.0 } else { 0.6 };
            a_stats.apply_signal(effective_delta * artist_mult, now, bucket);
            for g in &listen.track.genres {
                let norm = normalize_token(g);
                if !norm.is_empty() && a_stats.genres.len() < 12 && !a_stats.genres.contains(&norm)
                {
                    a_stats.genres.push(norm);
                }
            }
        }

        // Featured artists on the same track form strong artist-graph edges!
        if artist_keys.len() >= 2 {
            for i in 0..artist_keys.len() {
                for j in (i + 1)..artist_keys.len() {
                    self.add_artist_edge(&artist_keys[i], &artist_keys[j], 2.2);
                }
            }
        }

        // 3. Album stats
        if let Some(album) = &listen.track.album
            && !album.id.is_empty()
        {
            self.albums
                .entry(album.id.clone())
                .or_default()
                .apply_signal(effective_delta * 0.85, now);
        }

        // 4. Genre stats
        for g in &inferred_genres {
            let g_stats = self.genres.entry(g.clone()).or_default();
            if listen.completed {
                g_stats.complete_count = g_stats.complete_count.saturating_add(1);
            } else if listen.weight < 0 {
                g_stats.skip_count = g_stats.skip_count.saturating_add(1);
            }
            g_stats.apply_signal(effective_delta * 0.75, now, bucket);
        }

        // 5. Sequential session co-occurrence edges when two positive tracks are played back-to-back!
        if listen.weight > 0 {
            if let Some(prev_id) = self.last_completed_track_id.clone()
                && prev_id != listen.track.id
            {
                self.add_cooccurrence_edge(&prev_id, &listen.track.id, 1.5);
            }
            if let Some(prev_artist) = self.last_completed_artist.clone()
                && let Some(curr_artist) = artist_keys.first()
                && &prev_artist != curr_artist
            {
                self.add_artist_edge(&prev_artist, curr_artist, 0.9);
            }
            self.last_completed_track_id = Some(listen.track.id.clone());
            self.last_completed_artist = artist_keys.first().cloned();
        }

        self.listens.push(listen);
        if self.listens.len() > MAX_RECENT_LISTENS {
            let excess = self.listens.len() - MAX_RECENT_LISTENS;
            self.listens.drain(..excess);
        }

        self.prune_bounds(now);
    }

    /// Explicit like / unlike signal.
    pub fn record_like(&mut self, track: &Track, liked: bool, now: i64) {
        let bucket = time_bucket_from_unix_secs(now);
        let delta = if liked { 6.0 } else { -2.5 };
        let t_stats = self.tracks.entry(track.id.clone()).or_default();
        if liked {
            t_stats.disliked = false;
        }
        t_stats.apply_signal(delta, now, bucket);

        for (idx, a_key) in normalized_artists(track).into_iter().enumerate() {
            let a_stats = self.artists.entry(a_key).or_default();
            if liked {
                a_stats.consecutive_skips = 0;
            }
            a_stats.apply_signal(delta * if idx == 0 { 0.8 } else { 0.45 }, now, bucket);
        }
        if let Some(album) = &track.album
            && !album.id.is_empty()
        {
            self.albums
                .entry(album.id.clone())
                .or_default()
                .apply_signal(delta * 0.6, now);
        }
        for g in self.genres_for_track(track) {
            self.genres
                .entry(g)
                .or_default()
                .apply_signal(delta * 0.55, now, bucket);
        }
    }

    /// Explicit local dislike / "Меньше такого" feedback: immediately excludes the track and
    /// strongly cools its artist and genres.
    pub fn record_dislike(&mut self, track: &Track, now: i64) {
        let bucket = time_bucket_from_unix_secs(now);
        let t_stats = self.tracks.entry(track.id.clone()).or_default();
        t_stats.disliked = true;
        t_stats.skip_count = t_stats.skip_count.saturating_add(2);
        t_stats.apply_signal(-12.0, now, bucket);

        for (idx, a_key) in normalized_artists(track).into_iter().enumerate() {
            let a_stats = self.artists.entry(a_key).or_default();
            a_stats.consecutive_skips = a_stats.consecutive_skips.saturating_add(2);
            a_stats.apply_signal(if idx == 0 { -4.5 } else { -2.0 }, now, bucket);
        }
        for g in self.genres_for_track(track) {
            self.genres
                .entry(g)
                .or_default()
                .apply_signal(-1.8, now, bucket);
        }
    }

    /// Explicit playlist addition signal + playlist co-occurrence graph enrichment.
    pub fn record_playlist_add(&mut self, track: &Track, siblings: &[Track], now: i64) {
        let bucket = time_bucket_from_unix_secs(now);
        let t_stats = self.tracks.entry(track.id.clone()).or_default();
        t_stats.playlist_adds = t_stats.playlist_adds.saturating_add(1);
        t_stats.disliked = false;
        t_stats.apply_signal(4.5, now, bucket);

        let curr_artists = normalized_artists(track);
        for (idx, a_key) in curr_artists.iter().enumerate() {
            let a_stats = self.artists.entry(a_key.clone()).or_default();
            a_stats.apply_signal(if idx == 0 { 3.5 } else { 1.8 }, now, bucket);
        }

        for sib in siblings.iter().rev().take(12) {
            if sib.id != track.id {
                self.add_cooccurrence_edge(&track.id, &sib.id, 1.8);
                if let (Some(a1), Some(a2)) =
                    (curr_artists.first(), normalized_artists(sib).first())
                    && a1 != a2
                {
                    self.add_artist_edge(a1, a2, 1.2);
                }
            }
        }
    }

    /// Enriches the persistent artist similarity graph & learned artist genres from YouTube Music
    /// `music_related`, `music_artist`, playlists, or multi-artist tracks.
    pub fn ingest_artist_relationships(
        &mut self,
        seed_artist: &str,
        related_artists: &[(Option<String>, String)],
        inferred_genres: &[String],
    ) {
        let seed_key = normalize_token(seed_artist);
        if seed_key.is_empty() || is_generic_artist(&seed_key) {
            return;
        }
        if !inferred_genres.is_empty() {
            let entry = self.artists.entry(seed_key.clone()).or_default();
            if entry.display_name.is_empty() {
                entry.display_name = seed_artist.trim().to_owned();
            }
            for g in inferred_genres {
                let norm = normalize_token(g);
                if !norm.is_empty() && entry.genres.len() < 12 && !entry.genres.contains(&norm) {
                    entry.genres.push(norm);
                }
            }
        }
        for (rel_id, rel_name) in related_artists.iter().take(12) {
            let rel_key = normalize_token(rel_name);
            if rel_key.is_empty() || rel_key == seed_key || is_generic_artist(&rel_key) {
                continue;
            }
            self.add_artist_edge(&seed_key, &rel_key, 2.0);
            if let Some(id) = rel_id {
                let entry = self.artists.entry(rel_key).or_default();
                if entry.display_name.is_empty() {
                    entry.display_name = rel_name.trim().to_owned();
                }
                if entry.artist_id.is_none() {
                    entry.artist_id = Some(id.clone());
                }
            }
        }
    }

    /// Ingests co-occurrence relationships from the user's playlists and saved artists/albums.
    pub fn ingest_library_signals(
        &mut self,
        saved_artist_names: &[(Option<String>, String)],
        saved_album_ids: &[String],
        playlists: &[Vec<Track>],
    ) {
        for (id, name) in saved_artist_names {
            let key = normalize_token(name);
            if key.is_empty() || is_generic_artist(&key) {
                continue;
            }
            let entry = self.artists.entry(key).or_default();
            entry.saved = true;
            if entry.display_name.is_empty() {
                entry.display_name = name.trim().to_owned();
            }
            if entry.artist_id.is_none() && id.is_some() {
                entry.artist_id = id.clone();
            }
        }
        for album_id in saved_album_ids {
            if !album_id.is_empty() {
                self.albums.entry(album_id.clone()).or_default().saved = true;
            }
        }
        // Extract bounded playlist artist/track co-occurrence (sliding window of 4 tracks).
        for pl in playlists.iter().take(20) {
            for window in pl.windows(2).take(40) {
                let t1 = &window[0];
                let t2 = &window[1];
                if t1.id != t2.id {
                    self.add_cooccurrence_edge(&t1.id, &t2.id, 0.8);
                }
                if let (Some(a1), Some(a2)) = (
                    normalized_artists(t1).first(),
                    normalized_artists(t2).first(),
                ) && a1 != a2
                    && !is_generic_artist(a1)
                    && !is_generic_artist(a2)
                {
                    self.add_artist_edge(a1, a2, 0.7);
                }
            }
        }
    }

    /// Records wave tracks shown/served to the user so subsequent refreshes rotate cleanly.
    pub fn record_exposures(&mut self, tracks: &[Track], now: i64) {
        for track in tracks.iter().take(48) {
            let canonical_key = canonical_song_key(track);
            if let Some(existing) = self
                .recent_exposures
                .iter_mut()
                .find(|e| e.track_id == track.id || e.canonical_key == canonical_key)
            {
                existing.at = now;
            } else {
                self.recent_exposures.push(ExposureRecord {
                    track_id: track.id.clone(),
                    canonical_key,
                    at: now,
                });
            }
        }
        if self.recent_exposures.len() > MAX_RECENT_EXPOSURES {
            self.recent_exposures.sort_by_key(|e| e.at);
            let excess = self.recent_exposures.len() - MAX_RECENT_EXPOSURES;
            self.recent_exposures.drain(..excess);
        }
    }

    /// Finds candidate 1-hop related artists in the graph that the user has NEVER played (or barely
    /// heard), ranked by weighted connection strength to the user's loved artists.
    pub fn discover_adjacent_artists(
        &self,
        now: i64,
        limit: usize,
    ) -> Vec<(String, Option<String>, f32)> {
        let mut scores: HashMap<String, f32> = HashMap::new();
        for (src_artist, edges) in &self.artist_graph {
            let Some(src_stats) = self.artists.get(src_artist) else {
                continue;
            };
            let (short, long) = src_stats.decayed_scores(now);
            let src_strength =
                (short * 0.55 + long * 0.45 + if src_stats.saved { 4.0 } else { 0.0 }).max(0.0);
            if src_strength < 1.5 || src_stats.consecutive_skips >= 2 {
                continue;
            }
            for edge in edges {
                let target_plays = self
                    .artists
                    .get(&edge.target)
                    .map(|s| s.play_count)
                    .unwrap_or(0);
                let target_skips = self
                    .artists
                    .get(&edge.target)
                    .map(|s| s.consecutive_skips)
                    .unwrap_or(0);
                if target_plays > 2 || target_skips >= 2 || is_generic_artist(&edge.target) {
                    continue;
                }
                let novelty_mult = if target_plays == 0 { 1.35 } else { 0.85 };
                *scores.entry(edge.target.clone()).or_default() +=
                    (src_strength / 6.0).tanh() * edge.weight * novelty_mult;
            }
        }

        let mut ranked: Vec<(String, Option<String>, f32)> = scores
            .into_iter()
            .map(|(key, score)| {
                let st = self.artists.get(&key);
                let display = st
                    .map(|s| s.display_name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| key.clone());
                let id = st.and_then(|s| s.artist_id.clone());
                (display, id, score)
            })
            .collect();
        ranked.sort_by(|a, b| b.2.total_cmp(&a.2));
        ranked.truncate(limit);
        ranked
    }

    /// Top emerging genres (strong recent momentum) for genre discovery.
    pub fn rising_genres(&self, now: i64, limit: usize) -> Vec<String> {
        let mut items: Vec<(&String, f32)> = self
            .genres
            .iter()
            .filter_map(|(g, st)| {
                let m = st.momentum(now);
                let (s, l) = st.decayed_scores(now);
                let total = m * 1.4 + s * 0.5 + l * 0.25;
                (total > 1.2).then_some((g, total))
            })
            .collect();
        items.sort_by(|a, b| b.1.total_cmp(&a.1));
        items
            .into_iter()
            .take(limit)
            .map(|(g, _)| g.clone())
            .collect()
    }

    fn add_artist_edge(&mut self, a: &str, b: &str, weight: f32) {
        if a.is_empty() || b.is_empty() || a == b {
            return;
        }
        insert_bounded_edge(&mut self.artist_graph, a, b, weight, MAX_ARTIST_GRAPH_EDGES);
        insert_bounded_edge(&mut self.artist_graph, b, a, weight, MAX_ARTIST_GRAPH_EDGES);
    }

    fn add_cooccurrence_edge(&mut self, a: &str, b: &str, weight: f32) {
        if a.is_empty() || b.is_empty() || a == b {
            return;
        }
        insert_bounded_edge(
            &mut self.track_cooccurrence,
            a,
            b,
            weight,
            MAX_COOCCURRENCE_EDGES,
        );
        insert_bounded_edge(
            &mut self.track_cooccurrence,
            b,
            a,
            weight,
            MAX_COOCCURRENCE_EDGES,
        );
    }

    fn prune_bounds(&mut self, now: i64) {
        if self.tracks.len() > MAX_TRACK_STATS {
            let mut entries: Vec<(String, f32)> = self
                .tracks
                .iter()
                .map(|(k, v)| {
                    let (s, l) = v.decayed_scores(now);
                    let keep = if v.disliked { 100.0 } else { s.abs() + l.abs() };
                    (k.clone(), keep)
                })
                .collect();
            entries.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep_set: HashSet<String> = entries
                .into_iter()
                .take(MAX_TRACK_STATS * 4 / 5)
                .map(|(k, _)| k)
                .collect();
            self.tracks.retain(|k, _| keep_set.contains(k));
        }
        if self.artists.len() > MAX_ARTIST_STATS {
            let mut entries: Vec<(String, f32)> = self
                .artists
                .iter()
                .map(|(k, v)| {
                    let (s, l) = v.decayed_scores(now);
                    let keep = s.abs() + l.abs() + if v.saved { 50.0 } else { 0.0 };
                    (k.clone(), keep)
                })
                .collect();
            entries.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep_set: HashSet<String> = entries
                .into_iter()
                .take(MAX_ARTIST_STATS * 4 / 5)
                .map(|(k, _)| k)
                .collect();
            self.artists.retain(|k, _| keep_set.contains(k));
        }
        if self.albums.len() > MAX_ALBUM_STATS {
            let mut entries: Vec<(String, f32)> = self
                .albums
                .iter()
                .map(|(k, v)| (k.clone(), v.decayed(now).abs()))
                .collect();
            entries.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep_set: HashSet<String> = entries
                .into_iter()
                .take(MAX_ALBUM_STATS * 4 / 5)
                .map(|(k, _)| k)
                .collect();
            self.albums.retain(|k, _| keep_set.contains(k));
        }
        if self.genres.len() > MAX_GENRE_STATS {
            let mut entries: Vec<(String, f32)> = self
                .genres
                .iter()
                .map(|(k, v)| {
                    let (s, l) = v.decayed_scores(now);
                    (k.clone(), s.abs() + l.abs())
                })
                .collect();
            entries.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep_set: HashSet<String> = entries
                .into_iter()
                .take(MAX_GENRE_STATS * 4 / 5)
                .map(|(k, _)| k)
                .collect();
            self.genres.retain(|k, _| keep_set.contains(k));
        }
        if self.artist_graph.len() > MAX_ARTIST_GRAPH_NODES {
            let mut keys: Vec<(String, f32)> = self
                .artist_graph
                .iter()
                .map(|(k, edges)| (k.clone(), edges.iter().map(|e| e.weight).sum()))
                .collect();
            keys.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep_set: HashSet<String> = keys
                .into_iter()
                .take(MAX_ARTIST_GRAPH_NODES * 4 / 5)
                .map(|(k, _)| k)
                .collect();
            self.artist_graph.retain(|k, _| keep_set.contains(k));
        }
        if self.track_cooccurrence.len() > MAX_COOCCURRENCE_NODES {
            let mut keys: Vec<(String, f32)> = self
                .track_cooccurrence
                .iter()
                .map(|(k, edges)| (k.clone(), edges.iter().map(|e| e.weight).sum()))
                .collect();
            keys.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep_set: HashSet<String> = keys
                .into_iter()
                .take(MAX_COOCCURRENCE_NODES * 4 / 5)
                .map(|(k, _)| k)
                .collect();
            self.track_cooccurrence.retain(|k, _| keep_set.contains(k));
        }
    }
}

fn insert_bounded_edge(
    graph: &mut HashMap<String, Vec<GraphEdge>>,
    from: &str,
    to: &str,
    weight: f32,
    max_edges: usize,
) {
    let edges = graph.entry(from.to_owned()).or_default();
    if let Some(existing) = edges.iter_mut().find(|e| e.target == to) {
        existing.weight = (existing.weight + weight).min(20.0);
    } else {
        edges.push(GraphEdge {
            target: to.to_owned(),
            weight: weight.min(20.0),
        });
    }
    if edges.len() > max_edges {
        edges.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        edges.truncate(max_edges);
    }
}

// ============================================================================
// Multi-Signal Hybrid Taste Evaluator & Radio Flow Sequencer
// ============================================================================

/// Compiled taste snapshot combining persistent `TasteProfile`, current `WaveSeedPool`,
/// real-time `SessionContext`, and time-of-day context for fast O(1) candidate scoring.
#[derive(Default)]
pub struct Taste {
    now: i64,
    tracks: HashMap<String, f32>,
    track_long_scores: HashMap<String, f32>,
    track_last_played: HashMap<String, i64>,
    track_play_counts: HashMap<String, u32>,
    disliked_tracks: HashSet<String>,
    artists: HashMap<String, f32>,
    artist_momentum: HashMap<String, f32>,
    artist_skip_penalty: HashMap<String, f32>,
    artist_genres: HashMap<String, Vec<String>>,
    albums: HashMap<String, f32>,
    genres: HashMap<String, f32>,
    genre_momentum: HashMap<String, f32>,
    genre_skip_penalty: HashMap<String, f32>,
    artist_graph: HashMap<String, Vec<GraphEdge>>,
    track_cooccurrence: HashMap<String, Vec<GraphEdge>>,
    /// Co-occurrence-boosted candidate track IDs computed from user's top tracks.
    collaborative_track_scores: HashMap<String, f32>,
    /// 1-hop graph-boosted artist affinities computed from `artist_graph`.
    graph_artist_scores: HashMap<String, f32>,
    /// Tracks played very recently (strong anti-repeat cooldown).
    recent_ids: HashSet<String>,
    recent_keys: HashSet<String>,
    /// Exposed wave tracks with decayed exposure penalty (in `0.0..=1.0`).
    exposure_penalty: HashMap<String, f32>,
    /// Known track IDs & canonical keys (for Discovery novelty filtering).
    known_ids: HashSet<String>,
    known_keys: HashSet<String>,
    /// User's typical track duration in seconds (median-like anchor for pacing).
    typical_duration_secs: f32,
    /// Optional track language filter (`Any`, `Ru`, `En`).
    language_filter: WaveLanguageFilter,
}

impl Taste {
    pub fn from_pool(pool: &WaveSeedPool, now: i64) -> Self {
        let time_bucket = time_bucket_from_unix_secs(now);
        let mut taste = Self {
            now,
            typical_duration_secs: 215.0,
            language_filter: pool.language_filter,
            ..Default::default()
        };

        // 1. Hydrate from durable TasteProfile (multi-horizon short+long + time-of-day + graph).
        if let Some(profile) = &pool.profile {
            taste.artist_graph = profile.artist_graph.clone();
            taste.track_cooccurrence = profile.track_cooccurrence.clone();

            for (id, st) in &profile.tracks {
                let (short, long) = st.decayed_scores(now);
                let tod_bonus = (st.time_buckets[time_bucket] / 6.0).tanh() * 0.9;
                let combined = short * 0.60 + long * 0.40 + tod_bonus;
                *taste.tracks.entry(id.clone()).or_default() += combined;
                taste.track_long_scores.insert(id.clone(), long);
                taste
                    .track_last_played
                    .insert(id.clone(), st.last_played_at);
                taste.track_play_counts.insert(id.clone(), st.play_count);
                if st.disliked {
                    taste.disliked_tracks.insert(id.clone());
                }
                if st.play_count > 0 {
                    taste.known_ids.insert(id.clone());
                }
            }

            for (key, st) in &profile.artists {
                let (short, long) = st.decayed_scores(now);
                let tod_bonus = (st.time_buckets[time_bucket] / 8.0).tanh() * 0.8;
                let saved_bonus = if st.saved { 3.5 } else { 0.0 };
                let combined = short * 0.58 + long * 0.42 + tod_bonus + saved_bonus;
                *taste.artists.entry(key.clone()).or_default() += combined;
                let mom = st.momentum(now);
                if mom > 0.5 {
                    taste.artist_momentum.insert(key.clone(), mom);
                }
                if st.consecutive_skips > 0 {
                    *taste.artist_skip_penalty.entry(key.clone()).or_default() +=
                        (st.consecutive_skips as f32 * 1.6).min(6.0);
                } else if st.skip_count >= 3 && st.completion_rate() < 0.35 {
                    *taste.artist_skip_penalty.entry(key.clone()).or_default() += 2.2;
                }
                if !st.genres.is_empty() {
                    taste.artist_genres.insert(key.clone(), st.genres.clone());
                }
            }

            for (id, st) in &profile.albums {
                *taste.albums.entry(id.clone()).or_default() += st.decayed(now);
            }

            for (g, st) in &profile.genres {
                let (short, long) = st.decayed_scores(now);
                let tod_bonus = (st.time_buckets[time_bucket] / 8.0).tanh() * 0.7;
                *taste.genres.entry(g.clone()).or_default() +=
                    short * 0.60 + long * 0.40 + tod_bonus;
                let mom = st.momentum(now);
                if mom > 0.5 {
                    taste.genre_momentum.insert(g.clone(), mom);
                }
                if st.skip_count >= 3
                    && st.skip_count as f32 / (st.skip_count + st.complete_count).max(1) as f32
                        > 0.65
                {
                    *taste.genre_skip_penalty.entry(g.clone()).or_default() += 2.0;
                }
            }

            for exp in &profile.recent_exposures {
                let hours = now.saturating_sub(exp.at).max(0) as f32 / 3600.0;
                let decay = (-hours / EXPOSURE_COOLDOWN_HOURS).exp2();
                if decay > 0.08 {
                    let entry = taste
                        .exposure_penalty
                        .entry(exp.track_id.clone())
                        .or_default();
                    *entry = entry.max(decay);
                    let key_entry = taste
                        .exposure_penalty
                        .entry(exp.canonical_key.clone())
                        .or_default();
                    *key_entry = key_entry.max(decay);
                }
            }
        }

        // 2. Fold in library signals (likes, playlists, recent plays, saved albums, saved artists).
        let mut durations = Vec::new();
        for (tracks, weight) in [
            (&pool.liked, 3.4),
            (&pool.playlist_tracks, 1.4),
            (&pool.recent, 0.8),
        ] {
            let mut seen = HashSet::new();
            for t in tracks {
                taste.known_ids.insert(t.id.clone());
                if let Some(vid) = ytm_video_id(t) {
                    taste.known_ids.insert(vid);
                }
                taste.known_keys.insert(canonical_song_key(t));
                if let Some(d) = t.duration_secs.filter(|&d| (45..=900).contains(&d)) {
                    durations.push(d);
                }
                if seen.insert(&t.id) {
                    taste.add_track_signal(t, weight);
                }
            }
        }

        // 3. Fold in raw listen list when profile wasn't pre-populated (or for tests using `pool.listens`).
        if pool.profile.is_none() {
            for listen in &pool.listens {
                let days = now.saturating_sub(listen.at).max(0) as f32 / 86_400.0;
                let short = listen.weight as f32 * (-days / SHORT_TERM_HALF_LIFE_DAYS).exp2();
                let long = listen.weight as f32 * (-days / LONG_TERM_HALF_LIFE_DAYS).exp2();
                let combined = short * 0.6 + long * 0.4;
                taste.add_track_signal(&listen.track, combined);
                taste
                    .track_long_scores
                    .entry(listen.track.id.clone())
                    .and_modify(|v| *v += long)
                    .or_insert(long);
                taste
                    .track_last_played
                    .entry(listen.track.id.clone())
                    .and_modify(|ts| *ts = (*ts).max(listen.at))
                    .or_insert(listen.at);
                *taste
                    .track_play_counts
                    .entry(listen.track.id.clone())
                    .or_default() += 1;
                taste.known_ids.insert(listen.track.id.clone());
                taste.known_keys.insert(canonical_song_key(&listen.track));
                if listen.weight <= -3 {
                    for a in normalized_artists(&listen.track) {
                        *taste.artist_skip_penalty.entry(a).or_default() += 1.5;
                    }
                }
                if let Some(d) = listen
                    .track
                    .duration_secs
                    .filter(|&d| (45..=900).contains(&d))
                {
                    durations.push(d);
                }
            }
        }

        if !durations.is_empty() {
            durations.sort_unstable();
            taste.typical_duration_secs = durations[durations.len() / 2] as f32;
        }

        for album in &pool.saved_album_ids {
            *taste.albums.entry(album.clone()).or_default() += 3.8;
        }
        for artist_name in &pool.saved_artist_names {
            let key = normalize_token(artist_name);
            if !key.is_empty() && !is_generic_artist(&key) {
                *taste.artists.entry(key).or_default() += 3.5;
            }
        }

        // 4. Recent anti-repeat sets (most recently played listens + active session).
        let recent_listen_slice = pool
            .profile
            .as_ref()
            .map(|p| p.listens.as_slice())
            .filter(|l| !l.is_empty())
            .unwrap_or(pool.listens.as_slice());

        for l in recent_listen_slice.iter().rev().take(16) {
            taste.recent_ids.insert(l.track.id.clone());
            taste.recent_keys.insert(canonical_song_key(&l.track));
        }
        for t in pool.recent.iter().take(6) {
            taste.recent_ids.insert(t.id.clone());
            taste.recent_keys.insert(canonical_song_key(t));
        }
        for id in &pool.exposed {
            let entry = taste.exposure_penalty.entry(id.clone()).or_default();
            *entry = entry.max(0.85);
        }

        // 5. Real-time SessionContext immediate adaptation (skips & positive momentum!).
        if let Some(session) = &pool.session {
            for id in &session.recent_track_ids {
                taste.recent_ids.insert(id.clone());
            }
            for key in &session.recent_canonical_keys {
                taste.recent_keys.insert(key.clone());
            }
            for id in &session.skipped_tracks {
                *taste.tracks.entry(id.clone()).or_default() -= 5.0;
            }
            for (artist, pen) in &session.skipped_artists {
                *taste.artist_skip_penalty.entry(artist.clone()).or_default() += *pen;
            }
            for (genre, pen) in &session.skipped_genres {
                *taste.genre_skip_penalty.entry(genre.clone()).or_default() += *pen;
            }
            for (artist, boost) in &session.positive_artists {
                *taste.artists.entry(artist.clone()).or_default() += *boost * 0.9;
                *taste.artist_momentum.entry(artist.clone()).or_default() += *boost;
            }
            for (genre, boost) in &session.positive_genres {
                *taste.genres.entry(genre.clone()).or_default() += *boost * 0.8;
                *taste.genre_momentum.entry(genre.clone()).or_default() += *boost;
            }
        }

        // 6. Precompute 1-hop artist-graph affinity propagation (scores artists NEVER heard!).
        for (src, edges) in &taste.artist_graph {
            let src_aff = taste.artists.get(src).copied().unwrap_or(0.0);
            if src_aff <= 1.0 {
                continue;
            }
            let src_norm = (src_aff / 7.0).tanh();
            for edge in edges {
                let contrib = src_norm * (edge.weight / 3.0).tanh() * 2.2;
                let slot = taste
                    .graph_artist_scores
                    .entry(edge.target.clone())
                    .or_default();
                *slot = (*slot + contrib).min(4.5);
            }
        }

        // 7. Precompute local collaborative item-item co-occurrence scores from user's top tracks.
        for (src_id, edges) in &taste.track_cooccurrence {
            let src_aff = taste.tracks.get(src_id).copied().unwrap_or(0.0);
            if src_aff <= 1.0 {
                continue;
            }
            let src_norm = (src_aff / 5.0).tanh();
            for edge in edges {
                let contrib = src_norm * (edge.weight / 3.0).tanh() * 1.8;
                let slot = taste
                    .collaborative_track_scores
                    .entry(edge.target.clone())
                    .or_default();
                *slot = (*slot + contrib).min(3.5);
            }
        }

        taste
    }

    fn add_track_signal(&mut self, t: &Track, weight: f32) {
        *self.tracks.entry(t.id.clone()).or_default() += weight;
        for (idx, key) in normalized_artists(t).into_iter().enumerate() {
            if !key.is_empty() && !is_generic_artist(&key) {
                let mult = if idx == 0 { 1.0 } else { 0.55 };
                *self.artists.entry(key).or_default() += weight * mult;
            }
        }
        if let Some(album) = &t.album
            && !album.id.is_empty()
        {
            *self.albums.entry(album.id.clone()).or_default() += weight * 0.75;
        }
        for genre in &t.genres {
            let norm = normalize_token(genre);
            if !norm.is_empty() {
                *self.genres.entry(norm).or_default() += weight * 0.7;
            }
        }
    }

    /// Hard eligibility gate: rejects disliked tracks, repeatedly early-skipped tracks, and
    /// heavily rejected tracks.
    pub fn eligible(&self, t: &Track) -> bool {
        if t.like_status == LikeStatus::Dislike || self.disliked_tracks.contains(&t.id) {
            return false;
        }
        self.tracks.get(&t.id).copied().unwrap_or(0.0) > -3.0
    }

    /// Returns `true` when the user has never meaningfully played this artist before.
    pub fn is_unheard_artist(&self, t: &Track) -> bool {
        let primary = primary_artist_key(t);
        primary.is_empty()
            || !self.artists.contains_key(&primary)
            || self.artists.get(&primary).copied().unwrap_or(0.0) < 0.35
    }

    /// Returns `true` when the track is a throwback favorite (strong historical affinity,
    /// not played for >= 21 days).
    pub fn is_throwback(&self, t: &Track) -> bool {
        let long = self.track_long_scores.get(&t.id).copied().unwrap_or(0.0);
        let last = self.track_last_played.get(&t.id).copied().unwrap_or(0);
        long >= 2.2 && last > 0 && self.now.saturating_sub(last) >= 21 * 86_400
    }

    /// Combined multi-signal taste affinity (content + multi-horizon + artist graph + co-occurrence
    /// - skip/fatigue penalties).
    pub fn affinity(&self, t: &Track) -> f32 {
        self.affinity_with_extra_genres(t, &[])
    }

    pub fn affinity_with_extra_genres(&self, t: &Track, extra_genres: &[String]) -> f32 {
        let artists = normalized_artists(t);

        let direct_artist = artists
            .iter()
            .map(|a| self.artists.get(a).copied().unwrap_or(0.0))
            .reduce(f32::max)
            .unwrap_or(0.0);

        let graph_artist = artists
            .iter()
            .map(|a| self.graph_artist_scores.get(a).copied().unwrap_or(0.0))
            .reduce(f32::max)
            .unwrap_or(0.0);

        let artist_mom = artists
            .iter()
            .map(|a| self.artist_momentum.get(a).copied().unwrap_or(0.0))
            .reduce(f32::max)
            .unwrap_or(0.0);

        let artist_skip_pen = artists
            .iter()
            .map(|a| self.artist_skip_penalty.get(a).copied().unwrap_or(0.0))
            .reduce(f32::max)
            .unwrap_or(0.0);

        let track_score = self.tracks.get(&t.id).copied().unwrap_or(0.0);
        let collab_score = self
            .collaborative_track_scores
            .get(&t.id)
            .copied()
            .unwrap_or(0.0);

        let album_score = t
            .album
            .as_ref()
            .and_then(|a| self.albums.get(&a.id))
            .copied()
            .unwrap_or(0.0);

        // Gather explicit track genres + artist-learned genres + batch-inferred genres.
        let mut genre_best = 0.0_f32;
        let mut genre_mom_best = 0.0_f32;
        let mut genre_skip_pen = 0.0_f32;
        for g in t
            .genres
            .iter()
            .map(|s| normalize_token(s))
            .chain(extra_genres.iter().map(|s| normalize_token(s)))
            .chain(
                artists
                    .iter()
                    .filter_map(|a| self.artist_genres.get(a))
                    .flatten()
                    .cloned(),
            )
        {
            if g.is_empty() {
                continue;
            }
            if let Some(&v) = self.genres.get(&g) {
                genre_best = genre_best.max(v);
            }
            if let Some(&m) = self.genre_momentum.get(&g) {
                genre_mom_best = genre_mom_best.max(m);
            }
            if let Some(&p) = self.genre_skip_penalty.get(&g) {
                genre_skip_pen = genre_skip_pen.max(p);
            }
        }

        // Duration compatibility: mildly penalize extreme outliers (e.g. 45-min DJ sets when
        // user typically plays 3.5-min songs) while keeping normal variation untouched.
        let duration_pen = t
            .duration_secs
            .filter(|&d| d > 0)
            .map(|d| {
                let ratio = (d as f32 / self.typical_duration_secs.max(90.0))
                    .max(self.typical_duration_secs.max(90.0) / d as f32);
                if ratio > 3.5 {
                    ((ratio - 3.5) * 0.45).min(2.2)
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);

        // Saturate large libraries cleanly so one huge discography cannot drown out everything.
        2.0 * (direct_artist / 8.0).tanh()
            + 1.35 * (graph_artist / 2.6).tanh()
            + 0.75 * (artist_mom / 5.0).tanh()
            + 1.15 * (track_score / 5.0).tanh()
            + 1.0 * (collab_score / 2.2).tanh()
            + 0.75 * (album_score / 5.0).tanh()
            + 1.1 * (genre_best / 5.0).tanh()
            + 0.6 * (genre_mom_best / 4.0).tanh()
            - (artist_skip_pen * 0.85).min(5.5)
            - (genre_skip_pen * 0.45).min(2.5)
            - duration_pen
    }

    /// Selects diverse multi-cluster seeds using stratified exploration vs exploitation:
    /// 1. Short-term session / rising momentum seed
    /// 2. Evergreen high-affinity favorite seed
    /// 3. Exploration / throwback / underrepresented artist seed
    /// 4. Playlist / collaborative seed
    pub fn pick_smart_seeds<R: rand::Rng>(
        &self,
        pool: &WaveSeedPool,
        max_seeds: usize,
        rng: &mut R,
    ) -> Vec<SelectedSeed> {
        use rand::seq::SliceRandom;
        if max_seeds == 0 {
            return Vec::new();
        }

        let mut chosen: Vec<SelectedSeed> = Vec::with_capacity(max_seeds);
        let mut seen_ids = HashSet::new();
        let mut seen_artists = HashSet::new();

        let try_pick = |candidates: &mut Vec<(f32, Track)>,
                        role: SeedRole,
                        distinct_artist: bool,
                        chosen: &mut Vec<SelectedSeed>,
                        seen_ids: &mut HashSet<String>,
                        seen_artists: &mut HashSet<String>,
                        rng: &mut R| {
            if chosen.len() >= max_seeds || candidates.is_empty() {
                return;
            }
            candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
            // Stochastic top-K selection (prevents locking onto the exact same #1 seed every refresh).
            let top_k = candidates.len().min(6);
            candidates[..top_k].shuffle(rng);
            for (_, track) in candidates.iter() {
                let Some(vid) = ytm_video_id(track) else {
                    continue;
                };
                if !self.eligible(track) || seen_ids.contains(&vid) {
                    continue;
                }
                let artist = primary_artist_key(track);
                if distinct_artist && !artist.is_empty() && seen_artists.contains(&artist) {
                    continue;
                }
                // Avoid seeding from an artist the user just skipped in this session!
                if self
                    .artist_skip_penalty
                    .get(&artist)
                    .copied()
                    .unwrap_or(0.0)
                    >= 2.0
                {
                    continue;
                }
                seen_ids.insert(vid);
                if !artist.is_empty() {
                    seen_artists.insert(artist);
                }
                chosen.push(SelectedSeed {
                    track: track.clone(),
                    role,
                });
                return;
            }
        };

        // Bucket 1: Momentum / Recent active listening (what the user is vibing to right now!)
        let mut momentum_pool: Vec<(f32, Track)> = pool
            .recent
            .iter()
            .filter(|t| ytm_video_id(t).is_some() && self.eligible(t))
            .take(24)
            .enumerate()
            .map(|(i, t)| {
                let artist = primary_artist_key(t);
                let mom = self.artist_momentum.get(&artist).copied().unwrap_or(0.0);
                let recency = 1.5 / (1.0 + i as f32 * 0.25);
                (self.affinity(t) + mom * 0.6 + recency, t.clone())
            })
            .collect();
        try_pick(
            &mut momentum_pool,
            SeedRole::SessionMomentum,
            true,
            &mut chosen,
            &mut seen_ids,
            &mut seen_artists,
            rng,
        );

        // Bucket 2: Evergreen favorites (high long-term affinity & completion from likes/listens)
        let mut evergreen_pool: Vec<(f32, Track)> = pool
            .liked
            .iter()
            .chain(pool.recent.iter())
            .filter(|t| ytm_video_id(t).is_some() && self.eligible(t))
            .take(80)
            .map(|t| {
                let long = self.track_long_scores.get(&t.id).copied().unwrap_or(0.0);
                (self.affinity(t) + long * 0.35, t.clone())
            })
            .collect();
        try_pick(
            &mut evergreen_pool,
            SeedRole::EvergreenFavorite,
            true,
            &mut chosen,
            &mut seen_ids,
            &mut seen_artists,
            rng,
        );

        // Bucket 3: Throwback / underrepresented exploration seed (UCB-style novelty bonus!)
        let mut explore_pool: Vec<(f32, Track)> = pool
            .liked
            .iter()
            .chain(pool.playlist_tracks.iter())
            .filter(|t| ytm_video_id(t).is_some() && self.eligible(t))
            .take(120)
            .map(|t| {
                let plays = self.track_play_counts.get(&t.id).copied().unwrap_or(0) as f32;
                let throwback = if self.is_throwback(t) { 2.5 } else { 0.0 };
                let ucb = 1.8 / (1.0 + plays).sqrt();
                (self.affinity(t) * 0.6 + throwback + ucb, t.clone())
            })
            .collect();
        try_pick(
            &mut explore_pool,
            SeedRole::ExplorationOrThrowback,
            true,
            &mut chosen,
            &mut seen_ids,
            &mut seen_artists,
            rng,
        );

        // Bucket 4: Collaborative / Playlist seed (broadens taste span across user playlists)
        let mut collab_pool: Vec<(f32, Track)> = pool
            .playlist_tracks
            .iter()
            .chain(pool.liked.iter())
            .chain(pool.recent.iter())
            .filter(|t| ytm_video_id(t).is_some() && self.eligible(t))
            .take(120)
            .map(|t| (self.affinity(t), t.clone()))
            .collect();
        try_pick(
            &mut collab_pool,
            SeedRole::CollaborativeOrPlaylist,
            true,
            &mut chosen,
            &mut seen_ids,
            &mut seen_artists,
            rng,
        );

        // Fill remaining slots (allowing same artist only if user's library is single-artist).
        for distinct in [true, false] {
            while chosen.len() < max_seeds {
                let before = chosen.len();
                try_pick(
                    &mut evergreen_pool,
                    SeedRole::EvergreenFavorite,
                    distinct,
                    &mut chosen,
                    &mut seen_ids,
                    &mut seen_artists,
                    rng,
                );
                if chosen.len() == before {
                    try_pick(
                        &mut collab_pool,
                        SeedRole::CollaborativeOrPlaylist,
                        distinct,
                        &mut chosen,
                        &mut seen_ids,
                        &mut seen_artists,
                        rng,
                    );
                }
                if chosen.len() == before {
                    break;
                }
            }
        }

        chosen
    }

    /// Backwards-compatible simple ranking helper used by existing tests & local library mode.
    pub fn rank(
        &self,
        batches: Vec<Vec<Track>>,
        limit: usize,
        blocked: &HashSet<String>,
    ) -> Vec<Track> {
        let typed = batches
            .into_iter()
            .enumerate()
            .map(|(i, tracks)| CandidateBatch {
                origin: CandidateOrigin::SeedRadio {
                    seed_idx: i.min(u8::MAX as usize) as u8,
                },
                seed_artist: None,
                inferred_genres: Vec::new(),
                tracks,
            })
            .collect();
        self.rank_wave(typed, WaveMixMode::Personal, limit, blocked, None)
    }

    /// Next-gen hybrid ranker + radio flow sequencer supporting ALL 5 WaveMixModes.
    ///
    /// Performs:
    /// 1. Canonical deduplication (merges duplicate IDs + remasters/official-audio variants).
    /// 2. Multi-seed collaborative consensus boost (tracks surfaced by 2+ independent seeds).
    /// 3. Hybrid content + collaborative + artist-graph + temporal + mode scoring.
    /// 4. Exploration vs Exploitation radio slot pacing.
    /// 5. Transition-coherent greedy sequencing (smooth artist/genre/duration flow + strict spacing).
    pub fn rank_wave(
        &self,
        batches: Vec<CandidateBatch>,
        mode: WaveMixMode,
        limit: usize,
        blocked: &HashSet<String>,
        prev_playing: Option<&Track>,
    ) -> Vec<Track> {
        if limit == 0 {
            return Vec::new();
        }

        struct ScoredCandidate {
            track: Track,
            primary_artist: String,
            album_id: String,
            genres: Vec<String>,
            seed_mask: u32,
            from_discovery: bool,
            from_mood: bool,
            from_familiar: bool,
            unheard_artist: bool,
            is_known_track: bool,
            is_throwback: bool,
            best_rank_bonus: f32,
            base_score: f32,
        }

        let mut merged: HashMap<String, ScoredCandidate> = HashMap::new();
        let mut seen_ids = HashSet::new();

        for batch in batches {
            let batch_genres: Vec<String> = batch
                .inferred_genres
                .iter()
                .map(|g| normalize_token(g))
                .filter(|g| !g.is_empty())
                .collect();

            for (pos, track) in batch.tracks.into_iter().enumerate() {
                if !self.eligible(&track) || blocked.contains(&track.id) {
                    continue;
                }
                let canonical = canonical_song_key(&track);
                let artist = primary_artist_key(&track);
                let rank_bonus = 2.4 / (1.0 + pos as f32 / 6.0);
                let seed_bit = match batch.origin {
                    CandidateOrigin::SeedRadio { seed_idx }
                    | CandidateOrigin::SeedRelated { seed_idx } => 1u32 << (seed_idx.min(15)),
                    CandidateOrigin::ArtistDiscovery => 1u32 << 16,
                    CandidateOrigin::GenreOrMood => 1u32 << 17,
                    CandidateOrigin::FamiliarAnchor | CandidateOrigin::LibraryPool => 0,
                };

                if let Some(existing) = merged.get_mut(&canonical) {
                    existing.seed_mask |= seed_bit;
                    existing.best_rank_bonus = existing.best_rank_bonus.max(rank_bonus);
                    if matches!(batch.origin, CandidateOrigin::ArtistDiscovery) {
                        existing.from_discovery = true;
                    }
                    if matches!(batch.origin, CandidateOrigin::GenreOrMood) {
                        existing.from_mood = true;
                    }
                    for g in &batch_genres {
                        if !existing.genres.contains(g) {
                            existing.genres.push(g.clone());
                        }
                    }
                    // Prefer the version with a cover thumbnail / duration metadata if existing lacks it.
                    if existing.track.thumbnails.is_empty() && !track.thumbnails.is_empty() {
                        existing.track = track;
                    }
                    continue;
                }

                if !seen_ids.insert(track.id.clone()) {
                    continue;
                }

                let is_known_track = self.known_ids.contains(&track.id)
                    || ytm_video_id(&track).is_some_and(|v| self.known_ids.contains(&v))
                    || self.known_keys.contains(&canonical);

                let mut genres: Vec<String> = track
                    .genres
                    .iter()
                    .map(|g| normalize_token(g))
                    .filter(|g| !g.is_empty())
                    .collect();
                if let Some(artist_g) = self.artist_genres.get(&artist) {
                    for g in artist_g {
                        if !genres.contains(g) {
                            genres.push(g.clone());
                        }
                    }
                }
                for g in &batch_genres {
                    if !genres.contains(g) {
                        genres.push(g.clone());
                    }
                }

                let unheard_artist = self.is_unheard_artist(&track);
                let is_throwback = self.is_throwback(&track);
                let album_id = track
                    .album
                    .as_ref()
                    .map(|a| a.id.clone())
                    .unwrap_or_default();

                merged.insert(
                    canonical,
                    ScoredCandidate {
                        track,
                        primary_artist: artist,
                        album_id,
                        genres,
                        seed_mask: seed_bit,
                        from_discovery: matches!(batch.origin, CandidateOrigin::ArtistDiscovery),
                        from_mood: matches!(batch.origin, CandidateOrigin::GenreOrMood),
                        from_familiar: matches!(batch.origin, CandidateOrigin::FamiliarAnchor),
                        unheard_artist,
                        is_known_track,
                        is_throwback,
                        best_rank_bonus: rank_bonus,
                        base_score: 0.0,
                    },
                );
            }
        }

        // Compute hybrid base score for each deduplicated candidate.
        let mut candidates: Vec<ScoredCandidate> = merged
            .into_values()
            .map(|mut c| {
                let affinity = self.affinity_with_extra_genres(&c.track, &c.genres);

                // Multi-seed collaborative consensus: tracks surfaced by 2+ independent seeds
                // have strong graph convergence with the user's overall taste!
                let independent_sources = (c.seed_mask & 0xFFFF).count_ones();
                let consensus_bonus = match independent_sources {
                    0 | 1 => 0.0,
                    2 => 1.85,
                    _ => 2.8,
                };

                // Recency & exposure penalties (prevent loops & immediate repeats).
                let canonical = canonical_song_key(&c.track);
                let recent_pen = if self.recent_ids.contains(&c.track.id)
                    || self.recent_keys.contains(&canonical)
                {
                    5.2
                } else {
                    0.0
                };
                let exp_decay = self
                    .exposure_penalty
                    .get(&c.track.id)
                    .copied()
                    .unwrap_or(0.0)
                    .max(
                        self.exposure_penalty
                            .get(&canonical)
                            .copied()
                            .unwrap_or(0.0),
                    );
                let exposure_pen = exp_decay * 3.2;

                // Mode-specific steering!
                let mode_adj = match mode {
                    WaveMixMode::Personal => {
                        let disc_bonus = if c.from_discovery { 0.7 } else { 0.0 };
                        let throwback_bonus = if c.is_throwback { 1.1 } else { 0.0 };
                        disc_bonus + throwback_bonus
                    }
                    WaveMixMode::Discovery => {
                        // Strongly exclude already-known tracks when possible; reward novel artists
                        // with graph/genre affinity!
                        let known_pen = if c.is_known_track { -6.5 } else { 1.8 };
                        let novel_artist = if c.unheard_artist { 2.4 } else { -0.4 };
                        let disc_origin = if c.from_discovery { 1.5 } else { 0.0 };
                        known_pen + novel_artist + disc_origin
                    }
                    WaveMixMode::Iceberg => {
                        // Deep-cut underground exploration: heavy penalty on familiar tracks/artists,
                        // maximum reward for unheard 1-hop artists & rare catalog cuts.
                        let known_pen = if c.is_known_track { -8.5 } else { 2.2 };
                        let deep_artist = if c.unheard_artist { 3.6 } else { -1.8 };
                        let disc_origin = if c.from_discovery { 2.1 } else { 0.0 };
                        known_pen + deep_artist + disc_origin
                    }
                    WaveMixMode::Energy
                    | WaveMixMode::Chill
                    | WaveMixMode::Joy
                    | WaveMixMode::Sleep
                    | WaveMixMode::Night
                    | WaveMixMode::Melancholy
                    | WaveMixMode::Rage
                    | WaveMixMode::Focus
                    | WaveMixMode::Summer => {
                        let mood_match = mood_track_alignment(mode, &c.track, &c.genres);
                        let origin_bonus = if c.from_mood { 2.1 } else { 0.0 };
                        mood_match + origin_bonus
                    }
                };

                let lang_adj = language_alignment_bonus(&c.track, self.language_filter);

                // In Discovery/Iceberg mode, drop known tracks outright if there are plenty of fresh ones;
                // handled smoothly via strong penalty so sparse libraries still return tracks.
                c.base_score = affinity + c.best_rank_bonus + consensus_bonus + mode_adj + lang_adj
                    - recent_pen
                    - exposure_pen;
                c
            })
            .collect();

        // In Discovery/Iceberg mode, if we have enough genuinely unheard tracks, filter out known ones strictly.
        if matches!(mode, WaveMixMode::Discovery | WaveMixMode::Iceberg) {
            let fresh_count = candidates.iter().filter(|c| !c.is_known_track).count();
            if fresh_count >= limit.min(12) {
                candidates.retain(|c| !c.is_known_track);
            }
        }

        // Soft-then-hard track language filter: keep strictly matching tracks when pool has enough.
        if self.language_filter != WaveLanguageFilter::Any {
            let matching_count = candidates
                .iter()
                .filter(|c| track_matches_language(&c.track, self.language_filter))
                .count();
            if matching_count >= limit.min(8) {
                candidates.retain(|c| track_matches_language(&c.track, self.language_filter));
            }
        }

        // Deterministic descending baseline before transition-aware radio sequencing.
        candidates.sort_by(|a, b| b.base_score.total_cmp(&a.base_score));

        let unique_artist_count = candidates
            .iter()
            .map(|c| c.primary_artist.as_str())
            .filter(|a| !a.is_empty())
            .collect::<HashSet<_>>()
            .len();
        let max_per_artist: usize = if unique_artist_count >= 12 {
            2
        } else if unique_artist_count >= 5 {
            3
        } else {
            limit
        };
        let min_artist_gap: usize = if unique_artist_count >= 8 { 4 } else { 2 };

        let mut out: Vec<Track> = Vec::with_capacity(limit);
        let mut artist_counts: HashMap<String, usize> = HashMap::new();
        let mut last_artist_pos: HashMap<String, usize> = HashMap::new();
        let mut last_album_pos: HashMap<String, usize> = HashMap::new();

        let mut prev_artist = prev_playing.map(primary_artist_key).unwrap_or_default();
        let mut prev_genres: Vec<String> = prev_playing
            .map(|t| {
                let mut gs: Vec<String> = t.genres.iter().map(|g| normalize_token(g)).collect();
                if let Some(ag) = self.artist_genres.get(&prev_artist) {
                    gs.extend(ag.iter().cloned());
                }
                gs
            })
            .unwrap_or_default();
        let mut prev_duration = prev_playing.and_then(|t| t.duration_secs);
        let mut prev_seed_mask: u32 = 0;

        while out.len() < limit && !candidates.is_empty() {
            let slot_idx = out.len();
            // Radio pacing schedule (Exploration vs Exploitation + Throwback):
            // - Positions 2, 6, 10, ... (~25%): Discovery / Unheard Artist exploration slot
            // - Position 9, 21, 33 (~8%): Throwback / Familiar resurgence slot (in Personal mode)
            // - Position 0, 4, 8, ...: Strong Exploitation / Anchor slot
            let is_explore_slot = match mode {
                WaveMixMode::Discovery => true,
                WaveMixMode::Personal => slot_idx % 4 == 2,
                _ => slot_idx % 5 == 3,
            };
            let is_throwback_slot = mode == WaveMixMode::Personal && slot_idx % 12 == 9;
            let is_anchor_slot = mode == WaveMixMode::Personal && slot_idx % 6 == 0 && slot_idx > 0;

            let best_idx = candidates
                .iter()
                .enumerate()
                .max_by(|(idx_a, a), (idx_b, b)| {
                    let score_of = |c: &ScoredCandidate| -> f32 {
                        let count = artist_counts.get(&c.primary_artist).copied().unwrap_or(0);
                        let cap_pen = if !c.primary_artist.is_empty() && count >= max_per_artist {
                            12.0 + (count - max_per_artist) as f32 * 4.0
                        } else {
                            count as f32 * 2.6
                        };

                        let artist_gap_pen = if !c.primary_artist.is_empty() {
                            if c.primary_artist == prev_artist {
                                9.5
                            } else if let Some(&last_pos) = last_artist_pos.get(&c.primary_artist) {
                                let gap = slot_idx.saturating_sub(last_pos);
                                if gap < min_artist_gap {
                                    (min_artist_gap - gap) as f32 * 2.2
                                } else {
                                    0.0
                                }
                            } else {
                                0.0
                            }
                        } else {
                            0.0
                        };

                        let album_gap_pen = if !c.album_id.is_empty()
                            && let Some(&last_pos) = last_album_pos.get(&c.album_id)
                        {
                            let gap = slot_idx.saturating_sub(last_pos);
                            if gap < 3 { 3.5 } else { 0.0 }
                        } else {
                            0.0
                        };

                        // Radio pacing bonus (Exploration vs Exploitation balance)
                        let pacing_bonus =
                            if is_explore_slot && (c.unheard_artist || c.from_discovery) {
                                2.8
                            } else if is_throwback_slot && c.is_throwback {
                                3.0
                            } else if is_anchor_slot && (c.from_familiar || !c.unheard_artist) {
                                1.1
                            } else {
                                0.0
                            };

                        // Logical transition coherence from the previous track in the wave!
                        let transition_bonus = if slot_idx > 0 || prev_playing.is_some() {
                            self.transition_coherence(
                                &prev_artist,
                                &prev_genres,
                                prev_duration,
                                prev_seed_mask,
                                &c.primary_artist,
                                &c.genres,
                                c.track.duration_secs,
                                c.seed_mask,
                            )
                        } else {
                            0.0
                        };

                        c.base_score + pacing_bonus + transition_bonus
                            - cap_pen
                            - artist_gap_pen
                            - album_gap_pen
                    };
                    score_of(a)
                        .total_cmp(&score_of(b))
                        .then_with(|| idx_b.cmp(idx_a))
                })
                .map(|(i, _)| i)
                .unwrap();

            let picked = candidates.remove(best_idx);
            if !picked.primary_artist.is_empty() {
                *artist_counts
                    .entry(picked.primary_artist.clone())
                    .or_default() += 1;
                last_artist_pos.insert(picked.primary_artist.clone(), slot_idx);
            }
            if !picked.album_id.is_empty() {
                last_album_pos.insert(picked.album_id.clone(), slot_idx);
            }
            prev_artist = picked.primary_artist;
            prev_genres = picked.genres;
            prev_duration = picked.track.duration_secs;
            prev_seed_mask = picked.seed_mask;
            out.push(picked.track);
        }

        out
    }

    /// Computes smooth radio transition coherence between `prev` and `next`:
    /// rewards shared genre, 1-hop artist relationship, shared seed cluster, and compatible pacing,
    /// while avoiding jarring abrupt transitions.
    #[allow(clippy::too_many_arguments)]
    fn transition_coherence(
        &self,
        prev_artist: &str,
        prev_genres: &[String],
        prev_duration: Option<u64>,
        prev_seed_mask: u32,
        next_artist: &str,
        next_genres: &[String],
        next_duration: Option<u64>,
        next_seed_mask: u32,
    ) -> f32 {
        let mut coherence = 0.0_f32;

        // 1. Artist graph bridge: smooth flow between two related artists!
        if !prev_artist.is_empty()
            && !next_artist.is_empty()
            && prev_artist != next_artist
            && let Some(edges) = self.artist_graph.get(prev_artist)
            && let Some(edge) = edges.iter().find(|e| e.target == next_artist)
        {
            coherence += (edge.weight / 3.0).tanh() * 0.95;
        }

        // 2. Shared genre/subgenre continuity
        if !prev_genres.is_empty() && !next_genres.is_empty() {
            let shared = prev_genres
                .iter()
                .filter(|g| next_genres.contains(g))
                .count();
            if shared > 0 {
                coherence += (shared as f32 * 0.45).min(0.95);
            }
        }

        // 3. Shared seed cluster continuity (gentle glue between related YTM radio tracks)
        if prev_seed_mask != 0 && (prev_seed_mask & next_seed_mask & 0xFFFF) != 0 {
            coherence += 0.35;
        }

        // 4. Compatible pacing / duration continuity
        if let (Some(d1), Some(d2)) = (prev_duration, next_duration)
            && d1 > 0
            && d2 > 0
        {
            let ratio = (d1 as f32 / d2 as f32).max(d2 as f32 / d1 as f32);
            if ratio <= 1.45 {
                coherence += 0.2;
            } else if ratio > 2.6 {
                coherence -= 0.45;
            }
        }

        coherence
    }
}

/// Immediately re-ranks the remaining `up_next` queue when the user skips or dislikes a track
/// during Personal Wave, pushing rejected artists/genres down and promoting coherent alternatives.
pub fn rerank_active_wave_queue(
    pool: &WaveSeedPool,
    mode: WaveMixMode,
    current: Option<&Track>,
    up_next: Vec<Track>,
    now: i64,
) -> Vec<Track> {
    if up_next.len() <= 1 {
        return up_next;
    }
    let taste = Taste::from_pool(pool, now);
    let mut blocked = HashSet::new();
    if let Some(curr) = current {
        blocked.insert(curr.id.clone());
    }
    let limit = up_next.len();
    let batch = CandidateBatch {
        origin: CandidateOrigin::LibraryPool,
        seed_artist: None,
        inferred_genres: Vec::new(),
        tracks: up_next,
    };
    taste.rank_wave(vec![batch], mode, limit, &blocked, current)
}

/// Ranks a local / SoundCloud library offline using the exact same next-gen Taste & Flow engine.
pub(crate) fn rank_library(
    pool: &WaveSeedPool,
    candidates: Vec<Track>,
    mode: WaveMixMode,
) -> Vec<Track> {
    let taste = Taste::from_pool(pool, crate::rooms::now_unix_ms() / 1000);
    let batch = CandidateBatch {
        origin: CandidateOrigin::LibraryPool,
        seed_artist: None,
        inferred_genres: Vec::new(),
        tracks: candidates,
    };
    taste.rank_wave(vec![batch], mode, 36, &pool.queued_ids, None)
}

/// Extracts normalized genre/subgenre hints from YouTube Music playlist titles or descriptions.
pub fn extract_genre_hints_from_text(text: &str) -> Vec<String> {
    const KNOWN_GENRES: &[(&str, &str)] = &[
        ("synthwave", "synthwave"),
        ("retrowave", "synthwave"),
        ("post-punk", "post-punk"),
        ("пост-панк", "post-punk"),
        ("indie rock", "indie rock"),
        ("indie pop", "indie pop"),
        ("indie", "indie"),
        ("инди", "indie"),
        ("dream pop", "dream pop"),
        ("shoegaze", "shoegaze"),
        ("shoegazing", "shoegaze"),
        ("ambient", "ambient"),
        ("эмбиент", "ambient"),
        ("lo-fi", "lofi"),
        ("lofi", "lofi"),
        ("chillhop", "lofi"),
        ("drum and bass", "drum and bass"),
        ("dnb", "drum and bass"),
        ("uk garage", "uk garage"),
        ("garage", "garage"),
        ("techno", "techno"),
        ("техно", "techno"),
        ("deep house", "deep house"),
        ("house", "house"),
        ("хаус", "house"),
        ("trance", "trance"),
        ("phonk", "phonk"),
        ("фонк", "phonk"),
        ("hip-hop", "hip-hop"),
        ("hip hop", "hip-hop"),
        ("хип-хоп", "hip-hop"),
        ("rap", "rap"),
        ("рэп", "rap"),
        ("trap", "trap"),
        ("r&b", "r&b"),
        ("soul", "soul"),
        ("funk", "funk"),
        ("jazz", "jazz"),
        ("джаз", "jazz"),
        ("blues", "blues"),
        ("classical", "classical"),
        ("классик", "classical"),
        ("piano", "instrumental"),
        ("instrumental", "instrumental"),
        ("инструментал", "instrumental"),
        ("acoustic", "acoustic"),
        ("акустик", "acoustic"),
        ("metal", "metal"),
        ("метал", "metal"),
        ("punk", "punk"),
        ("панк", "punk"),
        ("alternative", "alternative"),
        ("альтернатив", "alternative"),
        ("rock", "rock"),
        ("рок", "rock"),
        ("electronic", "electronic"),
        ("электрон", "electronic"),
        ("edm", "electronic"),
        ("k-pop", "k-pop"),
        ("j-pop", "j-pop"),
        ("city pop", "city pop"),
        ("hyperpop", "hyperpop"),
        ("pop", "pop"),
        ("поп", "pop"),
        ("folk", "folk"),
        ("фолк", "folk"),
        ("soundtrack", "soundtrack"),
        ("ost", "soundtrack"),
    ];

    let lower = text.to_lowercase();
    let mut found = Vec::new();
    for &(needle, canonical) in KNOWN_GENRES {
        if lower.contains(needle) && !found.iter().any(|g: &String| g == canonical) {
            found.push(canonical.to_owned());
            if found.len() >= 4 {
                break;
            }
        }
    }
    found
}

/// Detects whether a track matches a requested language filter (`Ru` via Cyrillic script,
/// `En` via Latin script without Cyrillic).
pub fn track_matches_language(track: &Track, filter: WaveLanguageFilter) -> bool {
    match filter {
        WaveLanguageFilter::Any => true,
        WaveLanguageFilter::Ru => {
            let has_cyr = |s: &str| s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
            has_cyr(&track.title) || track.artists.iter().any(|a| has_cyr(&a.name))
        }
        WaveLanguageFilter::En => {
            let has_cyr = |s: &str| s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
            let has_lat = |s: &str| s.chars().any(|c| c.is_ascii_alphabetic());
            let any_cyr = has_cyr(&track.title) || track.artists.iter().any(|a| has_cyr(&a.name));
            let any_lat = has_lat(&track.title) || track.artists.iter().any(|a| has_lat(&a.name));
            !any_cyr && any_lat
        }
    }
}

fn language_alignment_bonus(track: &Track, filter: WaveLanguageFilter) -> f32 {
    if filter == WaveLanguageFilter::Any {
        return 0.0;
    }
    if track_matches_language(track, filter) {
        2.6
    } else {
        -2.4
    }
}

fn mood_track_alignment(mode: WaveMixMode, track: &Track, genres: &[String]) -> f32 {
    let title_lower = track.title.to_lowercase();
    let joined_genres = genres.join(" ");
    let text = format!("{title_lower} {joined_genres}");
    let score_kw = |pos: &[&str], neg: &[&str]| -> f32 {
        let mut s = 0.0_f32;
        if pos.iter().any(|k| text.contains(k)) {
            s += 1.65;
        }
        if neg.iter().any(|k| text.contains(k)) {
            s -= 1.80;
        }
        s
    };
    match mode {
        WaveMixMode::Energy => score_kw(
            &[
                "remix",
                "dance",
                "club",
                "phonk",
                "techno",
                "house",
                "drum and bass",
                "punk",
                "metal",
                "rock",
                "edm",
                "trap",
                "workout",
                "hype",
                "fast",
                "speed",
                "party",
                "энерг",
                "драйв",
                "хайп",
            ],
            &[
                "sleep",
                "lullaby",
                "ambient",
                "meditation",
                "slowed",
                "acoustic",
            ],
        ),
        WaveMixMode::Chill => score_kw(
            &[
                "chill",
                "acoustic",
                "lofi",
                "ambient",
                "dream pop",
                "shoegaze",
                "jazz",
                "soul",
                "r&b",
                "indie",
                "soft",
                "slow",
                "mellow",
                "unplugged",
                "спокой",
                "чилл",
            ],
            &[
                "metal", "hardcore", "phonk", "screamo", "workout", "gym", "rage",
            ],
        ),
        WaveMixMode::Joy => score_kw(
            &[
                "happy",
                "joy",
                "sunshine",
                "dance",
                "pop",
                "disco",
                "funk",
                "groove",
                "upbeat",
                "summer",
                "feel good",
                "love",
                "радост",
                "счаст",
                "позитив",
                "солнц",
            ],
            &[
                "sad",
                "depress",
                "funeral",
                "cry",
                "dark",
                "doom",
                "груст",
                "тоск",
            ],
        ),
        WaveMixMode::Sleep => score_kw(
            &[
                "sleep",
                "lullaby",
                "ambient",
                "piano",
                "rain",
                "soft",
                "calm",
                "dream",
                "slow",
                "meditation",
                "drone",
                "сон",
                "колыбел",
                "тиш",
            ],
            &[
                "metal", "hardcore", "club", "party", "workout", "trap", "phonk", "rage", "remix",
            ],
        ),
        WaveMixMode::Night => score_kw(
            &[
                "night",
                "midnight",
                "neon",
                "synthwave",
                "dark",
                "drive",
                "after hours",
                "r&b",
                "slowed",
                "reverb",
                "witch house",
                "wave",
                "ноч",
                "полноч",
                "темн",
            ],
            &["sunshine", "beach", "children", "morning", "утро", "пляж"],
        ),
        WaveMixMode::Melancholy => score_kw(
            &[
                "sad",
                "melanchol",
                "post-punk",
                "shoegaze",
                "indie",
                "acoustic",
                "rain",
                "alone",
                "cry",
                "nostalg",
                "emo",
                "slowed",
                "груст",
                "тоск",
                "печал",
                "дожд",
                "одиноч",
            ],
            &[
                "party",
                "club",
                "workout",
                "twerk",
                "happy",
                "вечерин",
                "радост",
            ],
        ),
        WaveMixMode::Rage => score_kw(
            &[
                "rage",
                "phonk",
                "metal",
                "hardcore",
                "trap",
                "heavy",
                "aggressive",
                "punk",
                "industrial",
                "breakcore",
                "screamo",
                "drift",
                "ярост",
                "агресс",
                "фонк",
            ],
            &[
                "lullaby",
                "sleep",
                "acoustic",
                "meditation",
                "soft",
                "calm",
                "сон",
                "спокой",
            ],
        ),
        WaveMixMode::Focus => score_kw(
            &[
                "instrumental",
                "ambient",
                "lofi",
                "classical",
                "piano",
                "soundtrack",
                "study",
                "focus",
                "beats",
                "minimal",
                "synthwave",
                "post-rock",
                "инструментал",
            ],
            &["party", "workout", "karaoke", "live", "concert"],
        ),
        WaveMixMode::Summer => score_kw(
            &[
                "summer",
                "sunset",
                "beach",
                "tropical",
                "house",
                "disco",
                "sun",
                "ocean",
                "breeze",
                "reggaeton",
                "funk",
                "лет",
                "пляж",
                "солнц",
                "море",
                "закат",
            ],
            &["winter", "snow", "doom", "funeral", "зима", "снег"],
        ),
        WaveMixMode::Personal | WaveMixMode::Discovery | WaveMixMode::Iceberg => 0.0,
    }
}

pub fn normalize_token(s: &str) -> String {
    s.trim().to_lowercase()
}

pub fn normalized_artists(t: &Track) -> Vec<String> {
    let mut out = Vec::new();
    for a in &t.artists {
        let key = normalize_token(&a.name);
        if !key.is_empty() && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

pub fn primary_artist_key(t: &Track) -> String {
    t.artists
        .first()
        .map(|a| normalize_token(&a.name))
        .unwrap_or_default()
}

fn is_generic_artist(lower: &str) -> bool {
    lower.is_empty()
        || lower == "various artists"
        || lower == "unknown artist"
        || lower == "разные исполнители"
}

/// Canonical song deduplication key stripping YouTube noise like `(Official Audio)`,
/// `[Remastered 2020]`, `(Lyrics)`, `(feat. X)` so alternate uploads of the exact same song
/// never appear twice in the wave.
pub fn canonical_song_key(track: &Track) -> String {
    let clean_title = normalize_song_title(&track.title);
    let artist = primary_artist_key(track);
    format!("{artist}\u{0}{clean_title}")
}

pub fn normalize_song_title(raw: &str) -> String {
    let mut s = raw.trim().to_lowercase();
    // Strip bracketed/parenthesized noise suffixes such as "(Official Audio)", "[Remastered]", "(feat. ...)".
    const NOISE_MARKERS: &[&str] = &[
        "official audio",
        "official video",
        "official music video",
        "music video",
        "lyric video",
        "lyrics",
        "audio",
        "remaster",
        "deluxe",
        "explicit",
        "hd",
        "hq",
        "4k",
        "feat.",
        "ft.",
        "featuring",
        "prod.",
        "visualizer",
        "radio edit",
        "album version",
        "single version",
    ];

    loop {
        let trimmed = s.trim_end();
        let stripped = strip_trailing_bracket(trimmed, '(', ')', NOISE_MARKERS)
            .or_else(|| strip_trailing_bracket(trimmed, '[', ']', NOISE_MARKERS));
        if let Some(next) = stripped {
            s = next.to_owned();
        } else {
            break;
        }
    }

    // Also strip trailing " - remastered 2020" / " - official audio" style suffixes.
    if let Some((head, tail)) = s.rsplit_once(" - ")
        && NOISE_MARKERS.iter().any(|m| tail.contains(m))
        && !head.trim().is_empty()
    {
        s = head.trim().to_owned();
    }

    // Collapse whitespace & strip trivial trailing punctuation.
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, '-' | '–' | '—' | ':' | '|'))
        .trim()
        .to_owned()
}

fn strip_trailing_bracket<'a>(
    s: &'a str,
    open: char,
    close: char,
    markers: &[&str],
) -> Option<&'a str> {
    if !s.ends_with(close) {
        return None;
    }
    let open_idx = s.rfind(open)?;
    let inner = &s[open_idx + open.len_utf8()..s.len() - close.len_utf8()];
    if markers.iter().any(|m| inner.contains(m)) {
        let head = s[..open_idx].trim_end();
        if !head.is_empty() {
            return Some(head);
        }
    }
    None
}
