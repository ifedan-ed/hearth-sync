//! The simulated disk: the engine's `Fs` over an in-memory volume.
//!
//! What it models, and why:
//!
//! - Names by the volume's rules (`volume`): case, Unicode forms, stored
//!   forms, refused names.
//! - File ids: every item has a number that stays with it across renames;
//!   on ext4 a freed number is given again to the next new item (inode
//!   reuse), so an engine that trusts a file id alone is caught
//!   (docs/sync.md 3.4).
//! - Durability as a journal would give it: every change goes to `log`
//!   until a flush (`sync_file`, `sync_dir`) commits the journal (every
//!   change of names so far) and the flushed file's data. A power cut
//!   keeps a random prefix of the uncommitted name changes and, per file,
//!   a random prefix of its uncommitted writes, the last one possibly torn
//!   in the middle. Unflushed renames and data are lost or kept at random,
//!   which is how a rename that reaches the disk before its file's bytes
//!   leaves an empty or half file at the new name ("torn rename").
//! - A process killed (not a power cut) keeps everything: the operating
//!   system had it.
//! - Faults, each at a numbered call: the process dies at the n-th call;
//!   the disk is full from the n-th write; permission denied below a path;
//!   a file in use by another program; a read returning other bytes than
//!   were written; the root missing or replaced by an empty folder.
//! - Contract checks of its own: the engine may remove only its temp files
//!   and holding-area entries (`Fs::remove_temp`, `Fs::remove_held`); a
//!   call outside those places is recorded as a breach (I1).
//!
//! People change the disk through `person_*` methods, which are durable at
//! once (a person's program flushes what it saves; "saved" in I1 means at
//! rest) and never count as the engine's calls.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hearth_sync_core::Clock;
use hearth_sync_core::fs::{DirEntry, EntryKind, Fs, FsError, FsResult, Meta};
use hearth_sync_core::guarantees::DiskFile;
use hearth_sync_core::ids::{FileId, Hash};
use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath, TEMP_SUFFIX};

use crate::clock::SimClock;
use crate::rng::SimRng;
use crate::volume::VolumeKind;

/// What an inode holds.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Body {
    /// File bytes.
    File(Vec<u8>),
    /// A folder: comparison key -> (stored name, inode).
    Dir(BTreeMap<Vec<u8>, (Vec<u8>, u64)>),
    /// A symbolic link and its target.
    Link(String),
}

/// One item on the volume.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Inode {
    body: Body,
    mtime_ns: i64,
    ctime_ns: i64,
    exec: bool,
}

/// A whole volume's state at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Volume {
    inodes: BTreeMap<u64, Inode>,
    root: u64,
}

/// A change of names or metadata (committed with the journal).
#[derive(Clone, Debug)]
enum MetaOp {
    /// A new item under a name.
    Link {
        dir: u64,
        key: Vec<u8>,
        name: Vec<u8>,
        ino: u64,
        init: Inode,
    },
    /// A rename (the target name was free, or held this same item).
    Rename {
        from_dir: u64,
        from_key: Vec<u8>,
        to_dir: u64,
        to_key: Vec<u8>,
        to_name: Vec<u8>,
    },
    /// Two names swap their items.
    Exchange {
        a_dir: u64,
        a_key: Vec<u8>,
        b_dir: u64,
        b_key: Vec<u8>,
    },
    /// A name removed (its item freed).
    Unlink { dir: u64, key: Vec<u8> },
    /// Times and the execute bit (`ctime_ns`: the system's time of the
    /// change).
    SetMeta {
        ino: u64,
        mtime_ns: i64,
        ctime_ns: i64,
        exec: bool,
    },
}

/// A change of one file's bytes (committed with that file's flush).
#[derive(Clone, Debug)]
enum DataOp {
    /// `ctime_ns` is the system's time of the change: unlike the
    /// modification time, no program can set it.
    Write {
        offset: u64,
        bytes: Vec<u8>,
        mtime_ns: i64,
        ctime_ns: i64,
    },
    Truncate {
        len: u64,
        mtime_ns: i64,
        ctime_ns: i64,
    },
}

/// One entry of the not-yet-durable log.
#[derive(Clone, Debug)]
enum LogOp {
    Meta(MetaOp),
    Data { ino: u64, op: DataOp },
}

/// What an engine call does to the volume (which faults apply to it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    /// Reads only.
    Read,
    /// Changes names or metadata: needs no new space.
    Change,
    /// Makes something or writes bytes: needs space.
    Grow,
}

/// Whether the sync root is there (docs/sync.md 3.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootState {
    /// There, as the engine left it.
    Present,
    /// Gone: unplugged, unmounted.
    Missing,
    /// An empty folder without the root marker in its place.
    Replaced,
}

/// Faults armed on a disk. Positions count the engine's calls from the
/// moment the fault was armed.
#[derive(Clone, Debug, Default)]
pub struct DiskFaults {
    /// The process dies at this call (and every later call of the same
    /// step fails as if it never happened).
    pub kill_at: Option<u64>,
    /// The disk is full from this write on, until cleared.
    pub full_at: Option<u64>,
    /// The disk is full now.
    pub full: bool,
    /// Reading this read (by number) returns altered bytes.
    pub bitrot_at: Option<u64>,
    /// Paths (as key components) below which every call is refused.
    pub denied: BTreeSet<Vec<Vec<u8>>>,
    /// Paths (as key components) another program holds open (Windows).
    pub in_use: BTreeSet<Vec<Vec<u8>>>,
}

