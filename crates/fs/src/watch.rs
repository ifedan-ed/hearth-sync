//! What a watcher tells the host, the same on every system: the hints
//! (`WatchEvent`) and their timing (`Timing`). The watchers themselves are
//! the systems' own (`linux::watch` with inotify, `macos::watch` with
//! `FSEvents`, `windows::watch` with `ReadDirectoryChangesW`).

use std::time::Duration;

use hearth_sync_core::names::LocalPath;

/// A hint for the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    /// Something in this folder (relative to the root) changed.
    Folder(LocalPath),
    /// Events were lost: the host scans everything.
    Overflow,
    /// The system's limit of watches (`fs.inotify.max_user_watches`) is
    /// reached; folders beyond it are seen only by the periodic scan.
    /// Told once per start. Linux only: macOS and Windows watch the
    /// whole tree with one watch.
    Limit,
    /// This folder, and what is below it, cannot be watched for another
    /// reason (no right to read it, no memory); it is seen only by the
    /// periodic scan. Told once for each folder, for the first
    /// 1,000 of them. Linux only, as `Limit`.
    Unwatched(LocalPath),
    /// The watcher has ended: the root was removed, moved or unmounted,
    /// or the system failed it. Nothing more is told. The host starts a
    /// new watcher and has everything scanned.
    Stopped,
}

/// The timing of hints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// A folder is told once no event came for it this long (3.3: 500 ms).
    pub quiet: Duration,
    /// ...or once its first untold event is this old (3.3: 5 s).
    pub max_delay: Duration,
    /// How often the watcher looks whether the root's path still leads to
    /// the folder it watches (see `State::run`).
    pub root_check: Duration,
    /// How often every folder's watch is checked against the disk and put
    /// right, where each folder has a watch of its own
    /// (`linux::watch`, `State::recheck`). macOS and Windows have one
    /// watch for the whole tree, and nothing to check.
    pub recheck: Duration,
}

impl Timing {
    /// The plan's values (docs/sync.md 3.3). The watches are checked as
    /// often as the engine scans everything (`Config::rescan_interval_s`),
    /// so a folder missed is unwatched for no longer than it is unread.
    pub const PLAN: Timing = Timing {
        quiet: Duration::from_millis(500),
        max_delay: Duration::from_secs(5),
        root_check: Duration::from_secs(5),
        recheck: Duration::from_hours(6),
    };
}
