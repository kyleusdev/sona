use std::collections::HashMap;
use std::time::Duration;

use rand::seq::SliceRandom;

use crate::audio::commands::RepeatMode;
use crate::ytm::models::Track;

/// Maximum number of recently played tracks kept in history to bound memory usage.
pub const MAX_HISTORY: usize = 200;

/// Threshold after which pressing "Previous" restarts the current track instead of stepping back.
pub const RESTART_THRESHOLD: Duration = Duration::from_secs(3);

/// Result of pressing "Previous".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviousAction {
    /// Seek the currently playing track back to `0:00`.
    RestartCurrent,
    /// Load and play the previous track popped from history.
    PlayTrack(Track),
    /// Nothing to restart or play.
    None,
}

/// Playback queue state: bounded history, active track, Up Next list, lossless shuffle toggle,
/// and Off / All / One repeat modes.
#[derive(Debug, Clone, Default)]
pub struct QueueManager {
    pub listens: Vec<crate::ytm::wave::Listen>,
    pub current: Option<Track>,
    pub up_next: Vec<Track>,
    /// Unshuffled order snapshot kept while `shuffle == true` so disabling shuffle cleanly
    /// restores the original order for remaining items.
    original_up_next: Option<Vec<Track>>,
    pub history: Vec<Track>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
}

