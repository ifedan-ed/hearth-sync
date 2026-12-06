//! Observations: what a run looked like after every step. The checkers
//! read only this.
//!
//! It holds what can be seen from outside the engine's decisions: the
//! trees on Hearth and on each disk, the places on a device where bytes
//! may still exist (its temporary names, `.hearthsync/recovered/`, the
//! computer's trash), what Hearth's own writes kept of each entry, what
//! each device lists as not syncable, the requests made and how they
//! ended, and a few facts of the engine's state (its synced tree and its
//! view of Hearth, each with Hearth's entry ids) that the contract makes
//! observable. It never holds a plan or a reason for a decision.
//! docs/model-needs.md says what a runner must fill in.
//!
//! Invariants of this module:
//!
//! - A [`Trace`] is plain data. Nothing here checks or decides; a trace
//!   that breaks a guarantee is still a valid trace, and the checkers
//!   say what it breaks.
//! - A [`Step`]'s snapshot is the state right after its event, and the
//!   snapshot before step 0 is [`Trace::start`]; [`Trace::before`] is the
//!   only way the checkers reach "the state before a step".
//! - The trees of a snapshot are shared, never copied ([`Shared`]): a
//!   runner hands the same tree to every snapshot it has not changed in,
//!   so a trace costs memory for what changed, not for every step. A
//!   shared tree is never changed after it is put in a snapshot.
//! - [`Event::Stuck`] is always the last step of its trace.
//! - A listing names its side ([`ListedAt`]); no reader of a trace has to
//!   guess from a path whether the device's item or Hearth's is meant.
//! - Entries are named by Hearth's ids where the contract names them so
//!   (sync.md 3.17, R50): Hearth's tree, a device's synced tree and view
//!   of Hearth, and every request about an entry. A disk's tree carries
//!   none. Ids are only ever compared for equality.
//! - There is no holding area (R52): a device keeps no copy of what sync
//!   removes. The places a removed content may still be on a device are
//!   its real names, its temporary names, `recovered/` and the
//!   computer's trash, each its own field.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::scenario::{Act, AdminOp, FaultOp, Scenario, Side};
use crate::tree::{EntryId, Hash, PathTree};

/// A tree of a snapshot, shared between the snapshots it is the same in.
/// Read it as a [`PathTree`]; make one with `Shared::new(tree)`, and for
/// the next snapshot pass a clone of the handle when the tree did not
/// change (see [`share`]).
pub type Shared = Arc<PathTree>;

/// The handle to put in the next snapshot for `tree`: `previous` itself
/// when the tree is still equal to it (no new memory), else a new one.
/// Runners call this for each tree of each snapshot, which is what keeps
/// a long trace from growing by a whole world per step.
#[must_use]
pub fn share(previous: &Shared, tree: PathTree) -> Shared {
    if **previous == tree {
        Arc::clone(previous)
    } else {
        Arc::new(tree)
    }
}

/// A whole run: the scenario and a snapshot after every step.
#[derive(Debug, Clone)]
pub struct Trace {
    /// What was run (devices, mounts, and the ops).
    pub scenario: Scenario,
    /// The state before the first step.
    pub start: Snapshot,
    /// Every step, in order.
    pub steps: Vec<Step>,
    /// The run's log, line by line, for the determinism check (I13).
    pub log: Vec<String>,
}

/// One step: one thing that happened, and the state right after it.
#[derive(Debug, Clone)]
pub struct Step {
    /// What happened.
    pub event: Event,
    /// The state after it.
    pub after: Snapshot,
    /// For a request: the device as its engine held it when the engine
    /// step that sent the request began (its synced tree, and its local
    /// and remote pictures), when that differs from the device in the
    /// snapshot before this trace step. An engine step may write a new
    /// synced row and send a request that depends on the old one; the
    /// trace shows the new row first, but the request is judged against
    /// what the device held when the step began, never a state that same
    /// step wrote (the lead's ruling MI3: a replace of `c1` on `c1`'s
    /// etag after the row already says `c0`). `None`: the snapshot before
    /// this trace step is that state.
    pub held: Option<DeviceView>,
}

