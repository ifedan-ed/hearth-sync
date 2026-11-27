//! The one source of chance in a simulated run.
//!
//! Every choice the simulator makes (which device steps next, when a
//! person acts, which request fails, what a power cut keeps) is drawn from
//! a `SimRng`, and every `SimRng` is split from the run's seed by a fixed
//! label. So a seed is a complete description of a run (I13), and adding
//! a new kind of choice in one place does not shift the draws of another:
//! each stream has its own label.
//!
//! splitmix64: tiny, fast, statistically good enough for test choices, and
//! written out here so no outside crate (whose output could change between
//! versions) decides what a seed means.
//!
//! Invariants:
//!
//! - A generator's stream is a pure function of its seed (or of the seed
//!   and label it was split from); cloning one gives the same stream.
//! - `below(n)` is in `0..n` (0 for `n == 0`), `range(lo, hi)` in
//!   `lo..=hi`, `pick` an element of the slice or none for an empty one.

use hearth_sync_core::{Random, Scheduler};

/// A seeded generator (splitmix64).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimRng {
    state: u64,
}

impl SimRng {
    /// A generator from a seed.
    #[must_use]
    pub fn new(seed: u64) -> SimRng {
        SimRng { state: seed }
    }

    /// A generator for one purpose, split from a seed by a label: the same
    /// (seed, label) always gives the same stream, and different labels
    /// give unrelated streams.
    #[must_use]
    pub fn split(seed: u64, label: &str) -> SimRng {
        // FNV-1a over the label, mixed into the seed once.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in label.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let mut r = SimRng::new(seed ^ h);
        r.draw();
        r
    }

    /// The next 64 random bits.
    pub fn draw(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (0 when `n` is 0).
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.draw() % n }
    }

    /// A number in `lo..=hi`.
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi.saturating_sub(lo) + 1)
    }

    /// A small number in `lo..=hi` (a count of steps, a fault's position).
    pub fn small(&mut self, lo: u32, hi: u32) -> u32 {
        u32::try_from(self.range(u64::from(lo), u64::from(hi))).unwrap_or(hi)
    }

    /// True with probability `percent` in a hundred.
    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    /// One element of a slice, if any.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            items.get(crate::index_of(self.below(items.len() as u64)))
        }
    }
}

impl Random for SimRng {
    fn next_u64(&mut self) -> u64 {
        self.draw()
    }
}

impl Scheduler for SimRng {
    fn pick(&mut self, ready: usize) -> usize {
        crate::index_of(self.below(ready as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_stream_and_labels_differ() {
        let a: Vec<u64> = (0..5).map(|_| SimRng::split(7, "net").draw()).collect();
        let mut x = SimRng::split(7, "net");
        let mut y = SimRng::split(7, "net");
        let mut z = SimRng::split(7, "disk");
        let xs: Vec<u64> = (0..5).map(|_| x.draw()).collect();
        let ys: Vec<u64> = (0..5).map(|_| y.draw()).collect();
        let zs: Vec<u64> = (0..5).map(|_| z.draw()).collect();
        assert_eq!(xs, ys);
        assert_ne!(xs, zs);
        assert_eq!(a.len(), 5);
    }
}
