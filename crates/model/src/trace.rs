//! Observations: what a run looked like after every step. The checkers
//! read only this.
//!
//! It holds what can be seen from outside the engine's decisions: the
//! trees on Hearth and on each disk, the holding areas, what each device
//! lists as not syncable, the requests made and how they ended, and a few
//! facts of the engine's state (its synced tree and its view of Hearth)
//! that the contract makes observable. It never holds a plan or a reason
//! for a decision. docs/model-needs.md says what a runner must fill in.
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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::scenario::{Act, AdminOp, FaultOp, Scenario, Side};
use crate::tree::{Hash, PathTree};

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

/// Hearth as the person's tree shows it, plus where displaced content
/// went.
#[derive(Debug, Clone, Default)]
pub struct ServerView {
    /// The person's tree: home with every present mount at its path.
    pub tree: Shared,
    /// Every content kept as an older version.
    pub versions: BTreeSet<Hash>,
    /// Every content held in the trash.
    pub trash: BTreeSet<Hash>,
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
    /// `.hearthsync` folder and `*.hearthtmp` files. Names as on disk.
    pub tree: Shared,
    /// Every content in the holding area proper, `.hearthsync/held/`
    /// ("Removed by sync", sync.md 3.7).
    pub holding: BTreeSet<Hash>,
    /// Every content under a temporary name that an operation in the
    /// engine's journal names (`.hearthsync/tmp/<op id>`, or
    /// `.<name>.<op id>.hearthtmp` beside a target): a download being
    /// written, or a replaced file waiting for its check between steps
    /// 4 and 5 of 3.7. Held for I1 (R17), but told apart from `holding`,
    /// because I2 lets an unsynced file wait only here (3.17, R24).
    pub temporary: BTreeSet<Hash>,
    /// What the device lists as not syncable: the item, by side and path,
    /// to its reason code (docs/model-needs.md has the codes).
    pub listed: BTreeMap<ListedAt, String>,
    /// The engine's synced tree (its base, sync.md 1), by path.
    pub synced: Shared,
    /// The engine's view of Hearth (its remote tree, sync.md 1), by path.
    pub remote_view: Shared,
    /// The root's state.
    pub root: RootState,
    /// The device has network.
    pub online: bool,
    /// The engine is paused waiting for the person, and why
    /// (`mass_change`, `root`, `instance`).
    pub paused: Option<String>,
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
    /// A content in the device's holding area that no path names any
    /// more (3.17, R24 (e): listed `recovered`).
    Held(Hash),
}

impl ListedAt {
    /// The path, whichever side it is on (for a held content, which has
    /// no path, the content's hash: it is what a report can show).
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            ListedAt::Device(p) | ListedAt::Hearth(p) | ListedAt::Held(p) => p,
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
    /// held, a rename, a folder made). The snapshot shows its effect; the
    /// text is for people reading a counterexample.
    Disk(String),
    /// The holding area was emptied of old entries (sync.md 3.7).
    Purge,
    /// Anything else the runner wants in the record (a scan, a commit).
    Note(String),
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
    /// `/sync/changes`.
    Changes,
    /// `/sync/tree`.
    Tree,
    /// `/sync/mounts`.
    Mounts,
    /// Reading a file's content.
    Download {
        /// The path on Hearth.
        path: String,
        /// The content asked for.
        hash: Hash,
    },
    /// Sending a file's content (one request or a session's finish).
    Upload {
        /// The path on Hearth.
        path: String,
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
    /// The condition sent with it (sync-api 8.1).
    pub condition: Option<Condition>,
    /// What Hearth held at `path` when the write arrived: a file's hash,
    /// or `None` for a folder or nothing.
    pub before: Option<Hash>,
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
    /// Refused with this status and code; nothing changed.
    Refused(u16, String),
    /// Done by Hearth, but the answer was lost (the device cannot know).
    AnswerLost,
    /// Failed before Hearth acted (refused connection, reset, stall).
    Failed,
}

impl ServerView {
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
}
