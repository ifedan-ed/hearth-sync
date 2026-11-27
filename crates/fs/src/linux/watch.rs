//! The Linux watcher: inotify, one watch per folder (docs/sync.md 3.3).
//!
//! It runs on a thread of its own and hands the host hints: "this folder
//! changed" (after a quiet period, so a save in progress is one hint),
//! "events were lost, scan everything" (the queue overflowed, or the root
//! itself moved or went away), and "the system's watch limit is reached"
//! (folders beyond it are covered only by the periodic scan). A hint is
//! never a fact: the engine lists the folder and compares.
//!
//! Invariants:
//!
//! - `nodes` maps each watch to its folder as (parent watch, name), so a
//!   folder's path is always computed from the present tree: a renamed
//!   folder's watches keep working under the new path without being
//!   added again.
//! - `by_name` is the reverse index of `nodes` (parent, name) -> watch,
//!   kept in step with it by `insert` and `unlink_row` only.
//! - A hint not yet told is kept by watch, not by path, and its path is
//!   computed at the moment it is told: a folder renamed or moved in the
//!   quiet period before its hint is hinted under its present path. A
//!   watch that goes away with a hint untold passes the hint to its
//!   parent, so no hint is dropped.
//! - The engine's own folder `.hearthsync` at the root is never watched:
//!   the engine's temporary and held files there are not the person's.
//! - After a lost event (overflow) every watch is dropped and the tree is
//!   watched afresh, so no stale path survives a missed rename.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath};
use rustix::event::{EventfdFlags, PollFd, PollFlags};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::io::Errno;

/// A hint for the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    /// Something in this folder (relative to the root) changed.
    Folder(LocalPath),
    /// Events were lost: the host scans everything.
    Overflow,
    /// The system's limit of watches (`fs.inotify.max_user_watches`) is
    /// reached; folders beyond it are seen only by the periodic scan.
    /// Told once per start.
    Limit,
}

/// The running watcher. Dropping it stops the thread.
pub struct Watcher {
    /// Written to stop the thread.
    stop: OwnedFd,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watcher")
    }
}

/// The timing of hints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// A folder is told once no event came for it this long (3.3: 500 ms).
    pub quiet: Duration,
    /// ...or once its first untold event is this old (3.3: 5 s).
    pub max_delay: Duration,
}

impl Timing {
    /// The plan's values (docs/sync.md 3.3).
    pub const PLAN: Timing = Timing {
        quiet: Duration::from_millis(500),
        max_delay: Duration::from_secs(5),
    };
}