/// The simulated disk of one device.
pub struct SimDisk {
    kind: VolumeKind,
    volume_id: u64,
    cur: Volume,
    durable: Volume,
    log: Vec<LogOp>,
    free_inos: BTreeSet<u64>,
    next_ino: u64,
    root_state: RootState,
    /// The volume while the root is replaced or missing.
    stashed: Option<(Volume, Volume, Vec<LogOp>)>,
    clock: Rc<SimClock>,
    /// The faults armed now.
    pub faults: DiskFaults,
    calls: u64,
    writes: u64,
    reads: u64,
    dead: Rc<Cell<bool>>,
    breaches: Vec<String>,
    /// Bytes the volume offers in all.
    pub capacity: u64,
}

const KILLED: &str = "process killed (simulated)";

impl SimDisk {
    /// An empty sync root on a volume of a kind. `dead` is the device's
    /// process-death flag: once set, every call fails until the runner
    /// starts a new engine.
    pub fn new(
        kind: VolumeKind,
        volume_id: u64,
        clock: Rc<SimClock>,
        dead: Rc<Cell<bool>>,
    ) -> SimDisk {
        let now = clock.now_ns();
        let mut inodes = BTreeMap::new();
        inodes.insert(
            1,
            Inode {
                body: Body::Dir(BTreeMap::new()),
                mtime_ns: now,
                ctime_ns: now,
                exec: false,
            },
        );
        let v = Volume { inodes, root: 1 };
        SimDisk {
            kind,
            volume_id,
            cur: v.clone(),
            durable: v,
            log: Vec::new(),
            free_inos: BTreeSet::new(),
            next_ino: 2,
            root_state: RootState::Present,
            stashed: None,
            clock,
            faults: DiskFaults::default(),
            calls: 0,
            writes: 0,
            reads: 0,
            dead,
            breaches: Vec::new(),
            capacity: 1 << 40,
        }
    }

    /// The volume's kind.
    pub fn kind(&self) -> VolumeKind {
        self.kind
    }

    /// The root's state.
    pub fn root_state(&self) -> RootState {
        self.root_state
    }

    /// The engine's calls so far (fault positions count these).
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// Writes so far.
    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// Reads so far.
    pub fn reads(&self) -> u64 {
        self.reads
    }

    /// Calls the engine made outside what `Fs` allows it (each one a lost
    /// guarantee: I1).
    pub fn take_breaches(&mut self) -> Vec<String> {
        std::mem::take(&mut self.breaches)
    }

    // ----- faults of the whole volume ---------------------------------

    /// The root disappears (unplugged, unmounted).
    pub fn root_vanish(&mut self) {
        if self.root_state == RootState::Present {
            self.stash();
        }
        self.root_state = RootState::Missing;
    }

    /// An empty folder without the marker takes the root's place.
    pub fn root_replace(&mut self) {
        if self.root_state == RootState::Present {
            self.stash();
        }
        self.root_state = RootState::Replaced;
    }

    /// The root comes back as it was.
    pub fn root_back(&mut self) {
        if let Some((cur, durable, log)) = self.stashed.take() {
            self.cur = cur;
            self.durable = durable;
            self.log = log;
        }
        self.root_state = RootState::Present;
    }

    fn stash(&mut self) {
        let now = self.clock.now_ns();
        let mut inodes = BTreeMap::new();
        inodes.insert(
            self.cur.root,
            Inode {
                body: Body::Dir(BTreeMap::new()),
                mtime_ns: now,
                ctime_ns: now,
                exec: false,
            },
        );
        let empty = Volume {
            inodes,
            root: self.cur.root,
        };
        let cur = std::mem::replace(&mut self.cur, empty.clone());
        let durable = std::mem::replace(&mut self.durable, empty);
        let log = std::mem::take(&mut self.log);
        self.stashed = Some((cur, durable, log));
    }

    /// A power cut: what was not flushed is kept or lost at random, as the
    /// module comment says. Returns a line for the run's log.
    pub fn power_cut(&mut self, rng: &mut SimRng) -> String {
        let metas = self
            .log
            .iter()
            .filter(|o| matches!(o, LogOp::Meta(_)))
            .count() as u64;
        let keep_meta = rng.range(0, metas);
        // Per file: how many of its pending writes survive, and whether the
        // first lost one is torn halfway.
        let mut data_count: BTreeMap<u64, u64> = BTreeMap::new();
        for o in &self.log {
            if let LogOp::Data { ino, .. } = o {
                *data_count.entry(*ino).or_default() += 1;
            }
        }
        let keep_data: BTreeMap<u64, (u64, bool)> = data_count
            .iter()
            .map(|(ino, n)| (*ino, (rng.range(0, *n), rng.chance(30))))
            .collect();
        let mut v = self.durable.clone();
        let mut seen_meta = 0;
        let mut seen_data: BTreeMap<u64, u64> = BTreeMap::new();
        let mut kept = (0, 0, 0);
        for o in std::mem::take(&mut self.log) {
            match o {
                LogOp::Meta(m) => {
                    if seen_meta < keep_meta {
                        apply_meta(&mut v, &m);
                        kept.0 += 1;
                    }
                    seen_meta += 1;
                }
                LogOp::Data { ino, op } => {
                    let i = seen_data.entry(ino).or_default();
                    let (keep, torn) = keep_data.get(&ino).copied().unwrap_or((0, false));
                    if *i < keep {
                        apply_data(&mut v, ino, &op);
                        kept.1 += 1;
                    } else if *i == keep && torn {
                        apply_data(&mut v, ino, &tear(&op, rng));
                        kept.2 += 1;
                    }
                    *i += 1;
                }
            }
        }
        // Items no name reaches any more are gone (their numbers free).
        gc(&mut v);
        if self.kind == VolumeKind::Ext4 {
            self.free_inos = (2..self.next_ino)
                .filter(|i| !v.inodes.contains_key(i))
                .collect();
        }
        self.cur = v.clone();
        self.durable = v;
        format!(
            "power cut: kept {} of {metas} name changes, {} writes whole, {} torn",
            kept.0, kept.1, kept.2
        )
    }

