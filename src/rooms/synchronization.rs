use std::time::{Duration, Instant};

use crate::rooms::protocol::RoomPlaybackState;

/// Default drift tolerance (ms) before triggering an audio seek correction.
pub const DEFAULT_DRIFT_THRESHOLD_MS: u64 = 350;

/// Minimum cooldown between consecutive automatic drift-correction seeks to avoid seek loops.
pub const DEFAULT_DRIFT_COOLDOWN_MS: u64 = 3_000;

/// Deadzone (ms) inside which playback runs at bit-exact `1.0x` speed with zero adjustments.
pub const SOFT_SYNC_DEADZONE_MS: i64 = 85;
/// Hysteresis release band (ms) to return cleanly from micro-speed nudge to `1.0x`.
pub const SOFT_SYNC_RELEASE_MS: i64 = 35;
/// Maximum drift (ms) handled by smooth inaudible micro-speed nudge before falling back to hard seek.
pub const SOFT_SYNC_MAX_DRIFT_MS: i64 = 650;
/// Subtle ±3% micro-speed adjustment (practically imperceptible pitch/tempo change).
pub const SOFT_SYNC_NUDGE_DELTA: f32 = 0.03;
/// Small forward seek lead compensation (ms) to absorb Symphonia seek/buffer-fill latency.
pub const SEEK_LEAD_COMPENSATION_MS: i64 = 35;

/// Synchronization action chosen by [`DriftController::evaluate_sync`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DriftDecision {
    /// Already tightly aligned; ensure unity `1.0x` speed.
    InSync,
    /// Small drift (`85..=650 ms`): apply smooth, inaudible micro-speed nudge (`0.97x` or `1.03x`)
    /// so playback converges smoothly without a seek stutter!
    SpeedNudge(f32),
    /// Large drift (`> 650 ms` or paused mismatch): seek directly to `target_ms`.
    HardSeek { target_ms: i64 },
    /// Drift exceeds hard threshold, but cooldown is still active — hold current state.
    CooldownHold,
}

/// Computes the authoritative expected playback position in ms at `local_now_ms`.
pub fn expected_room_position_ms(
    playback: &RoomPlaybackState,
    local_now_ms: i64,
    clock_offset_ms: i64,
) -> i64 {
    let est_server_now = local_now_ms.saturating_add(clock_offset_ms);
    let elapsed = if playback.is_playing {
        est_server_now
            .saturating_sub(playback.server_timestamp_ms)
            .max(0)
    } else {
        0
    };
    let expected = playback.position_ms.saturating_add(elapsed).max(0);
    if let Some(dur_secs) = playback.current_track.as_ref().and_then(|t| t.duration) {
        expected.min(i64::try_from(dur_secs.saturating_mul(1000)).unwrap_or(i64::MAX))
    } else {
        expected
    }
}

/// Returns `true` only when `|local_pos_ms - expected_pos_ms| > threshold_ms`.
pub fn should_correct_drift(local_pos_ms: i64, expected_pos_ms: i64, threshold_ms: u64) -> bool {
    local_pos_ms.abs_diff(expected_pos_ms) > threshold_ms
}

/// Two-stage cooldown-guarded drift controller combining inaudible micro-speed nudging for small
/// drift (`85..=650 ms`) with lead-compensated hard seeks for large jumps (`> 650 ms`).
#[derive(Debug, Clone, Default)]
pub struct DriftController {
    last_correction_at: Option<Instant>,
    active_nudge_speed: Option<f32>,
}

