//! The Linux watcher: inotify, one watch per folder (docs/sync.md 3.3).
//!
//! It runs on a thread of its own and hands the host hints: "this folder
//! changed" (after a quiet period, so a save in progress is one hint),
//! "events were lost, scan everything" (the queue overflowed), "the
//! system's watch limit is reached", "this folder cannot be watched", and
//! "the watcher has stopped" (its root went away, or the system failed
//! it). A hint is never a fact: the engine lists the folder and compares.
//!
//! How a folder is reached. The root is opened by its path once, at the
//! start, and held. Every folder below it is opened beneath that
//! descriptor without following a link or entering another file system
//! (module `resolve`, as `LinuxFs` does), watched through that open
//! descriptor (`/proc/self/fd/N`, the one way inotify takes a folder that
//! is already open) and listed from it. So the watcher, too, never reads
//! a name outside the root, whatever is swapped into the tree while it
//! walks. It needs `/proc` mounted, as it is on every usual system;
//! without it the watcher does not start.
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
//!   parent. (The one exception: when a whole tree is taken as moved out
//!   of the root, the hints pending inside it go with it, and the folder
//!   that held the tree is hinted instead. The engine reads a known
//!   folder found at a new place with everything below it, which is the
//!   cover when the two halves of a move inside the root were read apart
//!   and so taken as "out" and "in again".)
//! - The engine's own folder `.hearthsync` at the root is never watched:
//!   the engine's temporary and held files there are not the person's.
//! - A watch is placed before its folder is listed, so what is made in a
//!   folder while the walk passes is either listed or told.
//! - A folder that appeared is looked for again when it was not found at
//!   the path the tree gave it. The kernel tells a folder's creation
//!   before the rename of a folder above it that followed at once, so
//!   the path computed at its event may be the one from before that
//!   rename. It is tried again after each later read of the queue (the
//!   rename is told by then), for `Timing::max_delay` (see
//!   `retry_unreached`). Without it the new folder had no watch and what
//!   was made in it later reached Hearth only with the next full scan.
//! - After lost events the tree is walked again from the root with every
//!   existing watch left in place (a folder already watched keeps its
//!   watch and takes its present place in `nodes`), watches of folders no
//!   longer found are dropped, and only then is `Overflow` told: when the
//!   host starts its full scan, every folder is watched, so a change is
//!   in the scan or in a hint.
//! - The host is never left believing in a watcher that is gone. When the
//!   root's path no longer leads to the folder watched (removed, moved,
//!   unmounted, a folder above it renamed) or the system fails the
//!   thread, `Stopped` is told as the last thing and the thread ends: at
//!   once where the kernel tells it, within `Timing::root_check` where it
//!   does not (see `State::run`). A folder that cannot be watched is told
//!   (`Limit` once, `Unwatched` once for each folder).

use std::collections::{BTreeMap, BTreeSet};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath};
use rustix::event::{EventfdFlags, PollFd, PollFlags};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, StatxFlags};
use rustix::io::Errno;

use super::resolve;

/// How many folders that cannot be watched are named one by one. Beyond
/// that nothing more is told of them: the host knows by then that the
/// periodic scan carries part of the tree, and the list would only grow.
const UNWATCHED_TOLD: usize = 1000;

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
    /// This folder, and what is below it, cannot be watched for another
    /// reason (no right to read it, no memory); it is seen only by the
    /// periodic scan. Told once for each folder, for the first
    /// `UNWATCHED_TOLD` of them.
    Unwatched(LocalPath),
    /// The watcher has ended: the root was removed, moved or unmounted,
    /// or the system failed it. Nothing more is told. The host starts a
    /// new watcher and has everything scanned.
    Stopped,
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
    /// How often the watcher looks whether the root's path still leads to
    /// the folder it watches (see `State::run`).
    pub root_check: Duration,
}

impl Timing {
    /// The plan's values (docs/sync.md 3.3).
    pub const PLAN: Timing = Timing {
        quiet: Duration::from_millis(500),
        max_delay: Duration::from_secs(5),
        root_check: Duration::from_secs(5),
    };
}