    // ----- what the checkers read --------------------------------------

    /// Every file on the volume now, the engine's own included, for the
    /// guarantee functions (I2, I4, I5).
    pub fn files(&self) -> Vec<DiskFile> {
        let mut out = Vec::new();
        self.walk(self.cur.root, &LocalPath::root(), &mut |p, ino, node| {
            if let Body::File(b) = &node.body {
                out.push(DiskFile {
                    path: p.clone(),
                    hash: Hash::of(b),
                    file_id: FileId {
                        volume: self.volume_id,
                        id: u128::from(ino),
                    },
                    size: b.len() as u64,
                    mtime_ns: node.mtime_ns,
                });
            }
        });
        out
    }

    /// Every folder on the volume now (paths), the engine's own included.
    pub fn folders(&self) -> Vec<LocalPath> {
        let mut out = Vec::new();
        self.walk(self.cur.root, &LocalPath::root(), &mut |p, _, node| {
            if matches!(node.body, Body::Dir(_)) && !p.0.is_empty() {
                out.push(p.clone());
            }
        });
        out
    }

    /// The bytes of a file at a path, if one is there.
    pub fn content(&self, path: &LocalPath) -> Option<Vec<u8>> {
        let ino = self.lookup(path)?;
        match &self.cur.inodes.get(&ino)?.body {
            Body::File(b) => Some(b.clone()),
            _ => None,
        }
    }

    /// The change time of the item at a path (what the system's own clock
    /// said when it last changed).
    pub fn ctime(&self, path: &LocalPath) -> Option<i64> {
        let ino = self.lookup(path)?;
        self.cur.inodes.get(&ino).map(|n| n.ctime_ns)
    }

    /// Whether a folder is at a path.
    pub fn is_folder(&self, path: &LocalPath) -> bool {
        self.lookup(path)
            .and_then(|i| self.cur.inodes.get(&i))
            .is_some_and(|n| matches!(n.body, Body::Dir(_)))
    }

    /// Whether anything is at a path (as the volume compares names).
    pub fn exists(&self, path: &LocalPath) -> bool {
        self.lookup(path).is_some()
    }

    /// The name stored on disk for each component of a path that exists.
    pub fn stored_path(&self, path: &LocalPath) -> Option<LocalPath> {
        let mut cur = self.cur.root;
        let mut out = LocalPath::root();
        for c in &path.0 {
            let Body::Dir(d) = &self.cur.inodes.get(&cur)?.body else {
                return None;
            };
            let (name, ino) = d.get(&self.kind.key(&c.0))?;
            out = out.join(&LocalName(name.clone()));
            cur = *ino;
        }
        Some(out)
    }

    fn walk(&self, ino: u64, path: &LocalPath, f: &mut dyn FnMut(&LocalPath, u64, &Inode)) {
        let Some(node) = self.cur.inodes.get(&ino) else {
            return;
        };
        f(path, ino, node);
        if let Body::Dir(d) = &node.body {
            for (name, child) in d.values() {
                self.walk(*child, &path.join(&LocalName(name.clone())), f);
            }
        }
    }

    fn lookup(&self, path: &LocalPath) -> Option<u64> {
        let mut cur = self.cur.root;
        for c in &path.0 {
            let Body::Dir(d) = &self.cur.inodes.get(&cur)?.body else {
                return None;
            };
            cur = d.get(&self.kind.key(&c.0))?.1;
        }
        Some(cur)
    }

    // ----- people ------------------------------------------------------

    /// A person writes a whole file (new or replacing in place), with a
    /// modification time of the device's clock plus `mtime_shift_ns`.
    /// Durable at once. Fails when the parent folder is missing or the
    /// volume cannot hold the name.
    pub fn person_write(
        &mut self,
        path: &LocalPath,
        bytes: &[u8],
        mtime_shift_ns: i64,
    ) -> FsResult<()> {
        self.person_check()?;
        let mtime = self.clock.now_ns().saturating_add(mtime_shift_ns);
        if self.lookup(path).is_none() {
            self.do_create(path, Body::File(Vec::new()))?;
        }
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        if !matches!(
            self.cur.inodes.get(&ino).map(|n| &n.body),
            Some(Body::File(_))
        ) {
            return Err(FsError::Exists);
        }
        self.push(LogOp::Data {
            ino,
            op: DataOp::Truncate {
                len: 0,
                mtime_ns: mtime,
                ctime_ns: self.clock.now_ns(),
            },
        });
        self.push(LogOp::Data {
            ino,
            op: DataOp::Write {
                offset: 0,
                bytes: bytes.to_vec(),
                mtime_ns: mtime,
                ctime_ns: self.clock.now_ns(),
            },
        });
        self.commit_all();
        Ok(())
    }

