//! The simulator: fakes of everything outside the core, under the control
//! of one seeded random generator.
//!
//! Owns: an in-memory file system with each operating system's behaviour
//! (case, Unicode forms, refused names, file ids and their reuse, what a
//! crash keeps and loses), an in-memory Hearth built from the contract
//! alone, a clock that moves only when told, the fault injector (network,
//! process, disk, time, server), and the runner that drives several
//! devices through a scenario and judges every step: with the engine's own
//! guarantee functions, with its own checks of the world, and (feature
//! `model`) with the reference model's checkers. docs/sim.md says how the
//! world is modelled, what is not, and how to run, replay and extend it.
//!
//! One thread and no real time, so a seed is a complete description of a
//! run: the same seed gives the same log, byte for byte, and a failing
//! seed is replayed as often as wanted. Every failing seed is kept as a
//! named regression test.
//!
//! The simulated server must not drift from the real one: the same
//! scripted request sequences run against both and must agree (planned:
//! docs/sim.md, "Not simulated, or not yet").
//!
//! The parts:
//!
//! - [`rng`], [`clock`]: the seed's streams; simulated time and skew.
//! - [`volume`], [`disk`]: names per volume; the disk with durability,
//!   power cuts and faults (the engine's `Fs`).
//! - [`hearth`]: the server, from the contract.
//! - [`link`]: the network and its faults (the engine's `Remote`).
//! - [`store`]: the state database with a kill switch.
//! - [`scenario`], [`generate`]: scenarios as text, and random ones.
//! - [`run`], [`judge`]: the runner and the world's judge.
//! - [`finding`], [`expected`]: what a judge reports, how a run's outcome
//!   is written, and the lists of expected failures that can only shrink.
//! - [`record`]: the seam a second judge plugs into; [`model`] is the
//!   reference model's adapter (feature `model`).
//! - [`shrink`], [`archive`], [`campaign`]: shrinking a failure, the seed
//!   archive, and the sets of runs (quick, merge, nightly).
//!
//! Invariants of the crate: no `unsafe`; no real clock, thread, file of a
//! person or network; no map or set with a random order (every one is a
//! `BTreeMap` or `BTreeSet`); nothing of `crates/core` is changed or
//! reached around: the engine runs as a client would run it.
#![forbid(unsafe_code)]

pub mod archive;
pub mod boundary;
pub mod campaign;
pub mod clock;
pub mod corpus;
pub mod disk;
pub mod expected;
pub mod finding;
pub mod generate;
pub mod hearth;
pub mod judge;
pub mod link;
#[cfg(feature = "model")]
pub mod model;
pub mod probe;
pub mod record;
pub mod rng;
pub mod run;
pub mod scenario;
pub mod shrink;
pub mod store;
pub mod volume;

/// A count or an offset as an index. One too large for this machine's
/// address space lies beyond the end of anything it could index, and so
/// does the largest index: callers clamp to a length next.
pub(crate) fn index_of(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// What the crate's own tests share.
#[cfg(test)]
pub(crate) mod testing {
    /// Asserts that nothing was found, and shows what was when something
    /// is.
    pub(crate) fn assert_none<T: PartialEq + std::fmt::Debug>(found: &[T]) {
        assert_eq!(*found, [] as [T; 0]);
    }
}
