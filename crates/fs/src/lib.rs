//! The real file system, per operating system, behind the core's `Fs`
//! interface.
//!
//! Owns: scanning (the fastest listing each system has), watching
//! (inotify, FSEvents, ReadDirectoryChangesW, with their resume points),
//! file ids, the atomic swap that puts a download in place while keeping
//! the replaced file, flushing, the probe of a volume's case and Unicode
//! behaviour, and each system's rules for names.
//!
//! One sub-module per operating system. This is the only crate allowed
//! `unsafe`, for system calls with no safe wrapper; each such block is
//! small, wrapped in a safe function, and carries a comment saying why it
//! is sound.
//!
//! A watcher event is a hint that a folder needs looking at, never a
//! fact: this crate reports what it then reads from disk.
//!
//! What exists here today: `identity`, the reading of one item's kind,
//! file number, birth time, size and times on Linux, macOS and Windows;
//! `probe`, the set-up probe of the sync root's volume (docs/sync.md
//! 3.8), whose facts the engine's rules for names are built from; and the
//! tests that hold a real disk of each system to what the engine's rules
//! assume (`tests/real_disk_identity.rs`) and to the facts the probe is
//! expected to measure there (`tests/real_disk_probe.rs`).
//! On any other system the crate offers nothing, so no client can be
//! built there against an unproven reading by mistake.

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod identity;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod probe;