impl QueueManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.current.is_none() && self.up_next.is_empty()
    }

    /// Replaces the currently playing track without clearing Up Next, archiving the previous track.
    pub fn play_now(&mut self, track: Track) -> Track {
        if let Some(prev) = self.current.take() {
            self.push_history(prev);
        }
        self.current = Some(track.clone());
        track
    }

    /// Loads an entire playlist or album into the queue starting at `start_index`.
    ///
    /// - When shuffle is OFF: tracks before `start_index` go into history (so Previous steps back
    ///   through the album/playlist) and tracks after `start_index` become `up_next`.
    /// - When shuffle is ON: `tracks[start_index]` plays immediately and all remaining tracks are
    ///   shuffled into `up_next` while preserving original order for un-shuffling.
    pub fn play_list(&mut self, mut tracks: Vec<Track>, start_index: usize) -> Option<Track> {
        if tracks.is_empty() {
            return None;
        }
        let idx = start_index.min(tracks.len() - 1);

        if let Some(prev) = self.current.take() {
            self.push_history(prev);
        }

        if self.shuffle {
            let selected = tracks.remove(idx);
            self.original_up_next = Some(tracks.clone());
            let anchor = track_primary_artist_key(&selected);
            smart_shuffle_tracks(&mut tracks, Some(anchor.as_str()));
            self.up_next = tracks;
            self.current = Some(selected.clone());
            Some(selected)
        } else {
            let mut after = tracks.split_off(idx);
            let selected = after.remove(0);
            for prior in tracks {
                self.push_history(prior);
            }
            self.up_next = after;
            self.original_up_next = None;
            self.current = Some(selected.clone());
            Some(selected)
        }
    }

    /// Inserts a track at the very front of `up_next` to play immediately after the current track.
    pub fn play_next(&mut self, track: Track) {
        self.up_next.insert(0, track.clone());
        if let Some(orig) = &mut self.original_up_next {
            orig.insert(0, track);
        }
    }

    /// Appends a track to the end of `up_next`.
    pub fn add_to_queue(&mut self, track: Track) {
        self.up_next.push(track.clone());
        if let Some(orig) = &mut self.original_up_next {
            orig.push(track);
        }
    }

    /// Appends multiple tracks to `up_next`.
    pub fn extend_queue(&mut self, tracks: impl IntoIterator<Item = Track>) {
        for track in tracks {
            self.add_to_queue(track);
        }
    }

    /// Removes the track at `index` from `up_next`.
    pub fn remove_at(&mut self, index: usize) -> Option<Track> {
        if index >= self.up_next.len() {
            return None;
        }
        let removed = self.up_next.remove(index);
        if let Some(orig) = &mut self.original_up_next
            && let Some(pos) = orig.iter().position(|t| t.id == removed.id)
        {
            orig.remove(pos);
        }
        Some(removed)
    }

    /// Reorders an item within `up_next` (returns `true` if moved).
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        if from >= self.up_next.len() || to >= self.up_next.len() || from == to {
            return false;
        }
        let item = self.up_next.remove(from);
        self.up_next.insert(to, item);
        true
    }

    /// Jumps directly to `up_next[index]`, archiving the current track and any skipped items.
    pub fn jump_to(&mut self, index: usize) -> Option<Track> {
        if index >= self.up_next.len() {
            return None;
        }
        if let Some(prev) = self.current.take() {
            self.push_history(prev);
        }

        let drained: Vec<Track> = self.up_next.drain(..=index).collect();
        let mut iter = drained.into_iter();
        let mut target = None;
        while let Some(item) = iter.next() {
            if iter.len() == 0 {
                target = Some(item);
            } else {
                self.push_history(item);
            }
        }

        if let Some(ref t) = target {
            self.sync_original_after_consume();
            self.current = Some(t.clone());
        }
        target
    }

    /// Clears all upcoming tracks while keeping the currently playing track intact.
    pub fn clear_up_next(&mut self) {
        self.up_next.clear();
        self.original_up_next = None;
    }

    /// Toggles shuffle mode and returns the new state.
    pub fn toggle_shuffle(&mut self) -> bool {
        self.set_shuffle(!self.shuffle);
        self.shuffle
    }

    /// Enables or disables shuffle mode, preserving original order when toggled off.
    pub fn set_shuffle(&mut self, enabled: bool) {
        if self.shuffle == enabled {
            return;
        }
        self.shuffle = enabled;

        if enabled {
            self.original_up_next = Some(self.up_next.clone());
            let current_artist = self.current.as_ref().map(track_primary_artist_key);
            smart_shuffle_tracks(&mut self.up_next, current_artist.as_deref());
        } else if let Some(orig) = self.original_up_next.take() {
            // Reconstruct unshuffled order keeping only tracks still present in `up_next`
            // (preserving multiplicities if duplicate IDs were queued).
            let mut remaining_counts: HashMap<String, usize> = HashMap::new();
            for track in &self.up_next {
                *remaining_counts.entry(track.id.clone()).or_insert(0) += 1;
            }

            let mut restored = Vec::with_capacity(self.up_next.len());
            for track in orig {
                if let Some(count) = remaining_counts.get_mut(&track.id)
                    && *count > 0
                {
                    *count -= 1;
                    restored.push(track);
                }
            }

            // Append any tracks added after shuffle that weren't captured in `orig`.
            for track in self.up_next.drain(..) {
                if let Some(count) = remaining_counts.get_mut(&track.id)
                    && *count > 0
                {
                    *count -= 1;
                    restored.push(track);
                }
            }

            self.up_next = restored;
        }
    }

    /// Cycles repeat mode `Off -> All -> One -> Off`.
    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat = self.repeat.cycle();
        self.repeat
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    /// Advances to the next track.
    ///
    /// - When `manual_skip` is `false` (track ended naturally) and `repeat == RepeatMode::One`,
    ///   returns the current track again.
    /// - When `up_next` is empty and `repeat == RepeatMode::All`, cycles `history + current`
    ///   back into the queue (re-shuffling if shuffle is enabled).
    pub fn next_track(&mut self, manual_skip: bool) -> Option<Track> {
        if !manual_skip && self.repeat == RepeatMode::One {
            return self.current.clone();
        }

        if !self.up_next.is_empty() {
            if let Some(prev) = self.current.take() {
                self.push_history(prev);
            }
            let next = self.up_next.remove(0);
            self.sync_original_after_consume();
            self.current = Some(next.clone());
            return Some(next);
        }

        if self.repeat == RepeatMode::All {
            let mut cycle = std::mem::take(&mut self.history);
            if let Some(curr) = self.current.take() {
                cycle.push(curr);
            }
            if cycle.is_empty() {
                return None;
            }
            if self.shuffle {
                self.original_up_next = Some(cycle.clone());
                smart_shuffle_tracks(&mut cycle, None);
            } else {
                self.original_up_next = None;
            }
            let next = cycle.remove(0);
            self.up_next = cycle;
            self.sync_original_after_consume();
            self.current = Some(next.clone());
            return Some(next);
        }

        // RepeatMode::Off and queue exhausted.
        if let Some(prev) = self.current.take() {
            self.push_history(prev);
        }
        None
    }

    /// Handles pressing "Previous": restarts current track if past `RESTART_THRESHOLD`, otherwise
    /// pops from `history` and pushes the current track back onto the front of `up_next`.
    pub fn previous_track(&mut self, current_position: Duration) -> PreviousAction {
        if self.current.is_some() && current_position >= RESTART_THRESHOLD {
            return PreviousAction::RestartCurrent;
        }

        if let Some(prev) = self.history.pop() {
            if let Some(curr) = self.current.take() {
                self.up_next.insert(0, curr.clone());
                if let Some(orig) = &mut self.original_up_next {
                    orig.insert(0, curr);
                }
            }
            self.current = Some(prev.clone());
            PreviousAction::PlayTrack(prev)
        } else if self.current.is_some() {
            PreviousAction::RestartCurrent
        } else {
            PreviousAction::None
        }
    }

    /// Non-mutating lookahead used by the 70% playback prefetcher to warm the next stream URL.
    pub fn peek_next(&self) -> Option<&Track> {
        match self.repeat {
            RepeatMode::One => self.current.as_ref(),
            RepeatMode::Off => self.up_next.first(),
            RepeatMode::All => self
                .up_next
                .first()
                .or_else(|| self.history.first())
                .or(self.current.as_ref()),
        }
    }

    fn push_history(&mut self, track: Track) {
        self.history.push(track);
        if self.history.len() > MAX_HISTORY {
            let overflow = self.history.len() - MAX_HISTORY;
            self.history.drain(..overflow);
        }
    }

    fn sync_original_after_consume(&mut self) {
        if let Some(orig) = &mut self.original_up_next {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for t in &self.up_next {
                *counts.entry(t.id.as_str()).or_insert(0) += 1;
            }
            orig.retain(|t| {
                if let Some(c) = counts.get_mut(t.id.as_str())
                    && *c > 0
                {
                    *c -= 1;
                    true
                } else {
                    false
                }
            });
        }
    }
}

