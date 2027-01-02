//! A small harness for the core's own tests: a fake disk, a fake Hearth, a
//! clock that only moves when told, seeded randomness, and a runner that
//! steps an engine until it is idle. The simulator (hearth-sync-sim) is
//! the full harness; this one is just enough to test the decision table
//! end to end and to property-test pieces of the engine.

pub mod fs;
pub mod probe;
pub mod remote;
pub mod watch;

use std::cell::Cell;

use crate::config::Config;
use crate::engine::{Engine, EngineResult, StepOutcome};
use crate::env::{Clock, Env, Random, Scheduler};
use crate::names::VolumeRules;
use crate::store::Store;

pub use fs::{AtRename, FakeFs};
pub use probe::kit_volume;
pub use remote::{FakeRemote, Fault};
pub use watch::Watched;

/// A clock that moves only when told (or when the runner jumps to a timer).
/// It keeps a wall clock and, beside it, the machine's elapsed time since
/// boot and the boot's number, so tests can jump the wall clock without
/// moving elapsed time, and reboot the machine.
#[derive(Debug)]
pub struct FakeClock {
    now: Cell<i64>,
    monotonic: Cell<u64>,
    boot: Cell<u64>,
    /// The local offset from UTC it reports, in seconds.
    pub offset_s: i32,
}

impl FakeClock {
    /// A clock at a moment, in the machine's first boot.
    #[must_use]
    pub fn at(ns: i64) -> FakeClock {
        FakeClock {
            now: Cell::new(ns),
            monotonic: Cell::new(0),
            boot: Cell::new(1),
            offset_s: 0,
        }
    }

    /// Moves time on: the wall clock and the elapsed time alike.
    pub fn advance(&self, ns: i64) {
        self.now.set(self.now.get().saturating_add(ns));
        self.monotonic.set(
            self.monotonic
                .get()
                .saturating_add(ns.max(0).unsigned_abs()),
        );
    }

    /// Sets the time, as the runner's jump to a timer: elapsed time moves
    /// on by the same amount when it is later, and stays when it is
    /// earlier (a wall clock set back does not take elapsed time back).
    pub fn set(&self, ns: i64) {
        let ahead = ns.saturating_sub(self.now.get()).max(0).unsigned_abs();
        self.monotonic
            .set(self.monotonic.get().saturating_add(ahead));
        self.now.set(ns);
    }

    /// Sets the wall clock alone, as a person or a time service does:
    /// elapsed time does not move.
    pub fn jump_wall(&self, ns: i64) {
        self.now.set(ns);
    }

    /// The machine is off for `off_ns` and boots again: the wall clock
    /// moves on by that much, elapsed time starts again from zero, and the
    /// boot has a new id.
    pub fn reboot(&self, off_ns: i64) {
        self.now.set(self.now.get().saturating_add(off_ns));
        self.monotonic.set(0);
        self.boot.set(self.boot.get() + 1);
    }
}

impl Clock for FakeClock {
    fn now_ns(&self) -> i64 {
        self.now.get()
    }

    fn utc_offset_s(&self, _at_ns: i64) -> i32 {
        self.offset_s
    }

    fn monotonic_ns(&self) -> u64 {
        self.monotonic.get()
    }

    fn boot_id(&self) -> String {
        format!("boot-{}", self.boot.get())
    }
}

/// splitmix64 as `Random` and as a `Scheduler` that explores orders.
#[derive(Clone, Debug)]
pub struct SeededRandom(pub u64);

impl SeededRandom {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl Random for SeededRandom {
    fn next_u64(&mut self) -> u64 {
        self.next()
    }
}

impl Scheduler for SeededRandom {
    // The remainder is below `ready`, a `usize`: the cast loses nothing.
    #[allow(clippy::cast_possible_truncation)]
    fn pick(&mut self, ready: usize) -> usize {
        (self.next() % ready.max(1) as u64) as usize
    }
}

/// Everything outside one engine.
pub struct World {
    /// The disk.
    pub fs: FakeFs,
    /// Hearth, with the engine's requests watched for refused ones sent
    /// again unchanged (`Watched::repeated`).
    pub remote: Watched<FakeRemote>,
    /// Time.
    pub clock: FakeClock,
    /// Randomness.
    pub random: SeededRandom,
    /// The order of work.
    pub scheduler: SeededRandom,
}

impl World {
    /// A world with an empty disk and an empty Hearth, from a seed.
    #[must_use]
    pub fn new(seed: u64, rules: VolumeRules) -> World {
        World {
            fs: FakeFs::new(rules),
            remote: Watched::new(FakeRemote::new()),
            clock: FakeClock::at(1_795_615_402_000_000_000),
            random: SeededRandom(seed),
            scheduler: SeededRandom(seed ^ 0x5EED),
        }
    }

    /// The environment to lend to one call of the engine.
    pub fn env(&mut self) -> Env<'_> {
        // The watch judges R46's slow retry by the time (watch.rs).
        self.remote.at(self.clock.now_ns());
        Env {
            fs: &mut self.fs,
            remote: &mut self.remote,
            clock: &self.clock,
            random: &mut self.random,
            scheduler: &mut self.scheduler,
        }
    }

    /// Settings for tests: the plan's values, a short device name.
    #[must_use]
    pub fn config(rules: VolumeRules) -> Config {
        Config {
            // As far away as the slow timer, so that `run_to_idle` does not
            // wait for a lock's retry; tests/locked_sooner.rs has the
            // shorter time a client runs with.
            lock_retry_s: 3600,
            ..Config::recommended("Laptop", probe::kit_volume(rules))
        }
    }
}

/// How a run to idle ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// Idle, with nothing new on Hearth: converged as far as it can.
    Idle {
        /// Steps taken.
        steps: usize,
    },
    /// A guard paused it.
    Paused(crate::engine::PauseReason),
    /// It did not settle within the bound (a sync loop: I7).
    Unbounded,
}

/// Steps an engine until it is idle and Hearth's wait says nothing is new
/// (or a guard pauses it), jumping the clock to the engine's timers so
/// retries happen. Bounded by `max_steps`.
///
/// # Errors
///
/// The engine's own: `Store` when its state database fails.
pub fn run_to_idle<S: Store>(
    engine: &mut Engine<S>,
    world: &mut World,
    max_steps: usize,
) -> EngineResult<Settled> {
    let mut steps = 0;
    let mut idle_rounds = 0;
    while steps < max_steps {
        steps += 1;
        match engine.step(&mut world.env())? {
            StepOutcome::Worked => idle_rounds = 0,
            StepOutcome::Paused(p) => return Ok(Settled::Paused(p)),
            StepOutcome::Idle { wake_at } => {
                engine.wait_remote(&mut world.env(), 0)?;
                // Did the wait report anything? Step once more to find out.
                match engine.step(&mut world.env())? {
                    StepOutcome::Worked => idle_rounds = 0,
                    StepOutcome::Paused(p) => return Ok(Settled::Paused(p)),
                    StepOutcome::Idle { wake_at: w2 } => {
                        let next = w2.or(wake_at);
                        // Timers far away (the rescan, the slow retry) are
                        // not waited for; near ones (backoff) are.
                        match next {
                            Some(t) if t - world.clock.now_ns() < 3_600_000_000_000 => {
                                if t > world.clock.now_ns() {
                                    world.clock.set(t);
                                }
                                idle_rounds += 1;
                                if idle_rounds > 50 {
                                    return Ok(Settled::Unbounded);
                                }
                            }
                            _ => return Ok(Settled::Idle { steps }),
                        }
                    }
                }
            }
        }
    }
    Ok(Settled::Unbounded)
}
