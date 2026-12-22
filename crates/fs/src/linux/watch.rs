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
//!   kept in step with it by `insert` and `unlink_row`. Only within one
//!   read of the queue may a watch have a row and no entry here: its
//!   folder is told to have left the place, or another to have taken it,
//!   and where it went is still to be read (`Moves`). At the end of the
//!   read such a watch is dropped with everything below it.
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
//! - The tree is changed by events, the disk is looked at after them. The
//!   kernel tells what happened in its order, and by the time an event is
//!   read the disk may be several changes further: a path computed from
//!   the tree in the middle of a read may lead nowhere, or to another
//!   folder that has taken the name. So an event about a folder only
//!   changes the rows and notes the place it names (`places`: the holding
//!   folder's watch and the name); the places are looked at when the queue
//!   is empty and every rename in it is in the rows (`look_at_places`).
//! - A folder is given a watch at a place only while it is in the folder
//!   the place is in: the folder opened is asked for the folder above it
//!   (`..`), which must be the one whose watch the row names (`add`). A
//!   path that has gone stale since is thus never taken for the place, nor
//!   a refusal met on it for a folder that cannot be watched, and the
//!   place is looked at again.
//! - A place where nothing was found, or where something other than its row
//!   says is found, is kept and looked at again, at most once in
//!   `Timing::quiet`. Nothing found for `Timing::max_delay`: the folder is
//!   gone (its parent was hinted at its event). A row that twice does not
//!   agree with the disk: the rows cannot be trusted, and the watcher does
//!   what it does after lost events. Of places that nothing was found at,
//!   `PLACES_KEPT` are kept; more, and the same is done.
//! - What a folder held when its watch was placed may be news to the
//!   engine at any depth (it may have read the folder before the watch was
//!   there), so every folder watched after the start is hinted, not only
//!   the top one of a tree that appeared.
//! - Whatever is missed all the same is put right by `Timing::recheck`,
//!   the interval of the engine's own full scan: the tree is walked as
//!   after lost events, and only what was not watched, or under another
//!   place, is hinted (`recheck`).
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

/// How many places at which nothing was found are kept to be looked at
/// again. A build that makes and removes folders fast leaves few (their
/// removal is told and ends them); with more than this, one walk of the
/// tree costs less than looking for each.
const PLACES_KEPT: usize = 10_000;