impl Step {
    /// A step whose requests are judged against the snapshot before it.
    #[must_use]
    pub fn new(event: Event, after: Snapshot) -> Step {
        Step {
            event,
            after,
            held: None,
        }
    }
}

/// The state of everything at one moment.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// Simulated time, microseconds since 1970 UTC (Hearth's clock).
    pub time: i64,
    /// Hearth.
    pub server: ServerView,
    /// Each device, by name.
    pub devices: BTreeMap<String, DeviceView>,
}

/// Hearth as the person's tree shows it, plus what Hearth's own writes
/// kept of each entry.
#[derive(Debug, Clone, Default)]
pub struct ServerView {
    /// The person's tree: home with every present mount at its path,
    /// each entry with its id (sync.md 3.17, R50).
    pub tree: Shared,
    /// For each entry, every content Hearth's own writes put into that
    /// entry's versions or its trash, as the server records it: a replace
    /// on a mount with `versions`, a delete on a mount with `trash`
    /// (sync-api 8.3). Retention does not take a content out of this
    /// record (R52: "whatever its retention did afterwards"); a restore
    /// puts back the record of the backup's day. What a backend act did
    /// behind Hearth's back is never in it (R37, R52).
    pub kept: BTreeMap<EntryId, BTreeSet<Hash>>,
    /// The mounts present now, by path ("" is home).
    pub mounts: BTreeMap<String, MountView>,
}

/// One mount as observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountView {
    /// A delete goes to the trash.
    pub trash: bool,
    /// A replaced content is kept as a version.
    pub versions: bool,
    /// Rights bits.
    pub perms: u8,
    /// The storage's kind, as the contract's mounts answer gives it
    /// (sync-api 4: `home`, `share`, `team`, `library`, `external`,
    /// `remote`). Plan 4.3 judges a move between mounts by it (Hearth main
    /// 79c1a8ac); never read from `trash` or `versions` (the lead).
    pub kind: String,
    /// The present epoch of the mount's storage (sync-api 4 and 6.8): a
    /// value that names the storage and its past together. In a trace
    /// each mount is one storage; a restore gives every storage a new
    /// epoch, and nothing else changes one. Compared only for equality.
    pub epoch: String,
    /// The mount's identity: the contract's `id`, `storage` and `root`
    /// together (sync-api 4, and 6.6 rule 5: a mount of a later answer is
    /// the one held only if all three are), as one value compared only for
    /// equality. Its path may change (contract (o): a numbered place, a
    /// move by the person); its identity does not. R6's departure and
    /// return, and which folder a device knew as a mount's, are judged by
    /// it, never by the place (the third review's finding 6). New with
    /// that review: a runner fills it from the mounts answer.
    pub id: String,
}

/// Whether a device's sync root is there (sync.md 3.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RootState {
    /// There, with its marker.
    #[default]
    Present,
    /// Gone (unplugged, unmounted).
    Missing,
    /// A folder is there but without the engine's marker.
    Replaced,
}

