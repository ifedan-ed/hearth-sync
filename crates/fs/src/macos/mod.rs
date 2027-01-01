//! macOS: the core's `Fs` on a real folder (`unix`, with this system's
//! calls from `sys`) and the `FSEvents` watcher. (The volume probe is the
//! crate's `probe`, the same on every system.)
//!
//! `unsafe` stands in two places only, each block with its reason: the
//! volume's UUID (`sys::volume_uuid`) and the binding of `FSEvents`
//! (`events`). Everything else goes through rustix's safe wrappers.

mod events;
pub(crate) mod sys;
pub mod watch;

/// The sync root on a macOS file system.
pub use crate::unix::UnixFs as MacFs;
pub use crate::watch::WatchEvent;
pub use watch::Watcher;

#[cfg(test)]
mod tests;