    /// A person's program sets a file's modification time, content
    /// unchanged.
    pub fn person_set_mtime(&mut self, path: &LocalPath, mtime_ns: i64) -> FsResult<()> {
        self.person_check()?;
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        let exec = self.cur.inodes.get(&ino).is_some_and(|n| n.exec);
        let ctime_ns = self.clock.now_ns();
        self.push(LogOp::Meta(MetaOp::SetMeta {
            ino,
            mtime_ns,
            ctime_ns,
            exec,
        }));
        self.commit_all();
        Ok(())
    }

    /// A person makes a folder.
    pub fn person_mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.person_check()?;
        if self.lookup(path).is_some() {
            return Err(FsError::Exists);
        }
        self.do_create(path, Body::Dir(BTreeMap::new()))?;
        self.commit_all();
        Ok(())
    }

    /// A person makes a symbolic link.
    pub fn person_symlink(&mut self, path: &LocalPath, target: &str) -> FsResult<()> {
        self.person_check()?;
        if self.lookup(path).is_some() {
            return Err(FsError::Exists);
        }
        self.do_create(path, Body::Link(target.to_owned()))?;
        self.commit_all();
        Ok(())
    }

    /// A person renames or moves (refused when the target name is taken
    /// by another item; a case-only rename of one item is allowed).
    pub fn person_rename(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        self.person_check()?;
        let r = self.do_rename(from, to);
        self.commit_all();
        r
    }

    /// A person deletes a file or a folder with all it holds.
    pub fn person_delete(&mut self, path: &LocalPath) -> FsResult<()> {
        self.person_check()?;
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        if ino == self.cur.root {
            return Err(FsError::PermissionDenied);
        }
        // Children first, as `rm -r` does.
        if let Some(Body::Dir(d)) = self.cur.inodes.get(&ino).map(|n| n.body.clone()) {
            for (name, _) in d.values() {
                self.person_delete(&path.join(&LocalName(name.clone())))?;
            }
        }
        let parent = path.parent().ok_or(FsError::PermissionDenied)?;
        let dir = self.lookup(&parent).ok_or(FsError::NotFound)?;
        let key = self.key_of(path)?;
        self.push(LogOp::Meta(MetaOp::Unlink { dir, key }));
        self.commit_all();
        Ok(())
    }

    fn person_check(&self) -> FsResult<()> {
        if self.root_state == RootState::Missing {
            return Err(FsError::RootUnavailable);
        }
        Ok(())
    }

    // ----- the machinery -----------------------------------------------

    fn key_of(&self, path: &LocalPath) -> FsResult<Vec<u8>> {
        Ok(self
            .kind
            .key(&path.file_name().ok_or(FsError::PermissionDenied)?.0))
    }

    /// Logs a change and applies it to the present state.
    fn push(&mut self, op: LogOp) {
        match &op {
            LogOp::Meta(m) => apply_meta(&mut self.cur, m),
            LogOp::Data { ino, op } => apply_data(&mut self.cur, *ino, op),
        }
        if let LogOp::Meta(MetaOp::Unlink { .. }) = &op {
            let before: BTreeSet<u64> = self.cur.inodes.keys().copied().collect();
            gc(&mut self.cur);
            for i in before {
                if !self.cur.inodes.contains_key(&i) && self.kind == VolumeKind::Ext4 {
                    self.free_inos.insert(i);
                }
            }
        }
        self.log.push(op);
    }

    /// Makes the journal durable, and the data of `file` if given.
    fn commit(&mut self, file: Option<u64>) {
        let mut rest = Vec::new();
        for o in std::mem::take(&mut self.log) {
            match &o {
                LogOp::Meta(m) => apply_meta(&mut self.durable, m),
                LogOp::Data { ino, op } if Some(*ino) == file => {
                    apply_data(&mut self.durable, *ino, op);
                }
                LogOp::Data { .. } => rest.push(o),
            }
        }
        gc(&mut self.durable);
        self.log = rest;
    }

    fn commit_all(&mut self) {
        self.durable = self.cur.clone();
        self.log.clear();
    }

    fn new_ino(&mut self) -> u64 {
        if let Some(i) = self.free_inos.pop_first() {
            return i;
        }
        let i = self.next_ino;
        self.next_ino += 1;
        i
    }

    fn do_create(&mut self, path: &LocalPath, body: Body) -> FsResult<()> {
        let name = path.file_name().ok_or(FsError::Exists)?;
        if !self.kind.holds(&name.0) {
            return Err(FsError::NameNotHoldable);
        }
        let parent = path.parent().ok_or(FsError::Exists)?;
        let dir = self.dir_ino(&parent)?;
        let key = self.kind.key(&name.0);
        if self.dir_has(dir, &key) {
            return Err(FsError::Exists);
        }
        let now = self.clock.now_ns();
        let ino = self.new_ino();
        self.push(LogOp::Meta(MetaOp::Link {
            dir,
            key,
            name: self.kind.stored(&name.0),
            ino,
            init: Inode {
                body,
                mtime_ns: now,
                ctime_ns: now,
                exec: false,
            },
        }));
        Ok(())
    }

    fn do_rename(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        let src = self.lookup(from).ok_or(FsError::NotFound)?;
        if src == self.cur.root {
            return Err(FsError::PermissionDenied);
        }
        let to_name = to.file_name().ok_or(FsError::Exists)?;
        if !self.kind.holds(&to_name.0) {
            return Err(FsError::NameNotHoldable);
        }
        let to_dir = self.dir_ino(&to.parent().ok_or(FsError::Exists)?)?;
        // Not into itself.
        let mut p = to.parent();
        while let Some(pp) = p {
            if self.lookup(&pp) == Some(src) {
                return Err(FsError::Io("into itself".into()));
            }
            p = pp.parent();
        }
        let to_key = self.kind.key(&to_name.0);
        if let Some(Body::Dir(d)) = self.cur.inodes.get(&to_dir).map(|n| &n.body)
            && let Some((_, held)) = d.get(&to_key)
            && *held != src
        {
            return Err(FsError::Exists);
        }
        let from_dir = self.dir_ino(&from.parent().ok_or(FsError::NotFound)?)?;
        let from_key = self.key_of(from)?;
        self.push(LogOp::Meta(MetaOp::Rename {
            from_dir,
            from_key,
            to_dir,
            to_key,
            to_name: self.kind.stored(&to_name.0),
        }));
        Ok(())
    }

    fn dir_ino(&self, path: &LocalPath) -> FsResult<u64> {
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        match self.cur.inodes.get(&ino).map(|n| &n.body) {
            Some(Body::Dir(_)) => Ok(ino),
            _ => Err(FsError::NotAFolder),
        }
    }

    fn dir_has(&self, dir: u64, key: &[u8]) -> bool {
        matches!(self.cur.inodes.get(&dir).map(|n| &n.body), Some(Body::Dir(d)) if d.contains_key(key))
    }

    /// Counts one engine call and applies the faults that fire on it.
    fn enter(&mut self, path: Option<&LocalPath>, access: Access) -> FsResult<()> {
        let writes = access != Access::Read;
        if self.dead.get() {
            return Err(FsError::Io(KILLED.into()));
        }
        self.calls += 1;
        if self.faults.kill_at == Some(self.calls) {
            self.faults.kill_at = None;
            self.dead.set(true);
            return Err(FsError::Io(KILLED.into()));
        }
        match self.root_state {
            RootState::Missing => return Err(FsError::RootUnavailable),
            RootState::Replaced | RootState::Present => {}
        }
        if let Some(p) = path {
            let keys: Vec<Vec<u8>> = p.0.iter().map(|c| self.kind.key(&c.0)).collect();
            if self.faults.denied.iter().any(|d| keys.starts_with(d)) {
                return Err(FsError::PermissionDenied);
            }
            if writes && self.faults.in_use.iter().any(|d| keys == *d) {
                return Err(FsError::InUse);
            }
        }
        if writes {
            self.writes += 1;
            if self.faults.full_at.is_some_and(|n| self.writes >= n) {
                self.faults.full = true;
            }
            // A full disk refuses what needs space; renames and removals
            // still work, as on the file systems the engine runs on.
            if self.faults.full && access == Access::Grow {
                return Err(FsError::NoSpace);
            }
        }
        Ok(())
    }

    fn meta_of(&self, ino: u64) -> Option<Meta> {
        let n = self.cur.inodes.get(&ino)?;
        let (kind, size) = match &n.body {
            Body::File(b) => (EntryKind::File, b.len() as u64),
            Body::Dir(_) => (EntryKind::Folder, 0),
            Body::Link(t) => (EntryKind::Symlink(t.clone()), t.len() as u64),
        };
        Some(Meta {
            kind,
            file_id: FileId {
                volume: self.volume_id,
                id: u128::from(ino),
            },
            size,
            mtime_ns: n.mtime_ns,
            ctime_ns: n.ctime_ns,
            exec: n.exec,
        })
    }

    fn used(&self) -> u64 {
        self.cur
            .inodes
            .values()
            .map(|n| match &n.body {
                Body::File(b) => b.len() as u64,
                _ => 0,
            })
            .sum()
    }

    fn in_engine_dir(path: &LocalPath, sub: &str) -> bool {
        path.0.len() >= 3 && path.0[0].0 == ENGINE_DIR.as_bytes() && path.0[1].0 == sub.as_bytes()
    }
}

