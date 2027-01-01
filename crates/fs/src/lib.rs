//! The real file system, per operating system, behind the core's `Fs`
//! interface.
//!
//! Owns: listing folders with their metadata, file ids, the atomic swap
//! that puts a download in place while keeping the replaced file,
//! flushing, the probe of a volume's case and name behaviour, and the
//! watcher that hints which folders changed.
//!
//! One sub-module per operating system: Linux (`linux::LinuxFs`,
//! `linux::Watcher`), macOS (`macos::MacFs`, `macos::Watcher`) and
//! Windows (`windows::WindowsFs`, `windows::Watcher`, with the swap
//! Windows lacks built in `windows::swap`). Linux and macOS share one
//! implementation (`unix`) over each one's own calls (`linux::sys`,
//! `macos::sys`). The hints a watcher gives are the same everywhere
//! (`watch`).
//!
//! Invariants the Linux and macOS implementation keeps (`unix`):
//!
//! - No path leads outside the sync root through a link or a mount that
//!   appears inside it while the engine runs: every folder is resolved
//!   below the root's own descriptor without following a symbolic link
//!   and without crossing into another mounted file system, by the file
//!   system calls and by the watcher alike. (What the kernel cannot close
//!   is said where it applies: `unix`, "What no kernel flag closes", and
//!   `macos::sys`.)
//! - A synced file is never unlinked by this crate on its own account:
//!   the only removals are the ones the engine asks for through `Fs`,
//!   and of the engine's own temporary files, and each call refuses a
//!   path outside the root.
//! - The root is one folder, held open: if another folder comes to stand
//!   at the root's path (an unmounted disk, a folder replaced, a folder
//!   removed and made again) every call answers `RootUnavailable` (I6)
//!   until the marker is written again or the host has the engine check
//!   the folder that is there (`look_again` with `Engine::resume`).
//! - A watcher event is a hint that a folder needs looking at, never a
//!   fact: the engine reads the folder again.
//!
//! Also here, for every system: `identity`, the reading of one item's
//! kind, file number, birth time, size and times on Linux, macOS and
//! Windows (the one reading the engine's `fs::Meta` is built from);
//! `probe`, the set-up probe of the sync root's volume (docs/sync.md
//! 3.8), whose facts the engine's rules for names are built from; and the
//! tests that hold a real disk of each system to what the engine's rules
//! assume (`tests/real_disk_identity.rs`) and to the facts the probe is
//! expected to measure there (`tests/real_disk_probe.rs`). On any other
//! system the crate offers nothing, so no client can be built there
//! against an unproven reading by mistake.
//!
//! `unsafe` only in `identity` and `probe` for Windows and macOS calls
//! with no safe wrapper, in the Windows module's `nt` (the system's file
//! calls) and `watch`, and in the macOS module's `sys` (the volume's
//! UUID) and `events` (the binding of `FSEvents`), each block saying why
//! it is sound; `unix` and the Linux module forbid it (their calls go
//! through rustix's safe wrappers).
#![warn(clippy::pedantic)]

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod identity;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod pending;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod probe;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod watch;
#[cfg(windows)]
pub mod windows;