/// One device as observed.
#[derive(Debug, Clone, Default)]
pub struct DeviceView {
    /// The synced folder as a person sees it: without the engine's own
    /// `.hearthsync` folder and `*.hearthtmp` files. Names as on disk. No
    /// ids: a disk knows none of Hearth's.
    pub tree: Shared,
    /// Every content under a temporary name that an operation in the
    /// engine's journal names (`.hearthsync/tmp/<op id>`, or
    /// `.<name>.<op id>.hearthtmp` beside a target): a download being
    /// written, a file being deleted or replaced between its swap and its
    /// check (sync.md 3.7 steps 4 and 5). A replaced file waiting there is
    /// still on the device (R17), and an unsynced one may wait only here
    /// (R24).
    pub temporary: BTreeSet<Hash>,
    /// Every content under `.hearthsync/recovered/`: what a crash and a
    /// lost database left in the temporary places that Hearth does not
    /// have (R17, R24 (e)), listed `recovered` and never removed by the
    /// engine (R52: the one place of the engine's own that keeps a
    /// content).
    pub recovered: BTreeSet<Hash>,
    /// What entered the computer's own trash from this sync root, as
    /// (the original path the trash records, the content): where the
    /// engine puts a file when Hearth keeps nothing of what leaves (a
    /// replace on a mount without `versions`, a delete on a mount without
    /// `trash`, every removal Hearth reports as `deleted`; sync.md 3.7,
    /// R52). The original path is the file's real path as on disk, or for
    /// a replaced file trashed from the engine's own folder a path under
    /// an engine name (3.7: "the trash shows it under its own name").
    /// What the person or the system later empties from it is not taken
    /// out of this record (the computer's trash has its own retention,
    /// sync.md 2).
    ///
    /// One entry per time a file entered, in order, and only ever added
    /// to: the same content trashed twice from the same place is two
    /// entries. A set could not show the second, and the person may have
    /// emptied the trash in between (seed 1491: a replace on a mount
    /// without versions trashed `c2`, a restore brought `c2` back, and a
    /// second replace trashed it again).
    pub trash: Vec<(String, Hash)>,
    /// What the device lists as not syncable: the item, by side and path,
    /// to its reason code (docs/model-needs.md has the codes).
    pub listed: BTreeMap<ListedAt, String>,
    /// The engine's synced tree (its base, sync.md 1), by path, each row
    /// with the id of Hearth's entry it stands for (R50).
    pub synced: Shared,
    /// The engine's view of Hearth (its remote tree, sync.md 1), by path,
    /// with Hearth's entry ids (R50).
    pub remote_view: Shared,
    /// The engine's local tree (sync.md 1: "what it last saw on disk"),
    /// by path as on disk, without ids. It changes only at that device's
    /// engine steps. I6 reads it: a step that begins or ends with the
    /// root not there must not drop from it what the disk still held
    /// when the step began (a root that vanished during a scan is not
    /// "the person deleted everything").
    pub local_view: Shared,
    /// The root's state.
    pub root: RootState,
    /// The device has network.
    pub online: bool,
    /// The engine is paused waiting for the person, and why
    /// (`mass_change`, `root`, `instance`).
    pub paused: Option<String>,
    /// For a `mass_change` pause, the crossings it names (the lead's
    /// rulings R1W and MR2): each a mount and a side with the items the
    /// pause counted there. A confirmation of that pause restarts exactly
    /// those counts, and every other count of the device runs on. `None`
    /// where the runner does not report them; the model then reads them
    /// from its own counts. Empty while no `mass_change` pause stands.
    pub pause_crossings: Option<Vec<Crossing>>,
    /// How long the device's machine has been on, in microseconds from
    /// any fixed start: its monotonic clock, sleep included, added up over
    /// its boots, so that time it was off never counts and no wall-clock
    /// skew or jump changes it. R1's quiet day is measured on it (Maintainer's
    /// option (b), the lead's ruling). `None` when the runner does not
    /// report it; the model then measures on Hearth's clock
    /// ([`Snapshot::time`]), as for a device that never reboots.
    pub on_time: Option<i64>,
}

/// One crossing of the mass-change guard that a pause names (sync.md
/// 3.11, R1, the lead's R1W and MR2): the mount, the side and the items
/// counted there, which together passed both thresholds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Crossing {
    /// `device` (the disk) or `hearth`.
    pub side: String,
    /// The mount by its path on Hearth (`""` is home).
    pub mount: String,
    /// The items counted, each once: on the device's side by the path on
    /// the disk where it lost its content, on Hearth's by the entry's
    /// path then.
    pub items: BTreeSet<String>,
}

