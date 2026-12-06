//! The simulated disk: the engine's `Fs` over an in-memory volume.
//!
//! Invariants:
//!
//! - `cur` is what a reader of the volume sees now. `durable` together
//!   with the pending changes in `log` whose `durable` flag is set is what
//!   a power cut is certain to leave; every other pending change is kept
//!   or lost by the cut. Applying the whole of `log` to `durable` in order
//!   gives `cur`.
//! - A change of names (a new item, a rename, an exchange, a removal) is
//!   certain to survive only once every folder that gains or loses a
//!   name by it was flushed with `sync_dir` after it was made: for a new
//!   item or a removal its folder; for a rename or an exchange both
//!   folders (one, when both names are in one folder). A rename or an
//!   exchange is one change: a cut keeps it whole or loses it whole.
//!   Flushing a file (`sync_file`) makes that file's bytes, times and
//!   execute bit certain and nothing else: not its name, not any other
//!   change. This is the strictest reading of what XFS, btrfs, APFS,
//!   NTFS and ext4 promise of a directory flush, the one the core's test
//!   disk keeps since core-fix df554ef (review 2026-11-29, findings 2 and
//!   14): every flush the engine makes is one a run needs, and an engine
//!   correct here is correct on each of them. Not modelled: a file
//!   system on which a cut leaves a renamed item visible under both
//!   names.
//! - A person's act (`person_*`) is durable at once, with the folders
//!   leading to what it touches, and makes nothing else durable: saving
//!   one's own file does not flush the engine's.
//! - A power cut loses unflushed changes in one of two patterns the
//!   device's generator picks: as a journal would (a prefix of the name
//!   changes survives, and per file a prefix of its writes, the next one
//!   possibly torn), or scattered (each change kept or lost by itself, so
//!   a later rename can survive an earlier one, and a lost write under a
//!   kept later one leaves zeros in the file).
//! - The root vanishing or being replaced is a power cut for this disk
//!   first: pulling a disk flushes nothing.
//! - `root_away` holds whether the root is anything but present, at every
//!   moment: every change of `root_state` goes through `set_root`. The
//!   device's link reads it as each request is sent, so a request made
//!   after the root went inside one engine step (`fault root-vanish-at`)
//!   is known as one (`link::Logged::root_away`).
//! - Every item has a number that stays with it across renames; on ext4 a
//!   freed number is given again to the next new item (inode reuse), so
//!   an engine that trusts a file id alone is caught (docs/sync.md 3.4).
//!   A rename or exchange moves the item's change time, as Linux, macOS
//!   and Windows do.
//! - `was_real` of an item is true from the moment it is first at a name
//!   outside the engine's own places and stays true: it tells a replaced
//!   or removed file waiting in a temporary place (once a person's) from
//!   a file the engine made for itself (`judge::holds_saved_content`).
//! - `placed_by_person` of an item is whether the act that put it at its
//!   present name was a person's (made, or renamed there); an engine's
//!   rename or exchange clears it. A file a person made at an engine name
//!   is so told from the engine's own temporary files
//!   (`persons_at_engine_name`, the lead's ruling MQ5).
//! - The engine may take a file away only from its temporary places:
//!   `Fs::remove_temp` unlinks it, `Fs::move_to_system_trash` moves it
//!   into the computer's trash. A call on any other path changes nothing
//!   and is recorded as a breach (I1). A removal, of a file or of an
//!   empty folder, is a change of names like any other: a power cut
//!   undoes it until the folder it left is flushed.
//! - The computer's trash (R52) lies outside the sync root and outside
//!   `cur` and `durable`: what enters it is kept for the rest of the run,
//!   whatever happens to the root, and nothing ever leaves it (the trace
//!   records what entered, docs/model-needs.md). `move_to_system_trash`
//!   is durable on return as its doc comment promises: the file is in
//!   the trash, and its removal from the temporary name, with every
//!   change of names that removal stands on, is certain to survive a
//!   power cut. Where the switch `no_trash` covers the file's real path
//!   (the whole volume, or below a place) the call answers `NoTrash` and
//!   moves nothing. The trash's files are on the root's volume (the
//!   freedesktop.org `$topdir/.Trash-$uid`), so their bytes count as used.
//! - There is no holding area: nothing of the disk's gives
//!   `.hearthsync/held/` a meaning (R52).
//! - A process killed (not a power cut) loses nothing: the operating
//!   system had it. Once the device's `dead` flag is set, every call
//!   fails until the runner starts a new engine.
//!
//! Faults, each at a numbered call counted from when it was armed and
//! each happening once: the process dies or the power is cut at the n-th
//! call; the disk is full from the n-th write; the n-th read returns
//! other bytes than were written; a file changes between two reads of it.
//! Standing until lifted: permission denied below a path; a file held
//! open by another program; the root missing, replaced by an empty folder
//! without the marker, or answered by another volume.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hearth_sync_core::Clock;
use hearth_sync_core::fs::{DirEntry, EntryKind, Fs, FsError, FsResult, Meta, TrashPlace};
use hearth_sync_core::guarantees::DiskFile;
use hearth_sync_core::ids::{FileId, Hash};
use hearth_sync_core::memstore::DiskCall;
use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath, NameKey, TEMP_SUFFIX};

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
/// Who places an item at a name: a person's act or the engine's call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Person,
    Engine,
}

// Not comparable on purpose: the remembered hash is no part of what an
// item is.
#[derive(Clone, Debug)]
struct Inode {
    body: Body,
    mtime_ns: i64,
    ctime_ns: i64,
    /// When the item was made, by the device's clock (statx `btime`, the
    /// creation time of macOS, Windows and FAT): a rename keeps it, a new
    /// item gets its own, also where it takes a reused number. Shown to
    /// the engine only where the volume keeps one
    /// (`VolumeKind::has_birth_times`; plan 3.4 rule 3, E36).
    birth_ns: i64,
    exec: bool,
    /// Whether it has ever been at a name outside the engine's places.
    was_real: bool,
    /// Whether the act that put it at its present name was a person's
    /// (a creation or a rename), not the engine's. It tells a person's
    /// own file at an engine name (MQ5: outside sync, never removed by
    /// the engine) from the engine's temporary files.
    placed_by_person: bool,
    /// The hash of a file's bytes, kept from the last time it was asked
    /// for and forgotten whenever the bytes change (`apply_data`, the one
    /// place that writes them). The judges ask for every file's hash
    /// around every engine step; hashing each file anew each time made a
    /// run with a few hundred files several times slower than the engine
    /// it runs.
    hash: Cell<Option<Hash>>,
}

/// A whole volume's state at one moment.
#[derive(Clone, Debug)]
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
    /// `ino` is the item moved; `to_real` whether the new name is outside
    /// the engine's places; `ctime_ns` the system's time of the rename.
    Rename {
        from_dir: u64,
        from_key: Vec<u8>,
        to_dir: u64,
        to_key: Vec<u8>,
        to_name: Vec<u8>,
        ino: u64,
        to_real: bool,
        /// Whether a person renamed it (`Inode::placed_by_person`).
        by_person: bool,
        ctime_ns: i64,
    },
    /// Two names swap their items (`a_ino` was at name a, `b_ino` at b;
    /// `a_real` and `b_real` say whether each name is a real one).
    Exchange {
        a_dir: u64,
        a_key: Vec<u8>,
        b_dir: u64,
        b_key: Vec<u8>,
        a_ino: u64,
        b_ino: u64,
        a_real: bool,
        b_real: bool,
        ctime_ns: i64,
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

impl MetaOp {
    /// The folders whose flushes, all of them, make this change durable:
    /// the folder a name appears in or is removed from; for a rename or
    /// an exchange both folders it changes (the module's invariants).
    fn commits_with(&self) -> Vec<u64> {
        match self {
            MetaOp::Link { dir, .. } | MetaOp::Unlink { dir, .. } => vec![*dir],
            MetaOp::Rename {
                from_dir, to_dir, ..
            } => vec![*from_dir, *to_dir],
            MetaOp::Exchange { a_dir, b_dir, .. } => vec![*a_dir, *b_dir],
            MetaOp::SetMeta { .. } => Vec::new(),
        }
    }

    /// The folders this change is made in.
    fn dirs(&self) -> Vec<u64> {
        match self {
            MetaOp::Link { dir, .. } | MetaOp::Unlink { dir, .. } => vec![*dir],
            MetaOp::Rename {
                from_dir, to_dir, ..
            } => vec![*from_dir, *to_dir],
            MetaOp::Exchange { a_dir, b_dir, .. } => vec![*a_dir, *b_dir],
            MetaOp::SetMeta { .. } => Vec::new(),
        }
    }

    /// The names (folder and key) this change acts at.
    fn slots(&self) -> Vec<(u64, Vec<u8>)> {
        match self {
            MetaOp::Link { dir, key, .. } | MetaOp::Unlink { dir, key } => {
                vec![(*dir, key.clone())]
            }
            MetaOp::Rename {
                from_dir,
                from_key,
                to_dir,
                to_key,
                ..
            } => vec![(*from_dir, from_key.clone()), (*to_dir, to_key.clone())],
            MetaOp::Exchange {
                a_dir,
                a_key,
                b_dir,
                b_key,
                ..
            } => vec![(*a_dir, a_key.clone()), (*b_dir, b_key.clone())],
            MetaOp::SetMeta { .. } => Vec::new(),
        }
    }

    /// The items this change puts at a name.
    fn places(&self) -> Vec<u64> {
        match self {
            MetaOp::Link { ino, .. } | MetaOp::Rename { ino, .. } => vec![*ino],
            MetaOp::Exchange { a_ino, b_ino, .. } => vec![*a_ino, *b_ino],
            MetaOp::Unlink { .. } | MetaOp::SetMeta { .. } => Vec::new(),
        }
    }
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

/// A change made since `durable`.
#[derive(Clone, Debug)]
enum LogOp {
    Meta(MetaOp),
    Data { ino: u64, op: DataOp },
}

/// One pending change with what it still waits for.
#[derive(Clone, Debug)]
struct Pending {
    op: LogOp,
    /// The folders a change of names still waits for: it is durable once
    /// each of them was flushed after it was made.
    waits: BTreeSet<u64>,
    /// Certain to survive a power cut.
    durable: bool,
}

impl Pending {
    /// Whether this is a change of names (as opposed to one file's bytes,
    /// times or execute bit, which that file's flush makes durable).
    fn is_names(&self) -> bool {
        matches!(
            self.op,
            LogOp::Meta(
                MetaOp::Link { .. }
                    | MetaOp::Rename { .. }
                    | MetaOp::Exchange { .. }
                    | MetaOp::Unlink { .. }
            )
        )
    }

    /// The file whose flush makes this change durable, if it is one of a
    /// file's own.
    fn file(&self) -> Option<u64> {
        match &self.op {
            LogOp::Data { ino, .. } | LogOp::Meta(MetaOp::SetMeta { ino, .. }) => Some(*ino),
            LogOp::Meta(_) => None,
        }
    }
}

/// How a process ends at a numbered call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Death {
    /// Killed: the operating system keeps everything written.
    Kill,
    /// The power is cut: what was not flushed is kept or lost.
    PowerCut,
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
    /// The same files answered by another volume (a disk restored onto a
    /// new one): the marker is there, the volume's identity is not.
    OtherVolume,
}

/// Faults armed on a disk. Positions count the engine's calls from the
/// moment the fault was armed.
#[derive(Clone, Debug, Default)]
pub struct DiskFaults {
    /// The process dies at these calls (and every later call of the same
    /// step fails as if it never happened).
    pub kill_at: BTreeMap<u64, Death>,
    /// The root vanishes at these calls (with the seed of the cut it is
    /// for this disk): `fault root-vanish-at`.
    pub vanish_at: BTreeMap<u64, u64>,
    /// The next item made takes the number of the item removed last
    /// (`fault reuse-number`), once.
    pub reuse_number: bool,
    /// The disk is full from these writes on, until cleared.
    pub full_at: BTreeSet<u64>,
    /// The disk is full now.
    pub full: bool,
    /// These reads (by number) return altered bytes.
    pub bitrot_at: BTreeSet<u64>,
    /// A file (as key components) that another program rewrites with
    /// these bytes between two reads of it by the engine.
    pub change_during_read: Option<(Vec<Vec<u8>>, Vec<u8>)>,
    /// `fault edit-after-rename <n> <content>`: right after the engine's
    /// n-th move of a file from a real name to one of its own places (by
    /// rename or exchange) from now, a program that holds the file open
    /// writes these bytes into it, at its new name (the engine's temporary
    /// name, between the move and the compare: I2, R52). The count left.
    pub edit_after_rename: Option<(u32, Vec<u8>)>,
    /// Paths (as key components) below which every call is refused.
    pub denied: BTreeSet<Vec<Vec<u8>>>,
    /// Paths (as key components) at and below which nothing may be
    /// changed (no name made, renamed or removed, no bytes written) and
    /// everything may be read: a folder without write permission, a
    /// volume mounted read-only (the core's `FakeFs::read_only`).
    pub read_only: BTreeSet<Vec<Vec<u8>>>,
    /// Paths (as key components) another program holds open (Windows).
    pub in_use: BTreeSet<Vec<Vec<u8>>>,
}

/// What a recorder reads of the disk, as it stood at one moment inside
/// an engine step (`SimDisk::take_moment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskMoment {
    /// Every file, as `SimDisk::files` lists them then.
    pub files: Vec<DiskFile>,
    /// Every folder, as `SimDisk::folders` lists them then.
    pub folders: Vec<LocalPath>,
    /// How many entries the computer's trash held then (it only grows).
    pub trashed: usize,
}

