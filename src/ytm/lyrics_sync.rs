use std::time::Duration;

use crate::ytm::lyrics_parser::{LyricLine, LyricWord};

/// Minimum & maximum manual user offset in milliseconds (`±15 s`).
pub const MIN_USER_OFFSET_MS: i64 = -15_000;
pub const MAX_USER_OFFSET_MS: i64 = 15_000;

/// Step increment for UI offset adjustment controls (`±100 ms`).
pub const OFFSET_STEP_MS: i64 = 100;

/// Minimum silence after a line's explicit `end_ms` (e.g. Musixmatch RichSync `te`) before
/// dropping `active_line` into an instrumental interlude. Shorter breaths (< 2.5s) keep the
/// current line stably active until the next line begins instead of blinking off between bars.
pub const MIN_INTERLUDE_GAP_MS: u64 = 2_500;

/// Maximum inter-word gap (ms) inside a word-synced line that is bridged seamlessly into the
/// next word so RichSync space tokens never cause dead flicker holes between consecutive words.
const MAX_BRIDGED_WORD_GAP_MS: u64 = 400;

/// Real-time synchronization snapshot computed strictly from the audio engine's playback position.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricsSyncSnapshot {
    /// Currently active lyric line index, or `None` before the first line / during an instrumental break.
    pub active_line: Option<usize>,
    /// Upcoming lyric line index (useful for centering/pre-highlighting during interludes).
    pub next_line: Option<usize>,
    /// True when playback is in an instrumental intro or explicit break between lines.
    pub in_interlude: bool,
    /// Progress through the active line in `0.0..=1.0`, computed strictly from real timestamps.
    pub line_progress: f32,
    /// Active word index inside `lines[active_line].words`, ONLY `Some` when real word timestamps exist.
    pub active_word: Option<usize>,
    /// Progress through the active word in `0.0..=1.0`, ONLY non-zero when real word timestamps exist.
    pub word_progress: f32,
    /// Effective track timestamp in milliseconds after applying LRC `[offset]` and manual user offset.
    pub effective_ms: i64,
    /// Current audio playback speed (`1.0` = normal).
    pub playback_speed: f32,
}

impl Default for LyricsSyncSnapshot {
    fn default() -> Self {
        Self {
            active_line: None,
            next_line: None,
            in_interlude: false,
            line_progress: 0.0,
            active_word: None,
            word_progress: 0.0,
            effective_ms: 0,
            playback_speed: 1.0,
        }
    }
}

/// Visual state of a single word token inside an enhanced-LRC active line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WordHighlightState {
    /// Word has already finished singing (`progress == 1.0`).
    Passed,
    /// Word is actively being sung right now with exact intra-word progress (`0.0..=1.0`).
    Active { progress: f32 },
    /// Word has not started yet (`progress == 0.0`) — never highlighted prematurely!
    Upcoming,
}

/// Stateless, deterministic synchronization evaluator backed purely by actual audio playback time.
///
/// Never uses wall-clock timers or independent progress estimators: seeking, pausing, resuming,
/// playback-speed changes, and offset adjustments always produce exact, jump-free results.
pub struct LyricsSyncEngine;

