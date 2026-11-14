//! Rate limits (protocol.md §11) and progress reporting. No I/O; callers
//! pass in the time.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use passa_identity::Fingerprint;
use passa_protocol::limits::UNKNOWN_SENDER_OFFERS_PER_MINUTE;

const WINDOW: Duration = Duration::from_secs(60);

/// Limits how many offers each unknown sender may make per minute.
#[derive(Debug, Default)]
pub(crate) struct OfferLimiter {
    recent: HashMap<Fingerprint, VecDeque<Instant>>,
}

impl OfferLimiter {
    /// Records an offer from `sender` and says whether it's allowed.
    /// Offers over the limit aren't recorded, so a sender that keeps trying
    /// gets through again a minute after its last allowed offer.
    pub(crate) fn allow(&mut self, sender: Fingerprint, now: Instant) -> bool {
        // Forget senders that have been quiet for a minute.
        if self.recent.len() > 1_000 {
            self.recent.retain(|_, times| {
                times
                    .back()
                    .is_some_and(|t| now.duration_since(*t) < WINDOW)
            });
        }
        let times = self.recent.entry(sender).or_default();
        while times
            .front()
            .is_some_and(|t| now.duration_since(*t) >= WINDOW)
        {
            times.pop_front();
        }
        if times.len() >= UNKNOWN_SENDER_OFFERS_PER_MINUTE as usize {
            return false;
        }
        times.push_back(now);
        true
    }
}

/// How often progress is reported, at most (architecture.md §4.3).
pub(crate) const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Over how long the speed is averaged.
const SPEED_WINDOW: Duration = Duration::from_secs(2);

/// Turns a byte counter into progress events with a speed.
#[derive(Debug)]
pub(crate) struct ProgressMeter {
    samples: VecDeque<(Instant, u64)>,
    reported: Option<u64>,
}

impl ProgressMeter {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            samples: VecDeque::from([(now, 0)]),
            reported: None,
        }
    }

    /// Adds a sample. Returns `(bytes, bytes_per_sec)` when the count
    /// changed since the last report.
    pub(crate) fn sample(&mut self, bytes: u64, now: Instant) -> Option<(u64, u64)> {
        self.samples.push_back((now, bytes));
        while self.samples.len() > 2
            && self
                .samples
                .front()
                .is_some_and(|(t, _)| now.duration_since(*t) > SPEED_WINDOW)
        {
            self.samples.pop_front();
        }
        if self.reported == Some(bytes) {
            return None;
        }
        self.reported = Some(bytes);
        let (start, start_bytes) = self.samples.front().copied().unwrap_or((now, bytes));
        let elapsed = now.duration_since(start).as_secs_f64();
        let speed = if elapsed > 0.0 {
            (bytes.saturating_sub(start_bytes) as f64 / elapsed) as u64
        } else {
            0
        };
        Some((bytes, speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Fingerprint = Fingerprint::from_bytes([1; 32]);
    const B: Fingerprint = Fingerprint::from_bytes([2; 32]);

    #[test]
    fn three_offers_per_minute() {
        let start = Instant::now();
        let mut limiter = OfferLimiter::default();
        for i in 0..3 {
            assert!(limiter.allow(A, start + Duration::from_secs(i)));
        }
        assert!(!limiter.allow(A, start + Duration::from_secs(10)));
        // Each sender has its own limit.
        assert!(limiter.allow(B, start + Duration::from_secs(10)));
        // A minute after the first offer, one more is allowed.
        assert!(limiter.allow(A, start + Duration::from_secs(60)));
        assert!(!limiter.allow(A, start + Duration::from_secs(60)));
        assert!(limiter.allow(A, start + Duration::from_secs(62)));
    }

    #[test]
    fn progress_reports_changes_with_speed() {
        let start = Instant::now();
        let mut meter = ProgressMeter::new(start);
        assert_eq!(meter.sample(0, start), Some((0, 0)));
        assert_eq!(meter.sample(0, start + Duration::from_millis(100)), None);
        let (bytes, speed) = meter
            .sample(1_000_000, start + Duration::from_secs(1))
            .unwrap();
        assert_eq!(bytes, 1_000_000);
        assert_eq!(speed, 1_000_000);
        // The speed is averaged over the last two seconds.
        let (_, speed) = meter
            .sample(5_000_000, start + Duration::from_secs(4))
            .unwrap();
        assert!(speed > 1_000_000 && speed <= 4_000_000, "{speed}");
    }
}