/// Which item a listing is about. An item a device cannot sync is on its
/// disk, on Hearth, or on both under two paths; a path alone cannot say
/// which is meant (a device may hold another item at the very path of
/// the Hearth item it lists), so every listing names its side.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ListedAt {
    /// The item on the device's disk at this path, exactly as on disk.
    Device(String),
    /// The item on Hearth at this path (Hearth's own spelling, NFC).
    Hearth(String),
    /// A content in `.hearthsync/recovered/` that no path names any more
    /// (3.17, R17, R24 (e): listed `recovered`).
    Recovered(Hash),
}

impl ListedAt {
    /// The path, whichever side it is on (for a recovered content, which
    /// has no path, the content's hash: it is what a report can show).
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            ListedAt::Device(p) | ListedAt::Hearth(p) | ListedAt::Recovered(p) => p,
        }
    }
}

/// What one step was.
#[derive(Debug, Clone)]
pub enum Event {
    /// A person acted. `applied` is false when the act was skipped
    /// because its target was missing or its name taken at that moment.
    Person {
        /// Where.
        side: Side,
        /// What.
        act: Act,
        /// Whether it happened.
        applied: bool,
    },
    /// The operator or another person acted on Hearth.
    Admin(AdminOp),
    /// A fault was set or happened on a device.
    Fault {
        /// Which device.
        device: String,
        /// What.
        fault: FaultOp,
    },
    /// The person answered a pause with "go on".
    Confirm {
        /// Which device.
        device: String,
    },
    /// The person pressed "Remove" on an item the device lists
    /// `no_trash` (sync.md 3.7, R52): it may be removed for good, and a
    /// replace that waited for it may go on.
    Remove {
        /// Which device.
        device: String,
        /// The listed item's path, as on disk.
        path: String,
    },
    /// The engine of one device did one thing.
    Engine {
        /// Which device.
        device: String,
        /// What.
        action: EngineAction,
    },
    /// The runner declares the run settled: faults stopped, every device
    /// online and with nothing left to do. The convergence checks run
    /// here (sync.md 7.3).
    Settled,
    /// The runner gave up: after an outside event the engines did not
    /// come to rest within the runner's own bound (rounds of every
    /// device, or steps of the whole run). The run ends here; nothing
    /// follows this step. It is a failure of I7 ("in bounded steps ...
    /// no sync loops"), reported with the scenario, never a silent cut.
    Stuck {
        /// Which bound was passed, for the reader of a counterexample.
        reason: String,
    },
}

/// One action of an engine.
#[derive(Debug, Clone)]
pub enum EngineAction {
    /// A request to Hearth and how it ended.
    Request(Request),
    /// A change on the device's disk (download put in place, a file
    /// swapped to a temporary name, taken away or put in the computer's
    /// trash, a rename, a folder made). The snapshot shows its effect;
    /// the text is for people reading a counterexample.
    Disk(String),
    /// A disk operation on the item at `path` (as on the disk) that the
    /// disk refused, with the reason: `in_use` where the disk reports the
    /// file in use by another program (sync.md 3.10: listed "in use" after
    /// two failures in a row for that reason). Nothing changed on the
    /// disk.
    DiskRefused {
        /// The item's path on the disk.
        path: String,
        /// Why: `in_use`.
        reason: String,
    },
    /// Anything else the runner wants in the record (a scan, a commit).
    /// Never a request: every request is [`EngineAction::Request`].
    Note(String),
    /// The engine's process died here (a `crash` fault took effect). What
    /// the device's engine does next is a new life: its start-up (hello,
    /// mounts, the feed from its cursor) is no request of a settled
    /// engine. R25's "a new wait and nothing else" holds only for an
    /// engine that kept running since it settled; it ends at a death and
    /// starts again at the next settled point, and the start-up's
    /// requests count against I7's bound to that point (the lead's
    /// ruling on sim-crash-in-the-quiet-steps-then-a-network-change).
    Died,
}

/// One request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// What was asked.
    pub kind: RequestKind,
    /// How it ended.
    pub outcome: Outcome,
}

