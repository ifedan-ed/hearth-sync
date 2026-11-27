//! Simulated time.
//!
//! One `WorldTime` moves only when the runner moves it: there is no real
//! time anywhere in a run (I13). Each device reads it through its own
//! `SimClock`, which adds the device's skew (clocks hours or years apart,
//! jumping backwards: docs/sync.md 7.3, "time") and reports the device's
//! time zone. Hearth reads the world time without skew. No rule of the
//! contract compares times (sync-api.md 1.6), so skew may only ever change
//! names of conflict copies and the holding area's days, never what syncs.
//!
//! Invariants:
//!
//! - The world's time never goes back and moves only through `advance`
//!   and `advance_to`; nothing reads a real clock.
//! - A device's time is the world's time plus that device's skew, which
//!   only `skew` changes (either way: a device's clock may jump back).

use std::cell::Cell;
use std::rc::Rc;

use hearth_sync_core::Clock;

/// The moment the simulated world starts: 2026-11-24, like the plan.
pub const EPOCH_NS: i64 = 1_795_615_402_000_000_000;

/// The world's time, shared by every clock of a run.
#[derive(Clone, Debug)]
pub struct WorldTime(Rc<Cell<i64>>);

impl WorldTime {
    /// Time at the start of a run.
    #[must_use]
    pub fn new() -> WorldTime {
        WorldTime(Rc::new(Cell::new(EPOCH_NS)))
    }

    /// Now, nanoseconds since 1970.
    #[must_use]
    pub fn now_ns(&self) -> i64 {
        self.0.get()
    }

    /// Now, microseconds (Hearth's unit, sync-api.md 1.6).
    #[must_use]
    pub fn now_us(&self) -> i64 {
        self.0.get() / 1000
    }

    /// Moves time on (never back: skew is per device, the world is one).
    pub fn advance(&self, ns: i64) {
        self.0.set(self.0.get().saturating_add(ns.max(0)));
    }

    /// Moves time on to `ns` if that is later.
    pub fn advance_to(&self, ns: i64) {
        if ns > self.0.get() {
            self.0.set(ns);
        }
    }
}

impl Default for WorldTime {
    fn default() -> Self {
        WorldTime::new()
    }
}

/// One device's clock: the world's time plus the device's skew.
#[derive(Clone, Debug)]
pub struct SimClock {
    world: WorldTime,
    skew_ns: Cell<i64>,
    utc_offset_s: i32,
}

impl SimClock {
    /// A clock on the world's time, in a time zone.
    #[must_use]
    pub fn new(world: WorldTime, utc_offset_s: i32) -> SimClock {
        SimClock {
            world,
            skew_ns: Cell::new(0),
            utc_offset_s,
        }
    }

    /// Moves this device's clock by `secs` (either way), as a person
    /// changing it or a dead clock battery does.
    pub fn skew(&self, secs: i64) {
        let d = secs.saturating_mul(1_000_000_000);
        self.skew_ns.set(self.skew_ns.get().saturating_add(d));
    }

    /// The device's skew now, nanoseconds.
    pub fn skew_ns(&self) -> i64 {
        self.skew_ns.get()
    }
}

impl Clock for SimClock {
    fn now_ns(&self) -> i64 {
        self.world.now_ns().saturating_add(self.skew_ns.get())
    }

    fn utc_offset_s(&self, _at_ns: i64) -> i32 {
        self.utc_offset_s
    }
}