impl DriftController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.last_correction_at = None;
        self.active_nudge_speed = None;
    }

    pub fn active_nudge_speed(&self) -> Option<f32> {
        self.active_nudge_speed
    }

    /// Evaluates two-stage drift correction for continuous synchronized playback.
    pub fn evaluate_sync(
        &mut self,
        local_pos_ms: i64,
        expected_pos_ms: i64,
        is_playing: bool,
        configured_threshold_ms: u64,
        now: Instant,
    ) -> DriftDecision {
        // Positive `drift_ms` means local playback is AHEAD of the room; negative means BEHIND.
        let drift_ms = local_pos_ms.saturating_sub(expected_pos_ms);
        let abs_drift = drift_ms.unsigned_abs();

        if !is_playing {
            self.active_nudge_speed = None;
            if abs_drift > 100 {
                if self.arm_hard_seek(now) {
                    return DriftDecision::HardSeek {
                        target_ms: expected_pos_ms.max(0),
                    };
                }
                return DriftDecision::CooldownHold;
            }
            return DriftDecision::InSync;
        }

        let hard_threshold = configured_threshold_ms
            .max(SOFT_SYNC_MAX_DRIFT_MS as u64)
            .max(DEFAULT_DRIFT_THRESHOLD_MS);

        // Stage 2: Large jump (> 650ms) -> hard seek with small forward lead compensation.
        if abs_drift > hard_threshold {
            self.active_nudge_speed = None;
            if self.arm_hard_seek(now) {
                return DriftDecision::HardSeek {
                    target_ms: expected_pos_ms
                        .saturating_add(SEEK_LEAD_COMPENSATION_MS)
                        .max(0),
                };
            }
            return DriftDecision::CooldownHold;
        }

        // Stage 1: Small drift (85..=650ms) -> smooth inaudible micro-speed nudge!
        if self.active_nudge_speed.is_some() {
            if abs_drift <= SOFT_SYNC_RELEASE_MS as u64 {
                self.active_nudge_speed = None;
                return DriftDecision::InSync;
            }
            // Keep nudging in the right direction until inside the 35ms release band.
            let nudge = if drift_ms < 0 {
                1.0 + SOFT_SYNC_NUDGE_DELTA
            } else {
                1.0 - SOFT_SYNC_NUDGE_DELTA
            };
            self.active_nudge_speed = Some(nudge);
            return DriftDecision::SpeedNudge(nudge);
        }

        if abs_drift > SOFT_SYNC_DEADZONE_MS as u64 {
            let nudge = if drift_ms < 0 {
                1.0 + SOFT_SYNC_NUDGE_DELTA
            } else {
                1.0 - SOFT_SYNC_NUDGE_DELTA
            };
            self.active_nudge_speed = Some(nudge);
            return DriftDecision::SpeedNudge(nudge);
        }

        DriftDecision::InSync
    }

    fn arm_hard_seek(&mut self, now: Instant) -> bool {
        if let Some(prev) = self.last_correction_at
            && now.duration_since(prev) < Duration::from_millis(DEFAULT_DRIFT_COOLDOWN_MS)
        {
            return false;
        }
        self.last_correction_at = Some(now);
        true
    }

    /// Returns `true` and records timestamp when a hard drift correction seek should execute.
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
        self.arm_hard_seek(now)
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
                item_id: None,
                video_id: "vid1".to_owned(),
                title: "Track".to_owned(),
                artist: "Artist".to_owned(),
                cover_url: None,
                duration: Some(240),
                added_by_id: None,
                added_by_name: None,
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
        assert!(!ctrl.check_and_arm(15_000, expected, DEFAULT_DRIFT_THRESHOLD_MS, t0));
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

    #[test]
    fn two_stage_sync_uses_micro_speed_nudge_for_small_drift_and_hard_seek_for_large() {
        let mut ctrl = DriftController::new();
        let t0 = Instant::now();

        // Within 85ms deadzone -> exact 1.0x
        assert_eq!(
            ctrl.evaluate_sync(10_040, 10_000, true, 350, t0),
            DriftDecision::InSync
        );

        // 220ms behind -> smooth 1.03x catch-up nudge (no seek click!)
        assert_eq!(
            ctrl.evaluate_sync(9_780, 10_000, true, 350, t0),
            DriftDecision::SpeedNudge(1.03)
        );
        // Hysteresis keeps nudging at 60ms behind until inside 35ms band
        assert_eq!(
            ctrl.evaluate_sync(9_940, 10_000, true, 350, t0),
            DriftDecision::SpeedNudge(1.03)
        );
        // Inside 35ms release band -> snaps back cleanly to 1.0x!
        assert_eq!(
            ctrl.evaluate_sync(9_975, 10_000, true, 350, t0),
            DriftDecision::InSync
        );

        // 1500ms behind -> hard seek with lead compensation
        assert_eq!(
            ctrl.evaluate_sync(8_500, 10_000, true, 350, t0),
            DriftDecision::HardSeek {
                target_ms: 10_000 + SEEK_LEAD_COMPENSATION_MS
            }
        );
        // Immediately after hard seek -> cooldown prevents seek loop
        assert_eq!(
            ctrl.evaluate_sync(8_500, 10_000, true, 350, t0 + Duration::from_millis(400)),
            DriftDecision::CooldownHold
        );
    }
}