/// One file the computer's trash took from this sync root
/// (`Fs::move_to_system_trash`; docs/sync.md 3.7, R52).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    /// The real path under the sync root that the trash records (the
    /// `.trashinfo`'s `Path`), where Restore would put the file back.
    pub original: LocalPath,
    /// The engine's temporary name the file was trashed from.
    pub from: LocalPath,
    /// The file's bytes.
    pub bytes: Vec<u8>,
    /// Their hash.
    pub hash: Hash,
    /// The world time it entered the trash (ns).
    pub at_ns: i64,
}

/// Where the computer has no trash for this device (R52's switch "no
/// trash on this volume", and per place): a volume where no trash folder
/// can be made, a system refusing the item, a phone's app storage. Set by
/// the scenario, never lifted by `settle` (docs/model-needs.md).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoTrash {
    /// No trash anywhere on the root's volume.
    pub volume: bool,
    /// No trash for anything at or below these paths (as key
    /// components).
    pub below: BTreeSet<Vec<Vec<u8>>>,
}

/// The simulated disk of one device.
pub struct SimDisk {
    kind: VolumeKind,
    volume_id: u64,
    cur: Volume,
    durable: Volume,
    log: Vec<Pending>,
    free_inos: BTreeSet<u64>,
    /// The number of the item removed last, for `fault reuse-number`.
    last_freed: Option<u64>,
    next_ino: u64,
    root_state: RootState,
    /// Whether the root is anything but present now, shared with the
    /// device's link (`root_away_flag`); kept by `set_root`.
    root_away: Rc<Cell<bool>>,
    /// The volume while the root is replaced or missing.
    stashed: Option<Volume>,
    /// The volume as it was just before the last power cut (`power_cut`),
    /// until the runner's next step forgets it (`forget_cut`): what the
    /// cut itself took away is told from what the step that died had
    /// already taken away (`files_before_cut`).
    before_cut: Option<Volume>,
    clock: Rc<SimClock>,
    /// The faults armed now.
    pub faults: DiskFaults,
    calls: u64,
    writes: u64,
    reads: u64,
    dead: Rc<Cell<bool>>,
    breaches: Vec<String>,
    /// The device's durability boundary, checked at every engine call
    /// (`crate::store::BoundaryWatch`).
    pub boundary: crate::store::BoundaryWatch,
    /// How the process died at its last numbered call, until taken.
    death: Option<Death>,
    /// The file `change_during_read` names was read once already.
    read_once: bool,
    /// Contents another program replaced during the engine's calls.
    replaced: BTreeSet<Hash>,
    /// Paths of the engine's calls the disk refused because another
    /// program holds the file open, since the last call of
    /// `take_refused_in_use` (the model's `DiskRefused`).
    refused_in_use: Vec<LocalPath>,
    /// Files another program wrote into during the engine's calls, as each
    /// stood right after the write: saved content that may be born and
    /// lost inside one engine step, which the step's judge must see
    /// though the disk before and after the step shows neither.
    written: Vec<DiskFile>,
    /// The disk as it stood right after another program's write into a
    /// file at one of the engine's places (`fault edit-after-rename`),
    /// until taken: the moment that splits the engine step it fell in
    /// into two visible changes (docs/model-needs.md: "two visible
    /// changes must not" share one step).
    moment: Option<DiskMoment>,
    /// Numbered faults that happened, by their word, until taken.
    fired: Vec<&'static str>,
    /// The contents of files whose read a `bitrot` fault altered
    /// (`take_bitrot_read`).
    bitrot_read: Vec<Hash>,
    /// Bytes the volume offers in all.
    pub capacity: u64,
    /// What the computer's trash took from this root, in order.
    trash: Vec<Trashed>,
    /// Where the computer has no trash.
    no_trash: NoTrash,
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
                birth_ns: now,
                exec: false,
                was_real: true,
                placed_by_person: false,
                hash: Cell::new(None),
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
            last_freed: None,
            next_ino: 2,
            root_state: RootState::Present,
            root_away: Rc::new(Cell::new(false)),
            stashed: None,
            before_cut: None,
            clock,
            faults: DiskFaults::default(),
            calls: 0,
            writes: 0,
            reads: 0,
            dead,
            breaches: Vec::new(),
            boundary: crate::store::BoundaryWatch::default(),
            death: None,
            read_once: false,
            replaced: BTreeSet::new(),
            written: Vec::new(),
            moment: None,
            refused_in_use: Vec::new(),
            fired: Vec::new(),
            bitrot_read: Vec::new(),
            capacity: 1 << 40,
            trash: Vec::new(),
            no_trash: NoTrash::default(),
        }
    }

    /// The volume's kind.
    #[must_use]
    pub fn kind(&self) -> VolumeKind {
        self.kind
    }

    /// The root's state.
    #[must_use]
    pub fn root_state(&self) -> RootState {
        self.root_state
    }

    /// Whether the root is anything but present, as a flag that follows
    /// every change of it: the device's link reads it as each request is
    /// sent (`link::Link::root_away`), which tells the requests an engine
    /// step made before its root went from those made after.
    #[must_use]
    pub fn root_away_flag(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.root_away)
    }

    /// The one place the root's state changes, so that the shared flag
    /// always says the same.
    fn set_root(&mut self, state: RootState) {
        self.root_state = state;
        self.root_away.set(state != RootState::Present);
    }

    /// The engine's calls so far (fault positions count these).
    #[must_use]
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// Writes so far.
    #[must_use]
    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// Reads so far.
    #[must_use]
    pub fn reads(&self) -> u64 {
        self.reads
    }

    /// Calls the engine made outside what `Fs` allows it (each one a lost
    /// guarantee: I1).
    pub fn take_breaches(&mut self) -> Vec<String> {
        std::mem::take(&mut self.breaches)
    }

    /// How the process died at a numbered call since the last time this
    /// was asked.
    pub fn take_death(&mut self) -> Option<Death> {
        self.death.take()
    }

    /// The numbered faults that happened since the last call, by word
    /// (`crash`, `power-cut`, `disk-full`, `bitrot`, `change-during-read`).
    pub fn take_fired(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.fired)
    }

    /// The contents of the files whose read a `bitrot` fault altered since
    /// the last call (the lead's ruling R19-local on quick 23208).
    pub fn take_bitrot_read(&mut self) -> Vec<Hash> {
        std::mem::take(&mut self.bitrot_read)
    }

    /// Contents another program replaced while the engine was working,
    /// since the last call.
    pub fn take_replaced(&mut self) -> BTreeSet<Hash> {
        std::mem::take(&mut self.replaced)
    }

    /// Files another program wrote into while the engine was working,
    /// since the last call (`written`).
    pub fn take_written(&mut self) -> Vec<DiskFile> {
        std::mem::take(&mut self.written)
    }

    /// The disk as another program's write inside the engine's calls
    /// left it, since the last call (`moment`).
    pub fn take_moment(&mut self) -> Option<DiskMoment> {
        self.moment.take()
    }

    /// Notes the file at `path` as another program just left it.
    fn note_written(&mut self, path: &LocalPath) {
        if let Some(f) = self.files().into_iter().find(|f| f.path == *path) {
            self.written.push(f);
        }
    }

    /// What the computer's trash took from this root so far, in order.
    #[must_use]
    pub fn trash(&self) -> &[Trashed] {
        &self.trash
    }

    /// The contents the computer's trash took from this root so far.
    #[must_use]
    pub fn trash_hashes(&self) -> BTreeSet<Hash> {
        self.trash.iter().map(|t| t.hash).collect()
    }

    /// From now on the computer has no trash on this root's volume.
    pub fn no_trash_on_volume(&mut self) {
        self.no_trash.volume = true;
    }

    /// From now on the computer has no trash for anything at or below
    /// `path`.
    pub fn no_trash_below(&mut self, path: &LocalPath) {
        let keys = path.0.iter().map(|c| self.kind.key(&c.0)).collect();
        self.no_trash.below.insert(keys);
    }

    /// Whether the computer has a trash for a file whose real path is
    /// `path`.
    #[must_use]
    pub fn has_trash_for(&self, path: &LocalPath) -> bool {
        let keys: Vec<Vec<u8>> = path.0.iter().map(|c| self.kind.key(&c.0)).collect();
        !self.no_trash.volume && !self.no_trash.below.iter().any(|b| keys.starts_with(b))
    }

    /// Whether the item with this file id has ever been at a name outside
    /// the engine's own places.
    #[must_use]
    pub fn was_at_real_name(&self, id: u128) -> bool {
        u64::try_from(id)
            .ok()
            .and_then(|i| self.cur.inodes.get(&i))
            .is_some_and(|n| n.was_real)
    }

    /// Whether the item at `path` is a person's own at an engine name
    /// (the lead's ruling MQ5): outside the engine's folder, below or at
    /// a `*.hearthtmp` name, and the first such name on the way down was
    /// put there by a person's act (made or renamed so), not by the
    /// engine. Such an item is outside sync (R21): the engine never sends,
    /// lists or removes it, unless an operation of its journal names it.
    #[must_use]
    pub fn persons_at_engine_name(&self, path: &LocalPath) -> bool {
        if path.0.first().is_some_and(|n| n.0 == ENGINE_DIR.as_bytes()) {
            return false;
        }
        let Some(i) = path
            .0
            .iter()
            .position(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
        else {
            return false;
        };
        let named = LocalPath(path.0[..=i].to_vec());
        self.lookup(&named)
            .and_then(|ino| self.cur.inodes.get(&ino))
            .is_some_and(|n| n.placed_by_person)
    }

    /// Whether a symbolic link is at a path given as text.
    #[must_use]
    pub fn is_symlink_text(&self, path: &str) -> bool {
        let p = LocalPath::from_strs(&path.split('/').collect::<Vec<_>>());
        self.lookup(&p)
            .and_then(|i| self.cur.inodes.get(&i))
            .is_some_and(|n| matches!(n.body, Body::Link(_)))
    }

    /// A path (as key components) below which every call of the engine
    /// is refused from now on.
    pub fn deny(&mut self, keys: Vec<Vec<u8>>) {
        self.faults.denied.insert(keys);
    }

    /// Nothing at or below this path (as key components) may be changed
    /// from now on; it may be read.
    pub fn make_read_only(&mut self, keys: Vec<Vec<u8>>) {
        self.faults.read_only.insert(keys);
    }

    /// A file (as key components) another program holds open from now on.
    pub fn hold_open(&mut self, keys: Vec<Vec<u8>>) {
        self.faults.in_use.insert(keys);
    }

    /// The other program closes that file.
    pub fn close(&mut self, keys: &[Vec<u8>]) {
        self.faults.in_use.remove(keys);
    }

    /// The paths the disk refused to the engine as in use since the last
    /// call (`refused_in_use`).
    pub fn take_refused_in_use(&mut self) -> Vec<LocalPath> {
        std::mem::take(&mut self.refused_in_use)
    }

    /// For the tests of the judges (`run::Sabotage`): removes a file as a
    /// faulty engine would, with no trace in the holding area. Returns
    /// whether a file was there.
    pub fn rogue_remove(&mut self, path: &LocalPath) -> bool {
        let mark = self.log.len();
        let done = self.unlink_file(path).is_ok();
        self.person_done(mark);
        done
    }

    /// For the tests of the judges (`run::Sabotage::TrashAfter`): moves a
    /// file straight from its name into the computer's trash, unexamined,
    /// as an engine that never makes the conflict copy would. Returns
    /// whether a file was there.
    pub fn rogue_trash(&mut self, path: &LocalPath) -> bool {
        let Some(bytes) = self.content(path) else {
            return false;
        };
        let mark = self.log.len();
        if self.unlink_file(path).is_err() {
            return false;
        }
        self.person_done(mark);
        self.trash.push(Trashed {
            original: path.clone(),
            from: path.clone(),
            hash: Hash::of(&bytes),
            bytes,
            at_ns: self.clock.now_ns(),
        });
        true
    }

    /// For the judges' tests only (`run::Sabotage::FlipAfter`): one byte
    /// of the file at `path` changes in place and nothing else does, not
    /// its size, its times or its durability, as a faulty engine's
    /// unverified write would leave it. Whether a file was there.
    pub fn rogue_flip(&mut self, path: &LocalPath) -> bool {
        let Some(ino) = self.lookup(path) else {
            return false;
        };
        let mut flipped = false;
        for v in [&mut self.cur, &mut self.durable] {
            if let Some(node) = v.inodes.get_mut(&ino)
                && let Body::File(b) = &mut node.body
                && let Some(first) = b.first_mut()
            {
                *first ^= 0x20;
                node.hash.set(None);
                flipped = true;
            }
        }
        flipped
    }

    /// The volume's identity as the engine is told it now.
    fn volume_now(&self) -> u64 {
        if self.root_state == RootState::OtherVolume {
            self.volume_id ^ 0x5a5a_0000
        } else {
            self.volume_id
        }
    }

    // ----- faults of the whole volume ---------------------------------

    /// The root disappears (unplugged, unmounted): a power cut for this
    /// disk, then nothing answers. Returns the cut's line for the log.
    pub fn root_vanish(&mut self, rng: &mut SimRng) -> String {
        let line = self.leave(rng);
        self.set_root(RootState::Missing);
        line
    }

    /// An empty folder without the marker takes the root's place (the
    /// volume was unmounted and its mount point is left): a power cut for
    /// the volume that was there.
    pub fn root_replace(&mut self, rng: &mut SimRng) -> String {
        let line = self.leave(rng);
        self.set_root(RootState::Replaced);
        line
    }

    /// Another volume with the same files answers at the root's path.
    pub fn volume_change(&mut self) {
        if self.root_state == RootState::Present {
            self.set_root(RootState::OtherVolume);
        }
    }

    /// The root comes back as the cut left it.
    pub fn root_back(&mut self) {
        if let Some(v) = self.stashed.take() {
            self.cur = v.clone();
            self.durable = v;
            self.log.clear();
        }
        self.set_root(RootState::Present);
    }

    /// The person accepts the folder found in the root's place as the
    /// root from now on (plan 3.17, R5): what was there before is gone
    /// from this device.
    pub fn root_accept(&mut self) {
        self.stashed = None;
        self.set_root(RootState::Present);
    }

    /// Cuts the present volume off and leaves an empty folder in its
    /// place, unless that already happened.
    fn leave(&mut self, rng: &mut SimRng) -> String {
        if self.root_state != RootState::Present && self.root_state != RootState::OtherVolume {
            return "the root was gone already".to_owned();
        }
        let line = self.power_cut(rng);
        let now = self.clock.now_ns();
        let mut inodes = BTreeMap::new();
        inodes.insert(
            self.cur.root,
            Inode {
                body: Body::Dir(BTreeMap::new()),
                mtime_ns: now,
                ctime_ns: now,
                birth_ns: now,
                exec: false,
                was_real: true,
                placed_by_person: false,
                hash: Cell::new(None),
            },
        );
        let empty = Volume {
            inodes,
            root: self.cur.root,
        };
        self.stashed = Some(std::mem::replace(&mut self.cur, empty.clone()));
        self.durable = empty;
        line
    }

    /// A clean shutdown: the system flushes everything, so all that a
    /// reader sees now is what the disk holds (`fault reboot`).
    pub fn shut_down(&mut self) {
        self.log.clear();
        self.durable = self.cur.clone();
    }

    /// A power cut: every pending change that is not durable is kept or
    /// lost, in one of the two patterns of the module comment. Returns a
    /// line for the run's log.
    pub fn power_cut(&mut self, rng: &mut SimRng) -> String {
        self.before_cut = Some(self.cur.clone());
        let journal = rng.chance(50);
        let pending_names = self
            .log
            .iter()
            .filter(|p| p.is_names() && !p.durable)
            .count() as u64;
        // Journal pattern: a prefix of the pending name changes, and per
        // file a prefix of its pending changes.
        let keep_names = rng.range(0, pending_names);
        let mut per_file: BTreeMap<u64, u64> = BTreeMap::new();
        for p in self.log.iter().filter(|p| !p.durable) {
            if let Some(ino) = p.file() {
                *per_file.entry(ino).or_default() += 1;
            }
        }
        let keep_file: BTreeMap<u64, u64> = per_file
            .iter()
            .map(|(ino, n)| (*ino, rng.range(0, *n)))
            .collect();
        let mut v = self.durable.clone();
        let mut seen_names = 0;
        let mut seen_file: BTreeMap<u64, u64> = BTreeMap::new();
        let (mut kept, mut lost, mut torn) = (0u32, 0u32, 0u32);
        // Scattered pattern: a change of names cannot survive a lost one
        // it stands on (the same name, the item's own creation, the
        // folder it is in): unrelated changes are lost by themselves.
        let mut lost_slots: BTreeSet<(u64, Vec<u8>)> = BTreeSet::new();
        let mut lost_inos: BTreeSet<u64> = BTreeSet::new();
        for p in std::mem::take(&mut self.log) {
            let keep = if p.durable {
                true
            } else if let (true, LogOp::Meta(m)) = (p.is_names(), &p.op) {
                seen_names += 1;
                let keep = if journal {
                    seen_names <= keep_names
                } else {
                    let stands_on_lost = m.slots().iter().any(|x| lost_slots.contains(x))
                        || m.places().iter().any(|x| lost_inos.contains(x))
                        || m.dirs().iter().any(|x| lost_inos.contains(x));
                    !stands_on_lost && rng.chance(50)
                };
                if !keep {
                    lost_slots.extend(m.slots());
                    if let MetaOp::Link { ino, .. } = m {
                        lost_inos.insert(*ino);
                    }
                }
                keep
            } else {
                let ino = p.file().unwrap_or_default();
                let i = seen_file.entry(ino).or_default();
                *i += 1;
                if journal {
                    *i <= keep_file.get(&ino).copied().unwrap_or(0)
                } else {
                    rng.chance(50)
                }
            };
            match (&p.op, keep) {
                (LogOp::Meta(m), true) => apply_meta(&mut v, m),
                (LogOp::Data { ino, op }, true) => apply_data(&mut v, *ino, op),
                // A lost write may have landed in part.
                (LogOp::Data { ino, op }, false) if rng.chance(30) => {
                    apply_data(&mut v, *ino, &tear(op, rng));
                    torn += 1;
                }
                _ => {}
            }
            if !p.durable {
                if keep {
                    kept += 1;
                } else {
                    lost += 1;
                }
            }
        }
        // Items no name reaches any more are gone (their numbers free).
        gc(&mut v);
        // A number is free when no item holds it: not on the volume the
        // cut leaves, and not on the root's own volume while it is away
        // (`stashed`, a replaced or missing root), which comes back with
        // every number it held (`root_back`). Counting the away volume's
        // numbers free gave them out again after its return, and a new
        // file took the place of `.hearthsync` itself, so the marker was
        // gone for good (quick seed 20698 on c176228: a power cut while
        // the root was replaced, then a hang paused on the root).
        if self.kind.reuses_numbers() {
            let away = self.stashed.as_ref();
            self.free_inos = (2..self.next_ino)
                .filter(|i| !v.inodes.contains_key(i))
                .filter(|i| away.is_none_or(|s| !s.inodes.contains_key(i)))
                .collect();
        }
        self.cur = v.clone();
        self.durable = v;
        format!(
            "power cut ({}): of the unflushed changes {kept} kept, {lost} lost, {torn} of the lost torn",
            if journal { "as a journal" } else { "scattered" }
        )
    }

    // ----- what the checkers read --------------------------------------

    /// Every file on the volume now, the engine's own included, for the
    /// guarantee functions (I2, I4, I5).
    #[must_use]
    pub fn files(&self) -> Vec<DiskFile> {
        self.files_of(&self.cur)
    }

    /// Every file on the root's own volume, also while it is away: the
    /// volume as its going left it (the power cut of `leave` applied),
    /// out of the engine's sight but not lost. A judge of the step in
    /// which the root went (`fault root-vanish-at`) compares the step's
    /// start with this, never with the empty folder left in the root's
    /// place: what the person saved is still on the unplugged disk.
    #[must_use]
    pub fn files_while_away(&self) -> Vec<DiskFile> {
        self.files_of(self.stashed.as_ref().unwrap_or(&self.cur))
    }

    /// Every file on the volume as it was just before the last power cut,
    /// since the runner's last `forget_cut`: what the engine's dying step
    /// had left (I11 judges only what the cut itself took). `None` when
    /// no cut came since.
    #[must_use]
    pub fn files_before_cut(&self) -> Option<Vec<DiskFile>> {
        self.before_cut.as_ref().map(|v| self.files_of(v))
    }

    /// Forgets the volume kept at the last power cut: called as each
    /// engine step begins, so a cut is judged only in its own step.
    pub fn forget_cut(&mut self) {
        self.before_cut = None;
    }

    /// The files of a volume, by path from its root.
    fn files_of(&self, vol: &Volume) -> Vec<DiskFile> {
        let mut out = Vec::new();
        Self::walk_in(vol, vol.root, &LocalPath::root(), &mut |p, ino, node| {
            if let Body::File(b) = &node.body {
                let hash = node.hash.get().unwrap_or_else(|| {
                    let h = Hash::of(b);
                    node.hash.set(Some(h));
                    h
                });
                out.push(DiskFile {
                    path: p.clone(),
                    hash,
                    file_id: FileId {
                        volume: self.volume_now(),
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
    #[must_use]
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
    #[must_use]
    pub fn content(&self, path: &LocalPath) -> Option<Vec<u8>> {
        let ino = self.lookup(path)?;
        match &self.cur.inodes.get(&ino)?.body {
            Body::File(b) => Some(b.clone()),
            _ => None,
        }
    }

    /// The change time of the item at a path (what the system's own clock
    /// said when it last changed).
    #[must_use]
    pub fn ctime(&self, path: &LocalPath) -> Option<i64> {
        let ino = self.lookup(path)?;
        self.cur.inodes.get(&ino).map(|n| n.ctime_ns)
    }

    /// Whether a file (not a folder or a link) is at a path.
    fn is_file(&self, path: &LocalPath) -> bool {
        self.lookup(path)
            .and_then(|i| self.cur.inodes.get(&i))
            .is_some_and(|n| matches!(n.body, Body::File(_)))
    }

    /// Whether a folder is at a path.
    #[must_use]
    pub fn is_folder(&self, path: &LocalPath) -> bool {
        self.lookup(path)
            .and_then(|i| self.cur.inodes.get(&i))
            .is_some_and(|n| matches!(n.body, Body::Dir(_)))
    }

    /// The number of the item at a path (as the volume compares names),
    /// the `id` of its `FileId`: tells two items apart where their paths
    /// are the same text (a file on one side, a folder on the other).
    #[must_use]
    pub fn item_id(&self, path: &LocalPath) -> Option<u128> {
        self.lookup(path).map(u128::from)
    }

    /// The item at a path as the world knows it: its number and the
    /// moment it was made, which together name one item even where the
    /// volume hands a freed number out again (quick 24236: a download
    /// took the number of the file the person had moved away). Kept for
    /// every volume, also one that reports no birth times.
    #[must_use]
    pub fn item_identity(&self, path: &LocalPath) -> Option<(u128, i64)> {
        let ino = self.lookup(path)?;
        self.cur
            .inodes
            .get(&ino)
            .map(|n| (u128::from(ino), n.birth_ns))
    }

    /// Whether anything is at a path (as the volume compares names).
    #[must_use]
    pub fn exists(&self, path: &LocalPath) -> bool {
        self.lookup(path).is_some()
    }

    /// The name stored on disk for each component of a path that exists.
    #[must_use]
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
        Self::walk_in(&self.cur, ino, path, f);
    }

    /// Every item of a volume from `ino` down, with its path.
    fn walk_in(
        vol: &Volume,
        ino: u64,
        path: &LocalPath,
        f: &mut dyn FnMut(&LocalPath, u64, &Inode),
    ) {
        let Some(node) = vol.inodes.get(&ino) else {
            return;
        };
        f(path, ino, node);
        if let Body::Dir(d) = &node.body {
            for (name, child) in d.values() {
                Self::walk_in(vol, *child, &path.join(&LocalName(name.clone())), f);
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
    ///
    /// # Errors
    ///
    /// When the folder is missing, the volume cannot hold the name, or
    /// the root is not there.
    pub fn person_write(
        &mut self,
        path: &LocalPath,
        bytes: &[u8],
        mtime_shift_ns: i64,
    ) -> FsResult<()> {
        self.person_check()?;
        let mark = self.log.len();
        let mtime = self.clock.now_ns().saturating_add(mtime_shift_ns);
        if let Some(old) = self.content(path) {
            self.replaced.insert(Hash::of(&old));
        }
        if self.lookup(path).is_none() {
            self.do_create(path, Body::File(Vec::new()), By::Person)?;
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
        self.person_done(mark);
        Ok(())
    }

    /// A person's program sets a file's modification time, content
    /// unchanged.
    ///
    /// # Errors
    ///
    /// When no file is there, or the root is not.
    pub fn person_set_mtime(&mut self, path: &LocalPath, mtime_ns: i64) -> FsResult<()> {
        self.person_check()?;
        let mark = self.log.len();
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        let exec = self.cur.inodes.get(&ino).is_some_and(|n| n.exec);
        let ctime_ns = self.clock.now_ns();
        self.push(LogOp::Meta(MetaOp::SetMeta {
            ino,
            mtime_ns,
            ctime_ns,
            exec,
        }));
        self.person_done(mark);
        Ok(())
    }

    /// A person makes a folder.
    ///
    /// # Errors
    ///
    /// When the folder above is missing, the name is taken or cannot be
    /// held, or the root is not there.
    pub fn person_mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.person_check()?;
        let mark = self.log.len();
        if self.lookup(path).is_some() {
            return Err(FsError::Exists);
        }
        self.do_create(path, Body::Dir(BTreeMap::new()), By::Person)?;
        self.person_done(mark);
        Ok(())
    }

    /// A person makes a symbolic link.
    ///
    /// # Errors
    ///
    /// As for a new file.
    pub fn person_symlink(&mut self, path: &LocalPath, target: &str) -> FsResult<()> {
        self.person_check()?;
        let mark = self.log.len();
        if self.lookup(path).is_some() {
            return Err(FsError::Exists);
        }
        self.do_create(path, Body::Link(target.to_owned()), By::Person)?;
        self.person_done(mark);
        Ok(())
    }

    /// A person renames or moves (refused when the target name is taken
    /// by another item; a case-only rename of one item is allowed).
    ///
    /// # Errors
    ///
    /// When the source is missing, the target name is taken or cannot be
    /// held, or the root is not there.
    pub fn person_rename(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        self.person_check()?;
        let mark = self.log.len();
        let r = self.do_rename(from, to, By::Person);
        self.person_done(mark);
        r
    }

    /// A person deletes a file or a folder with all it holds.
    ///
    /// # Errors
    ///
    /// When nothing is there, or the root is not.
    pub fn person_delete(&mut self, path: &LocalPath) -> FsResult<()> {
        self.person_check()?;
        let mark = self.log.len();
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
        self.person_done(mark);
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

    /// Logs a change and applies it to the present state. A change of
    /// names waits for the flush of every folder it touches; a change of
    /// one file's bytes or times for that file's flush.
    fn push(&mut self, op: LogOp) {
        match &op {
            LogOp::Meta(m) => apply_meta(&mut self.cur, m),
            LogOp::Data { ino, op } => apply_data(&mut self.cur, *ino, op),
        }
        if let LogOp::Meta(MetaOp::Unlink { .. }) = &op {
            let before: BTreeSet<u64> = self.cur.inodes.keys().copied().collect();
            gc(&mut self.cur);
            for i in before {
                if !self.cur.inodes.contains_key(&i) {
                    self.last_freed = Some(i);
                    if self.kind.reuses_numbers() {
                        self.free_inos.insert(i);
                    }
                }
            }
        }
        let waits = match &op {
            LogOp::Meta(m) => m.commits_with().into_iter().collect(),
            LogOp::Data { .. } => BTreeSet::new(),
        };
        self.log.push(Pending {
            op,
            waits,
            durable: false,
        });
    }

    /// Makes the pending changes at `seeds` durable, with every earlier
    /// pending change of names they depend on (the item they act on, the
    /// name they act at, the folders they are in): a file system commits a
    /// change only with what it stands on. Then folds what is durable at
    /// the front of the log into `durable`.
    fn harden(&mut self, seeds: &BTreeSet<usize>) {
        let mut slots: BTreeSet<(u64, Vec<u8>)> = BTreeSet::new();
        let mut inos: BTreeSet<u64> = BTreeSet::new();
        for i in (0..self.log.len()).rev() {
            let p = &self.log[i];
            let (p_slots, p_places, p_needs) = match &p.op {
                LogOp::Meta(m) => (m.slots(), m.places(), m.dirs()),
                LogOp::Data { ino, .. } => (Vec::new(), Vec::new(), vec![*ino]),
            };
            let wanted = seeds.contains(&i)
                || (p.is_names()
                    && !p.durable
                    && (p_slots.iter().any(|x| slots.contains(x))
                        || p_places.iter().any(|x| inos.contains(x))));
            if !wanted {
                continue;
            }
            slots.extend(p_slots);
            inos.extend(p_places);
            inos.extend(p_needs);
            if let LogOp::Meta(MetaOp::SetMeta { ino, .. }) = &self.log[i].op {
                inos.insert(*ino);
            }
            self.log[i].durable = true;
            self.log[i].waits.clear();
        }
        let done = self.log.iter().take_while(|p| p.durable).count();
        for p in self.log.drain(..done) {
            match &p.op {
                LogOp::Meta(m) => apply_meta(&mut self.durable, m),
                LogOp::Data { ino, op } => apply_data(&mut self.durable, *ino, op),
            }
        }
        if done > 0 {
            gc(&mut self.durable);
        }
    }

    /// `sync_dir`: the pending changes of names that waited for this
    /// folder no longer do, and those that wait for no folder more are
    /// durable (with what they stand on: `harden`).
    fn flush_dir(&mut self, dir: u64) {
        let mut seeds = BTreeSet::new();
        for (i, p) in self.log.iter_mut().enumerate() {
            if p.is_names() && !p.durable && p.waits.remove(&dir) && p.waits.is_empty() {
                seeds.insert(i);
            }
        }
        self.harden(&seeds);
    }

    /// `sync_file`: this file's pending bytes, times and execute bit are
    /// durable. Its name is not (the invariants above).
    fn flush_file(&mut self, file: u64) {
        let mut any = false;
        for p in &mut self.log {
            if !p.durable && p.file() == Some(file) {
                p.durable = true;
                any = true;
            }
        }
        if any {
            self.harden(&BTreeSet::new());
        }
    }

    /// A person's act is done: its own changes (the log from `mark` on)
    /// are durable, with the folders leading to them.
    fn person_done(&mut self, mark: usize) {
        let seeds: BTreeSet<usize> = (mark..self.log.len()).collect();
        self.harden(&seeds);
    }

    fn new_ino(&mut self) -> u64 {
        if std::mem::take(&mut self.faults.reuse_number)
            && let Some(i) = self.last_freed.take()
            && !self.cur.inodes.contains_key(&i)
        {
            self.free_inos.remove(&i);
            self.fired.push("reuse-number");
            return i;
        }
        if let Some(i) = self.free_inos.pop_first() {
            return i;
        }
        let i = self.next_ino;
        self.next_ino += 1;
        i
    }

    fn do_create(&mut self, path: &LocalPath, body: Body, by: By) -> FsResult<()> {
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
                birth_ns: now,
                exec: false,
                was_real: !crate::judge::engine_path(path),
                placed_by_person: by == By::Person,
                hash: Cell::new(None),
            },
        }));
        Ok(())
    }

    fn do_rename(&mut self, from: &LocalPath, to: &LocalPath, by: By) -> FsResult<()> {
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
            ino: src,
            to_real: !crate::judge::engine_path(to),
            by_person: by == By::Person,
            ctime_ns: self.clock.now_ns(),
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

    /// The durability boundary at one engine call (`BoundaryWatch`),
    /// asked before the call counts: `name` the call, `paths` what it
    /// names, `temp` its path when it may be a download's step on its own
    /// temporary file, `changes` when it changes the disk, `folder` when it
    /// moves or removes a folder. A dead process makes no call to judge.
    fn boundary_at(
        &self,
        name: &str,
        paths: &[&LocalPath],
        temp: Option<&LocalPath>,
        changes: bool,
        folder: bool,
    ) {
        if self.dead.get() {
            return;
        }
        let call = DiskCall {
            paths,
            temp,
            changes,
            folder,
        };
        let kind = self.kind;
        // The witness compares names as this volume does.
        let key = move |n: &LocalName| {
            Some(NameKey(
                String::from_utf8_lossy(&kind.key(&n.0)).into_owned(),
            ))
        };
        self.boundary.check_disk(&call, &key, || {
            format!(
                "the disk's `{name}` on {:?}",
                paths.iter().map(|p| p.display()).collect::<Vec<_>>()
            )
        });
    }

    /// Counts one engine call and applies the faults that fire on it.
    fn enter(&mut self, path: Option<&LocalPath>, access: Access) -> FsResult<()> {
        let writes = access != Access::Read;
        if self.dead.get() {
            return Err(FsError::Io(KILLED.into()));
        }
        self.calls += 1;
        if let Some(death) = self.faults.kill_at.remove(&self.calls) {
            self.dead.set(true);
            self.death = Some(death);
            self.fired.push(match death {
                Death::Kill => "crash",
                Death::PowerCut => "power-cut",
            });
            return Err(FsError::Io(KILLED.into()));
        }
        if let Some(seed) = self.faults.vanish_at.remove(&self.calls) {
            let _ = self.root_vanish(&mut SimRng::new(seed));
            self.fired.push("root-vanish-at");
        }
        if self.root_state == RootState::Missing {
            return Err(FsError::RootUnavailable);
        }
        if let Some(p) = path {
            let keys: Vec<Vec<u8>> = p.0.iter().map(|c| self.kind.key(&c.0)).collect();
            if self.faults.denied.iter().any(|d| keys.starts_with(d)) {
                return Err(FsError::PermissionDenied);
            }
            if writes && self.faults.read_only.iter().any(|d| keys.starts_with(d)) {
                return Err(FsError::PermissionDenied);
            }
            if writes && self.faults.in_use.iter().any(|d| keys == *d) {
                self.refused_in_use.push(p.clone());
                return Err(FsError::InUse);
            }
            // NTFS refuses to move or remove a folder while a file below
            // it is open without delete sharing (a sharing violation; the
            // engine's NTFS ruling, core-fix 1c82f71). The refusal is the
            // folder's, and is told to the model as such (model-fix
            // 7c9d85e: `DiskRefused` at the folder, `in_use`).
            if writes
                && self.kind.rules().windows_names
                && self.is_folder(p)
                && self
                    .faults
                    .in_use
                    .iter()
                    .any(|d| d.len() > keys.len() && d.starts_with(&keys))
            {
                self.refused_in_use.push(p.clone());
                return Err(FsError::InUse);
            }
        }
        if writes {
            self.writes += 1;
            let due: Vec<u64> = self.faults.full_at.range(..=self.writes).copied().collect();
            for n in due {
                self.faults.full_at.remove(&n);
                self.faults.full = true;
                self.fired.push("disk-full");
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
                volume: self.volume_now(),
                id: u128::from(ino),
            },
            size,
            mtime_ns: n.mtime_ns,
            ctime_ns: n.ctime_ns,
            birth_ns: self.kind.has_birth_times().then_some(n.birth_ns),
            exec: n.exec,
        })
    }

    /// The bytes free now as the judges see them, without counting a
    /// call: none while the disk is full by a fault, else what the
    /// capacity leaves (`Fs::free_space` answers the engine the same).
    #[must_use]
    pub fn free_now(&self) -> u64 {
        if self.faults.full {
            0
        } else {
            self.capacity.saturating_sub(self.used())
        }
    }

    fn used(&self) -> u64 {
        let trashed: u64 = self.trash.iter().map(|t| t.bytes.len() as u64).sum();
        trashed
            + self
                .cur
                .inodes
                .values()
                .map(|n| match &n.body {
                    Body::File(b) => b.len() as u64,
                    _ => 0,
                })
                .sum::<u64>()
    }

    fn in_engine_dir(path: &LocalPath, sub: &str) -> bool {
        path.0.len() >= 3 && path.0[0].0 == ENGINE_DIR.as_bytes() && path.0[1].0 == sub.as_bytes()
    }
}

impl Fs for SimDisk {
    fn volume(&mut self) -> FsResult<u64> {
        self.boundary_at("volume", &[], None, false, false);
        self.enter(None, Access::Read)?;
        Ok(self.volume_now())
    }

    fn read_marker(&mut self) -> FsResult<Option<String>> {
        self.boundary_at("read_marker", &[], None, false, false);
        self.enter(None, Access::Read)?;
        let p = LocalPath::from_strs(&[ENGINE_DIR, "root"]);
        Ok(self
            .content(&p)
            .map(|b| String::from_utf8_lossy(&b).into_owned()))
    }

    fn write_marker(&mut self, marker: &str) -> FsResult<()> {
        self.boundary_at("write_marker", &[], None, true, false);
        self.enter(None, Access::Grow)?;
        let dir = LocalPath::from_strs(&[ENGINE_DIR]);
        if self.lookup(&dir).is_none() {
            self.do_create(&dir, Body::Dir(BTreeMap::new()), By::Engine)?;
        }
        let p = dir.join(&LocalName(b"root".to_vec()));
        if self.lookup(&p).is_none() {
            self.do_create(&p, Body::File(Vec::new()), By::Engine)?;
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
        // The marker is written as a careful program writes: the file
        // and the folders leading to it flushed.
        self.flush_file(ino);
        let engine_dir = self.lookup(&dir).ok_or(FsError::NotFound)?;
        self.flush_dir(engine_dir);
        self.flush_dir(self.cur.root);
        Ok(())
    }

    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>> {
        self.boundary_at("list_dir", &[dir], None, false, false);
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

    /// From the faults alone, as `access(2)` answers from permissions: a
    /// denied folder (or one below a denied place) cannot be looked at, a
    /// read-only one may not be written in.
    fn may_write_in(&mut self, dir: &LocalPath) -> FsResult<bool> {
        self.boundary_at("may_write_in", &[dir], None, false, false);
        self.enter(Some(dir), Access::Read)?;
        let Some(ino) = self.lookup(dir) else {
            return Err(FsError::NotFound);
        };
        if !matches!(
            self.cur.inodes.get(&ino).map(|n| &n.body),
            Some(Body::Dir(_))
        ) {
            return Err(FsError::NotAFolder);
        }
        let keys: Vec<Vec<u8>> = dir.0.iter().map(|c| self.kind.key(&c.0)).collect();
        Ok(!self.faults.read_only.iter().any(|d| keys.starts_with(d)))
    }

    fn stat(&mut self, path: &LocalPath) -> FsResult<Option<Meta>> {
        self.boundary_at("stat", &[path], Some(path), false, false);
        self.enter(Some(path), Access::Read)?;
        match path.parent() {
            Some(p) if self.lookup(&p).is_none() => return Ok(None),
            _ => {}
        }
        Ok(self.lookup(path).and_then(|i| self.meta_of(i)))
    }

    fn read(&mut self, path: &LocalPath, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        self.boundary_at("read", &[path], Some(path), false, false);
        self.enter(Some(path), Access::Read)?;
        self.reads += 1;
        self.change_between_reads(path);
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        let Some(Body::File(b)) = self.cur.inodes.get(&ino).map(|n| &n.body) else {
            return Err(FsError::Io("not a file".into()));
        };
        let start = crate::index_of(offset).min(b.len());
        let end = crate::index_of(offset.saturating_add(len)).min(b.len());
        let mut out = b[start..end].to_vec();
        if self.faults.bitrot_at.remove(&self.reads) {
            self.fired.push("bitrot");
            self.bitrot_read.push(Hash::of(b));
            if let Some(b) = out.first_mut() {
                *b ^= 0x5a;
            }
        }
        Ok(out)
    }

    fn create(&mut self, path: &LocalPath) -> FsResult<()> {
        self.boundary_at("create", &[path], None, true, false);
        self.enter(Some(path), Access::Grow)?;
        self.do_create(path, Body::File(Vec::new()), By::Engine)
    }

    fn write_at(&mut self, path: &LocalPath, offset: u64, data: &[u8]) -> FsResult<()> {
        self.boundary_at("write_at", &[path], Some(path), true, false);
        self.enter(Some(path), Access::Grow)?;
        // Also a write far beyond the end: the volume has no room for the
        // file it would make, and the simulator's memory is not the
        // engine's to take.
        if self.used().saturating_add(data.len() as u64) > self.capacity
            || offset.saturating_add(data.len() as u64) > self.capacity
        {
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
        self.boundary_at("truncate", &[path], None, true, false);
        self.enter(Some(path), Access::Grow)?;
        if len > self.capacity {
            return Err(FsError::NoSpace);
        }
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
        self.boundary_at("set_meta", &[path], Some(path), true, false);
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
        self.boundary_at("sync_file", &[path], Some(path), false, false);
        self.enter(Some(path), Access::Read)?;
        let ino = self.lookup(path).ok_or(FsError::NotFound)?;
        self.flush_file(ino);
        Ok(())
    }

    fn sync_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.boundary_at("sync_dir", &[path], None, false, false);
        self.enter(Some(path), Access::Read)?;
        let dir = self.dir_ino(path)?;
        self.flush_dir(dir);
        Ok(())
    }

    fn rename_noreplace(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        self.boundary_at(
            "rename_noreplace",
            &[from, to],
            None,
            true,
            self.is_folder(from),
        );
        self.enter(Some(from), Access::Change)?;
        self.enter_path_only(to)?;
        self.do_rename(from, to, By::Engine)?;
        // A file moved from a real name to one of the engine's places (to
        // take it away or replace it, sync.md 3.7 steps 4 and 5) is what
        // `edit-after-rename` writes into.
        if !crate::judge::engine_path(from) && crate::judge::engine_path(to) {
            self.edit_after_a_rename(to);
        }
        Ok(())
    }

    fn exchange(&mut self, a: &LocalPath, b: &LocalPath) -> FsResult<()> {
        self.boundary_at(
            "exchange",
            &[a, b],
            None,
            true,
            self.is_folder(a) || self.is_folder(b),
        );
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
            a_ino: ia,
            b_ino: ib,
            a_real: !crate::judge::engine_path(a),
            b_real: !crate::judge::engine_path(b),
            ctime_ns: self.clock.now_ns(),
        }));
        // The file that was at a real name is now at the engine's place
        // (a replace by exchange, sync.md 3.7 step 4): what
        // `edit-after-rename` writes into.
        match (crate::judge::engine_path(a), crate::judge::engine_path(b)) {
            (false, true) => self.edit_after_a_rename(b),
            (true, false) => self.edit_after_a_rename(a),
            _ => {}
        }
        Ok(())
    }

    fn mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.boundary_at("mkdir", &[path], None, true, false);
        self.enter(Some(path), Access::Grow)?;
        self.do_create(path, Body::Dir(BTreeMap::new()), By::Engine)
    }

    fn remove_empty_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.boundary_at("remove_empty_dir", &[path], None, true, true);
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
        self.boundary_at("remove_temp", &[path], None, true, self.is_folder(path));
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

    /// The computer's trash as the freedesktop.org specification has it
    /// on Linux (docs/sync.md 3.7): the file is renamed from its temporary
    /// name into the trash, which records `original`. A death at this call
    /// (the process killed or the power cut while the system works) leaves
    /// the file at `temp` on an odd call number and in the trash, the move
    /// finished, on an even one, so both of the doc comment's outcomes of
    /// a crash inside the call are met.
    fn move_to_system_trash(
        &mut self,
        temp: &LocalPath,
        original: &LocalPath,
    ) -> FsResult<TrashPlace> {
        self.boundary_at(
            "move_to_system_trash",
            &[temp, original],
            None,
            true,
            self.is_folder(temp),
        );
        let next = self.calls + 1;
        if !self.dead.get() && self.faults.kill_at.contains_key(&next) && next.is_multiple_of(2) {
            // The system finished the move; the process died before it
            // heard so (`enter` below meets the death). What it answers
            // does not matter: nobody hears it.
            let _finished = self.trash_now(temp, original);
        }
        self.enter(Some(temp), Access::Change)?;
        self.trash_now(temp, original)
    }

    fn free_space(&mut self) -> FsResult<u64> {
        self.boundary_at("free_space", &[], None, false, false);
        self.enter(None, Access::Read)?;
        if self.faults.full {
            return Ok(0);
        }
        Ok(self.capacity.saturating_sub(self.used()))
    }
}

impl SimDisk {
    /// `move_to_system_trash` once the call is counted: the checks of the
    /// interface, then the move, durable on return (the module's
    /// invariants).
    fn trash_now(&mut self, temp: &LocalPath, original: &LocalPath) -> FsResult<TrashPlace> {
        if self.root_state == RootState::Missing {
            return Err(FsError::RootUnavailable);
        }
        let in_temp_place = SimDisk::in_engine_dir(temp, "tmp")
            || temp
                .file_name()
                .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()));
        if !in_temp_place {
            self.breaches.push(format!(
                "move_to_system_trash outside the engine's temp places: {}",
                temp.display()
            ));
            return Err(FsError::PermissionDenied);
        }
        if original.0.is_empty() || crate::judge::engine_path(original) {
            self.breaches.push(format!(
                "move_to_system_trash with an original that is no real path: {}",
                original.display()
            ));
            return Err(FsError::PermissionDenied);
        }
        self.enter_path_only(temp)?;
        let ino = self.lookup(temp).ok_or(FsError::NotFound)?;
        let Some(Body::File(bytes)) = self.cur.inodes.get(&ino).map(|n| n.body.clone()) else {
            return Err(FsError::Io("not a file".into()));
        };
        if !self.has_trash_for(original) {
            return Err(FsError::NoTrash(format!(
                "no trash for {} (simulated)",
                original.display()
            )));
        }
        let dir = self.dir_ino(&temp.parent().ok_or(FsError::NotFound)?)?;
        let key = self.key_of(temp)?;
        self.push(LogOp::Meta(MetaOp::Unlink { dir, key }));
        // The folder it left is flushed: its removal is durable, and with
        // it every change of names it stands on (the rename that brought
        // it to the temporary name, `harden`).
        self.flush_dir(dir);
        let name = original
            .file_name()
            .map_or_else(String::new, |n| String::from_utf8_lossy(&n.0).into_owned());
        let place = format!("Trash/files/{name}.{}", self.trash.len() + 1);
        self.trash.push(Trashed {
            original: original.clone(),
            from: temp.clone(),
            hash: Hash::of(&bytes),
            bytes,
            at_ns: self.clock.now_ns(),
        });
        Ok(TrashPlace(place))
    }

    /// Applies the path faults to a second path of a call (no new count).
    fn enter_path_only(&mut self, path: &LocalPath) -> FsResult<()> {
        let keys: Vec<Vec<u8>> = path.0.iter().map(|c| self.kind.key(&c.0)).collect();
        if self.faults.denied.iter().any(|d| keys.starts_with(d)) {
            return Err(FsError::PermissionDenied);
        }
        if self.faults.in_use.iter().any(|d| keys == *d) {
            self.refused_in_use.push(path.clone());
            return Err(FsError::InUse);
        }
        Ok(())
    }

    /// The armed "file changes while it is read" fault: the first read of
    /// the named file passes; before the second, another program saves new
    /// bytes over it (durably, as a person's program does).
    fn change_between_reads(&mut self, path: &LocalPath) {
        let Some((keys, _)) = &self.faults.change_during_read else {
            return;
        };
        let mine: Vec<Vec<u8>> = path.0.iter().map(|c| self.kind.key(&c.0)).collect();
        if *keys != mine {
            return;
        }
        if !self.read_once {
            self.read_once = true;
            return;
        }
        self.read_once = false;
        if let Some((_, bytes)) = self.faults.change_during_read.take()
            && self.person_write(path, &bytes, 0).is_ok()
        {
            self.note_written(path);
            self.fired.push("change-during-read");
        }
    }

    /// The armed "edit after a rename" fault: counts the engine's moves of
    /// a file from a real name to one of its own places (a rename or an
    /// exchange; the caller knows which) and, at the one it was armed for,
    /// writes into the file at its new place as a program that held it
    /// open does (durably), before the engine's compare.
    fn edit_after_a_rename(&mut self, to: &LocalPath) {
        if self.faults.edit_after_rename.is_none() || !self.is_file(to) {
            return;
        }
        if let Some((left, _)) = &mut self.faults.edit_after_rename
            && *left > 1
        {
            *left -= 1;
            return;
        }
        if let Some((_, bytes)) = self.faults.edit_after_rename.take()
            && self.person_write(to, &bytes, 0).is_ok()
        {
            self.note_written(to);
            self.moment = Some(DiskMoment {
                files: self.files(),
                folders: self.folders(),
                trashed: self.trash.len(),
            });
            self.fired.push("edit-after-rename");
        }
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
            ino: _,
            to_real,
            by_person,
            ctime_ns,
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
                        touch_moved(v, ino, *to_real, *by_person, *ctime_ns);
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
            a_real,
            b_real,
            ctime_ns,
            ..
        } => {
            let a = dir_get(v, *a_dir, a_key);
            let b = dir_get(v, *b_dir, b_key);
            if let (Some((an, ai)), Some((bn, bi))) = (a, b) {
                dir_put(v, *a_dir, a_key, an, bi);
                dir_put(v, *b_dir, b_key, bn, ai);
                touch_moved(v, bi, *a_real, false, *ctime_ns);
                touch_moved(v, ai, *b_real, false, *ctime_ns);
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

/// An item arrived at a new name: its change time moves (as on Linux,
/// macOS and Windows), it has been at a real name if this one is, and it
/// is a person's placing or the engine's as the rename was (an exchange
/// is always the engine's).
fn touch_moved(v: &mut Volume, ino: u64, real: bool, by_person: bool, ctime_ns: i64) {
    if let Some(n) = v.inodes.get_mut(&ino) {
        n.ctime_ns = ctime_ns;
        n.was_real |= real;
        n.placed_by_person = by_person;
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
    // The bytes change: the remembered hash is theirs no more.
    n.hash.set(None);
    match op {
        DataOp::Write {
            offset,
            bytes,
            mtime_ns,
            ctime_ns,
        } => {
            let off = crate::index_of(*offset);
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
            b.resize(crate::index_of(*len), 0);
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
            bytes: bytes[..crate::index_of(rng.below(bytes.len() as u64 + 1))].to_vec(),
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
// The simulated disk's own calls, tried directly (clippy.toml).
#[allow(clippy::disallowed_methods)]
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

    /// Plan 3.4 rule 3 (E36): a folder keeps its birth time across a
    /// rename and a new one gets its own, also on the number of a removed
    /// one (`reuse-number`); a volume without birth times shows none.
    #[test]
    fn a_reused_number_comes_with_a_new_birth_time() {
        let world = WorldTime::new();
        let clock = Rc::new(SimClock::new(world.clone(), 0));
        let mut d = SimDisk::new(VolumeKind::Ext4, 9, clock, Rc::new(Cell::new(false)));
        d.person_mkdir(&p("A")).unwrap();
        let a = d.stat(&p("A")).unwrap().expect("A");
        world.advance(1_000);
        d.person_rename(&p("A"), &p("B")).unwrap();
        let b = d.stat(&p("B")).unwrap().expect("B");
        assert_eq!(
            (b.file_id, b.birth_ns),
            (a.file_id, a.birth_ns),
            "a rename keeps both"
        );
        d.person_mkdir(&p("X")).unwrap();
        d.person_delete(&p("B")).unwrap();
        d.faults.reuse_number = true;
        world.advance(1_000);
        d.person_mkdir(&p("C")).unwrap();
        let c = d.stat(&p("C")).unwrap().expect("C");
        assert_eq!(c.file_id, a.file_id, "the removed number again");
        assert!(
            c.birth_ns.is_some() && c.birth_ns != a.birth_ns,
            "a new birth time"
        );
        let mut nfs = disk(VolumeKind::Nfs);
        nfs.person_mkdir(&p("A")).unwrap();
        assert_eq!(nfs.stat(&p("A")).unwrap().expect("A").birth_ns, None);
    }

    /// What every volume promises: a name is certain only after its
    /// folder was flushed, a file's bytes only after the file was.
    #[test]
    fn only_what_was_flushed_is_certain_to_survive_a_power_cut() {
        let (mut lost_name, mut lost_bytes) = (false, false);
        for seed in 0..60 {
            let mut d = disk(VolumeKind::Ext4);
            d.person_write(&p("a"), b"old", 0).unwrap();
            // Flushed in full: bytes, then the folder.
            d.create(&p("c")).unwrap();
            d.write_at(&p("c"), 0, b"kept").unwrap();
            d.sync_file(&p("c")).unwrap();
            d.sync_dir(&LocalPath::root()).unwrap();
            // Bytes flushed, the folder not: the name may go (finding 16,
            // point 1: flushing a file flushes no name).
            d.create(&p("n")).unwrap();
            d.write_at(&p("n"), 0, b"named?").unwrap();
            d.sync_file(&p("n")).unwrap();
            // Nothing flushed.
            d.create(&p("t")).unwrap();
            d.write_at(&p("t"), 0, b"new bytes").unwrap();
            d.rename_noreplace(&p("t"), &p("b")).unwrap();
            d.power_cut(&mut SimRng::new(seed));
            assert_eq!(d.content(&p("c")).as_deref(), Some(&b"kept"[..]));
            assert_eq!(d.content(&p("a")).as_deref(), Some(&b"old"[..]));
            match d.content(&p("n")) {
                Some(bytes) => assert_eq!(
                    bytes, b"named?",
                    "a name that survives has its flushed bytes"
                ),
                None => lost_name = true,
            }
            if let Some(bytes) = d.content(&p("b")) {
                assert!(b"new bytes".starts_with(&bytes));
                lost_bytes |= bytes != b"new bytes";
            }
        }
        assert!(
            lost_name,
            "some cut loses a name whose folder was not flushed"
        );
        assert!(lost_bytes, "some cut loses unflushed bytes");
    }

    /// A rename is durable once both folders it changes are flushed (the
    /// strictest reading, as the core's test disk keeps it since core-fix
    /// df554ef), is one change (never at both names, never at neither),
    /// and flushing either folder alone makes nothing certain. An exchange
    /// likewise.
    #[test]
    fn a_rename_or_an_exchange_is_durable_once_both_its_folders_are_flushed() {
        let moved = |exchange: bool, flush: &[&str], seed: u64| {
            let mut d = disk(VolumeKind::Apfs);
            d.person_mkdir(&p("x")).unwrap();
            d.person_mkdir(&p("y")).unwrap();
            d.person_write(&p("x/f"), b"content", 0).unwrap();
            if exchange {
                d.person_write(&p("y/f"), b"other", 0).unwrap();
                d.exchange(&p("x/f"), &p("y/f")).unwrap();
            } else {
                d.rename_noreplace(&p("x/f"), &p("y/f")).unwrap();
            }
            for dir in flush {
                d.sync_dir(&p(dir)).unwrap();
            }
            d.power_cut(&mut SimRng::new(seed));
            if exchange {
                // Whole: each name holds one of the two, never the same.
                assert_ne!(d.content(&p("x/f")), d.content(&p("y/f")), "whole");
            } else {
                assert_ne!(
                    d.exists(&p("x/f")),
                    d.exists(&p("y/f")),
                    "at one name, whole"
                );
            }
            d.content(&p("y/f")).as_deref() == Some(&b"content"[..])
        };
        for exchange in [false, true] {
            let mut undone = [false; 3];
            for seed in 0..60 {
                assert!(moved(exchange, &["x", "y"], seed), "both flushed: it stays");
                for (i, flush) in [&[][..], &["x"][..], &["y"][..]].into_iter().enumerate() {
                    undone[i] |= !moved(exchange, flush, seed);
                }
            }
            assert_eq!(
                undone, [true; 3],
                "exchange {exchange}: some cut undoes it unless both are flushed"
            );
        }
    }

    /// Finding 16, point 2: a person saving a file flushes that file and
    /// the way to it, not what the engine left unflushed.
    #[test]
    fn a_persons_save_does_not_flush_the_engines_changes() {
        let mut lost = false;
        for seed in 0..60 {
            let mut d = disk(VolumeKind::Ntfs);
            d.mkdir(&p("made-by-engine")).unwrap();
            d.create(&p("t")).unwrap();
            d.write_at(&p("t"), 0, b"unflushed").unwrap();
            // The person saves into the folder the engine has not flushed:
            // their file is durable, and so the folder must be.
            d.person_write(&p("made-by-engine/mine"), b"saved", 0)
                .unwrap();
            d.power_cut(&mut SimRng::new(seed));
            assert_eq!(
                d.content(&p("made-by-engine/mine")).as_deref(),
                Some(&b"saved"[..])
            );
            lost |= d.content(&p("t")).as_deref() != Some(&b"unflushed"[..]);
        }
        assert!(lost, "some cut loses what the engine had not flushed");
    }

    /// Finding 16, point 3: a root that vanishes is cut off, not kept
    /// whole for its return.
    #[test]
    fn a_vanishing_root_is_a_power_cut_for_that_disk() {
        let mut lost = false;
        for seed in 0..60 {
            let mut d = disk(VolumeKind::Ext4);
            d.create(&p("t")).unwrap();
            d.write_at(&p("t"), 0, b"unflushed").unwrap();
            d.root_vanish(&mut SimRng::new(seed));
            assert_eq!(d.root_state(), RootState::Missing);
            d.root_back();
            lost |= d.content(&p("t")).as_deref() != Some(&b"unflushed"[..]);
        }
        assert!(lost, "some unplugging loses what was not flushed");
    }

    /// A power cut while the root is replaced frees no number the root's
    /// own volume holds: back in its place, its folders stay folders when
    /// new items are made (quick seed 20698 on c176228, where a new file
    /// took `.hearthsync`'s number and the marker was gone for good;
    /// `regressions/sim-a-power-cut-while-the-root-is-away-keeps-its-numbers`).
    #[test]
    fn a_power_cut_while_the_root_is_away_keeps_its_numbers() {
        for seed in 0..20 {
            let mut d = disk(VolumeKind::Ext4);
            d.write_marker("m").unwrap();
            d.mkdir(&p("docs")).unwrap();
            d.person_write(&p("docs/a"), b"a", 0).unwrap();
            d.shut_down();
            d.root_replace(&mut SimRng::new(seed));
            d.power_cut(&mut SimRng::new(seed));
            d.root_back();
            for i in 0..8 {
                d.person_write(&p(&format!("new{i}")), b"n", 0).unwrap();
            }
            assert_eq!(d.read_marker().unwrap().as_deref(), Some("m"), "{seed}");
            assert!(d.folders().contains(&p("docs")), "{seed}");
            assert_eq!(
                d.content(&p("docs/a")).as_deref(),
                Some(&b"a"[..]),
                "{seed}"
            );
        }
    }

    /// Finding 16, point 4: a later change can survive an earlier,
    /// unrelated one, and a lost write under a kept later one leaves
    /// zeros; a change never survives one it stands on.
    #[test]
    fn unflushed_changes_are_lost_one_by_one_but_never_out_of_order() {
        let (mut later_only, mut hole) = (false, false);
        for seed in 0..200 {
            let mut d = disk(VolumeKind::Ext4);
            d.person_write(&p("one"), b"1", 0).unwrap();
            d.person_write(&p("two"), b"2", 0).unwrap();
            d.rename_noreplace(&p("one"), &p("uno")).unwrap();
            d.rename_noreplace(&p("two"), &p("dos")).unwrap();
            // A chain: each step stands on the one before.
            d.create(&p("c")).unwrap();
            d.rename_noreplace(&p("c"), &p("c2")).unwrap();
            d.rename_noreplace(&p("c2"), &p("c3")).unwrap();
            // Two writes to one durable file.
            d.person_write(&p("data"), b"", 0).unwrap();
            d.write_at(&p("data"), 0, b"AAAA").unwrap();
            d.write_at(&p("data"), 4, b"BBBB").unwrap();
            d.power_cut(&mut SimRng::new(seed));
            later_only |= d.exists(&p("one")) && d.exists(&p("dos"));
            let names = [p("c"), p("c2"), p("c3")];
            assert!(names.iter().filter(|n| d.exists(n)).count() <= 1);
            hole |= d.content(&p("data")).as_deref() == Some(&b"\0\0\0\0BBBB"[..]);
        }
        assert!(
            later_only,
            "some cut keeps a later rename and loses an earlier one"
        );
        assert!(hole, "some cut loses a write under a kept later one");
    }

    #[test]
    fn a_rename_moves_the_change_time_and_marks_a_real_name() {
        let world = WorldTime::new();
        let clock = Rc::new(SimClock::new(world.clone(), 0));
        let mut d = SimDisk::new(VolumeKind::Ext4, 9, clock, Rc::new(Cell::new(false)));
        d.mkdir(&p(".hearthsync")).unwrap();
        d.mkdir(&p(".hearthsync/tmp")).unwrap();
        d.create(&p(".hearthsync/tmp/1")).unwrap();
        let id = d.files()[0].file_id.id;
        assert!(!d.was_at_real_name(id), "made by the engine for itself");
        let before = d.ctime(&p(".hearthsync/tmp/1")).unwrap();
        world.advance(5);
        d.rename_noreplace(&p(".hearthsync/tmp/1"), &p("doc"))
            .unwrap();
        assert!(d.ctime(&p("doc")).unwrap() > before);
        assert!(d.was_at_real_name(id));
        d.rename_noreplace(&p("doc"), &p(".hearthsync/tmp/2"))
            .unwrap();
        assert!(d.was_at_real_name(id), "once a person's, always");
    }

    /// MQ5: a file a person made at an engine name, or put there by a
    /// rename, and everything below a folder a person so named, is the
    /// person's; the engine's own temporary files are not, and an
    /// engine's rename makes an item the engine's.
    #[test]
    fn a_persons_item_at_an_engine_name_is_told_from_the_engines() {
        let mut d = disk(VolumeKind::Ext4);
        d.person_write(&p("a.hearthtmp"), b"1", 0).unwrap();
        assert!(d.persons_at_engine_name(&p("a.hearthtmp")));
        d.person_write(&p("b"), b"2", 0).unwrap();
        assert!(!d.persons_at_engine_name(&p("b")), "a real name");
        d.person_rename(&p("b"), &p("b.hearthtmp")).unwrap();
        assert!(d.persons_at_engine_name(&p("b.hearthtmp")));
        d.person_mkdir(&p("f")).unwrap();
        d.person_write(&p("f/x"), b"3", 0).unwrap();
        d.person_rename(&p("f"), &p("f.hearthtmp")).unwrap();
        assert!(
            d.persons_at_engine_name(&p("f.hearthtmp/x")),
            "below a person's engine name"
        );
        d.create(&p(".c.7.hearthtmp")).unwrap();
        assert!(
            !d.persons_at_engine_name(&p(".c.7.hearthtmp")),
            "the engine's own"
        );
        d.rename_noreplace(&p("a.hearthtmp"), &p(".a.8.hearthtmp"))
            .unwrap();
        assert!(
            !d.persons_at_engine_name(&p(".a.8.hearthtmp")),
            "the engine moved it"
        );
        d.person_mkdir(&p(".hearthsync")).unwrap();
        d.person_write(&p(".hearthsync/z.hearthtmp"), b"4", 0)
            .unwrap();
        assert!(
            !d.persons_at_engine_name(&p(".hearthsync/z.hearthtmp")),
            "the engine's folder"
        );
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
        // Nor trash it from its real name, nor name an engine path as the
        // place it came from.
        assert!(d.move_to_system_trash(&p("doc"), &p("doc")).is_err());
        assert_eq!(d.take_breaches().len(), 1);
        swap_out(&mut d, "doc", "1");
        let temp = p(".hearthsync/tmp/1");
        assert!(d.move_to_system_trash(&temp, &temp).is_err());
        assert_eq!(d.take_breaches().len(), 1);
        assert!(d.exists(&temp));
        assert_eq!(d.trash(), []);
    }

    /// The engine's first two steps of a removal (3.7): its temp folder,
    /// and the file renamed there from its name, nothing flushed.
    fn swap_out(d: &mut SimDisk, name: &str, op: &str) {
        for dir in [".hearthsync", ".hearthsync/tmp"] {
            if !d.exists(&p(dir)) {
                d.mkdir(&p(dir)).unwrap();
            }
        }
        d.rename_noreplace(&p(name), &p(&format!(".hearthsync/tmp/{op}")))
            .unwrap();
    }

    /// R52: what the trash takes is recorded with its real path, and it is
    /// durable on return: no power cut brings it back to the temporary
    /// name or to its own, though nothing of the engine's was flushed
    /// before the call.
    #[test]
    fn a_file_moved_to_the_trash_is_there_for_good() {
        for seed in 0..40 {
            let mut d = disk(VolumeKind::Ext4);
            d.person_mkdir(&p("docs")).unwrap();
            d.person_write(&p("docs/a"), b"old", 0).unwrap();
            swap_out(&mut d, "docs/a", "7");
            let place = d
                .move_to_system_trash(&p(".hearthsync/tmp/7"), &p("docs/a"))
                .unwrap();
            assert!(place.0.contains('a'), "{place:?}");
            d.power_cut(&mut SimRng::new(seed));
            assert!(!d.exists(&p("docs/a")), "seed {seed}: back at its name");
            assert!(
                !d.exists(&p(".hearthsync/tmp/7")),
                "seed {seed}: back in tmp"
            );
            assert_eq!(d.trash().len(), 1);
            let t = &d.trash()[0];
            assert_eq!(
                (t.original.display(), t.from.display(), t.bytes.as_slice()),
                (
                    "docs/a".to_owned(),
                    ".hearthsync/tmp/7".to_owned(),
                    &b"old"[..]
                )
            );
            assert_eq!(d.trash_hashes(), BTreeSet::from([Hash::of(b"old")]));
        }
    }

    /// R52's switch: where the computer has no trash, for the volume or
    /// below a place, the answer is `NoTrash` and nothing moves.
    #[test]
    fn no_trash_refuses_and_moves_nothing() {
        let mut d = disk(VolumeKind::Ntfs);
        d.person_mkdir(&p("Team")).unwrap();
        d.person_write(&p("Team/a"), b"1", 0).unwrap();
        d.person_write(&p("b"), b"2", 0).unwrap();
        d.no_trash_below(&p("team"));
        swap_out(&mut d, "Team/a", "1");
        swap_out(&mut d, "b", "2");
        assert!(
            !d.has_trash_for(&p("Team/a")),
            "compared as the volume compares"
        );
        assert!(matches!(
            d.move_to_system_trash(&p(".hearthsync/tmp/1"), &p("Team/a")),
            Err(FsError::NoTrash(_))
        ));
        assert_eq!(
            d.content(&p(".hearthsync/tmp/1")).as_deref(),
            Some(&b"1"[..])
        );
        d.move_to_system_trash(&p(".hearthsync/tmp/2"), &p("b"))
            .unwrap();
        d.no_trash_on_volume();
        d.person_write(&p("c"), b"3", 0).unwrap();
        swap_out(&mut d, "c", "3");
        assert!(matches!(
            d.move_to_system_trash(&p(".hearthsync/tmp/3"), &p("c")),
            Err(FsError::NoTrash(_))
        ));
        assert!(d.exists(&p(".hearthsync/tmp/3")));
        assert_eq!(d.trash().len(), 1);
        assert_eq!(d.take_breaches(), Vec::<String>::new());
    }

    /// A death inside the trash call: the file is at its temporary name
    /// or in the trash, both outcomes met, never lost and never twice.
    #[test]
    fn a_death_in_the_trash_call_leaves_the_file_in_one_place() {
        let (mut stayed, mut trashed) = (false, false);
        for extra in 0..2 {
            for death in [Death::Kill, Death::PowerCut] {
                let mut d = disk(VolumeKind::Ext4);
                d.person_write(&p("a"), b"x", 0).unwrap();
                for _ in 0..extra {
                    d.stat(&p("a")).unwrap();
                }
                swap_out(&mut d, "a", "1");
                d.faults.kill_at.insert(d.calls() + 1, death);
                assert!(
                    d.move_to_system_trash(&p(".hearthsync/tmp/1"), &p("a"))
                        .is_err()
                );
                if death == Death::PowerCut {
                    d.power_cut(&mut SimRng::new(extra));
                }
                let at_temp = d.exists(&p(".hearthsync/tmp/1"));
                let in_trash = !d.trash().is_empty();
                let at_name = d.exists(&p("a"));
                assert_eq!(
                    u8::from(at_temp) + u8::from(in_trash) + u8::from(at_name),
                    1,
                    "{death:?}, {extra}"
                );
                stayed |= at_temp || at_name;
                trashed |= in_trash;
            }
        }
        assert!(
            stayed && trashed,
            "both outcomes of a crash inside the call"
        );
    }

    /// `Fs::sync_dir` makes a folder's removal durable: until the folder
    /// it left is flushed, a power cut may bring an emptied folder back
    /// (E28's family, core-fix's ruling 3).
    #[test]
    fn a_folder_removal_is_durable_once_its_parent_is_flushed() {
        let removed = |flush: bool, seed: u64| {
            let mut d = disk(VolumeKind::Ext4);
            d.person_mkdir(&p("x")).unwrap();
            d.person_mkdir(&p("x/d")).unwrap();
            d.remove_empty_dir(&p("x/d")).unwrap();
            if flush {
                d.sync_dir(&p("x")).unwrap();
            }
            d.power_cut(&mut SimRng::new(seed));
            !d.exists(&p("x/d"))
        };
        let mut undone = false;
        for seed in 0..60 {
            assert!(removed(true, seed), "flushed: it stays removed");
            undone |= !removed(false, seed);
        }
        assert!(undone, "some cut undoes an unflushed folder removal");
    }
}