impl Fs for SimDisk {
    fn volume(&mut self) -> FsResult<u64> {
        self.enter(None, Access::Read)?;
        Ok(self.volume_id)
    }

    fn read_marker(&mut self) -> FsResult<Option<String>> {
        self.enter(None, Access::Read)?;
        let p = LocalPath::from_strs(&[ENGINE_DIR, "root"]);
        Ok(self
            .content(&p)
            .map(|b| String::from_utf8_lossy(&b).into_owned()))
    }

    fn write_marker(&mut self, marker: &str) -> FsResult<()> {
        self.enter(None, Access::Grow)?;
        let dir = LocalPath::from_strs(&[ENGINE_DIR]);
        if self.lookup(&dir).is_none() {
            self.do_create(&dir, Body::Dir(BTreeMap::new()))?;
        }
        let p = dir.join(&LocalName(b"root".to_vec()));
        if self.lookup(&p).is_none() {
            self.do_create(&p, Body::File(Vec::new()))?;
        }
        let ino = self.lookup(&p).ok_or(FsError::NotFound)?;
        let now = self.clock.now_ns();
        self.push(LogOp::Data {
            ino,
            op: DataOp::Truncate {
                len: 0,
                mtime_ns: now,
                ctime_ns: now,
            },
        });
        self.push(LogOp::Data {
            ino,
            op: DataOp::Write {
                offset: 0,
                bytes: marker.as_bytes().to_vec(),
                mtime_ns: now,
                ctime_ns: now,
            },
        });
        self.commit(Some(ino));
        Ok(())
    }

    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>> {
        self.enter(Some(dir), Access::Read)?;
        let ino = self.dir_ino(dir)?;
        let Some(Body::Dir(d)) = self.cur.inodes.get(&ino).map(|n| &n.body) else {
            return Err(FsError::NotAFolder);
        };
        Ok(d.values()
            .filter_map(|(name, child)| {
                Some(DirEntry {
                    name: LocalName(name.clone()),
                    meta: self.meta_of(*child)?,
                })
            })
            .collect())
    }