impl Watcher {
    /// Starts watching the folder at `root` (absolute) and everything
    /// below it, handing hints to `sink` on the watcher's thread.
    ///
    /// # Errors
    ///
    /// The system's error when inotify or the stop signal cannot be made,
    /// or when the root is not there or cannot be watched.
    pub fn start(
        root: &Path,
        timing: Timing,
        sink: Box<dyn FnMut(WatchEvent) + Send>,
    ) -> std::io::Result<Watcher> {
        let ino = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
        let stop = rustix::event::eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?;
        let stop_rd = stop.try_clone()?;
        let root_fd = rustix::fs::open(
            root,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let mut state = State {
            root: root.to_path_buf(),
            root_fd,
            ino,
            nodes: BTreeMap::new(),
            by_name: BTreeMap::new(),
            pending: BTreeMap::new(),
            unreached: BTreeMap::new(),
            limit_told: false,
            unwatched_told: BTreeSet::new(),
            timing,
            sink,
        };
        state.watch_all().map_err(|e| match e {
            NotWatched::Limit => std::io::Error::other(
                "the system's limit of watched folders is reached (fs.inotify.max_user_watches)",
            ),
            NotWatched::Nothing | NotWatched::Missing => {
                std::io::Error::from(std::io::ErrorKind::NotFound)
            }
            NotWatched::Failed(e) => std::io::Error::from(e),
        })?;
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
    /// The root's path, to see whether it still leads to the folder held.
    root: PathBuf,
    /// The root folder as found at the start, held open: every folder is
    /// reached beneath it.
    root_fd: OwnedFd,
    ino: OwnedFd,
    nodes: BTreeMap<i32, Node>,
    by_name: BTreeMap<(i32, Vec<u8>), i32>,
    /// Folders to tell, by watch: (first untold event, last event).
    pending: BTreeMap<i32, (Instant, Instant)>,
    /// Folders not found at the path the tree gave them, by (parent
    /// watch, name), with when they were first missed: looked for again
    /// after the next reads of the queue (`retry_unreached`).
    unreached: BTreeMap<(i32, Vec<u8>), Instant>,
    limit_told: bool,
    /// The folders already told as `Unwatched`.
    unwatched_told: BTreeSet<LocalPath>,
    timing: Timing,
    sink: Box<dyn FnMut(WatchEvent) + Send>,
}

/// Why a folder got no watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotWatched {
    /// Nothing to watch there: not a folder, a link, or another mounted
    /// file system.
    Nothing,
    /// No such path: the folder is gone, or a folder above it was renamed
    /// and the event of that is still to be read.
    Missing,
    /// The system's limit of watches.
    Limit,
    /// The system refused, with its error.
    Failed(Errno),
}

/// Whether the queue of events was read to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    /// Go on.
    Go,
    /// The watcher cannot go on: the root is gone or the system failed.
    Lost,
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
        // Not `DONT_FOLLOW`: a watch is added through the folder's open
        // descriptor (`/proc/self/fd/N`), which is followed on purpose
        // and leads to exactly the folder that was resolved.
        | WatchFlags::ONLYDIR
        | WatchFlags::EXCL_UNLINK
}