impl LyricsSyncEngine {
    /// Evaluates active line, active word, and karaoke progress at `position`.
    ///
    /// - `lrc_offset_ms`: Author `[offset:ms]` tag from LRC metadata (positive = lyrics appear earlier).
    /// - `user_offset_ms`: Manual user fine-tuning offset in milliseconds (positive = lyrics appear earlier).
    /// - `playback_speed`: Current audio playback speed (`0.5..=2.0`); note `position` from the audio
    ///   clock is already in exact track-time, while `playback_speed` is preserved in the snapshot for
    ///   transition-duration scaling.
    pub fn evaluate(
        lines: &[LyricLine],
        position: Duration,
        lrc_offset_ms: i64,
        user_offset_ms: i64,
        playback_speed: f32,
        track_duration: Option<Duration>,
    ) -> LyricsSyncSnapshot {
        let speed = if playback_speed.is_finite() {
            playback_speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
        let pos_ms = position.as_millis() as i64;
        let clamped_user_offset = user_offset_ms.clamp(MIN_USER_OFFSET_MS, MAX_USER_OFFSET_MS);
        let effective_ms = pos_ms
            .saturating_add(lrc_offset_ms)
            .saturating_add(clamped_user_offset);

        if lines.is_empty() {
            return LyricsSyncSnapshot {
                effective_ms,
                playback_speed: speed,
                ..Default::default()
            };
        }

        // Before the first timestamped lyric line -> intro interlude, never activate line 0 early!
        if effective_ms < lines[0].timestamp_ms as i64 {
            return LyricsSyncSnapshot {
                active_line: None,
                next_line: Some(0),
                in_interlude: true,
                line_progress: 0.0,
                active_word: None,
                word_progress: 0.0,
                effective_ms,
                playback_speed: speed,
            };
        }

        let eff_u64 = effective_ms as u64;
        // O(log N) binary search finds the last line whose `timestamp_ms <= eff_u64`.
        let upper = lines.partition_point(|line| line.timestamp_ms <= eff_u64);
        let Some(candidate_idx) = upper.checked_sub(1) else {
            return LyricsSyncSnapshot {
                active_line: None,
                next_line: Some(0),
                in_interlude: true,
                line_progress: 0.0,
                active_word: None,
                word_progress: 0.0,
                effective_ms,
                playback_speed: speed,
            };
        };

        let line = &lines[candidate_idx];
        let next_line = (candidate_idx + 1 < lines.len()).then_some(candidate_idx + 1);

        // If this line has an explicit `end_ms` (from an empty LRC break line or RichSync `te`)
        // and we have passed it, only enter an instrumental interlude when the silence before the
        // next line is a genuine instrumental break (>= 2.5s). Normal short breaths between bars
        // keep the line stably active so lyrics never flicker off between every line!
        if let Some(end_ms) = line.end_ms
            && eff_u64 >= end_ms
        {
            let is_genuine_interlude = match next_line {
                Some(next_idx) => {
                    lines[next_idx].timestamp_ms.saturating_sub(end_ms) >= MIN_INTERLUDE_GAP_MS
                }
                None => eff_u64.saturating_sub(end_ms) >= MIN_INTERLUDE_GAP_MS,
            };
            if is_genuine_interlude {
                return LyricsSyncSnapshot {
                    active_line: None,
                    next_line,
                    in_interlude: true,
                    line_progress: 1.0,
                    active_word: None,
                    word_progress: 0.0,
                    effective_ms,
                    playback_speed: speed,
                };
            }
        }

        // Determine the effective end boundary of this active line for real-time progress display.
        let line_end_ms = line
            .end_ms
            .or_else(|| next_line.map(|n| lines[n].timestamp_ms))
            .or_else(|| {
                track_duration
                    .map(|d| d.as_millis() as u64)
                    .filter(|&d| d > line.timestamp_ms)
            });

        let line_progress = match line_end_ms {
            Some(end) if end > line.timestamp_ms => {
                let span = (end - line.timestamp_ms) as f32;
                ((eff_u64.saturating_sub(line.timestamp_ms)) as f32 / span).clamp(0.0, 1.0)
            }
            _ => 1.0,
        };

        // Word-level evaluation ONLY when real Enhanced LRC word timestamps are present.
        let (active_word, word_progress) = if !line.words.is_empty() {
            evaluate_words(&line.words, eff_u64, line_end_ms)
        } else {
            (None, 0.0)
        };

        LyricsSyncSnapshot {
            active_line: Some(candidate_idx),
            next_line,
            in_interlude: false,
            line_progress,
            active_word,
            word_progress,
            effective_ms,
            playback_speed: speed,
        }
    }

    /// Computes the effective end timestamp of a word token, seamlessly bridging short inter-word
    /// gaps (< 400ms, such as Musixmatch RichSync space tokens) directly into the next word while
    /// still honoring genuine mid-line pauses.
    pub fn effective_word_end_ms(
        word: &LyricWord,
        next_word_start_ms: Option<u64>,
        line_end_ms: Option<u64>,
    ) -> u64 {
        match (word.end_ms, next_word_start_ms) {
            (Some(end), Some(next))
                if next > end && next.saturating_sub(end) <= MAX_BRIDGED_WORD_GAP_MS =>
            {
                next
            }
            (Some(end), _) => end,
            (None, Some(next)) => next,
            (None, None) => line_end_ms.unwrap_or_else(|| word.start_ms.saturating_add(400)),
        }
    }

    /// Evaluates the exact highlight state of each word in an active word-synced line.
    /// Guarantees words are NEVER highlighted before their real `start_ms`.
    pub fn word_state(
        word: &LyricWord,
        next_word_start_ms: Option<u64>,
        line_end_ms: Option<u64>,
        effective_ms: i64,
    ) -> WordHighlightState {
        if effective_ms < word.start_ms as i64 {
            return WordHighlightState::Upcoming;
        }
        let eff = effective_ms as u64;
        let end = Self::effective_word_end_ms(word, next_word_start_ms, line_end_ms);

        if eff >= end && end > word.start_ms {
            WordHighlightState::Passed
        } else if end > word.start_ms {
            let progress =
                ((eff - word.start_ms) as f32 / (end - word.start_ms) as f32).clamp(0.0, 1.0);
            WordHighlightState::Active { progress }
        } else {
            // Zero-duration marker word: mark active cleanly once reached.
            WordHighlightState::Active { progress: 1.0 }
        }
    }

    /// Clamps a user offset into `[MIN_USER_OFFSET_MS, MAX_USER_OFFSET_MS]`.
    pub fn clamp_offset_ms(offset_ms: i64) -> i64 {
        offset_ms.clamp(MIN_USER_OFFSET_MS, MAX_USER_OFFSET_MS)
    }

    /// Computes the exact seek target `Duration` for clicking a lyric line, accounting for active
    /// offsets so playback jumps right to where that line becomes active.
    pub fn seek_target_for_line(
        line: &LyricLine,
        lrc_offset_ms: i64,
        user_offset_ms: i64,
    ) -> Duration {
        let clamped_user = Self::clamp_offset_ms(user_offset_ms);
        let raw = (line.timestamp_ms as i64)
            .saturating_sub(lrc_offset_ms)
            .saturating_sub(clamped_user)
            .max(0) as u64;
        Duration::from_millis(raw)
    }
}

fn evaluate_words(
    words: &[LyricWord],
    effective_ms: u64,
    line_end_ms: Option<u64>,
) -> (Option<usize>, f32) {
    if words.is_empty() || effective_ms < words[0].start_ms {
        return (None, 0.0);
    }

    let upper = words.partition_point(|w| w.start_ms <= effective_ms);
    let Some(idx) = upper.checked_sub(1) else {
        return (None, 0.0);
    };

    let w = &words[idx];
    let next_start = words.get(idx + 1).map(|n| n.start_ms);
    let end = LyricsSyncEngine::effective_word_end_ms(w, next_start, line_end_ms);

    let progress = if end > w.start_ms {
        ((effective_ms.saturating_sub(w.start_ms)) as f32 / (end - w.start_ms) as f32)
            .clamp(0.0, 1.0)
    } else {
        1.0
    };

    (Some(idx), progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ytm::lyrics_parser::parse_lrc_document;

    #[test]
    fn active_line_and_interlude_detection_are_exact() {
        let doc = parse_lrc_document(
            "\
[00:10.00]Line one
[00:15.00]
[00:25.00]Line two
[00:35.00]Line three
",
        );

        // Before first line: intro interlude, never highlights line 0 early.
        let s0 =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(9_999), 0, 0, 1.0, None);
        assert_eq!(s0.active_line, None);
        assert_eq!(s0.next_line, Some(0));
        assert!(s0.in_interlude);

        // Exact onset of line 0.
        let s1 =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(10_000), 0, 0, 1.0, None);
        assert_eq!(s1.active_line, Some(0));
        assert!(!s1.in_interlude);
        assert!((s1.line_progress - 0.0).abs() < 1e-4);

        // Midpoint of line 0 (10s..15s -> 12.5s = 50%).
        let s2 =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(12_500), 0, 0, 1.0, None);
        assert_eq!(s2.active_line, Some(0));
        assert!((s2.line_progress - 0.5).abs() < 1e-4);

