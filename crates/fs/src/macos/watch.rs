//! The macOS watcher: one `FSEvents` stream on the root folder for the
//! whole tree (docs/sync.md 3.3).
//!
//! It runs on a thread of its own and hands the host the same hints as
//! the Linux watcher (`crate::watch::WatchEvent`): "this folder changed"
//! (after a quiet period, so a save in progress is one hint), "events were
//! lost, scan everything", and "the watcher has stopped". A hint is never
//! a fact: the engine lists the folder and compares.
//!
//! Why `FSEvents` and not kqueue: kqueue needs every folder held open (a
//! large tree has more than a process may open) and a watch placed on
//! every new one in time. `FSEvents` tells folders, which is what a hint
//! names, for a tree of any size.
//!
//! Invariants:
//!
//! - One stream covers the root and every folder below it, and tells
//!   every change after `Watcher::start` was called, so no folder is ever
//!   unwatched and `Limit` and `Unwatched` are never told. It does not
//!   tell through a link, which the engine does not sync (3.9).
//! - A hint names the folder by the path it had when it changed. (On Linux
//!   it is the path when told.) A folder renamed meanwhile is covered all
//!   the same: the folders it left and entered are told too, and the
//!   engine reads a known folder found at a new place with everything
//!   below it. A hint for a path nothing stands at is read at the nearest
//!   folder the engine knows above it.
//! - Where the system says that it lost changes or put those below a
//!   folder together into one, names a folder that is neither the root,
//!   nor below it, nor above it, or says that the root went away and it is
//!   back, `Overflow` is told at once. The stream was never off, so the
//!   scan it asks for and the hints that follow leave no gap.
//! - The engine's own folder `.hearthsync` at the root is never hinted:
//!   its temporary files are not the person's.
//! - The host is never left believing in a watcher that is gone. When the
//!   root's path no longer leads to the folder watched, or the folder has
//!   another path of its own than the one the stream was given (a folder
//!   above it renamed, and reached through a link that was changed with
//!   it), `Stopped` is told as the last thing and the thread ends: at once
//!   where the system tells it, within `Timing::root_check` otherwise.

use std::ffi::CString;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Instant;

use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath};
use rustix::fs::{Mode, OFlags};

use super::events::{self, Change, Stream};
use super::sys;
use crate::pending::Pending;
use crate::watch::{Timing, WatchEvent};

/// The running watcher. Dropping it stops the thread.
pub struct Watcher {
    /// An empty list of changes, which the stream never sends, stops the
    /// thread.
    stop: Sender<Vec<Change>>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watcher")
    }
}