/// What a request asked, in the terms the checkers need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestKind {
    /// `/sync/wait` (the only request allowed once quiet, I7).
    Wait,
    /// `/sync/changes`, of a mount and page the trace does not name. A
    /// runner's fault in any trace (the lead's ruling on the twelfth
    /// review's finding 1: `check::check_reads_named`); every producer
    /// traces a read as [`RequestKind::MountRead`].
    Changes,
    /// `/sync/tree`, unnamed: as [`RequestKind::Changes`].
    Tree,
    /// `/sync/changes` or `/sync/tree` of one mount, named (sync-api 6.3,
    /// 6.4: `mount` is required): what the answer tells of that mount's
    /// paths. Only a read that reached the feed's last page tells all of
    /// them (the eleventh review's finding 4: a device that read one
    /// mount's feed has heard nothing of another's).
    MountRead {
        /// The mount read, by its identity (`MountView::id`).
        mount: String,
        /// Whether the answer was the feed's last page.
        last_page: bool,
    },
    /// `/sync/mounts`.
    Mounts,
    /// Reading a file's content.
    Download {
        /// The path on Hearth.
        path: String,
        /// The entry read (R50).
        entry: Option<EntryId>,
        /// The content asked for.
        hash: Hash,
    },
    /// Sending a file's bytes: a one-request body, or a part of an upload
    /// session other than its finish (start, chunks, status, abort). It
    /// commits nothing: the file is made or replaced on Hearth by the
    /// [`RequestKind::Write`] that follows (a create, a replace, a
    /// session's finish), and Hearth's tree never changes at an `Upload`.
    Upload {
        /// The path on Hearth.
        path: String,
        /// The entry it will replace, when it replaces one (R50).
        entry: Option<EntryId>,
        /// The hash announced.
        hash: Hash,
    },
    /// A write that changes or removes something already on Hearth, or
    /// makes something new (sync-api 9).
    Write(Write),
    /// `/sync/ack`: a mount's batch taken (allowed once settled, R25).
    Ack,
    /// The sync token's rotation when it is due (allowed once settled,
    /// R25).
    TokenRotation,
    /// Anything else (`/sync/hello`, the device grant). Never allowed
    /// once settled (R25).
    Other(String),
}

/// A write to Hearth with its condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    /// Which operation.
    pub op: WriteOp,
    /// The entry's path on Hearth when the write was sent.
    pub path: String,
    /// The entry written, moved or deleted (R50: every write of the
    /// contract names its entry by id); `None` for a create, whose entry
    /// does not exist yet.
    pub entry: Option<EntryId>,
    /// The condition sent with it (sync-api 8.1).
    pub condition: Option<Condition>,
    /// What Hearth held for that entry when the write arrived: a file's
    /// hash, or `None` for a folder or nothing (R50).
    pub before: Option<Hash>,
    /// The `X-Hearth-Epoch` header the write carried (sync-api 8.1,
    /// changelog (l)): the epochs of the storages its plan read, as the
    /// device last applied them. `None`: the request carried no such
    /// header, as a client built before the feature `epoch-writes` sends
    /// it.
    pub epochs: Option<BTreeSet<String>>,
}

/// The kinds of write (sync-api 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOp {
    /// Create a file (9.1) or finish an upload session as a new file.
    CreateFile,
    /// Replace a file's content (9.2).
    Replace,
    /// Make a folder (9.4).
    Mkdir,
    /// Move or rename (9.5), to this path.
    Move(String),
    /// Delete a file (9.7).
    DeleteFile,
    /// Delete a folder with all it holds (9.7).
    DeleteFolder,
}

/// The condition of a write (sync-api 8.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    /// `If-Match` or `X-Hearth-If-Hash`: the file version the device
    /// expects, given here by its content hash.
    Version(Hash),
    /// Create only if nothing has the name (`If-None-Match: *`).
    Absent,
    /// A folder's delete: nothing below changed since the cursor.
    UnchangedSince,
    /// A folder's move: its `seq`.
    Seq,
}

