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
//! - A device's monotonic clock (`monotonic_ns`, `CLOCK_BOOTTIME`'s kind)
//!   is the world's time since its present boot: no skew moves it, it
//!   never goes back within a boot, and it starts again from zero at a
//!   `reboot`, which also gives a new `boot_id`. Its time on
//!   (`on_time_ns`) is the sum over its boots, so time it was off never
//!   counts (R1's quiet day; docs/model-needs.md, `on_time`).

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
    /// Which boot of the machine this is, from 1.
    boot: Cell<u32>,
    /// The world's time when the present boot began.
    booted_at_ns: Cell<i64>,
    /// How long the machine was on in its earlier boots.
    on_before_ns: Cell<i64>,
}

impl SimClock {
    /// A clock on the world's time, in a time zone.
    #[must_use]
    pub fn new(world: WorldTime, utc_offset_s: i32) -> SimClock {
        let now = world.now_ns();
        SimClock {
            world,
            skew_ns: Cell::new(0),
            utc_offset_s,
            boot: Cell::new(1),
            booted_at_ns: Cell::new(now),
            on_before_ns: Cell::new(0),
        }
    }

    /// The machine shuts down, stays off for `off_ns` of the world's time
    /// (which moves on for everyone), and boots again: a new boot id, the
    /// monotonic clock from zero, the time off not counted as time on.
    pub fn reboot(&self, off_ns: i64) {
        self.on_before_ns.set(self.on_time_ns());
        self.world.advance(off_ns);
        self.boot.set(self.boot.get().saturating_add(1));
        self.booted_at_ns.set(self.world.now_ns());
    }

    /// How long the machine has been on, over all its boots, nanoseconds.
    #[must_use]
    pub fn on_time_ns(&self) -> i64 {
        self.on_before_ns
            .get()
            .saturating_add(self.world.now_ns() - self.booted_at_ns.get())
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

    fn monotonic_ns(&self) -> u64 {
        u64::try_from(self.world.now_ns() - self.booted_at_ns.get()).unwrap_or(0)
    }

    fn boot_id(&self) -> String {
        format!("boot-{}", self.boot.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The monotonic clock ignores skew and starts again at a reboot with
    /// a new boot id; the time on leaves out the time off.
    #[test]
    fn a_reboot_restarts_the_monotonic_clock_and_time_off_never_counts() {
        let world = WorldTime::new();
        let c = SimClock::new(world.clone(), 0);
        world.advance(10);
        c.skew(-3600);
        assert_eq!(c.monotonic_ns(), 10, "skew moves no monotonic clock");
        let first = c.boot_id();
        c.reboot(1_000);
        assert_ne!(c.boot_id(), first);
        assert_eq!(c.monotonic_ns(), 0);
        world.advance(5);
        assert_eq!(c.monotonic_ns(), 5);
        assert_eq!(c.on_time_ns(), 15, "the 1,000 off are not counted");
        assert_eq!(world.now_ns(), EPOCH_NS + 1_015);
    }
}