        // During explicit interlude break (15s..25s).
        let s3 =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(18_000), 0, 0, 1.0, None);
        assert_eq!(s3.active_line, None);
        assert_eq!(s3.next_line, Some(1));
        assert!(s3.in_interlude);

        // Seek forward to line 2, then seek backward to line 0.
        let s4 =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(40_000), 0, 0, 1.0, None);
        assert_eq!(s4.active_line, Some(2));
        let s5 =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(11_000), 0, 0, 1.0, None);
        assert_eq!(s5.active_line, Some(0));
    }

    #[test]
    fn word_level_sync_never_highlights_early_and_tracks_progress() {
        let doc = parse_lrc_document(
            "[00:05.00]<00:05.00>Hello <00:05.50>world,<00:06.20> <00:06.50>Sona!<00:07.50>\n",
        );

        // At 5.25s: word 0 ("Hello ") is 50% complete; word 1 is strictly Upcoming.
        let s =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(5_250), 0, 0, 1.0, None);
        assert_eq!(s.active_line, Some(0));
        assert_eq!(s.active_word, Some(0));
        assert!((s.word_progress - 0.5).abs() < 1e-4);

        let w0 = LyricsSyncEngine::word_state(
            &doc.lines[0].words[0],
            Some(5_500),
            Some(7_500),
            s.effective_ms,
        );
        let w1 = LyricsSyncEngine::word_state(
            &doc.lines[0].words[1],
            Some(6_200),
            Some(7_500),
            s.effective_ms,
        );
        assert!(
            matches!(w0, WordHighlightState::Active { progress } if (progress - 0.5).abs() < 1e-4)
        );
        assert_eq!(w1, WordHighlightState::Upcoming);

        // At 6.50s: word 0 & 1 are Passed; word 2 ("Sona!") just started (0.0).
        let s2 =
            LyricsSyncEngine::evaluate(&doc.lines, Duration::from_millis(6_500), 0, 0, 1.0, None);
        assert_eq!(s2.active_word, Some(2));
        assert!((s2.word_progress - 0.0).abs() < 1e-4);
    }

    #[test]
    fn offset_adjustment_shifts_activation_and_seek_target_consistently() {
        let doc = parse_lrc_document("[offset:200]\n[00:10.00]Target line\n");
        // With lrc_offset=200 and user_offset=300 (+500ms total), line activates at 9,500ms.
        let before = LyricsSyncEngine::evaluate(
            &doc.lines,
            Duration::from_millis(9_499),
            200,
            300,
            1.0,
            None,
        );
        assert_eq!(before.active_line, None);
        let at = LyricsSyncEngine::evaluate(
            &doc.lines,
            Duration::from_millis(9_500),
            200,
            300,
            1.0,
            None,
        );
        assert_eq!(at.active_line, Some(0));

        // Clicking the line seeks to 9,500ms so it activates immediately upon seek!
        let seek_dur = LyricsSyncEngine::seek_target_for_line(&doc.lines[0], 200, 300);
        assert_eq!(seek_dur, Duration::from_millis(9_500));
    }
}
