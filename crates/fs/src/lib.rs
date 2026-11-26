//! The real file system, per operating system, behind the core's `Fs`
//! interface.
//!
//! Owns: listing folders with their metadata, file ids, the atomic swap
//! that puts a download in place while keeping the replaced file,
//! flushing, the probe of a volume's case and name behaviour, and the
//! watcher that hints which folders changed.
//!
//! One sub-module per operating system. Linux is the first
//! (`linux::LinuxFs`, `linux::probe`, `linux::Watcher`); macOS and
//! Windows come later, and until then this crate offers them nothing, so
//! no client on those systems can be built against a stand-in by mistake.
//!
//! Invariants every implementation keeps:
//!
//! - Nothing outside the sync root is ever read, written, renamed or
//!   removed, whatever links or mounts appear inside it while the engine
//!   runs: every path is resolved below the root without following a
//!   symbolic link and without crossing into another mounted file system.
//! - A synced file is never unlinked. The only removals are of the
//!   engine's own temporary files and of holding-area entries, and each
//!   of those calls refuses a path outside its place.
//! - The root is the folder that was found there first: if another folder
//!   comes to stand at the root's path (an unmounted disk, a folder
//!   replaced) every call answers `RootUnavailable` until the marker is
//!   written again (I6).
//! - A watcher event is a hint that a folder needs looking at, never a
//!   fact: the engine reads the folder again.
//!
//! No `unsafe`: the system calls go through rustix's safe wrappers.
#![forbid(unsafe_code)]
#![warn(clippy::pedantic)]

#[cfg(target_os = "linux")]
pub mod linux;