/// How long the queue is read without a pause when events come as fast as
/// they are read: a folder made meanwhile gets its watch after this.
const READ_AT_MOST: Duration = Duration::from_millis(500);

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
    /// How often every folder's watch is checked against the disk and put
    /// right (`State::recheck`).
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
        let stop = rustix::event::eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?;
        let stop_rd = stop.try_clone()?;
        let mut state = State::new(root, timing, sink)?;
        state.watch_all().map_err(|e| match e {
            NotWatched::Limit => std::io::Error::other(
                "the system's limit of watched folders is reached (fs.inotify.max_user_watches)",
            ),
            NotWatched::Nothing | NotWatched::Missing | NotWatched::Elsewhere => {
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

/// Which folder one is: its volume (major, minor) and number there. A
/// watched folder keeps its number: the kernel holds it for the watch.
type Identity = (u32, u32, u64);

/// A folder's place: the watch of the folder that holds it, and its name.
type PlaceKey = (i32, Vec<u8>);

/// One watched folder: its parent's watch (none for the root), its name,
/// and which folder it is.
#[derive(Clone)]
struct Node {
    parent: Option<i32>,
    name: Vec<u8>,
    id: Identity,
}

/// A place to look at: an event named a folder there, or a walk did not
/// find the folder it had read the name of.
struct Place {
    /// When it was noted.
    since: Instant,
    /// When it was last looked at; none for one just noted.
    looked: Option<Instant>,
    /// How often its row did not agree with the disk.
    misses: u8,
}

/// What the events of one read of the queue leave open until its end.
#[derive(Default)]
struct Moves {
    /// Folders moved away whose arrival has not been read yet, by cookie:
    /// the watch the place had when the folder left it. Kept as the watch,
    /// never as the place to be asked later: another folder may have
    /// arrived there by then.
    left: BTreeMap<u32, i32>,
    /// Watches whose place a folder that arrived took, by that place. Two
    /// folders exchanged are told as two renames, the first onto the
    /// second's place: the second is still to be told as leaving it.
    displaced: BTreeMap<PlaceKey, i32>,
    /// The places a folder arrived at. A folder told to have left one of
    /// them may be the other half of an exchange, whose first half brought
    /// the one that stands there now.
    arrived: BTreeSet<PlaceKey>,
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
    /// The places to look at when the queue is empty (`look_at_places`).
    places: BTreeMap<PlaceKey, Place>,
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
    /// The path leads to a folder that is not in the folder its row would
    /// name as its parent: the path is stale.
    Elsewhere,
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

/// Which folder an open one is, or, with `name` `..`, the one above it.
fn identity(dir: &OwnedFd, name: &str) -> Result<Identity, Errno> {
    let how = AtFlags::EMPTY_PATH | AtFlags::SYMLINK_NOFOLLOW;
    let st = rustix::fs::statx(dir, name, how, StatxFlags::INO)?;
    Ok((st.stx_dev_major, st.stx_dev_minor, st.stx_ino))
}

impl State {
    /// A watcher of the folder at `root` with nothing watched yet.
    fn new(
        root: &Path,
        timing: Timing,
        sink: Box<dyn FnMut(WatchEvent) + Send>,
    ) -> std::io::Result<State> {
        Ok(State {
            root: root.to_path_buf(),
            root_fd: rustix::fs::open(
                root,
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            )?,
            ino: inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?,
            nodes: BTreeMap::new(),
            by_name: BTreeMap::new(),
            pending: BTreeMap::new(),
            places: BTreeMap::new(),
            limit_told: false,
            unwatched_told: BTreeSet::new(),
            timing,
            sink,
        })
    }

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
        let mut next_recheck = Instant::now() + self.timing.recheck;
        loop {
            let wake = [self.next_due(), self.next_look(), Some(next_recheck)]
                .into_iter()
                .flatten()
                .fold(next_check, Instant::min);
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
            if ino_ready || self.next_look().is_some_and(|t| t <= Instant::now()) {
                flow = self.read_events(&mut buf);
            }
            if flow == Flow::Go && Instant::now() >= next_check {
                next_check = Instant::now() + self.timing.root_check;
                if !self.root_is_there() {
                    flow = Flow::Lost;
                }
            }
            if flow == Flow::Go && Instant::now() >= next_recheck {
                flow = self.recheck();
                next_recheck = Instant::now() + self.timing.recheck;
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

    /// When the next place is to be looked at.
    fn next_look(&self) -> Option<Instant> {
        self.places
            .values()
            .map(|p| p.looked.map_or(p.since, |t| t + self.timing.quiet))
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
    /// The watch whose place it took, if another had it.
    fn insert(&mut self, wd: i32, node: Node) -> Option<i32> {
        self.unlink_row(wd);
        let taken = node
            .parent
            .and_then(|p| self.by_name.insert((p, node.name.clone()), wd));
        self.nodes.insert(wd, node);
        taken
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
            NotWatched::Elsewhere | NotWatched::Failed(_) => self.unwatched(rel),
        }
    }

    /// Adds the watch of one folder, reached beneath the root, and gives
    /// the watch and the folder open for listing. A folder that is not in
    /// the parent's own folder is refused: the path was stale, and a row
    /// made from it would name another folder.
    fn add(
        &mut self,
        parent: Option<i32>,
        name: Vec<u8>,
        rel: &LocalPath,
    ) -> Result<(i32, OwnedFd), NotWatched> {
        let (fd, id) = self.open_in(parent, rel).map_err(|why| match why {
            // Refused on a stale path is no refusal of this folder, and
            // what is no folder there says nothing of it either.
            NotWatched::Failed(_) | NotWatched::Nothing if !self.parent_is_above(parent, rel) => {
                NotWatched::Elsewhere
            }
            why => why,
        })?;
        let through = format!("/proc/self/fd/{}", fd.as_raw_fd());
        match inotify::add_watch(&self.ino, through.as_str(), flags()) {
            Ok(wd) => {
                self.insert(wd, Node { parent, name, id });
                Ok((wd, fd))
            }
            Err(Errno::NOSPC) => Err(NotWatched::Limit),
            Err(e) => Err(NotWatched::Failed(e)),
        }
    }

    /// Opens the folder at `rel` for reading, and says which one it is.
    /// `Elsewhere` when it is not in the folder watched as `parent`.
    fn open_in(
        &self,
        parent: Option<i32>,
        rel: &LocalPath,
    ) -> Result<(OwnedFd, Identity), NotWatched> {
        let names: Vec<&[u8]> = rel.0.iter().map(|n| n.0.as_slice()).collect();
        let fd = resolve::open_dir(&self.root_fd, &names, OFlags::RDONLY)?;
        if let Some(p) = parent {
            let above = identity(&fd, "..").map_err(NotWatched::Failed)?;
            if self.nodes.get(&p).is_none_or(|n| n.id != above) {
                return Err(NotWatched::Elsewhere);
            }
        }
        let id = identity(&fd, "").map_err(NotWatched::Failed)?;
        Ok((fd, id))
    }

    /// Whether the path above `rel` leads to the folder watched as
    /// `parent` (true of the root, which has none above).
    fn parent_is_above(&self, parent: Option<i32>, rel: &LocalPath) -> bool {
        let (Some(p), Some(above)) = (parent, rel.parent()) else {
            return true;
        };
        let known = self.nodes.get(&p).map(|n| n.id);
        self.folder_at(&above).is_ok_and(|id| Some(id) == known)
    }

    /// Which folder is at a path beneath the root now.
    fn folder_at(&self, rel: &LocalPath) -> Result<Identity, NotWatched> {
        let names: Vec<&[u8]> = rel.0.iter().map(|n| n.0.as_slice()).collect();
        let fd = resolve::open_dir(&self.root_fd, &names, OFlags::PATH)?;
        identity(&fd, "").map_err(NotWatched::Failed)
    }

    /// Watches a folder and every folder below it: each is watched first
    /// and listed after, one open folder at a time. Links are not
    /// followed and other mounted file systems are not entered (the
    /// kernel refuses them when a folder is opened). Every folder watched
    /// is added to `seen`. An error when the top folder has no watch; one
    /// below it that has none is looked at again later (`places`), or told
    /// where that cannot help.
    fn watch_tree(
        &mut self,
        parent: Option<i32>,
        name: Vec<u8>,
        rel: LocalPath,
        seen: &mut BTreeSet<i32>,
    ) -> Result<(), NotWatched> {
        let mut top = true;
        let mut stack = vec![(parent, name, rel)];
        while let Some((parent, name, rel)) = stack.pop() {
            let (wd, fd) = match self.add(parent, name.clone(), &rel) {
                Ok(found) => found,
                Err(why) if top => return Err(why),
                Err(why) => {
                    match (why, parent) {
                        // Listed as a folder and not one now, or a mount
                        // point: nothing of the root's is there. (On a
                        // stale path it is `Elsewhere`: `add`.)
                        (NotWatched::Nothing, _) => {}
                        (NotWatched::Limit | NotWatched::Failed(_), _) | (_, None) => {
                            self.tell_not_watched(why, &rel);
                        }
                        (_, Some(_)) if self.places.len() >= PLACES_KEPT => self.unwatched(&rel),
                        (_, Some(p)) => self.note_place(p, name),
                    }
                    continue;
                }
            };
            top = false;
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
        Ok(())
    }

    /// Reads and handles the queued events, and looks at the places they
    /// leave to be looked at. `Lost` when the watcher cannot go on.
    ///
    /// The queue is read to its end, unless events come faster than they
    /// are read for `READ_AT_MOST`: the folders made meanwhile are then
    /// watched before the rest is read. The end of a buffer is the only
    /// place to stop (what is in it is read from the kernel already). A
    /// folder told to have left has one more buffer to be told to arrive
    /// in: the kernel tells the two together, so one not told by then went
    /// out of the root, and must not keep this read from ending.
    fn read_events(&mut self, buf: &mut [MaybeUninit<u8>]) -> Flow {
        let mut moves = Moves::default();
        let mut overflow = false;
        let mut lost = false;
        let mut to_the_end = false;
        let mut waited = false;
        let begun = Instant::now();
        {
            let Ok(ino) = self.ino.try_clone() else {
                return Flow::Lost;
            };
            let mut reader = inotify::Reader::new(&ino, buf);
            loop {
                if reader.is_buffer_empty() && begun.elapsed() > READ_AT_MOST {
                    if waited || moves.left.is_empty() {
                        break;
                    }
                    waited = true;
                }
                let ev = match reader.next() {
                    Ok(ev) => ev,
                    Err(Errno::INTR) => continue,
                    // The queue is read to its end.
                    Err(Errno::AGAIN) => {
                        to_the_end = true;
                        break;
                    }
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
                if self.handle(wd, mask, name, cookie, &mut moves) == Flow::Lost {
                    lost = true;
                }
            }
        }
        if lost {
            return Flow::Lost;
        }
        // Folders moved out of the tree: their watches would report under
        // a path that is no longer the root's. And those whose place
        // another folder took without their being told to leave it: a
        // rename replaced them, empty as they were.
        let left = moves.left.into_values();
        for wd in left.chain(moves.displaced.into_values()) {
            if self.nodes.contains_key(&wd) {
                self.forget_tree(wd);
            }
        }
        if overflow || !self.look_at_places(to_the_end) {
            return self.start_over();
        }
        Flow::Go
    }

    /// What is done when the rows cannot be trusted: events were lost, or
    /// a row does not agree with the disk. The watches first, the word
    /// after: see the invariants.
    fn start_over(&mut self) -> Flow {
        self.pending.clear();
        self.places.clear();
        if self.watch_all().is_err() {
            return Flow::Lost;
        }
        (self.sink)(WatchEvent::Overflow);
        Flow::Go
    }

    /// Checks every watch against the disk, and puts right what is wrong:
    /// the net under everything above, run as often as the engine scans
    /// everything (`Timing::recheck`). The tree is walked as after lost
    /// events, but no event was lost: only a folder that had no watch, or
    /// a row at another place, is hinted, and where a row led to nothing,
    /// the folder that held it. (An event read afterwards about a change
    /// the walk already saw moves a row at most until its place is looked
    /// at.)
    fn recheck(&mut self) -> Flow {
        let before = self.nodes.clone();
        if self.watch_all().is_err() {
            return Flow::Lost;
        }
        let place = |n: &Node| (n.parent, n.name.clone());
        let mut hints: BTreeSet<i32> = self
            .nodes
            .iter()
            .filter(|(wd, n)| before.get(wd).map(place) != Some(place(n)))
            .map(|(wd, _)| *wd)
            .collect();
        for (wd, n) in &before {
            if let Some(p) = n.parent
                && !self.nodes.contains_key(wd)
                && self.nodes.contains_key(&p)
            {
                hints.insert(p);
            }
        }
        for wd in hints {
            self.hint(wd);
        }
        Flow::Go
    }

    /// One event. `Lost` when it says the root is gone.
    fn handle(
        &mut self,
        wd: i32,
        mask: ReadFlags,
        name: Option<Vec<u8>>,
        cookie: u32,
        moves: &mut Moves,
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
        if self.path_of(wd).is_none() {
            return Flow::Go;
        }
        if is_root && name == ENGINE_DIR.as_bytes() {
            return Flow::Go;
        }
        self.hint(wd);
        if !mask.contains(ReadFlags::ISDIR) {
            return Flow::Go;
        }
        let place = (wd, name);
        if mask.contains(ReadFlags::MOVED_FROM) {
            // Nothing is to be looked for where a folder left, unless
            // another arrived there in this read: after an exchange that
            // one stands there still, and where it had no watch yet the
            // note is all that leads to it. (Told apart from a folder that
            // arrived and went on, which costs a few looks at nothing, the
            // two cannot be.) The row of the one that left keeps its place
            // until its arrival is read, but the place no longer leads to
            // it.
            if moves.arrived.contains(&place) {
                self.note_place(place.0, place.1.clone());
            } else {
                self.places.remove(&place);
            }
            let here = self.by_name.remove(&place);
            let displaced = moves.displaced.remove(&place);
            if let Some(d) = displaced.filter(|d| self.nodes.contains_key(d)) {
                // The place was taken by the first half of an exchange,
                // and this is the second: the folder leaving is the one
                // that had the place, the one that took it stays.
                if let Some(h) = here {
                    self.by_name.insert(place, h);
                }
                moves.left.insert(cookie, d);
            } else if let Some(h) = here {
                moves.left.insert(cookie, h);
            }
        } else if mask.contains(ReadFlags::MOVED_TO) {
            // A folder moved inside the tree: its watches stay, under the
            // new parent and name. One that had no watch is found when the
            // place is looked at.
            if let Some(moved) = moves.left.remove(&cookie)
                && let Some(id) = self.nodes.get(&moved).map(|n| n.id)
            {
                let node = Node {
                    parent: Some(wd),
                    name: place.1.clone(),
                    id,
                };
                if let Some(taken) = self.insert(moved, node) {
                    moves.displaced.insert(place.clone(), taken);
                }
                self.hint(moved);
            } else if let Some(taken) = self.by_name.remove(&place) {
                moves.displaced.insert(place.clone(), taken);
            }
            moves.arrived.insert(place.clone());
            self.note_place(place.0, place.1);
        } else if mask.contains(ReadFlags::CREATE) {
            self.note_place(place.0, place.1);
        } else if mask.contains(ReadFlags::DELETE) {
            // The folder is empty and gone. Its watch ends with it, but
            // not before everyone has closed it, and by then another may
            // stand at its place.
            self.places.remove(&place);
            if let Some(&gone) = self.by_name.get(&place) {
                self.forget_one(gone);
                let _ = inotify::remove_watch(&self.ino, gone);
            }
        }
        Flow::Go
    }

    /// Notes a place to be looked at when the queue is empty. One noted
    /// already starts anew: something else happened there.
    fn note_place(&mut self, parent: i32, name: Vec<u8>) {
        self.places.insert(
            (parent, name),
            Place {
                since: Instant::now(),
                looked: None,
                misses: 0,
            },
        );
    }

    /// Looks at the places that are due: whether the folder at each is
    /// watched as that place. A folder without a watch is watched, with
    /// what it holds, and every folder watched so is hinted. `to_the_end`:
    /// the queue was read to its end, so the rows are as new as the disk;
    /// otherwise nothing is concluded from what is not found.
    ///
    /// False when the rows cannot be trusted (see the invariants).
    fn look_at_places(&mut self, to_the_end: bool) -> bool {
        let now = Instant::now();
        let due: Vec<PlaceKey> = self
            .places
            .iter()
            .filter(|(_, p)| p.looked.is_none_or(|t| t + self.timing.quiet <= now))
            .map(|(k, _)| k.clone())
            .collect();
        let mut trusted = true;
        for key in due {
            let Some(place) = self.places.remove(&key) else {
                continue;
            };
            // The folder that held it lost its watch: the one that held
            // that folder is hinted.
            let Some(folder) = self.path_of(key.0) else {
                continue;
            };
            let rel = folder.join(&LocalName(key.1.clone()));
            let row = self
                .by_name
                .get(&key)
                .and_then(|wd| self.nodes.get(wd))
                .map(|n| n.id);
            let mut misses = place.misses;
            if let Some(known) = row {
                let agrees = match self.folder_at(&rel) {
                    Ok(found) => found == known,
                    // The way there is refused: nothing says the row is
                    // wrong.
                    Err(NotWatched::Failed(_)) => true,
                    Err(_) => false,
                };
                if agrees {
                    continue;
                }
                if to_the_end {
                    misses += 1;
                    trusted &= misses < 2;
                }
            } else {
                let mut seen = BTreeSet::new();
                match self.watch_tree(Some(key.0), key.1.clone(), rel.clone(), &mut seen) {
                    Ok(()) => {
                        for wd in seen {
                            self.hint(wd);
                        }
                        continue;
                    }
                    Err(why) => {
                        let age = now.saturating_duration_since(place.since);
                        let refused = matches!(why, NotWatched::Limit | NotWatched::Failed(_));
                        if refused || (to_the_end && age > self.timing.max_delay) {
                            self.tell_not_watched(why, &rel);
                            continue;
                        }
                    }
                }
            }
            let kept = Place {
                looked: Some(now),
                misses,
                ..place
            };
            self.places.insert(key, kept);
        }
        trusted && self.places.len() <= PLACES_KEPT
    }
}

impl From<Errno> for NotWatched {
    /// Why a folder could not be opened beneath the root.
    fn from(e: Errno) -> NotWatched {
        match e {
            Errno::NOENT => NotWatched::Missing,
            Errno::NOTDIR | Errno::LOOP | Errno::XDEV => NotWatched::Nothing,
            e => NotWatched::Failed(e),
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
        let mut state = State::new(
            root,
            Timing::PLAN,
            Box::new(move |e| log.lock().unwrap().push(e)),
        )
        .unwrap();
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

/// The watcher's state driven by hand, without its thread: what the disk
/// did is read when the test says so.
#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    type Told = Arc<Mutex<Vec<WatchEvent>>>;

    /// A state watching `root`, and what it tells. Every hint and every
    /// second look is due at once.
    fn watching(root: &Path, max_delay: Duration) -> (State, Told) {
        let told = Told::default();
        let log = Arc::clone(&told);
        let timing = Timing {
            quiet: Duration::ZERO,
            max_delay,
            ..Timing::PLAN
        };
        let sink = Box::new(move |e| log.lock().unwrap().push(e));
        let mut state = State::new(root, timing, sink).unwrap();
        state.watch_all().unwrap();
        (state, told)
    }

    /// Reads the queue, looks at the places, and gives what was told.
    fn read(state: &mut State, told: &Told) -> Vec<WatchEvent> {
        let mut buf = vec![MaybeUninit::<u8>::uninit(); 64 * 1024];
        assert_eq!(state.read_events(&mut buf), Flow::Go);
        state.tell_due();
        std::mem::take(&mut *told.lock().unwrap())
    }

    /// The watch at a path, by the rows.
    fn watch_at(state: &State, path: &[&str]) -> Option<i32> {
        let want = LocalPath::from_strs(path);
        let mut all = state.nodes.keys().copied();
        all.find(|wd| state.path_of(*wd).as_ref() == Some(&want))
    }

    /// A place noted long ago is still looked at before it is given up:
    /// the thread may have been busy for all that time.
    #[test]
    fn an_old_place_is_looked_at_before_it_is_given_up() {
        let d = tempfile::tempdir().unwrap();
        let (mut state, told) = watching(d.path(), Duration::ZERO);
        std::fs::create_dir(d.path().join("late")).unwrap();
        let root = watch_at(&state, &[]).unwrap();
        state.note_place(root, b"late".to_vec());
        state.note_place(root, b"never".to_vec());
        std::thread::sleep(Duration::from_millis(5));
        read(&mut state, &told);
        assert!(watch_at(&state, &["late"]).is_some());
        assert!(state.places.is_empty(), "looked at and not there: given up");
    }

    /// A path from before a rename not read yet leads to another folder,
    /// one that may not be entered at that: the place takes neither that
    /// folder's watch nor its refusal, and is right once the rename is
    /// read.
    #[test]
    fn a_stale_path_gives_no_watch_and_no_refusal() {
        use std::os::unix::fs::PermissionsExt;
        for closed in [false, true] {
            let d = tempfile::tempdir().unwrap();
            let at = |p: &str| d.path().join(p);
            std::fs::create_dir_all(at("live/b")).unwrap();
            std::fs::create_dir_all(at("staging/b/new")).unwrap();
            let (mut state, told) = watching(d.path(), Duration::from_secs(60));
            let b = watch_at(&state, &["live", "b"]).unwrap();
            let theirs = watch_at(&state, &["staging", "b", "new"]);
            std::fs::create_dir(at("live/b/new")).unwrap();
            std::fs::rename(at("live"), at("old")).unwrap();
            std::fs::rename(at("staging"), at("live")).unwrap();
            let mode = |m| std::fs::Permissions::from_mode(m);
            if closed {
                std::fs::set_permissions(at("live/b"), mode(0o000)).unwrap();
            }
            // Looked at with the queue unread.
            state.note_place(b, b"new".to_vec());
            assert!(state.look_at_places(true));
            assert!(told.lock().unwrap().is_empty());
            assert_eq!(watch_at(&state, &["staging", "b", "new"]), theirs);
            assert_eq!(state.places.len(), 1);
            let told = read(&mut state, &told);
            std::fs::set_permissions(at("live/b"), mode(0o700)).unwrap();
            assert!(
                told.iter().all(|e| matches!(e, WatchEvent::Folder(_))),
                "{told:?}"
            );
            assert_eq!(watch_at(&state, &["live", "b", "new"]), theirs);
            assert!(watch_at(&state, &["old", "b", "new"]).is_some());
            assert!(state.places.is_empty());
        }
    }

    /// What is not a folder on a stale path is no answer about the folder
    /// looked for: inside a walk it would otherwise be passed over with no
    /// place noted.
    #[test]
    fn what_is_no_folder_on_a_stale_path_is_looked_at_again() {
        let d = tempfile::tempdir().unwrap();
        let at = |p: &str| d.path().join(p);
        std::fs::create_dir_all(at("live/b/new")).unwrap();
        std::fs::create_dir_all(at("other/b")).unwrap();
        let (mut state, _told) = watching(d.path(), Duration::from_secs(60));
        let b = watch_at(&state, &["live", "b"]);
        std::fs::rename(at("live"), at("old")).unwrap();
        std::fs::rename(at("other"), at("live")).unwrap();
        std::fs::write(at("live/b/new"), b"a file").unwrap();
        let rel = LocalPath::from_strs(&["live", "b", "new"]);
        let refused = state.add(b, b"new".to_vec(), &rel).err();
        assert_eq!(refused, Some(NotWatched::Elsewhere));
        // On the present path it is what it says: a link is no folder.
        std::os::unix::fs::symlink("b", at("old/link")).unwrap();
        let root = watch_at(&state, &[]);
        std::fs::write(at("plain"), b"x").unwrap();
        let plain = LocalPath::from_strs(&["plain"]);
        let found = state.add(root, b"plain".to_vec(), &plain).err();
        assert_eq!(found, Some(NotWatched::Nothing));
    }

    /// A folder told as removed or moved away is not looked for.
    #[test]
    fn folders_that_went_leave_no_place_to_look_at() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("root");
        std::fs::create_dir(&root).unwrap();
        let (mut state, told) = watching(&root, Duration::from_secs(60));
        for i in 0..50 {
            std::fs::create_dir(root.join(format!("gone{i}"))).unwrap();
            std::fs::remove_dir(root.join(format!("gone{i}"))).unwrap();
        }
        std::fs::create_dir(root.join("left")).unwrap();
        std::fs::rename(root.join("left"), d.path().join("out")).unwrap();
        read(&mut state, &told);
        assert!(state.places.is_empty());
        assert_eq!(state.nodes.len(), 1);
    }

    /// More places with nothing at them than are kept: the tree is walked
    /// once instead, and everything scanned.
    #[test]
    fn too_many_places_end_in_one_walk() {
        let d = tempfile::tempdir().unwrap();
        let (mut state, told) = watching(d.path(), Duration::from_secs(60));
        let root = watch_at(&state, &[]).unwrap();
        for i in 0..PLACES_KEPT {
            state.note_place(root, format!("n{i}").into_bytes());
        }
        assert_eq!(read(&mut state, &told), vec![]);
        assert_eq!(state.places.len(), PLACES_KEPT);
        state.note_place(root, b"one more".to_vec());
        assert_eq!(read(&mut state, &told), vec![WatchEvent::Overflow]);
        assert!(state.places.is_empty());
    }

    /// A row that does not agree with the disk, twice: everything is
    /// watched afresh and `Overflow` told.
    #[test]
    fn a_row_that_stays_wrong_ends_in_a_walk() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("a")).unwrap();
        std::fs::create_dir_all(d.path().join("b")).unwrap();
        let (mut state, told) = watching(d.path(), Duration::from_secs(60));
        let root = watch_at(&state, &[]).unwrap();
        let (a, b) = (watch_at(&state, &["a"]), watch_at(&state, &["b"]));
        // `b`'s row says it is at `a`, whose folder has none.
        state.unlink_row(a.unwrap());
        let mut node = state.nodes[&b.unwrap()].clone();
        node.name = b"a".to_vec();
        state.insert(b.unwrap(), node);
        state.note_place(root, b"a".to_vec());
        assert_eq!(read(&mut state, &told), vec![], "once may be a race");
        assert_eq!(read(&mut state, &told), vec![WatchEvent::Overflow]);
        assert_eq!(watch_at(&state, &["a"]), a);
        assert_eq!(watch_at(&state, &["b"]), b);
    }

    /// The regular check finds a folder that lost its watch, with what is
    /// below it, and hints those and nothing else.
    #[test]
    fn the_regular_check_puts_a_lost_watch_right() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("lost/below")).unwrap();
        std::fs::create_dir_all(d.path().join("kept")).unwrap();
        let (mut state, told) = watching(d.path(), Duration::from_secs(60));
        state.forget_tree(watch_at(&state, &["lost"]).unwrap());
        std::fs::write(d.path().join("lost/below/f"), b"x").unwrap();
        assert_eq!(read(&mut state, &told), vec![], "nobody hears it");
        assert_eq!(state.recheck(), Flow::Go);
        let folder = |p: &[&str]| WatchEvent::Folder(LocalPath::from_strs(p));
        let mut hinted = read(&mut state, &told);
        hinted.sort_by_key(|e| format!("{e:?}").len());
        assert_eq!(hinted, vec![folder(&["lost"]), folder(&["lost", "below"])]);
        std::fs::write(d.path().join("lost/below/g"), b"x").unwrap();
        assert_eq!(read(&mut state, &told), vec![folder(&["lost", "below"])]);
        assert_eq!(state.recheck(), Flow::Go);
        assert_eq!(read(&mut state, &told), vec![], "nothing was wrong");
    }
}