/// Extracts and normalizes the primary artist key for a `Track`.
pub fn track_primary_artist_key(track: &Track) -> String {
    let raw = track.artists.first().map(|a| a.name.as_str()).unwrap_or("");
    primary_artist_key(raw)
}

/// Normalizes a track's primary artist name for artist-spread smart shuffling.
pub fn primary_artist_key(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .strip_suffix(" - Topic")
        .or_else(|| raw.trim().strip_suffix(" – Topic"))
        .unwrap_or(raw.trim());

    let lower = trimmed.to_lowercase();
    for sep in [
        ",", "&", "•", "×", " feat.", " feat ", " ft.", " ft ", " и ",
    ] {
        if let Some((head, _)) = lower.split_once(sep) {
            let key = head.trim();
            if !key.is_empty() {
                return key.to_string();
            }
        }
    }
    lower.trim().to_string()
}

/// Spotify / Martin Fiedler balanced artist-spread stratified shuffle:
/// groups tracks by primary artist, distributes each artist evenly across `[0.0, 1.0)` with
/// random phase + organic jitter, then runs a 4-artist anti-clustering pass.
pub fn smart_shuffle_tracks(tracks: &mut Vec<Track>, anchor_artist: Option<&str>) {
    if tracks.len() <= 1 {
        return;
    }

    use rand::RngExt;
    use std::collections::VecDeque;

    let mut rng = rand::rng();
    let drained: Vec<Track> = std::mem::take(tracks);
    let mut by_artist: HashMap<String, Vec<Track>> = HashMap::new();
    for tr in drained {
        let mut key = track_primary_artist_key(&tr);
        if key.is_empty() {
            key = format!("id_{}", tr.id);
        }
        by_artist.entry(key).or_default().push(tr);
    }

    let unique_artists = by_artist.len();
    let mut positioned: Vec<(f64, Track)> = Vec::new();
    for (_, mut bucket) in by_artist {
        bucket.shuffle(&mut rng);
        let k = bucket.len();
        if k == 1 {
            let pos: f64 = rng.random();
            positioned.push((pos, bucket.pop().unwrap()));
        } else {
            let step = 1.0 / (k as f64);
            let phase: f64 = rng.random::<f64>() * step;
            for (i, tr) in bucket.into_iter().enumerate() {
                let jitter = (rng.random::<f64>() - 0.5) * step * 0.44;
                let pos = ((i as f64) * step + phase + jitter).clamp(0.0, 0.999_999);
                positioned.push((pos, tr));
            }
        }
    }

    positioned.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ordered: Vec<Track> = positioned.into_iter().map(|(_, tr)| tr).collect();

    let window_size = unique_artists.saturating_sub(1).min(4);
    if window_size > 0 {
        let mut recent: VecDeque<String> = VecDeque::with_capacity(window_size + 1);
        if let Some(anchor) = anchor_artist {
            let norm = anchor.trim().to_lowercase();
            if !norm.is_empty() {
                recent.push_back(norm);
            }
        }
        for i in 0..ordered.len() {
            let cur_artist = track_primary_artist_key(&ordered[i]);
            if !cur_artist.is_empty() && recent.iter().any(|r| r == &cur_artist) {
                let prev_artist = recent.back();
                let swap_idx = ((i + 1)..ordered.len())
                    .find(|&j| {
                        let cand = track_primary_artist_key(&ordered[j]);
                        !recent.iter().any(|r| r == &cand)
                    })
                    .or_else(|| {
                        // Tail fallback: if every remaining track is inside the 4-artist window,
                        // still prevent an immediate back-to-back repeat whenever possible.
                        if prev_artist.is_some_and(|p| p == &cur_artist) {
                            ((i + 1)..ordered.len())
                                .find(|&j| track_primary_artist_key(&ordered[j]) != cur_artist)
                        } else {
                            None
                        }
                    });
                if let Some(swap_idx) = swap_idx {
                    ordered.swap(i, swap_idx);
                } else if prev_artist.is_some_and(|p| p == &cur_artist) {
                    // Last-resort tail repair: relocate `ordered[i]` to an earlier safe gap.
                    let n = ordered.len();
                    if let Some(k) = (1..i.saturating_sub(1)).rev().find(|&k| {
                        let cand = track_primary_artist_key(&ordered[k]);
                        let left_k = track_primary_artist_key(&ordered[k - 1]);
                        let right_k = track_primary_artist_key(&ordered[k + 1]);
                        let left_i = track_primary_artist_key(&ordered[i - 1]);
                        let right_i =
                            (i + 1 < n).then(|| track_primary_artist_key(&ordered[i + 1]));
                        cand != left_i
                            && right_i.as_deref() != Some(cand.as_str())
                            && cur_artist != left_k
                            && cur_artist != right_k
                    }) {
                        ordered.swap(i, k);
                    }
                }
            }
            let final_artist = track_primary_artist_key(&ordered[i]);
            if !final_artist.is_empty() {
                recent.push_back(final_artist);
                while recent.len() > window_size {
                    recent.pop_front();
                }
            }
        }
    }

    *tracks = ordered;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ytm::models::{ArtistRef, LikeStatus, TrackSource};
    use std::collections::HashSet;

    fn make_track(id: &str, artist: &str) -> Track {
        Track {
            id: id.to_string(),
            title: format!("Title {id}"),
            artists: vec![ArtistRef {
                id: None,
                name: artist.to_string(),
            }],
            album: None,
            duration_secs: Some(180),
            thumbnails: Vec::new(),
            like_status: LikeStatus::Unknown,
            is_explicit: false,
            genres: Vec::new(),
            source: TrackSource::YouTubeMusic {
                video_id: id.to_string(),
            },
        }
    }

    #[test]
    fn smart_shuffle_spreads_all_artists_without_adjacent_repeats() {
        let mut base_tracks = Vec::new();
        for a in 1..=3 {
            for i in 1..=15 {
                base_tracks.push(make_track(&format!("h_{a}_{i}"), &format!("Heavy{a}")));
            }
        }
        for a in 1..=30 {
            base_tracks.push(make_track(&format!("d_{a}"), &format!("Diverse{a}")));
        }

        // Run 10 independent shuffles to verify both strict per-run invariants and average spread
        // without flaking on extreme random phases (3 heavy artists take 60% of the 75-track pool).
        let mut top12_sum = 0usize;
        for _ in 0..10 {
            let mut tracks = base_tracks.clone();
            smart_shuffle_tracks(&mut tracks, Some("heavy1"));
            assert_eq!(tracks.len(), 75);

            let top12: HashSet<String> = tracks
                .iter()
                .take(12)
                .map(track_primary_artist_key)
                .collect();
            assert!(
                top12.len() >= 5,
                "expected >= 5 unique artists in top 12, got {}",
                top12.len()
            );
            top12_sum += top12.len();

            for pair in tracks.windows(2) {
                assert_ne!(
                    track_primary_artist_key(&pair[0]),
                    track_primary_artist_key(&pair[1]),
                    "back-to-back artist repeat found"
                );
            }
        }
        assert!(
            top12_sum >= 65,
            "expected average >= 6.5 unique artists in top 12 across 10 runs, got {}",
            top12_sum as f32 / 10.0
        );
    }
}
