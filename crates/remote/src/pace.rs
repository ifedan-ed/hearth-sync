//! The bandwidth limits (Hearth's docs/plans/sync-real-folders.md, phase
//! 2): one limit for what is sent to Hearth and one for what comes from
//! it, each in bytes a second, or none.
//!
//! A limit is kept by pacing whole requests, not by slowing a socket: the
//! bytes of a request's body (sent) or of an answer's body (received)
//! are counted when it is done, and the next request of that direction
//! waits until the time those bytes take at the limit has passed. The
//! engine's transfers are cut into chunks and ranges of at most a few
//! MiB, so the average over any few seconds is the limit; one request is
//! never split, and nothing is ever sent faster than the network allows
//! anyway.
//!
//! Invariants:
//!
//! - Without a limit nothing waits and nothing is counted.
//! - `free_at` only moves forward: a pause in the transfers earns no
//!   credit, so a burst after a quiet minute is paced like any other.
//! - The wait is the only effect: no request is refused, reordered or
//!   made smaller.

use std::time::{Duration, Instant};

/// One direction's pace.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pace {
    /// Bytes a second; none: no limit.
    limit: Option<u64>,
    /// When the next request of this direction may begin.
    free_at: Option<Instant>,
}

impl Pace {
    /// Sets the limit (none: no limit). What was counted so far keeps its
    /// time at the new limit from now on.
    pub(crate) fn set(&mut self, limit: Option<u64>) {
        self.limit = limit.filter(|l| *l > 0);
        if self.limit.is_none() {
            self.free_at = None;
        }
    }

    /// The limit, bytes a second.
    pub(crate) fn limit(&self) -> Option<u64> {
        self.limit
    }

    /// How long the next request must wait at `now`.
    pub(crate) fn wait_at(&self, now: Instant) -> Duration {
        self.free_at
            .map_or(Duration::ZERO, |t| t.saturating_duration_since(now))
    }

    /// Counts `bytes` moved by a request that ended at `now`.
    pub(crate) fn moved(&mut self, bytes: u64, now: Instant) {
        let Some(limit) = self.limit else {
            return;
        };
        if bytes == 0 {
            return;
        }
        // In whole nanoseconds, so no float rounds a large count.
        let ns = u128::from(bytes) * 1_000_000_000 / u128::from(limit);
        let takes = Duration::from_nanos(u64::try_from(ns).unwrap_or(u64::MAX));
        let from = self.free_at.map_or(now, |t| t.max(now));
        self.free_at = Some(from + takes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At 1 MiB a second, 4 MiB moved means the next request waits about
    /// four seconds; without a limit, nothing waits; a quiet time earns no
    /// credit.
    #[test]
    fn a_limit_paces_the_next_request_by_what_was_moved() {
        let t0 = Instant::now();
        let mut p = Pace::default();
        p.moved(4 << 20, t0);
        assert_eq!(p.wait_at(t0), Duration::ZERO, "no limit, no wait");
        p.set(Some(1 << 20));
        p.moved(4 << 20, t0);
        let w = p.wait_at(t0);
        assert!(
            w >= Duration::from_millis(3990) && w <= Duration::from_millis(4010),
            "{w:?}"
        );
        // A minute later: no credit, the next moves are paced from then.
        let later = t0 + Duration::from_secs(60);
        assert_eq!(p.wait_at(later), Duration::ZERO);
        p.moved(1 << 20, later);
        let w = p.wait_at(later);
        assert!(
            w >= Duration::from_millis(990) && w <= Duration::from_millis(1010),
            "{w:?}"
        );
        p.set(None);
        assert_eq!(p.wait_at(later), Duration::ZERO);
    }
}
