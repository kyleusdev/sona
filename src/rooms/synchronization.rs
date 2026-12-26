use std::time::{Duration, Instant};

use crate::rooms::protocol::RoomPlaybackState;

/// Default drift tolerance (ms) before triggering an audio seek correction.
pub const DEFAULT_DRIFT_THRESHOLD_MS: u64 = 1_500;

/// Minimum cooldown between consecutive automatic drift-correction seeks to avoid seek loops.
pub const DEFAULT_DRIFT_COOLDOWN_MS: u64 = 3_000;

/// Computes the authoritative expected playback position in ms at `local_now_ms`.
pub fn expected_room_position_ms(
    playback: &RoomPlaybackState,
    local_now_ms: i64,
    clock_offset_ms: i64,
) -> i64 {
    if !playback.is_playing {
        return playback.position_ms.max(0);
    }
    let est_server_now = local_now_ms + clock_offset_ms;
    let elapsed = (est_server_now - playback.server_timestamp_ms).max(0);
    let expected = playback.position_ms.saturating_add(elapsed).max(0);
    if let Some(dur_secs) = playback.current_track.as_ref().and_then(|t| t.duration) {
        expected.min((dur_secs as i64) * 1000)
    } else {
        expected
    }
}

/// Returns `true` only when `|local_pos_ms - expected_pos_ms| > threshold_ms`.
pub fn should_correct_drift(local_pos_ms: i64, expected_pos_ms: i64, threshold_ms: u64) -> bool {
    (local_pos_ms - expected_pos_ms).unsigned_abs() > threshold_ms
}

/// Cooldown-guarded drift correction helper to prevent oscillation / seek loops.
#[derive(Debug, Clone, Default)]
pub struct DriftController {
    last_correction_at: Option<Instant>,
}

impl DriftController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.last_correction_at = None;
    }

    /// Returns `true` and records timestamp when a drift correction seek should execute.
    pub fn check_and_arm(
        &mut self,
        local_pos_ms: i64,
        expected_pos_ms: i64,
        threshold_ms: u64,
        now: Instant,
    ) -> bool {
        if !should_correct_drift(local_pos_ms, expected_pos_ms, threshold_ms) {
            return false;
        }
        if let Some(prev) = self.last_correction_at
            && now.duration_since(prev) < Duration::from_millis(DEFAULT_DRIFT_COOLDOWN_MS)
        {
            return false;
        }
        self.last_correction_at = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rooms::protocol::RoomTrack;

    #[test]
    fn drift_controller_enforces_threshold_and_cooldown() {
        let playback = RoomPlaybackState {
            current_track: Some(RoomTrack {
                video_id: "vid1".to_owned(),
                title: "Track".to_owned(),
                artist: "Artist".to_owned(),
                cover_url: None,
                duration: Some(240),
            }),
            is_playing: true,
            position_ms: 10_000,
            server_timestamp_ms: 1_000_000,
            revision: 1,
        };

        let expected = expected_room_position_ms(&playback, 1_005_000, 200);
        assert_eq!(expected, 15_200);

        let mut ctrl = DriftController::new();
        let t0 = Instant::now();
        // Within 1500ms threshold -> no correction
        assert!(!ctrl.check_and_arm(14_000, expected, DEFAULT_DRIFT_THRESHOLD_MS, t0));
        // Beyond threshold -> triggers correction
        assert!(ctrl.check_and_arm(13_000, expected, DEFAULT_DRIFT_THRESHOLD_MS, t0));
        // Immediately after -> suppressed by cooldown
        assert!(!ctrl.check_and_arm(
            13_000,
            expected,
            DEFAULT_DRIFT_THRESHOLD_MS,
            t0 + Duration::from_millis(500)
        ));
        // After cooldown expires -> allowed again
        assert!(ctrl.check_and_arm(
            13_000,
            expected,
            DEFAULT_DRIFT_THRESHOLD_MS,
            t0 + Duration::from_millis(DEFAULT_DRIFT_COOLDOWN_MS + 10)
        ));
    }
}