    fn stat(&mut self, path: &LocalPath) -> FsResult<Option<Meta>> {
        self.enter(Some(path), Access::Read)?;
        match path.parent() {
            Some(p) if self.lookup(&p).is_none() => return Ok(None),
            _ => {}
        }
        Ok(self.lookup(path).and_then(|i| self.meta_of(i)))
    }

    fn read(&mut self, path: &LocalPath, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        self.enter(Some(path), Access::Read)?;
        self.reads += 1;
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        let Some(Body::File(b)) = self.cur.inodes.get(&ino).map(|n| &n.body) else {
            return Err(FsError::Io("not a file".into()));
        };
        let start = (offset as usize).min(b.len());
        let end = (offset.saturating_add(len) as usize).min(b.len());
        let mut out = b[start..end].to_vec();
        if self.faults.bitrot_at == Some(self.reads) && !out.is_empty() {
            self.faults.bitrot_at = None;
            out[0] ^= 0x5a;
        }
        Ok(out)
    }

    fn create(&mut self, path: &LocalPath) -> FsResult<()> {
        self.enter(Some(path), Access::Grow)?;
        self.do_create(path, Body::File(Vec::new()))
    }

    fn write_at(&mut self, path: &LocalPath, offset: u64, data: &[u8]) -> FsResult<()> {
        self.enter(Some(path), Access::Grow)?;
        if self.used().saturating_add(data.len() as u64) > self.capacity {
            self.faults.full = true;
            return Err(FsError::NoSpace);
        }
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        if !matches!(
            self.cur.inodes.get(&ino).map(|n| &n.body),
            Some(Body::File(_))
        ) {
            return Err(FsError::Io("not a file".into()));
        }
        let now = self.clock.now_ns();
        self.push(LogOp::Data {
            ino,
            op: DataOp::Write {
                offset,
                bytes: data.to_vec(),
                mtime_ns: now,
                ctime_ns: now,
            },
        });
        Ok(())
    }

    fn truncate(&mut self, path: &LocalPath, len: u64) -> FsResult<()> {
        self.enter(Some(path), Access::Grow)?;
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        let now = self.clock.now_ns();
        self.push(LogOp::Data {
            ino,
            op: DataOp::Truncate {
                len,
                mtime_ns: now,
                ctime_ns: now,
            },
        });
        Ok(())
    }

    fn set_meta(&mut self, path: &LocalPath, mtime_ns: i64, exec: bool) -> FsResult<()> {
        self.enter(Some(path), Access::Change)?;
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        let ctime_ns = self.clock.now_ns();
        self.push(LogOp::Meta(MetaOp::SetMeta {
            ino,
            mtime_ns,
            ctime_ns,
            exec,
        }));
        Ok(())
    }

    fn sync_file(&mut self, path: &LocalPath) -> FsResult<()> {
        self.enter(Some(path), Access::Read)?;
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        self.commit(Some(ino));
        Ok(())
    }

