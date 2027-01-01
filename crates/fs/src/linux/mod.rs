//! Linux: the core's `Fs` on a real folder (`unix`, with this system's
//! calls from `sys`) and the inotify watcher. (The volume probe is the
//! crate's `probe`, the same on every system.)
#![forbid(unsafe_code)]

pub(crate) mod sys;
pub mod watch;

/// The sync root on a Linux file system.
pub use crate::unix::UnixFs as LinuxFs;
pub use watch::{WatchEvent, Watcher};

#[cfg(test)]
mod tests;
