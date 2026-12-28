use std::collections::VecDeque;

const MAX_CLOCK_SAMPLES: usize = 10;

/// Multi-sample NTP-style clock offset estimator using lowest-RTT median filtering and
/// spike rejection to stay locked even under high latency (300-800ms) and asymmetric jitter.
#[derive(Debug, Clone, Default)]
pub struct ClockEstimator {
    samples: VecDeque<(i64, i64)>, // (offset_ms, rtt_ms)
    smoothed_offset_ms: i64,
    last_rtt_ms: Option<i64>,
}

impl ClockEstimator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.samples.clear();
        self.smoothed_offset_ms = 0;
        self.last_rtt_ms = None;
    }

    /// Records one `PING`/`PONG` sample and returns the smoothed `(offset_ms, rtt_ms)`.
    pub fn record_sample(
        &mut self,
        client_sent_ms: i64,
        server_ts_ms: i64,
        client_recv_ms: i64,
    ) -> (i64, i64) {
        let rtt_ms = (client_recv_ms - client_sent_ms).max(0);
        let est_server_now = server_ts_ms + (rtt_ms / 2);
        let sample_offset = est_server_now - client_recv_ms;

        if self.samples.len() >= MAX_CLOCK_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back((sample_offset, rtt_ms));
        self.last_rtt_ms = Some(rtt_ms);

        // Sort by RTT ascending and take the median offset of the lower-latency half.
        // Because asymmetric network delays inflate RTT, lowest-RTT samples provide the
        // tightest clock-offset bound!
        let mut by_rtt: Vec<(i64, i64)> = self.samples.iter().copied().collect();
        by_rtt.sort_by_key(|&(_, rtt)| rtt);
        let take_n = by_rtt.len().div_ceil(2).max(1);
        let mut best_offsets: Vec<i64> = by_rtt
            .into_iter()
            .take(take_n)
            .map(|(off, _)| off)
            .collect();
        best_offsets.sort_unstable();
        let median_offset = best_offsets[best_offsets.len() / 2];

        self.smoothed_offset_ms = if self.samples.len() <= 2 {
            // Fast lock during the initial 3-burst calibration phase.
            median_offset
        } else {
            // Smooth EMA transitions (35% new median / 65% previous) prevent sudden clock hops.
            ((self.smoothed_offset_ms as f64 * 0.65) + (median_offset as f64 * 0.35)).round() as i64
        };

        (self.smoothed_offset_ms, rtt_ms)
    }

    pub fn offset_ms(&self) -> i64 {
        self.smoothed_offset_ms
    }

    pub fn last_rtt_ms(&self) -> Option<i64> {
        self.last_rtt_ms
    }

    pub fn best_rtt_ms(&self) -> Option<i64> {
        self.samples.iter().map(|&(_, rtt)| rtt).min()
    }

    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_estimator_rejects_high_rtt_outlier_spikes() {
        let mut est = ClockEstimator::new();
        // Three normal samples (~40ms RTT, server ahead by +500ms)
        est.record_sample(1000, 1520, 1040);
        est.record_sample(2000, 2520, 2040);
        est.record_sample(3000, 3520, 3040);
        // Huge network spike (2000ms RTT, wildly skewed)
        let (offset, _) = est.record_sample(4000, 7000, 6000);
        assert!(
            (offset - 500).abs() < 50,
            "expected smoothed offset near 500ms despite RTT spike, got {offset}ms"
        );
    }

    #[test]
    fn clock_estimator_handles_high_latency_links_accurately() {
        let mut est = ClockEstimator::new();
        // Consistent 450ms high-latency link (true server offset = -1200ms)
        for i in 0..5 {
            let t0 = 10_000 + i * 1000;
            let rtt = 440 + (i % 3) * 20;
            let server_ts = t0 + (rtt / 2) - 1200;
            est.record_sample(t0, server_ts, t0 + rtt);
        }
        // Sudden 1400ms asymmetric spike
        let (offset, _) = est.record_sample(20_000, 19_800, 21_400);
        assert!(
            (offset - (-1200)).abs() <= 25,
            "high-latency link should remain accurately locked near -1200ms, got {offset}ms"
        );
    }
}