    fn sync_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.enter(Some(path), Access::Read)?;
        self.dir_ino(path)?;
        self.commit(None);
        Ok(())
    }

    fn rename_noreplace(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        self.enter(Some(from), Access::Change)?;
        self.enter_path_only(to)?;
        self.do_rename(from, to)
    }

    fn exchange(&mut self, a: &LocalPath, b: &LocalPath) -> FsResult<()> {
        self.enter(Some(a), Access::Change)?;
        self.enter_path_only(b)?;
        let (ia, ib) = (
            self.lookup(a).ok_or(FsError::NotFound)?,
            self.lookup(b).ok_or(FsError::NotFound)?,
        );
        if ia == ib {
            return Ok(());
        }
        let a_dir = self.dir_ino(&a.parent().ok_or(FsError::NotFound)?)?;
        let b_dir = self.dir_ino(&b.parent().ok_or(FsError::NotFound)?)?;
        self.push(LogOp::Meta(MetaOp::Exchange {
            a_dir,
            a_key: self.key_of(a)?,
            b_dir,
            b_key: self.key_of(b)?,
        }));
        Ok(())
    }

    fn mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.enter(Some(path), Access::Grow)?;
        self.do_create(path, Body::Dir(BTreeMap::new()))
    }

    fn remove_empty_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.enter(Some(path), Access::Change)?;
        let ino = self.dir_ino(path)?;
        if ino == self.cur.root {
            return Err(FsError::PermissionDenied);
        }
        if matches!(self.cur.inodes.get(&ino).map(|n| &n.body), Some(Body::Dir(d)) if !d.is_empty())
        {
            return Err(FsError::NotEmpty);
        }
        let dir = self.dir_ino(&path.parent().ok_or(FsError::NotFound)?)?;
        let key = self.key_of(path)?;
        self.push(LogOp::Meta(MetaOp::Unlink { dir, key }));
        Ok(())
    }

    fn remove_temp(&mut self, path: &LocalPath) -> FsResult<()> {
        self.enter(Some(path), Access::Change)?;
        let allowed = SimDisk::in_engine_dir(path, "tmp")
            || path
                .file_name()
                .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()));
        if !allowed {
            self.breaches.push(format!(
                "remove_temp outside the engine's temp places: {}",
                path.display()
            ));
            return Err(FsError::PermissionDenied);
        }
        self.unlink_file(path)
    }

    fn remove_held(&mut self, path: &LocalPath) -> FsResult<()> {
        self.enter(Some(path), Access::Change)?;
        if !SimDisk::in_engine_dir(path, "held") {
            self.breaches.push(format!(
                "remove_held outside the holding area: {}",
                path.display()
            ));
            return Err(FsError::PermissionDenied);
        }
        self.unlink_file(path)
    }

    fn free_space(&mut self) -> FsResult<u64> {
        self.enter(None, Access::Read)?;
        if self.faults.full {
            return Ok(0);
        }
        Ok(self.capacity.saturating_sub(self.used()))
    }
}

impl SimDisk {
    /// Applies the path faults to a second path of a call (no new count).
    fn enter_path_only(&mut self, path: &LocalPath) -> FsResult<()> {
        let keys: Vec<Vec<u8>> = path.0.iter().map(|c| self.kind.key(&c.0)).collect();
        if self.faults.denied.iter().any(|d| keys.starts_with(d)) {
            return Err(FsError::PermissionDenied);
        }
        if self.faults.in_use.iter().any(|d| keys == *d) {
            return Err(FsError::InUse);
        }
        Ok(())
    }

    fn unlink_file(&mut self, path: &LocalPath) -> FsResult<()> {
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        if matches!(
            self.cur.inodes.get(&ino).map(|n| &n.body),
            Some(Body::Dir(_))
        ) {
            return Err(FsError::Io("is a folder".into()));
        }
        let dir = self.dir_ino(&path.parent().ok_or(FsError::NotFound)?)?;
        let key = self.key_of(path)?;
        self.push(LogOp::Meta(MetaOp::Unlink { dir, key }));
        Ok(())
    }
}

/// Applies a change of names to a volume state. Changes whose names are
/// no longer there (a prefix kept after a power cut) do nothing.
fn apply_meta(v: &mut Volume, m: &MetaOp) {
    match m {
        MetaOp::Link {
            dir,
            key,
            name,
            ino,
            init,
        } => {
            if let Some(Inode {
                body: Body::Dir(d), ..
            }) = v.inodes.get_mut(dir)
            {
                d.insert(key.clone(), (name.clone(), *ino));
                v.inodes.insert(*ino, init.clone());
            }
        }
        MetaOp::Rename {
            from_dir,
            from_key,
            to_dir,
            to_key,
            to_name,
        } => {
            let taken = match v.inodes.get_mut(from_dir) {
                Some(Inode {
                    body: Body::Dir(d), ..
                }) => d.remove(from_key),
                _ => None,
            };
            if let Some((old_name, ino)) = taken {
                match v.inodes.get_mut(to_dir) {
                    Some(Inode {
                        body: Body::Dir(d), ..
                    }) => {
                        d.insert(to_key.clone(), (to_name.clone(), ino));
                    }
                    // The target folder is not there in this state: the
                    // item stays where it was.
                    _ => dir_put(v, *from_dir, from_key, old_name, ino),
                }
            }
        }
        MetaOp::Exchange {
            a_dir,
            a_key,
            b_dir,
            b_key,
        } => {
            let a = dir_get(v, *a_dir, a_key);
            let b = dir_get(v, *b_dir, b_key);
            if let (Some((an, ai)), Some((bn, bi))) = (a, b) {
                dir_put(v, *a_dir, a_key, an, bi);
                dir_put(v, *b_dir, b_key, bn, ai);
            }
        }
        MetaOp::Unlink { dir, key } => {
            if let Some(Inode {
                body: Body::Dir(d), ..
            }) = v.inodes.get_mut(dir)
            {
                d.remove(key);
            }
        }
        MetaOp::SetMeta {
            ino,
            mtime_ns,
            ctime_ns,
            exec,
        } => {
            if let Some(n) = v.inodes.get_mut(ino) {
                n.mtime_ns = *mtime_ns;
                n.ctime_ns = *ctime_ns;
                n.exec = *exec;
            }
        }
    }
}