impl Watcher {
    /// Starts watching the folder at `root` (absolute) and everything
    /// below it, handing hints to `sink` on the watcher's thread.
    ///
    /// # Errors
    ///
    /// The system's error when inotify or the stop signal cannot be made.
    pub fn start(
        root: &Path,
        timing: Timing,
        sink: Box<dyn FnMut(WatchEvent) + Send>,
    ) -> std::io::Result<Watcher> {
        let ino = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
        let stop = rustix::event::eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?;
        let stop_rd = stop.try_clone()?;
        let mut state = State {
            root: root.to_path_buf(),
            ino,
            nodes: BTreeMap::new(),
            by_name: BTreeMap::new(),
            pending: BTreeMap::new(),
            limit_told: false,
            timing,
            sink,
        };
        state.watch_all();
        let thread = std::thread::Builder::new()
            .name("hearth-sync-watch".into())
            .spawn(move || state.run(&stop_rd))?;
        Ok(Watcher {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = rustix::io::write(&self.stop, &1u64.to_ne_bytes());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// One watched folder: its parent's watch (none for the root) and name.
struct Node {
    parent: Option<i32>,
    name: Vec<u8>,
}

struct State {
    root: PathBuf,
    ino: OwnedFd,
    nodes: BTreeMap<i32, Node>,
    by_name: BTreeMap<(i32, Vec<u8>), i32>,
    /// Folders to tell, by watch: (first untold event, last event).
    pending: BTreeMap<i32, (Instant, Instant)>,
    limit_told: bool,
    timing: Timing,
    sink: Box<dyn FnMut(WatchEvent) + Send>,
}

/// What a folder's watch listens for.
fn flags() -> WatchFlags {
    WatchFlags::CREATE
        | WatchFlags::DELETE
        | WatchFlags::MODIFY
        | WatchFlags::CLOSE_WRITE
        | WatchFlags::ATTRIB
        | WatchFlags::MOVED_FROM
        | WatchFlags::MOVED_TO
        | WatchFlags::DELETE_SELF
        | WatchFlags::MOVE_SELF
        | WatchFlags::DONT_FOLLOW
        | WatchFlags::ONLYDIR
        | WatchFlags::EXCL_UNLINK
}

impl State {
    /// The thread's loop: wait for events or the next due hint, until
    /// stopped.
    fn run(mut self, stop: &OwnedFd) {
        let mut buf = vec![MaybeUninit::<u8>::uninit(); 64 * 1024];
        loop {
            let timeout = self.next_due().map(|d| {
                let left = d.saturating_duration_since(Instant::now());
                rustix::fs::Timespec {
                    tv_sec: i64::try_from(left.as_secs()).unwrap_or(i64::MAX),
                    tv_nsec: i64::from(left.subsec_nanos()),
                }
            });
            let (ino_ready, stopped) = {
                let mut fds = [
                    PollFd::new(&self.ino, PollFlags::IN),
                    PollFd::new(stop, PollFlags::IN),
                ];
                match rustix::event::poll(&mut fds, timeout.as_ref()) {
                    Ok(_) | Err(Errno::INTR) => {}
                    Err(_) => return,
                }
                (!fds[0].revents().is_empty(), !fds[1].revents().is_empty())
            };
            if stopped {
                return;
            }
            if ino_ready {
                self.read_events(&mut buf);
            }
            self.tell_due();
        }
    }

    /// When the earliest pending folder is due.
    fn next_due(&self) -> Option<Instant> {
        self.pending
            .values()
            .map(|(first, last)| (*last + self.timing.quiet).min(*first + self.timing.max_delay))
            .min()
    }

    /// Hands over every folder that is due.
    fn tell_due(&mut self) {
        let now = Instant::now();
        let due: Vec<i32> = self
            .pending
            .iter()
            .filter(|(_, (first, last))| {
                *last + self.timing.quiet <= now || *first + self.timing.max_delay <= now
            })
            .map(|(wd, _)| *wd)
            .collect();
        for wd in due {
            self.pending.remove(&wd);
            // The path as the tree is now, not as it was at the event. A
            // watch without a line to the root has no folder to name any
            // more (`forget_one` passed its hint upwards when it went).
            if let Some(path) = self.path_of(wd) {
                (self.sink)(WatchEvent::Folder(path));
            }
        }
    }

    /// Notes a watched folder as changed now.
    fn hint(&mut self, wd: i32) {
        let now = Instant::now();
        self.pending
            .entry(wd)
            .and_modify(|(_, last)| *last = now)
            .or_insert((now, now));
    }

    /// The path of a watched folder, relative to the root, or none if its
    /// line to the root is broken (a parent's watch went away).
    fn path_of(&self, mut wd: i32) -> Option<LocalPath> {
        let mut parts = Vec::new();
        let mut guard = 0usize;
        loop {
            let n = self.nodes.get(&wd)?;
            match n.parent {
                None => break,
                Some(p) => {
                    parts.push(LocalName(n.name.clone()));
                    wd = p;
                }
            }
            guard += 1;
            if guard > self.nodes.len() {
                return None;
            }
        }
        parts.reverse();
        Some(LocalPath(parts))
    }

    /// The absolute path of a relative one.
    fn absolute(&self, rel: &LocalPath) -> PathBuf {
        let mut p = self.root.clone();
        for c in &rel.0 {
            p.push(OsStr::from_bytes(&c.0));
        }
        p
    }

    /// Puts a watch at (parent, name): a new watch, or one whose folder
    /// moved. A hint it has pending stays with it.
    fn insert(&mut self, wd: i32, parent: Option<i32>, name: Vec<u8>) {
        self.unlink_row(wd);
        if let Some(p) = parent {
            self.by_name.insert((p, name.clone()), wd);
        }
        self.nodes.insert(wd, Node { parent, name });
    }

    /// Takes one watch's row out of both maps and gives its parent.
    fn unlink_row(&mut self, wd: i32) -> Option<i32> {
        let old = self.nodes.remove(&wd)?;
        if let Some(p) = old.parent
            && self.by_name.get(&(p, old.name.clone())) == Some(&wd)
        {
            self.by_name.remove(&(p, old.name));
        }
        old.parent
    }

    /// Drops one watch's row (not the kernel's watch). A hint it had
    /// pending goes to its parent: the folder is gone or out of sight,
    /// and the folder that held it is the one to read.
    fn forget_one(&mut self, wd: i32) {
        let parent = self.unlink_row(wd);
        if self.pending.remove(&wd).is_some()
            && let Some(p) = parent
        {
            self.hint(p);
        }
    }

    /// Drops a watch and every watch below it, from the kernel too.
    fn forget_tree(&mut self, wd: i32) {
        // One pass for the children of every watch, so a large folder
        // moved away costs a walk of the tree, not a walk per folder.
        let mut children: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
        for (k, n) in &self.nodes {
            if let Some(p) = n.parent {
                children.entry(p).or_default().push(*k);
            }
        }
        let mut stack = vec![wd];
        let mut seen = BTreeSet::new();
        while let Some(w) = stack.pop() {
            if !seen.insert(w) {
                continue;
            }
            if let Some(c) = children.get(&w) {
                stack.extend(c);
            }
            self.forget_one(w);
            let _ = inotify::remove_watch(&self.ino, w);
        }
    }

    /// Watches everything from the root down, afresh.
    fn watch_all(&mut self) {
        let olds: Vec<i32> = self.nodes.keys().copied().collect();
        for w in olds {
            let _ = inotify::remove_watch(&self.ino, w);
        }
        self.nodes.clear();
        self.by_name.clear();
        if let Some(root) = self.add(None, Vec::new(), &LocalPath::root()) {
            self.add_below(root, &LocalPath::root());
        }
    }

    /// Adds the watch of one folder; none if it cannot be watched.
    fn add(&mut self, parent: Option<i32>, name: Vec<u8>, rel: &LocalPath) -> Option<i32> {
        let abs = self.absolute(rel);
        match inotify::add_watch(&self.ino, &abs, flags()) {
            Ok(wd) => {
                self.insert(wd, parent, name);
                Some(wd)
            }
            Err(Errno::NOSPC) => {
                if !self.limit_told {
                    self.limit_told = true;
                    (self.sink)(WatchEvent::Limit);
                }
                None
            }
            // Gone meanwhile, a link, not a folder: nothing to watch.
            Err(_) => None,
        }
    }

    /// Adds watches for every folder below a watched one. Links are not
    /// followed and other mounted file systems are not entered.
    fn add_below(&mut self, wd: i32, rel: &LocalPath) {
        let mut stack = vec![(wd, rel.clone())];
        let root_dev = std::fs::symlink_metadata(&self.root)
            .ok()
            .map(|m| std::os::unix::fs::MetadataExt::dev(&m));
        while let Some((w, path)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(self.absolute(&path)) else {
                continue;
            };
            for e in rd.flatten() {
                let name = e.file_name().as_bytes().to_vec();
                if path.0.is_empty() && name == ENGINE_DIR.as_bytes() {
                    continue;
                }
                let Ok(md) = e.path().symlink_metadata() else {
                    continue;
                };
                if !md.is_dir() || Some(std::os::unix::fs::MetadataExt::dev(&md)) != root_dev {
                    continue;
                }
                let child = path.join(&LocalName(name.clone()));
                if let Some(cw) = self.add(Some(w), name, &child) {
                    stack.push((cw, child));
                }
            }
        }
    }

    /// Reads and handles every queued event.
    fn read_events(&mut self, buf: &mut [MaybeUninit<u8>]) {
        // Folders moved away whose arrival elsewhere in the tree has not
        // been seen yet, by cookie: (old parent watch, old name).
        let mut moved_from: BTreeMap<u32, (i32, Vec<u8>)> = BTreeMap::new();
        let mut overflow = false;
        {
            let ino = self.ino.try_clone();
            let Ok(ino) = ino else { return };
            let mut reader = inotify::Reader::new(&ino, buf);
            loop {
                let ev = match reader.next() {
                    Ok(ev) => ev,
                    Err(Errno::INTR) => continue,
                    Err(_) => break,
                };
                let mask = ev.events();
                let wd = ev.wd();
                let name = ev.file_name().map(|n| n.to_bytes().to_vec());
                let cookie = ev.cookie();
                if mask.contains(ReadFlags::QUEUE_OVERFLOW) {
                    overflow = true;
                    continue;
                }
                self.handle(wd, mask, name, cookie, &mut moved_from, &mut overflow);
            }
        }
        // A folder moved out of the tree: its watches would report under
        // a path that is no longer the root's.
        for (_, (parent, name)) in moved_from {
            if let Some(&child) = self.by_name.get(&(parent, name)) {
                self.forget_tree(child);
            }
        }
        if overflow {
            self.pending.clear();
            (self.sink)(WatchEvent::Overflow);
            self.watch_all();
        }
    }

    /// One event.
    fn handle(
        &mut self,
        wd: i32,
        mask: ReadFlags,
        name: Option<Vec<u8>>,
        cookie: u32,
        moved_from: &mut BTreeMap<u32, (i32, Vec<u8>)>,
        overflow: &mut bool,
    ) {
        if mask.contains(ReadFlags::IGNORED) {
            self.forget_one(wd);
            return;
        }
        let is_root = self.nodes.get(&wd).is_some_and(|n| n.parent.is_none());
        if is_root && mask.intersects(ReadFlags::DELETE_SELF | ReadFlags::MOVE_SELF) {
            // The root itself left: the engine's root guard must look.
            *overflow = true;
            return;
        }
        let Some(name) = name else { return };
        let Some(folder) = self.path_of(wd) else {
            return;
        };
        if is_root && name == ENGINE_DIR.as_bytes() {
            return;
        }
        self.hint(wd);
        if !mask.contains(ReadFlags::ISDIR) {
            return;
        }
        let child = folder.join(&LocalName(name.clone()));
        if mask.contains(ReadFlags::MOVED_FROM) {
            moved_from.insert(cookie, (wd, name));
        } else if mask.contains(ReadFlags::MOVED_TO) {
            let moved = moved_from
                .remove(&cookie)
                .and_then(|(old_parent, old_name)| {
                    self.by_name.get(&(old_parent, old_name)).copied()
                });
            let watch = match moved {
                // A folder moved inside the tree: its watches stay, under
                // the new parent and name.
                Some(cw) => {
                    self.insert(cw, Some(wd), name);
                    Some(cw)
                }
                None => self.add_tree(wd, name, &child),
            };
            if let Some(w) = watch {
                self.hint(w);
            }
        } else if mask.contains(ReadFlags::CREATE)
            && let Some(w) = self.add_tree(wd, name, &child)
        {
            self.hint(w);
        }
    }

    /// Watches a folder that appeared, and what it already holds. Its
    /// watch, if it could be watched.
    fn add_tree(&mut self, parent: i32, name: Vec<u8>, rel: &LocalPath) -> Option<i32> {
        let w = self.add(Some(parent), name, rel)?;
        self.add_below(w, rel);
        Some(w)
    }
}