/// How a request ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Done, and the answer arrived.
    Done,
    /// Refused with this status and code; nothing changed. A write refused
    /// for its epochs is `Refused(412, "epoch")` (sync-api 8.1, 14.2).
    Refused(u16, String),
    /// Done by Hearth, but the answer was lost (the device cannot know).
    AnswerLost,
    /// Failed before Hearth acted (refused connection, reset, stall).
    Failed,
}

impl ServerView {
    /// Whether entry `id`, synced at `row` (a Hearth path, NFC) of the
    /// device's synced tree `synced`, is on outside storage: the mount its
    /// row is in, known by identity (the root entry of a present mount of
    /// kind `external` or `remote`, sync-api 4, is the row's folder or one
    /// above it in `synced`, wherever Hearth has moved the mount since:
    /// the thirteenth review's finding 2, R56 after `admin mount-move`),
    /// or the mount Hearth has the entry in now. There alone R55 as the
    /// owner amended it (2026-12-06) keeps the computer's trash: synced
    /// content Hearth replaced where the storage keeps no versions, or
    /// removed where it keeps no trash, goes to the computer's trash.
    /// Everywhere else ("Hearth is source of truth") the device follows
    /// Hearth with no copy kept. Either mount being outside storage keeps
    /// the trash: the safe reading of a move between them.
    #[must_use]
    pub fn on_outside_storage(&self, synced: &PathTree, row: &str, id: EntryId) -> bool {
        let outside_roots: Vec<EntryId> = self
            .mounts
            .iter()
            .filter(|(_, m)| crate::scenario::is_external_kind(&m.kind))
            .filter_map(|(place, _)| self.tree.id_at(place))
            .collect();
        let mut at = row;
        let by_identity = loop {
            if synced
                .id_at(at)
                .is_some_and(|folder| outside_roots.contains(&folder))
            {
                break true;
            }
            if at.is_empty() {
                break false;
            }
            at = crate::tree::parent_path(at);
        };
        let outside_now = self.tree.path_of(id).is_some_and(|p| {
            self.mount_of(p)
                .is_some_and(|(_, m)| crate::scenario::is_external_kind(&m.kind))
        });
        by_identity || outside_now
    }

    /// The mount a Hearth path is in: the present mount with the longest
    /// path at or above it ("each entry is delivered through exactly one
    /// mount, the one whose root is nearest above it", sync-api 4).
    #[must_use]
    pub fn mount_of(&self, path: &str) -> Option<(&String, &MountView)> {
        self.mounts
            .iter()
            .filter(|(mount, _)| crate::tree::is_within(path, mount))
            .max_by_key(|(mount, _)| mount.len())
    }

    /// The present mount whose identity is `id` (`MountView::id`), with
    /// its place: a mount is known by its identity, wherever Hearth placed
    /// it (contract (o)).
    #[must_use]
    pub fn mount_by_id(&self, id: &str) -> Option<(&String, &MountView)> {
        self.mounts.iter().find(|(_, m)| m.id == id)
    }
}

impl Snapshot {
    /// The device `name`, if it exists in this snapshot.
    #[must_use]
    pub fn device(&self, name: &str) -> Option<&DeviceView> {
        self.devices.get(name)
    }
}

impl Trace {
    /// The snapshot before step `i` (the start for step 0).
    #[must_use]
    pub fn before(&self, i: usize) -> &Snapshot {
        if i == 0 {
            &self.start
        } else {
            self.steps.get(i - 1).map_or(&self.start, |s| &s.after)
        }
    }

    /// Device `dev` as its engine held it when the engine step that made
    /// trace step `i` began: [`Step::held`] when the runner gave it, else
    /// the device in the snapshot before step `i`. Every check that
    /// judges a request reads the device through this (ruling MI3).
    #[must_use]
    pub fn held(&self, i: usize, dev: &str) -> Option<&DeviceView> {
        self.steps
            .get(i)
            .and_then(|s| s.held.as_ref())
            .or_else(|| self.before(i).device(dev))
    }
}