impl Watcher {
    /// Starts watching the folder at `root` (absolute) and everything
    /// below it, handing hints to `sink` on the watcher's thread.
    ///
    /// # Errors
    ///
    /// The system's error when the root is not there or cannot be watched.
    pub fn start(
        root: &Path,
        timing: Timing,
        sink: Box<dyn FnMut(WatchEvent) + Send>,
    ) -> std::io::Result<Watcher> {
        let (stop, changes) = mpsc::channel();
        let mut state = State::new(root, timing, sink)?;
        let stream = Stream::start(&state.own_path, stop.clone())?;
        let thread = std::thread::Builder::new()
            .name("hearth-sync-watch".into())
            .spawn(move || {
                state.run(&changes);
                drop(stream);
            })?;
        Ok(Watcher {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // The thread may have ended by itself (`Stopped`).
        let _ = self.stop.send(Vec::new());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Whether the watcher goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    /// Go on.
    Go,
    /// The root is gone.
    Lost,
}

struct State {
    /// The root's path, to see whether it still leads to the folder held.
    root: PathBuf,
    /// The root folder as found at the start, held open.
    root_fd: OwnedFd,
    /// The path the system itself has for that folder, which the changes'
    /// paths begin with.
    own_path: CString,
    /// Folders to tell.
    pending: Pending<LocalPath>,
    timing: Timing,
    sink: Box<dyn FnMut(WatchEvent) + Send>,
}

impl State {
    fn new(
        root: &Path,
        timing: Timing,
        sink: Box<dyn FnMut(WatchEvent) + Send>,
    ) -> std::io::Result<State> {
        let root_fd = open(root)?;
        Ok(State {
            root: root.to_path_buf(),
            own_path: rustix::fs::getpath(&root_fd)?,
            root_fd,
            pending: Pending::default(),
            timing,
            sink,
        })
    }

    /// The thread's loop: wait for changes or the next due hint, until
    /// stopped. Whenever it ends by itself, `Stopped` is told first.
    fn run(&mut self, changes: &Receiver<Vec<Change>>) {
        let mut next_check = Instant::now() + self.timing.root_check;
        loop {
            let wake = self
                .pending
                .next_due(&self.timing)
                .map_or(next_check, |due| due.min(next_check));
            let mut flow = Flow::Go;
            match changes.recv_timeout(wake.saturating_duration_since(Instant::now())) {
                Ok(told) if told.is_empty() => return,
                Ok(told) => flow = self.take(&told),
                Err(RecvTimeoutError::Timeout) => {}
                // The stream is this thread's own and holds a sender, so
                // this is not met.
                Err(RecvTimeoutError::Disconnected) => flow = Flow::Lost,
            }
            if flow == Flow::Go && Instant::now() >= next_check {
                next_check = Instant::now() + self.timing.root_check;
                if !self.root_is_there() {
                    flow = Flow::Lost;
                }
            }
            if flow == Flow::Lost {
                (self.sink)(WatchEvent::Stopped);
                return;
            }
            for folder in self.pending.take_due(&self.timing) {
                (self.sink)(WatchEvent::Folder(folder));
            }
        }
    }

    /// Notes what the system told.
    fn take(&mut self, told: &[Change]) -> Flow {
        let mut lost = false;
        for change in told {
            if change.flags & events::HISTORY_DONE != 0 {
                continue;
            }
            if change.flags & events::ROOT_CHANGED != 0 {
                if !self.root_is_there() {
                    return Flow::Lost;
                }
                // It was away and is back: what was changed in it
                // meanwhile had another path, and was not told.
                lost = true;
                continue;
            }
            if change.flags & (events::MUST_SCAN_SUB_DIRS | events::DROPPED) != 0 {
                lost = true;
                continue;
            }
            let Some(mut folder) = below(self.own_path.as_bytes(), &change.path) else {
                // A folder above the root changed in itself: the root was
                // made there just before the watch began.
                lost |= below(&change.path, self.own_path.as_bytes()).is_none();
                continue;
            };
            if folder
                .0
                .first()
                .is_some_and(|n| n.0 == ENGINE_DIR.as_bytes())
            {
                continue;
            }
            // A volume mounted or unmounted changes what the folder above
            // it holds: an item there is another kind of item now.
            if change.flags & events::MOUNTED != 0 {
                folder.0.pop();
            }
            self.pending.note(folder);
        }
        if lost {
            // The scan reads every folder waiting here as well.
            self.pending.clear();
            (self.sink)(WatchEvent::Overflow);
        }
        Flow::Go
    }

    /// Whether the root's path still leads to the folder held, and the
    /// stream still watches that folder's own path.
    fn root_is_there(&self) -> bool {
        open(&self.root).is_ok_and(|now| sys::is_still(&self.root_fd, &now))
            && rustix::fs::getpath(&self.root_fd).is_ok_and(|p| p == self.own_path)
    }
}

/// Opens the root by its path, as `UnixFs` does.
fn open(root: &Path) -> std::io::Result<OwnedFd> {
    let how = sys::WAY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    Ok(rustix::fs::open(root, how, Mode::empty())?)
}

/// The folder at the absolute path `path` as one below the folder at
/// `root`; none when it is not.
fn below(root: &[u8], path: &[u8]) -> Option<LocalPath> {
    let trimmed = |p: &[u8]| -> usize { p.len() - usize::from(p.ends_with(b"/")) };
    let (root, path) = (&root[..trimmed(root)], &path[..trimmed(path)]);
    let rest = path.strip_prefix(root)?;
    if rest.is_empty() {
        return Some(LocalPath::root());
    }
    let names = rest.strip_prefix(b"/")?.split(|b| *b == b'/');
    Some(LocalPath(names.map(|n| LocalName(n.to_vec())).collect()))
}

/// What the system rarely or never tells on a test machine, given to the
/// watcher's state by hand.
#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;

    type Told = Arc<Mutex<Vec<WatchEvent>>>;

    fn p(parts: &[&str]) -> LocalPath {
        LocalPath::from_strs(parts)
    }

    /// A state for `root` with no stream, and what it tells.
    fn state(root: &Path) -> (State, Told) {
        let told = Told::default();
        let log = Arc::clone(&told);
        let timing = Timing {
            quiet: Duration::ZERO,
            ..Timing::PLAN
        };
        let sink = Box::new(move |e| log.lock().unwrap().push(e));
        (State::new(root, timing, sink).unwrap(), told)
    }

    /// A change at a path below the state's root.
    fn change(state: &State, at: &str, flags: u32) -> Change {
        let own = OsStr::from_bytes(state.own_path.as_bytes());
        let path = Path::new(own).join(at);
        Change {
            path: path.as_os_str().as_bytes().to_vec(),
            flags,
        }
    }

    #[test]
    fn a_path_is_placed_below_the_root_or_nowhere() {
        assert_eq!(below(b"/r/s", b"/r/s/"), Some(LocalPath::root()));
        assert_eq!(below(b"/r/s", b"/r/s/a/b/"), Some(p(&["a", "b"])));
        assert_eq!(below(b"/", b"/a/"), Some(p(&["a"])));
        assert_eq!(below(b"/r/s", b"/r/stone/"), None);
        assert_eq!(below(b"/r/s", b"/r/"), None);
    }

    /// Changes lost, put together, or told of a folder that is not below
    /// the root: everything is scanned, and the hints waiting are in that.
    #[test]
    fn lost_changes_end_in_one_overflow() {
        let d = tempfile::tempdir().unwrap();
        for flags in [0x1, 0x1 | 0x2, 0x1 | 0x4] {
            let (mut s, told) = state(d.path());
            let batch = [
                change(&s, "a", 0),
                change(&s, "b", flags),
                change(&s, "c", 0),
            ];
            assert_eq!(s.take(&batch), Flow::Go);
            assert_eq!(*told.lock().unwrap(), vec![WatchEvent::Overflow]);
            assert_eq!(s.pending.take_due(&s.timing), Vec::<LocalPath>::new());
        }
        let (mut s, told) = state(d.path());
        let elsewhere = Change {
            path: b"/elsewhere/".to_vec(),
            flags: 0,
        };
        assert_eq!(s.take(&[elsewhere]), Flow::Go);
        assert_eq!(*told.lock().unwrap(), vec![WatchEvent::Overflow]);
    }

    /// A change of a folder above the root, which the system tells when the
    /// root was made just before the watch began, is none of the root's;
    /// changes lost there may be.
    #[test]
    fn a_change_above_the_root_is_nothing_unless_changes_were_lost() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("root");
        std::fs::create_dir(&root).unwrap();
        let (mut s, told) = state(&root);
        let above = |flags| Change {
            path: b"/private/".to_vec(),
            flags,
        };
        assert_eq!(s.take(&[above(0)]), Flow::Go);
        assert_eq!(*told.lock().unwrap(), Vec::new());
        assert_eq!(s.take(&[above(events::MUST_SCAN_SUB_DIRS)]), Flow::Go);
        assert_eq!(*told.lock().unwrap(), vec![WatchEvent::Overflow]);
    }

    /// The end of the history is no change, the engine's folder is never
    /// told, and a volume that came or went is told where it is listed.
    #[test]
    fn each_flag_is_read_as_what_it_says() {
        let d = tempfile::tempdir().unwrap();
        let (mut s, told) = state(d.path());
        let batch = [
            change(&s, "x", events::HISTORY_DONE),
            change(&s, ".hearthsync/tmp", 0),
            change(&s, "disks/one", 0x40),
            change(&s, "gone/two", 0x80),
            change(&s, "plain", 0),
        ];
        assert_eq!(s.take(&batch), Flow::Go);
        let due = s.pending.take_due(&s.timing);
        assert_eq!(due, vec![p(&["disks"]), p(&["gone"]), p(&["plain"])]);
        assert_eq!(*told.lock().unwrap(), Vec::new());
        // The root went away and is back: everything is scanned.
        let root = change(&s, "", events::ROOT_CHANGED);
        assert_eq!(s.take(&[root]), Flow::Go);
        assert_eq!(*told.lock().unwrap(), vec![WatchEvent::Overflow]);
    }

    /// A folder above the root renamed, and the link the person's path
    /// goes through changed with it: the path still leads to the folder,
    /// but the stream watches the old one.
    #[test]
    fn a_root_reached_by_another_way_is_not_watched_any_more() {
        let d = tempfile::tempdir().unwrap();
        let at = |n: &str| d.path().join(n);
        std::fs::create_dir_all(at("one/root")).unwrap();
        std::os::unix::fs::symlink("one", at("link")).unwrap();
        let (mut s, _told) = state(&at("link/root"));
        assert!(s.root_is_there());
        std::fs::rename(at("one"), at("two")).unwrap();
        std::fs::remove_file(at("link")).unwrap();
        std::os::unix::fs::symlink("two", at("link")).unwrap();
        assert!(!s.root_is_there());
        let root = change(&s, "", events::ROOT_CHANGED);
        assert_eq!(s.take(&[root]), Flow::Lost);
    }
}
