//! The core of Hearth's sync engine.
//!
//! Owns: the three trees (remote: what Hearth last reported; local: what
//! was last seen on disk; synced: the last state both agreed on), the
//! planner, the executor, the operation journal's logic, and the four
//! interfaces through which everything outside is reached: `Fs`, `Remote`,
//! `Clock` and `Random`, plus `Store` for its own state.
//!
//! Why it is shaped this way:
//!
//! - The planner is a pure function: three trees in, operations out. It
//!   reads no clock, no disk and no network, so every case of the decision
//!   table can be tested by the million and replayed from a seed.
//! - The core does no I/O of its own. Real clients plug in the real disk
//!   and Hearth's API; the simulator plugs in fakes it controls. The same
//!   code runs in both, which is what makes a simulated run evidence.
//! - One control task owns all state; results of I/O come back to it as
//!   events. Nothing here starts a thread or an async runtime.
//! - Determinism is a rule: no iteration over randomly seeded maps where
//!   order can reach a decision, no time or randomness except through the
//!   interfaces.
//!
//! Must not: call the operating system, open sockets, read the system
//! clock, or contain `unsafe`. The reference model (hearth-sync-model) is
//! written without reading this crate's planner, and this crate's planner
//! is written without reading the model: when they disagree, one of them
//! has a bug, and that is the point of having two.
#![forbid(unsafe_code)]
// Clippy's pedantic group is on for this crate (AGENTS.md; review finding
// 15). It moves into the workspace's lint table once every crate is clean.
#![warn(clippy::pedantic)]

pub mod config;
pub mod engine;
pub mod env;
pub mod failure;
pub mod fs;
pub mod guarantees;
pub mod ids;
pub mod ignore;
pub mod memstore;
pub mod names;
pub mod observe;
pub mod photo;
pub mod plan;
pub mod remote;
pub mod store;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod tree;
pub mod view;
pub mod volume;

#[cfg(test)]
mod tests;

pub use config::Config;
pub use engine::{Engine, EngineError, Event, PauseReason, StepOutcome, WaitOutcome};
pub use env::{Clock, Env, FirstReady, Random, Scheduler};
pub use memstore::MemStore;
pub use store::Store;
