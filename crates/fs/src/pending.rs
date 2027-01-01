//! The hints a watcher has not told yet, and when each is due.
//!
//! Invariant: a folder noted is told once no change came to it for
//! `Timing::quiet`, or once its first untold change is `Timing::max_delay`
//! old, whichever is first; so a save in progress is one hint, and a
//! folder that never rests is told all the same.

use std::collections::BTreeMap;
use std::time::Instant;

use crate::watch::Timing;

/// The folders to tell, by whatever the watcher knows a folder by.
pub(crate) struct Pending<K>(
    /// The first untold change and the last.
    BTreeMap<K, (Instant, Instant)>,
);

impl<K> Default for Pending<K> {
    fn default() -> Self {
        Pending(BTreeMap::new())
    }
}

/// When a folder is due, from its first untold change and its last.
fn due((first, last): &(Instant, Instant), timing: &Timing) -> Instant {
    (*last + timing.quiet).min(*first + timing.max_delay)
}

impl<K: Ord + Clone> Pending<K> {
    /// Notes a folder as changed now.
    pub(crate) fn note(&mut self, folder: K) {
        let now = Instant::now();
        self.0
            .entry(folder)
            .and_modify(|(_, last)| *last = now)
            .or_insert((now, now));
    }

    /// When the earliest folder is due.
    pub(crate) fn next_due(&self, timing: &Timing) -> Option<Instant> {
        self.0.values().map(|t| due(t, timing)).min()
    }

    /// Takes out every folder that is due now.
    pub(crate) fn take_due(&mut self, timing: &Timing) -> Vec<K> {
        let now = Instant::now();
        let out: Vec<K> = self
            .0
            .iter()
            .filter(|(_, t)| due(t, timing) <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for k in &out {
            self.0.remove(k);
        }
        out
    }

    /// Forgets one folder; true if it was noted.
    #[cfg(target_os = "linux")]
    pub(crate) fn remove(&mut self, folder: &K) -> bool {
        self.0.remove(folder).is_some()
    }

    /// Forgets every folder.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}