fn dir_get(v: &Volume, dir: u64, key: &[u8]) -> Option<(Vec<u8>, u64)> {
    match v.inodes.get(&dir) {
        Some(Inode {
            body: Body::Dir(d), ..
        }) => d.get(key).cloned(),
        _ => None,
    }
}

fn dir_put(v: &mut Volume, dir: u64, key: &[u8], name: Vec<u8>, ino: u64) {
    if let Some(Inode {
        body: Body::Dir(d), ..
    }) = v.inodes.get_mut(&dir)
    {
        d.insert(key.to_vec(), (name, ino));
    }
}

/// Applies a change of bytes to a volume state.
fn apply_data(v: &mut Volume, ino: u64, op: &DataOp) {
    let Some(n) = v.inodes.get_mut(&ino) else {
        return;
    };
    let Body::File(b) = &mut n.body else {
        return;
    };
    match op {
        DataOp::Write {
            offset,
            bytes,
            mtime_ns,
            ctime_ns,
        } => {
            let off = *offset as usize;
            if b.len() < off + bytes.len() {
                b.resize(off + bytes.len(), 0);
            }
            b[off..off + bytes.len()].copy_from_slice(bytes);
            n.mtime_ns = *mtime_ns;
            n.ctime_ns = *ctime_ns;
        }
        DataOp::Truncate {
            len,
            mtime_ns,
            ctime_ns,
        } => {
            b.resize(*len as usize, 0);
            n.mtime_ns = *mtime_ns;
            n.ctime_ns = *ctime_ns;
        }
    }
}

/// A write cut short by a power cut: only a prefix of its bytes landed.
fn tear(op: &DataOp, rng: &mut SimRng) -> DataOp {
    match op {
        DataOp::Write {
            offset,
            bytes,
            mtime_ns,
            ctime_ns,
        } => DataOp::Write {
            offset: *offset,
            bytes: bytes[..rng.below(bytes.len() as u64 + 1) as usize].to_vec(),
            mtime_ns: *mtime_ns,
            ctime_ns: *ctime_ns,
        },
        DataOp::Truncate { .. } => op.clone(),
    }
}

/// Drops every inode no name reaches.
fn gc(v: &mut Volume) {
    let mut reach = BTreeSet::new();
    let mut stack = vec![v.root];
    while let Some(i) = stack.pop() {
        if !reach.insert(i) {
            continue;
        }
        if let Some(Inode {
            body: Body::Dir(d), ..
        }) = v.inodes.get(&i)
        {
            stack.extend(d.values().map(|(_, c)| *c));
        }
    }
    v.inodes.retain(|i, _| reach.contains(i));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::WorldTime;

    fn disk(kind: VolumeKind) -> SimDisk {
        let clock = Rc::new(SimClock::new(WorldTime::new(), 0));
        SimDisk::new(kind, 9, clock, Rc::new(Cell::new(false)))
    }

    fn p(s: &str) -> LocalPath {
        LocalPath::from_strs(&s.split('/').collect::<Vec<_>>())
    }

    #[test]
    fn unflushed_rename_and_data_can_be_lost_flushed_cannot() {
        let mut lost_some = false;
        for seed in 0..40 {
            let mut d = disk(VolumeKind::Ext4);
            d.person_write(&p("a"), b"old", 0).unwrap();
            d.create(&p("t")).unwrap();
            d.write_at(&p("t"), 0, b"new bytes").unwrap();
            d.rename_noreplace(&p("t"), &p("b")).unwrap();
            d.create(&p("c")).unwrap();
            d.write_at(&p("c"), 0, b"kept").unwrap();
            d.sync_file(&p("c")).unwrap();
            d.power_cut(&mut SimRng::new(seed));
            // Flushed: the journal (every name so far) and c's bytes.
            assert_eq!(d.content(&p("c")).as_deref(), Some(&b"kept"[..]));
            assert!(d.exists(&p("b")));
            assert_eq!(d.content(&p("a")).as_deref(), Some(&b"old"[..]));
            let b = d.content(&p("b")).unwrap();
            assert!(b"new bytes".starts_with(&b) || b.is_empty());
            lost_some |= b != b"new bytes";
        }
        assert!(lost_some, "some power cut loses unflushed bytes");
    }

    #[test]
    fn case_and_forms_follow_the_volume() {
        let mut d = disk(VolumeKind::Apfs);
        d.person_write(&p("Readme"), b"x", 0).unwrap();
        assert!(d.exists(&p("README")));
        assert_eq!(d.create(&p("readme")), Err(FsError::Exists));
        let mut n = disk(VolumeKind::Ntfs);
        assert_eq!(n.create(&p("aux.txt")), Err(FsError::NameNotHoldable));
        let mut e = disk(VolumeKind::Ext4);
        e.person_write(&p("x"), b"1", 0).unwrap();
        e.person_delete(&p("x")).unwrap();
        e.person_write(&p("y"), b"2", 0).unwrap();
        // ext4 gives the freed number again.
        assert_eq!(e.files()[0].file_id.id, 2);
    }

    #[test]
    fn engine_may_remove_only_its_own_files() {
        let mut d = disk(VolumeKind::Ext4);
        d.person_write(&p("doc"), b"x", 0).unwrap();
        assert!(d.remove_temp(&p("doc")).is_err());
        assert_eq!(d.take_breaches().len(), 1);
        assert!(d.exists(&p("doc")));
    }
}
