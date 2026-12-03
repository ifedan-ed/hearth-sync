//! The engine's own time for its timers: every backoff, retry, quiet
//! period and periodic timer is a moment on this timeline, never on the
//! wall clock (the lead's ruling on E65).
//!
//! Why: the wall clock is set by people and time services, back by years
//! or forward by hours. A retry time written as "wall now plus a delay"
//! then lies years ahead or has passed at once, and one timer missed by a
//! patch that brought timers forward (E65: the transfer backoff of a
//! download whose bytes arrived altered) left a file unsynced for good.
//! The machine's elapsed time (`Clock::monotonic_ns`) cannot be set, so a
//! timeline that moves only with it keeps every delay as long as it was
//! meant, whatever the wall clock does.
//!
//! Invariants:
//!
//! - A reading never goes back: each is at least the one before.
//! - Within one boot (`Clock::boot_id` unchanged and not empty) the
//!   timeline moves exactly as elapsed time does.
//! - Its zero is the wall clock at the first reading, so a moment kept in
//!   the store (an operation's next try, a listing's last refusal) reads
//!   as a wall time to whatever reads the store after a restart; the start
//!   brings every operation's retry to now and treats a listing written
//!   "in the future" as due, so a clock set back between two runs strands
//!   nothing either.
//! - Where the host cannot tell boots apart (an empty `boot_id`), or
//!   elapsed time is read lower than before (a new boot the host did not
//!   name), the timeline moves on by the wall clock's forward steps only:
//!   a clock set back costs at most the time it was set back by, once, and
//!   never strands a timer.
//!
//! Wall time is still read for what leaves the engine as a date: conflict
//! copies' and transient names, a recovered file's date, the mtime written
//! for a file Hearth dated zero. `Timeline::to_wall` turns a timer into
//! the wall moment the host sleeps to, from the latest reading.

use std::cell::RefCell;

use crate::env::Clock;

/// Where the timeline stood against the machine's clocks at its last
/// reading.
#[derive(Clone, Debug)]
struct Reading {
    /// The boot the elapsed time was read in.
    boot: String,
    /// Elapsed time since that boot, ns.
    monotonic: u64,
    /// The wall clock, ns since 1970.
    wall: i64,
    /// The timeline, ns (wall-like: its zero is the first wall reading).
    at: i64,
}

/// The engine's timer clock (module docs). In memory: a start begins a new
/// one at the wall clock, which is what the stored moments were written
/// against. A reading is taken through a shared reference (the cell), so
/// that it can be an argument of a call on the engine, as the wall clock's
/// was.
#[derive(Clone, Debug, Default)]
pub(super) struct Timeline {
    last: RefCell<Option<Reading>>,
}

impl Timeline {
    /// Reads the clocks and returns the timeline's now.
    pub(super) fn now(&self, clock: &dyn Clock) -> i64 {
        let wall = clock.now_ns();
        let monotonic = clock.monotonic_ns();
        let boot = clock.boot_id();
        let mut last = self.last.borrow_mut();
        let at = match &*last {
            None => wall,
            Some(r) if !boot.is_empty() && r.boot == boot && monotonic >= r.monotonic => {
                let d = i64::try_from(monotonic - r.monotonic).unwrap_or(i64::MAX);
                r.at.saturating_add(d)
            }
            // Boots the host cannot tell apart, or a new one: the wall
            // clock's forward steps only.
            Some(r) => r.at.saturating_add(wall.saturating_sub(r.wall).max(0)),
        };
        *last = Some(Reading {
            boot,
            monotonic,
            wall,
            at,
        });
        at
    }

    /// The wall moment that a moment `t` of the timeline falls on, as of
    /// the latest reading: what a host sleeps to (`StepOutcome::Idle`) and
    /// what a status screen shows. Before any reading, `t` itself.
    pub(super) fn to_wall(&self, t: i64) -> i64 {
        match &*self.last.borrow() {
            Some(r) => r.wall.saturating_add(t.saturating_sub(r.at)),
            None => t,
        }
    }

    /// The moment of the timeline that a wall moment `wall` (a lock's end
    /// as Hearth gives it) falls on, as of the latest reading.
    pub(super) fn from_wall(&self, wall: i64) -> i64 {
        match &*self.last.borrow() {
            Some(r) => r.at.saturating_add(wall.saturating_sub(r.wall)),
            None => wall,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Timeline;
    use crate::testkit::FakeClock;

    const S: i64 = 1_000_000_000;

    #[test]
    fn the_wall_clock_set_back_or_forward_moves_no_timer() {
        let c = FakeClock::at(1_000 * S);
        let t = Timeline::default();
        assert_eq!(t.now(&c), 1_000 * S);
        c.jump_wall(-94_608_000 * S);
        assert_eq!(t.now(&c), 1_000 * S, "set back: the timeline stays");
        c.advance(5 * S);
        assert_eq!(t.now(&c), 1_005 * S, "and moves with elapsed time");
        assert_eq!(t.to_wall(1_010 * S), -94_608_000 * S + 10 * S);
        c.jump_wall(10_000 * S);
        assert_eq!(t.now(&c), 1_005 * S, "set forward: no timer comes due");
        assert_eq!(t.from_wall(10_060 * S), 1_065 * S);
    }

    #[test]
    fn a_new_boot_moves_on_by_the_wall_clock_alone_and_never_back() {
        let c = FakeClock::at(1_000 * S);
        let t = Timeline::default();
        c.advance(100 * S);
        assert_eq!(t.now(&c), 1_100 * S);
        c.reboot(50 * S);
        assert_eq!(t.now(&c), 1_150 * S, "the time off, by the wall clock");
        c.jump_wall(0);
        assert_eq!(t.now(&c), 1_150 * S, "never back");
        c.advance(7 * S);
        assert_eq!(t.now(&c), 1_157 * S);
    }
}