impl State {
    /// The thread's loop: wait for events or the next due hint, until
    /// stopped. Whenever it ends by itself, `Stopped` is told first.
    ///
    /// The root is looked at every `Timing::root_check`, because the
    /// kernel does not tell of its removal: a folder that is held open
    /// (as this watcher and `LinuxFs` hold the root) gets no "deleted"
    /// event until the last descriptor closes, and one that is unmounted
    /// lazily or whose path was renamed further up gets none at all. A
    /// move of the root itself is told by the kernel and acted on at once.
    fn run(mut self, stop: &OwnedFd) {
        let mut buf = vec![MaybeUninit::<u8>::uninit(); 64 * 1024];
        let mut next_check = Instant::now() + self.timing.root_check;
        loop {
            let wake = self.next_due().map_or(next_check, |d| d.min(next_check));
            let left = wake.saturating_duration_since(Instant::now());
            let timeout = rustix::fs::Timespec {
                tv_sec: i64::try_from(left.as_secs()).unwrap_or(i64::MAX),
                tv_nsec: i64::from(left.subsec_nanos()),
            };
            let (ino_ready, stopped) = {
                let mut fds = [
                    PollFd::new(&self.ino, PollFlags::IN),
                    PollFd::new(stop, PollFlags::IN),
                ];
                match rustix::event::poll(&mut fds, Some(&timeout)) {
                    Ok(_) | Err(Errno::INTR) => {}
                    Err(_) => {
                        (self.sink)(WatchEvent::Stopped);
                        return;
                    }
                }
                (!fds[0].revents().is_empty(), !fds[1].revents().is_empty())
            };
            if stopped {
                return;
            }
            let mut flow = Flow::Go;
            if ino_ready {
                flow = self.read_events(&mut buf);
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

    /// Whether the folder held as the root is still linked and still what
    /// the root's path leads to.
    fn root_is_there(&self) -> bool {
        let seen = |fd: &OwnedFd| {
            rustix::fs::statx(
                fd,
                "",
                AtFlags::EMPTY_PATH,
                StatxFlags::INO | StatxFlags::NLINK,
            )
            .ok()
            .map(|st| (st.stx_dev_major, st.stx_dev_minor, st.stx_ino, st.stx_nlink))
        };
        let Some(held) = seen(&self.root_fd) else {
            return false;
        };
        let at_path = rustix::fs::open(
            &self.root,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()
        .and_then(|fd| seen(&fd));
        held.3 > 0 && at_path.is_some_and(|p| (p.0, p.1, p.2) == (held.0, held.1, held.2))
    }

    /// Watches everything from the root down. Watches that exist stay in
    /// place (the kernel gives a folder already watched its old watch
    /// again), so no folder is unwatched at any moment; the rows are
    /// built anew from the tree as it is, and watches of folders no
    /// longer found are dropped at the end.
    ///
    /// An error when the root itself is gone or cannot be watched.
    fn watch_all(&mut self) -> Result<(), NotWatched> {
        if !self.root_is_there() {
            return Err(NotWatched::Nothing);
        }
        let old: BTreeSet<i32> = self.nodes.keys().copied().collect();
        self.nodes.clear();
        self.by_name.clear();
        let mut seen = BTreeSet::new();
        self.watch_tree(None, Vec::new(), LocalPath::root(), &mut seen)?;
        for stale in old.difference(&seen) {
            self.pending.remove(stale);
            let _ = inotify::remove_watch(&self.ino, *stale);
        }
        Ok(())
    }

    /// Tells a folder that cannot be watched, once.
    fn unwatched(&mut self, rel: &LocalPath) {
        if self.unwatched_told.len() < UNWATCHED_TOLD && self.unwatched_told.insert(rel.clone()) {
            (self.sink)(WatchEvent::Unwatched(rel.clone()));
        }
    }

    /// Tells why a folder below the root got no watch, where the host is
    /// to know: the limit once, any other refusal once for that folder.
    fn tell_not_watched(&mut self, why: NotWatched, rel: &LocalPath) {
        match why {
            NotWatched::Nothing | NotWatched::Missing => {}
            NotWatched::Limit => {
                if !self.limit_told {
                    self.limit_told = true;
                    (self.sink)(WatchEvent::Limit);
                }
            }
            NotWatched::Failed(_) => self.unwatched(rel),
        }
    }

    /// Adds the watch of one folder, reached beneath the root, and gives
    /// the watch and the folder open for listing.
    fn add(
        &mut self,
        parent: Option<i32>,
        name: Vec<u8>,
        rel: &LocalPath,
    ) -> Result<(i32, OwnedFd), NotWatched> {
        let names: Vec<&[u8]> = rel.0.iter().map(|n| n.0.as_slice()).collect();
        let fd = resolve::open_dir(&self.root_fd, &names, OFlags::RDONLY).map_err(|e| match e {
            Errno::NOENT => NotWatched::Missing,
            Errno::NOTDIR | Errno::LOOP | Errno::XDEV => NotWatched::Nothing,
            e => NotWatched::Failed(e),
        })?;
        let through = format!("/proc/self/fd/{}", fd.as_raw_fd());
        match inotify::add_watch(&self.ino, through.as_str(), flags()) {
            Ok(wd) => {
                self.insert(wd, parent, name);
                Ok((wd, fd))
            }
            Err(Errno::NOSPC) => Err(NotWatched::Limit),
            Err(e) => Err(NotWatched::Failed(e)),
        }
    }

    /// Watches a folder and every folder below it: each is watched first
    /// and listed after, one open folder at a time. Links are not
    /// followed and other mounted file systems are not entered (the
    /// kernel refuses them when a folder is opened). The watch of the
    /// top folder, or why it has none; folders below that cannot be
    /// watched are told and passed over.
    fn watch_tree(
        &mut self,
        parent: Option<i32>,
        name: Vec<u8>,
        rel: LocalPath,
        seen: &mut BTreeSet<i32>,
    ) -> Result<i32, NotWatched> {
        let mut top = None;
        let mut stack = vec![(parent, name, rel)];
        while let Some((parent, name, rel)) = stack.pop() {
            let (wd, fd) = match self.add(parent, name, &rel) {
                Ok(found) => found,
                Err(why) if top.is_none() => return Err(why),
                Err(why) => {
                    self.note_unreached(why, parent, &rel);
                    self.tell_not_watched(why, &rel);
                    continue;
                }
            };
            top.get_or_insert(wd);
            seen.insert(wd);
            match folders_in(&fd) {
                Ok(children) => {
                    for child in children {
                        if rel.0.is_empty() && child == ENGINE_DIR.as_bytes() {
                            continue;
                        }
                        let below = rel.join(&LocalName(child.clone()));
                        stack.push((Some(wd), child, below));
                    }
                }
                Err(e) => self.tell_not_watched(NotWatched::Failed(e), &rel),
            }
        }
        top.ok_or(NotWatched::Nothing)
    }

    /// Reads and handles every queued event. `Lost` when the watcher
    /// cannot go on.
    fn read_events(&mut self, buf: &mut [MaybeUninit<u8>]) -> Flow {
        // Folders moved away whose arrival elsewhere in the tree has not
        // been seen yet, by cookie: (old parent watch, old name).
        let mut moved_from: BTreeMap<u32, (i32, Vec<u8>)> = BTreeMap::new();
        let mut overflow = false;
        let mut lost = false;
        {
            let Ok(ino) = self.ino.try_clone() else {
                return Flow::Lost;
            };
            let mut reader = inotify::Reader::new(&ino, buf);
            loop {
                let ev = match reader.next() {
                    Ok(ev) => ev,
                    Err(Errno::INTR) => continue,
                    // The queue is read to its end.
                    Err(Errno::AGAIN) => break,
                    Err(_) => {
                        lost = true;
                        break;
                    }
                };
                let mask = ev.events();
                let wd = ev.wd();
                let name = ev.file_name().map(|n| n.to_bytes().to_vec());
                let cookie = ev.cookie();
                if mask.contains(ReadFlags::QUEUE_OVERFLOW) {
                    overflow = true;
                    continue;
                }
                if self.handle(wd, mask, name, cookie, &mut moved_from) == Flow::Lost {
                    lost = true;
                }
            }
        }
        if lost {
            return Flow::Lost;
        }
        // A folder moved out of the tree: its watches would report under
        // a path that is no longer the root's.
        for (_, (parent, name)) in moved_from {
            if let Some(&child) = self.by_name.get(&(parent, name)) {
                self.forget_tree(child);
            }
        }
        if overflow {
            // The watches first, the word after: see the invariants.
            self.pending.clear();
            self.unreached.clear();
            if self.watch_all().is_err() {
                return Flow::Lost;
            }
            (self.sink)(WatchEvent::Overflow);
        }
        self.retry_unreached();
        Flow::Go
    }

    /// One event. `Lost` when it says the root is gone.
    fn handle(
        &mut self,
        wd: i32,
        mask: ReadFlags,
        name: Option<Vec<u8>>,
        cookie: u32,
        moved_from: &mut BTreeMap<u32, (i32, Vec<u8>)>,
    ) -> Flow {
        let is_root = self.nodes.get(&wd).is_some_and(|n| n.parent.is_none());
        if mask.contains(ReadFlags::IGNORED) {
            // The kernel dropped this watch: its folder was removed or
            // its volume unmounted (or this watcher removed the watch
            // itself, and has no row for it any more).
            self.forget_one(wd);
            return if is_root { Flow::Lost } else { Flow::Go };
        }
        if is_root
            && mask.intersects(ReadFlags::DELETE_SELF | ReadFlags::MOVE_SELF | ReadFlags::UNMOUNT)
        {
            // The root itself left: nothing told from here on would be
            // about the folder at the root's path.
            return Flow::Lost;
        }
        let Some(name) = name else { return Flow::Go };
        let Some(folder) = self.path_of(wd) else {
            return Flow::Go;
        };
        if is_root && name == ENGINE_DIR.as_bytes() {
            return Flow::Go;
        }
        self.hint(wd);
        if !mask.contains(ReadFlags::ISDIR) {
            return Flow::Go;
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
        Flow::Go
    }

    /// Watches a folder that appeared, and what it already holds. Its
    /// watch, if it could be watched.
    fn add_tree(&mut self, parent: i32, name: Vec<u8>, rel: &LocalPath) -> Option<i32> {
        let mut seen = BTreeSet::new();
        match self.watch_tree(Some(parent), name, rel.clone(), &mut seen) {
            Ok(wd) => Some(wd),
            Err(why) => {
                self.note_unreached(why, Some(parent), rel);
                self.tell_not_watched(why, rel);
                None
            }
        }
    }

    /// Keeps a folder that was not found at its path to be looked for
    /// again (see the invariants). The time it was first missed stays.
    fn note_unreached(&mut self, why: NotWatched, parent: Option<i32>, rel: &LocalPath) {
        if why != NotWatched::Missing {
            return;
        }
        if let (Some(p), Some(name)) = (parent, rel.0.last()) {
            self.unreached
                .entry((p, name.0.clone()))
                .or_insert_with(Instant::now);
        }
    }

    /// Looks again for the folders not found at their path, under their
    /// parent's path as the events read since have left it. One found is
    /// watched with what it holds and hinted, as a new folder is. One
    /// still missing is kept until `Timing::max_delay` after it was first
    /// missed: by then the rename that hid it has long been told, so it
    /// is gone (its parent was hinted at its event, and the engine reads
    /// that folder). One whose parent's watch went away is dropped: the
    /// folder that held the parent is hinted instead.
    fn retry_unreached(&mut self) {
        if self.unreached.is_empty() {
            return;
        }
        let now = Instant::now();
        for ((parent, name), since) in std::mem::take(&mut self.unreached) {
            if now.saturating_duration_since(since) > self.timing.max_delay {
                continue;
            }
            let Some(folder) = self.path_of(parent) else {
                continue;
            };
            let rel = folder.join(&LocalName(name.clone()));
            match self.add_tree(parent, name.clone(), &rel) {
                Some(w) => self.hint(w),
                None => {
                    if let Some(t) = self.unreached.get_mut(&(parent, name)) {
                        *t = since;
                    }
                }
            }
        }
    }
}

/// The names in an open folder that are, or may be, folders. A volume
/// that does not say an entry's type has every name tried; what is not a
/// folder is refused when it is opened as one.
fn folders_in(dir: &OwnedFd) -> Result<Vec<Vec<u8>>, Errno> {
    let mut out = Vec::new();
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name == b"." || name == b".." {
            continue;
        }
        if matches!(entry.file_type(), FileType::Directory | FileType::Unknown) {
            out.push(name.to_vec());
        }
    }
    Ok(out)
}

/// What the file system tests need of the watcher's inside.
#[cfg(test)]
pub(super) mod tests_support {
    use super::*;

    /// How often `Unwatched` is told when one folder is found unwatchable
    /// twice.
    pub(in crate::linux) fn unwatched_twice(root: &Path) -> usize {
        let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&told);
        let mut state = State {
            root: root.to_path_buf(),
            root_fd: rustix::fs::open(
                root,
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .unwrap(),
            ino: inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).unwrap(),
            nodes: BTreeMap::new(),
            by_name: BTreeMap::new(),
            pending: BTreeMap::new(),
            unreached: BTreeMap::new(),
            limit_told: false,
            unwatched_told: BTreeSet::new(),
            timing: Timing::PLAN,
            sink: Box::new(move |e| log.lock().unwrap().push(e)),
        };
        let path = LocalPath::from_strs(&["closed"]);
        state.tell_not_watched(NotWatched::Failed(Errno::ACCESS), &path);
        state.tell_not_watched(NotWatched::Failed(Errno::NOMEM), &path);
        // Nothing to watch is nothing to tell.
        state.tell_not_watched(NotWatched::Nothing, &LocalPath::from_strs(&["gone"]));
        let told = told.lock().unwrap();
        assert!(
            told.iter()
                .all(|e| *e == WatchEvent::Unwatched(path.clone()))
        );
        told.len()
    }
}
