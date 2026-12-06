//! The engine: one deterministic state machine per sync root, stepped by
//! its host (docs/observation.md 1 says how).
//!
//! Why a state machine stepped from outside: the simulator must be able to
//! stop it between any two of its calls to the outside world (a crash),
//! fail any call (a fault), and replay a whole run from one seed (I13).
//! So the engine owns no thread or timer; each `step` does one unit of
//! work through `Env` and commits what it learned before returning. All it
//! keeps in memory can be rebuilt from the store on the next start.
//!
//! The work, in the order a step looks for it:
//!
//! 1. Start: the root guard, recovery of operations a crash interrupted,
//!    the replaced files still waiting for their check, then Hearth's
//!    hello and instance check (docs/sync.md 3.10, 3.11; R24).
//! 2. A replaced file waiting for its check (3.7 step 5): before anything
//!    else, a request included (R24).
//! 3. Hearth's side: the mounts list, listings, feed pages (contract 6).
//! 4. The disk's side: one folder scanned or one file hashed (3.3).
//! 5. Planning, only when every mount is caught up and no scan is half
//!    done (contract 6.6 rule 7): a pass over dirty nodes (3.5).
//! 6. One step of one operation, chosen by the scheduler (3.6, 3.7).
//! 7. Otherwise idle, with the next timer.
//!
//! What is always true between two steps, and what a host may rely on:
//!
//! - Everything learnt is in the store; what is kept in memory (queues,
//!   timers, backoffs, the holds of R31 and R35) is rebuilt or harmlessly
//!   lost at the next start.
//! - A settled engine (`Idle`, nothing listed as waiting) makes no request
//!   but the wait (R25). A network change starts a new wait and nothing
//!   else.
//! - Every timer (backoff, retry, quiet period, periodic timer) is a
//!   moment on the engine's own timeline, which moves with the machine's
//!   elapsed time (`timeline`): a wall clock set back or forward neither
//!   strands nor hurries one (E65). The times a host is given (`wake_at`,
//!   `until_ns`, `retry_at_ns`, an operation's `next_try`) are wall
//!   moments, converted from the timeline at the latest reading.
//!
//! docs/core-design.md, "What a host must do", is the host's side of this.

mod choose;
mod durable;
mod exec;
mod moved;
mod noting;
mod overlay;
mod plan_pass;
mod remote_sync;
mod scan;
mod startup;
mod timeline;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::config::{Config, ConfigError};
use crate::env::Env;
use crate::ids::{ConflictId, MountId, NodeId, OpId, RecoveredId, RemoteId};
use crate::ignore::IgnoreRules;
use crate::names::{LocalPath, device_label};
use crate::observe::{MassChangeView, Observation};
use crate::remote::Hello;
use crate::store::{Batch, MetaKey, Store, StoreError, Write};
use crate::tree::{
    ConflictRow, LocalRow, OpKind, OpRow, OpState, ProblemKind, ProblemRow, Subject,
};

/// What one step did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    /// Did one unit of work; call again.
    Worked,
    /// Nothing to do until an event, Hearth's wait, or `wake_at` (ns).
    Idle {
        /// The next timer, if any, as a wall moment on the `Clock` (the
        /// timer's delay from the clock's present reading): a host that
        /// sleeps to it with a clock set meanwhile wakes early or late,
        /// and the engine's own timers are not moved by that.
        wake_at: Option<i64>,
    },
    /// A guard stopped syncing; nothing changes until it is resolved.
    Paused(PauseReason),
}

/// Why the engine stopped (docs/sync.md 3.11, 3.10 "stop the root").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PauseReason {
    /// The sync root is missing, or its marker or volume is not the one
    /// set up (unplugged disk, restored backup, folder replaced): I6.
    RootUnavailable,
    /// Hearth answered as another instance than the one set up.
    InstanceChanged {
        /// The instance set up.
        was: String,
        /// The one answering now.
        now: String,
    },
    /// A plan would delete or overwrite more than the thresholds allow.
    MassChange(MassChangeView),
    /// Signed out, the device removed, or the account disabled: the
    /// person must connect again. Hearth's message is kept.
    SignedOut(String),
    /// Hearth refused this client version (`client_refused`).
    ClientRefused(String),
    /// Hearth answered 403 `forbidden` to a request of the whole root
    /// (hello, the mounts, the feed, the wait): these credentials do not
    /// open the sync API, as a guest's do not (sync-api.md 14.1, 3.5).
    /// Hearth's message is kept, to be shown. `resume()` once the person
    /// has connected the device with an account of their own.
    Forbidden(String),
    /// Hearth speaks no contract version this engine speaks.
    ApiVersion,
    /// The engine's temporary folder (`.hearthsync/tmp`) cannot be read
    /// at a start, with the system's words (finding 10). What an earlier
    /// life left there may be the person's replaced, unexamined file, and
    /// a new download or removal would meet it under its own temporary
    /// name; so nothing is synced until the folder can be read and what it
    /// holds is taken in. `resume()` after the cause is fixed.
    TempFolderUnreadable(String),
    /// The sync root's volume answered the probe otherwise than when the
    /// root was set up (docs/sync.md 3.8): the folder was moved to another
    /// disk, or the disk was formatted otherwise. Each changed fact is
    /// named with what it was and what it is (`volume::FactChange`;
    /// `volume::changed_message` words it for the person). The engine's
    /// rules for names were built for the stored facts, so nothing is
    /// synced. The facts are the host's measurement given to `Engine::new`
    /// (`Config::volume`), which no call of a running engine takes again:
    /// when the person moves the folder back, the host probes the volume
    /// again and starts a new engine with those facts (`resume()` compares
    /// the same facts again and stops again). The other way out is to set
    /// the root up again on this volume (`confirm_replaced_root`), which
    /// drops what the engine knew of the old disk, every file's base among
    /// it, as for a replaced root (R5).
    VolumeChanged(Vec<crate::volume::FactChange>),
}

/// What `Engine::wait_remote` came to: what the host does next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    /// Hearth answered (or the host ended the wait early with an empty
    /// answer). With `news`, the engine has something to read: step it.
    /// Without, nothing is new: step once (timers may be due), and wait
    /// again when the engine is idle again.
    Answered {
        /// A mount or the mounts list was named as changed.
        news: bool,
    },
    /// No request was sent, because the engine is not at the point of
    /// waiting (it has not finished starting and its hello backs off, it
    /// follows no mount yet, or a replaced file's check waits for its
    /// retry, R24). The host sleeps until the `wake_at` that `Idle` gave
    /// (or an event), then steps: stepping at once would answer `Idle`
    /// again and spin.
    NotAsked,
    /// No request was sent, because an earlier request failed and its
    /// retry time has not come. The host sleeps until `until_ns` (or an
    /// event, or the time `Idle` gave), then steps. It must not call
    /// `wait_remote` again before that: nothing would be sent.
    BackingOff {
        /// When Hearth may be asked again (a wall moment on the `Clock`,
        /// as `Idle`'s `wake_at` is).
        until_ns: i64,
    },
    /// The request was sent and got no answer, or one that says "later"
    /// (a lost connection, 429, 5xx). The engine backs off: the host
    /// sleeps until `retry_at_ns` (or an event), then steps.
    Unreachable {
        /// When Hearth may be asked again (a wall moment on the `Clock`,
        /// as `Idle`'s `wake_at` is).
        retry_at_ns: i64,
    },
    /// The engine is paused (it was before, or the answer stopped it): the
    /// host shows the reason and waits for the person.
    Paused(PauseReason),
}

/// Something the host saw happen outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The watcher says something in this folder changed (a hint, never a
    /// fact: the folder is read again).
    FolderChanged(LocalPath),
    /// The watcher lost events (overflow, restart without a resume
    /// point): everything is scanned.
    WatcherOverflow,
    /// The event stream or a push says Hearth has news.
    RemoteHint,
    /// The network came back or changed: every request that backs off is
    /// tried now. It reads nothing by itself (R25): the host ends its open
    /// wait and starts a new one, and only that wait tells of news.
    NetworkChanged,
}

/// An error the engine cannot handle itself. A host drops the engine and
/// starts a new one on the same store; the simulator treats it as a crash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// The settings were refused.
    Config(ConfigError),
    /// The state database failed (its last committed state stands).
    Store(StoreError),
}

impl From<StoreError> for EngineError {
    fn from(e: StoreError) -> Self {
        EngineError::Store(e)
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for EngineError {}

/// Shorthand for engine results.
pub type EngineResult<T> = Result<T, EngineError>;

/// The start-up stages, in order. Everything before `Hello` touches only
/// the disk and the store: a replaced file waiting for its check after a
/// crash is examined before the first request (R24 (d)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The root guard (3.11) and the id counters.
    Root,
    /// The journal after a crash (3.10).
    Recover,
    /// Downloads caught between their swap and its check (3.7 steps 4 and
    /// 5) finished, one durable step at a time.
    Window,
    /// Hearth's hello and the instance check.
    Hello,
    /// Syncing.
    Running,
}

/// The engine's id counters, loaded from the store and written back in the
/// batch that uses them, so an id is never given twice.
#[derive(Clone, Debug, Default)]
pub(super) struct Counters {
    pub(super) node: u64,
    op: u64,
    recovered: u64,
    conflict: u64,
    round: u64,
    generation: u64,
    pub(super) changed: bool,
}

/// A mount whose storage Hearth said is down (503 `unavailable` naming it:
/// sync-api.md 4 and 14.1, R31). Its operations and feed reads are held
/// back together until `until_ns`, then one is tried; a second refusal
/// holds them again for longer. Kept in memory: after a restart the first
/// refusal sets it again.
#[derive(Clone, Copy, Debug)]
struct MountHold {
    until_ns: i64,
    attempt: u32,
    /// The refusal came for a read of the mount's feed or tree (and not
    /// for an operation): the next such read that is answered ends it.
    by_feed: bool,
}

/// A 404 for an entry the engine holds, waiting for the feed to explain
/// it (sync-api.md 6.6 rules 8 and 9, R22). `held` is every held entry the
/// refused request named, with its mount and the number held then; a
/// request may name entries of two mounts (a move from home into a
/// share), and the one answer is explained when the feed shows any of
/// them changed. `unread` is the mounts among them whose feed has not yet
/// been read to its end in a round begun after the 404: the 404 is judged
/// unexplained only when none is left (the simulator's seed 22899, where
/// the share's feed, judged alone, could not explain a 404 the home
/// mount's feed had explained, and the share was resynced without its
/// base).
#[derive(Clone, Debug)]
struct Unexplained {
    round: u64,
    held: Vec<(MountId, RemoteId, u64)>,
    unread: BTreeSet<MountId>,
}

impl Unexplained {
    /// Whether the 404 names an entry of this mount.
    fn names_mount(&self, mount: &MountId) -> bool {
        self.held.iter().any(|(m, _, _)| m == mount)
    }
}

/// The state of a transfer kept only in memory (an upload's is rebuilt
/// from Hearth's session status after a restart, as 3.6 says).
#[derive(Clone, Default)]
struct OpRuntime {
    /// The whole file's hash as far as the chunks were read.
    hasher: Option<crate::ids::ContentHasher>,
    /// The next chunk (from 1) to read.
    next_chunk: u64,
    /// Chunks Hearth already holds.
    stored: BTreeSet<u64>,
    /// For a download: the size and modification time of the file the
    /// engine wrote, read just before it is put in place. In this run
    /// of the engine the file found in place with them (and the number
    /// the journal holds) is that file; after a start they are not
    /// known, and the file is read instead (`downloaded_pictures`).
    placed: Option<(u64, i64)>,
    /// For a download of a file Hearth has no hash of (R19): how many
    /// bytes were received and written to the temp file in this run, and
    /// the hash of them. The read of the finished temp file is checked
    /// against it, so the base is a content seen twice, once from Hearth
    /// and once from the disk (3.6), never one read of the disk alone.
    received: Option<(u64, crate::ids::ContentHasher)>,
}

/// One sync root's engine.
// Independent switches of the engine's state, each said at its field.
#[allow(clippy::struct_excessive_bools)]
pub struct Engine<S: Store> {
    store: S,
    /// Which committed batches are durable yet (`durable`).
    durability: durable::Durability,
    cfg: Config,
    device: String,
    ignore: IgnoreRules,
    stage: Stage,
    pause: Option<PauseReason>,
    hello: Option<Hello>,
    ids: Counters,
    root: Option<NodeId>,
    // Hearth's side.
    mounts_stale: bool,
    wake: BTreeSet<MountId>,
    remote_retry_at: Option<i64>,
    remote_attempt: u32,
    /// The last `/sync/ack` of each mount: the cursor it named and when it
    /// was sent (6.7: after a batch, at most once a minute per mount). In
    /// memory: after a restart each mount's cursor is told once more.
    acked: BTreeMap<MountId, remote_sync::Acked>,
    /// Mounts whose storage is down (R31).
    mount_holds: BTreeMap<MountId, MountHold>,
    /// Owners whose quota a 507 said is used up: uploads that count
    /// against one wait, listed, until the slow timer tries one again or
    /// an upload for that owner succeeds (sync-api.md 14.2, R35). Compared
    /// for equality only.
    quota_full: BTreeSet<String>,
    /// Items refused for a lock whose end Hearth gave (`details.lock.
    /// until`), with that end on the clock: each is planned once more then
    /// (R46: "once more at a lock's until"), and forgotten. In memory: the
    /// end is also kept in the listing's time (`problem_write`), so a start
    /// finds its retry there.
    lock_ends: BTreeMap<NodeId, i64>,
    /// Items whose lock Hearth said ends at a time now reached
    /// (`lock_ends`): their next write goes once, though the slow period
    /// since the listing has not passed (R46: "once more at a lock's
    /// until"; `exec::slow_retry_due`). In memory: after a start the slow
    /// timer tries them.
    pub(super) lock_ended: BTreeSet<NodeId>,
    /// 404s for held entries that the feed has not explained yet (R22).
    unexplained: Vec<Unexplained>,
    // The disk's side.
    scan_queue: BTreeMap<NodeId, bool>,
    full_scan_wanted: bool,
    /// Items a read found gone from their folder, not yet confirmed gone
    /// (`scan::Missing` says when they are).
    missing: BTreeMap<NodeId, scan::Missing>,
    /// Full scans begun since the start, numbered from 1.
    full_scans_begun: u64,
    /// The number of the full scan under way, if one is.
    full_scan_running: Option<u64>,
    /// The number of the last full scan that read every folder.
    full_scans_done: u64,
    /// The old places of the folders the engine renamed itself, until a
    /// full scan has read over them (`moved`): a hint told under an old
    /// place is read where the folder is now. In memory: a start begins
    /// with a full scan.
    old_places: Vec<moved::MovedFolder>,
    hash_queue: BTreeSet<NodeId>,
    /// Folders the disk refused to list (not for a missing root), with
    /// whether the read was to go through everything below: listed, and
    /// read again on the slow timer or a hint, so a change inside them
    /// is not lost with the hint (E21). Rebuilt by a start's full scan.
    unread: BTreeMap<NodeId, bool>,
    /// Files the system refused the engine reading (E22), by a hash or by
    /// an upload's read (E86): listed, and read again on the slow timer
    /// or a read of their folder. Rebuilt by a start's full scan, which
    /// reads every file with no hash, and by the plan a start makes of
    /// every `denied` item (an upload reads its file again).
    refused_reads: BTreeSet<NodeId>,
    /// Steps of a node in a row that the disk refused because another
    /// program holds the item open (3.10's "in use"), for the listing at
    /// the second (`exec::IN_USE_BEFORE_LISTING`). In memory, as the hash
    /// mismatches are: a restart costs one more try.
    in_use: BTreeMap<NodeId, u32>,
    hash_tries: BTreeMap<NodeId, u32>,
    /// How many times in a row a read of its folder found a file
    /// changed again before it was in sync (a step turned back by the
    /// look at the file is followed by such a read). Ended by a plan
    /// that finds the file clean, which follows every step of its that
    /// is done (`Engine::changed_again`).
    changed_again: BTreeMap<NodeId, u32>,
    /// The nodes whose last step the outside did not take (Hearth gave
    /// no answer or refused, the disk would not): what holds their
    /// change up is that, not the file. The next read that finds such a
    /// file changed does not count it as changing under the engine
    /// (`changed_again`), and takes it out; so does an operation of the
    /// node that is done (the step went through after all). In memory,
    /// as the count is.
    held_up_outside: BTreeSet<NodeId>,
    /// Files with a creation in the journal whose finish was not sent
    /// (`UploadNew`, `Planned` or `Transferring`) which a read found moved
    /// or renamed since the plan: the creation is planned again from where
    /// the file is now, never made at the place it left
    /// (`exec::op_upload`). In memory: after a start, a creation not yet
    /// sent is kept as tried and finds a file away from its planned place
    /// by itself (`creation_as_planned`), and a move the store had not
    /// recorded is found again by the start's full scan. Not covered: a
    /// session under way whose move the store recorded just before a stop
    /// (the mark is lost with the process, and the file is made at the
    /// planned place, as without the mark). A mark left
    /// by an operation that ended otherwise costs the node's next creation
    /// one plan more, once.
    creations_moved: BTreeSet<NodeId>,
    absent_roots: BTreeSet<NodeId>,
    /// Transfers whose bytes did not hash to what they should, per node:
    /// what was being moved and how often in a row (`exec::Mismatch`).
    /// In memory: after a restart the count starts again, which costs at
    /// most a few more transfers before the item is listed.
    mismatches: BTreeMap<NodeId, exec::Mismatch>,
    /// The last request of a node that Hearth refused for the state it
    /// assumed (412, 404, 409, 422, 423: E23). The same request is not
    /// sent again before the entry is read. Those of nodes with an entry
    /// are kept in the store too (`MetaKey::RefusedEntries`, written by
    /// `commit` whenever the set changes), and a start reads them back as
    /// holds on every write of the node: a feed that brings no news of the
    /// entry (an answer that cannot be true) must not let a restart send
    /// the request again unread (review 2026-11-29 delta, F3).
    refused: BTreeMap<NodeId, exec::Refused>,
    /// `MetaKey::RefusedEntries` as the store holds it (or will, once the
    /// batches applied are durable).
    refused_stored: String,
    /// Ignored items found on disk, per folder, for the client's count
    /// (R16; they are not problems).
    ignored: BTreeMap<NodeId, u64>,
    /// The names of the items the ignore rules leave out, per folder, by
    /// their key under the volume's rules. An ignored item holds its name
    /// on the disk like any other (R42: "ignored or not"), so the planner
    /// reads these where it asks whether a name is free. In memory: a
    /// start reads every folder before anything there is placed, and a
    /// placement that meets one unknown fails `Exists` and reads again.
    ignored_names: BTreeMap<NodeId, BTreeMap<crate::names::NameKey, String>>,
    // Planning and operations.
    with_problem: BTreeSet<NodeId>,
    /// Nodes listed as a name clash, each with the node that holds the
    /// name: when the holder changes or goes, they are planned again at
    /// once (rebuilt at a start, when every listed node is planned again).
    blocked_on: BTreeMap<NodeId, NodeId>,
    /// `blocked_on` the other way round: for each holder, the nodes
    /// listed against it, so that a changed node finds them without a
    /// walk of the whole map (kept by `list_against` and `unlist`).
    listed_for: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// The nodes that wait for a listed item at the end of a way of waits
    /// (`Planner::wait_on_the_way`), each with the nodes on that way before
    /// the item: a change of any of them wakes it (the thirteenth review's
    /// F2). Memory only: at a start every node waiting behind a listing,
    /// of any kind, is planned again (`start_recover`), and the ways are
    /// found again.
    watching: BTreeMap<NodeId, Vec<NodeId>>,
    /// `watching` the other way round: for each node on a way, the nodes
    /// that watch it (kept by `watch` and `unwatch`).
    watched_by: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Whether the nodes waiting for any operation were planned once more
    /// since the last pass that planned an operation (`list_stuck`): a
    /// wait for any operation decided before another node's wait put it
    /// inside a listing is decided again once before anything is listed
    /// `Stuck` (the thirteenth review's search, seed 633689).
    stall_replanned: bool,
    /// How many stalls planned the waiting nodes again (`list_stuck`), for
    /// the tests: a wait woken by what changed its way needs none.
    #[cfg(test)]
    stall_replans: usize,
    /// The roots of the mounts, each with whether its mount has left,
    /// as the store has them; read once and kept until a batch writes a
    /// mount (`durable`). A read of a folder asks of every folder it
    /// meets whether it is a mount's, and the store's answer is the
    /// whole mounts table each time.
    mount_roots: std::cell::RefCell<Option<BTreeMap<NodeId, bool>>>,
    /// The nodes found listed `name_clash` at the start and not planned
    /// again yet: `blocked_on` is memory, so until its plan runs it is
    /// not known whether such a node is listed for a reason of its own
    /// or against a holder (`Planner::cannot_sync`).
    clash_not_decided: BTreeSet<NodeId>,
    /// The moves the person made that Hearth refused for rights, each
    /// with the change it was (the place the person gave the item): the
    /// planner undoes such a move on the device (R18). A note of one
    /// pending change (`RefusedChange`): it ends when that move is undone
    /// or done, when the item no longer stands at that place (the person
    /// moved it again, or back), and when a mounts answer changes a
    /// mount's rights (`end_notes_of_changes_gone`, `remote_sync`). Kept
    /// past those, a rename the person made days later was put back with
    /// no request, and a move listed for rights stayed listed after the
    /// rights came back (the fifth review, F3).
    refused_moves: BTreeMap<NodeId, RefusedChange>,
    /// The nodes whose write Hearth refused 403 `no_permission` though
    /// the rights the device held allowed it, since their last
    /// operation that was done and the last mounts answer that changed
    /// a mount's rights.
    ///
    /// Such a refusal contradicts the mounts the device holds: rights
    /// were taken away and the device has not heard. R46 leaves an item
    /// refused for rights to "a change that the feed reports", and the
    /// feed cannot report this one when the rights come back before
    /// the device has read the mounts: the mounts tag is then the one
    /// it holds, and nothing is ever told (the simulator's scenes
    /// races/rights-edit-6-back to -8-back: the edit stayed listed
    /// `read_only` and unsent for good with the share writable). So the
    /// first such refusal of a node has the mounts read again, one
    /// request, and the node planned again on that answer: if Hearth
    /// still gives no right the plan lists it by the rights held, and
    /// the feed reports their return; if it gives the right, the write
    /// goes once more. A second refusal while the node is in this set
    /// is against rights just confirmed, a server that contradicts
    /// itself: listed `read_only`, and left to a change of the item or
    /// of the mounts, with no timer and no further request. A fact about
    /// Hearth: dropped with the rest at `epoch`, `ahead` or `invalid`
    /// (`drop_held_of_mount`, R22). In memory: a start plans a listed
    /// item again, which costs one write and one mounts read.
    ///
    /// Each note is of one pending change of one node (`RefusedChange`):
    /// it ends with that change (done; or planned clean or for another
    /// step, so withdrawn by the person or overtaken), and never speaks
    /// for a later one (`end_notes_of_changes_gone`). Kept past its
    /// change, a later first refusal was taken for a second: an edit
    /// listed `read_only` and never sent with every right given (the
    /// fifth review, F2).
    refused_against_held_rights: BTreeMap<NodeId, RefusedChange>,
    /// The members of a circle whose first refusal against the rights
    /// held was just answered by a read of the mounts (the lead's ruling
    /// of 2026-12-05 on the sixth review's N5): noted in
    /// `refused_against_held_rights` when the circle's operation leaves
    /// the journal (`op_done`, which ends the notes of an operation's
    /// node), so that its second refusal is undone by R18.
    circle_refused_first: Vec<(NodeId, RefusedChange)>,
    orphan_temps_pending: bool,
    /// Items found under one of the engine's moving names that no node or
    /// operation names (`names::is_moving_name`): a person's item a crash
    /// and a lost database left between two places. Each goes to
    /// `.hearthsync/recovered/` (`recover_stray_moving`). In memory: a
    /// start reads every folder and finds them again.
    stray_moving: BTreeSet<LocalPath>,
    /// When a failed adoption of orphan temps is tried again.
    orphan_retry_ns: Option<i64>,
    /// Failed adoptions of orphan temps so far, for the backoff.
    orphan_attempt: u32,
    split_deletes: BTreeSet<NodeId>,
    /// Upload sessions whose abort Hearth has answered, waiting for a feed
    /// round before the operation is settled (`step_abort`, E74): the abort
    /// is not asked again. In memory: a restart asks once more, which
    /// Hearth answers 204 (10.6).
    aborts_answered: BTreeSet<OpId>,
    runtime: BTreeMap<OpId, OpRuntime>,
    /// Members of a circle whose last carrying through Hearth was refused
    /// at their move (R53 point 3): in that circle, one of them steps aside
    /// first next time. In memory: after a restart the engine's own choice
    /// (the lowest node) is as good, only possibly one round slower.
    swap_refused: BTreeSet<NodeId>,
    /// The first refusal of a `SwapRemote` that is going back, to be
    /// handled as a single move's once every answered move is undone (R53
    /// point 4). In memory: after a restart the members are planned again
    /// instead, which finds the refusal again if its cause stands.
    swap_refusal: BTreeMap<OpId, exec::SwapRefusal>,
    /// Why an upload now aborting its session was given up, when it is to
    /// be listed after the abort (R26). In memory: after a restart the
    /// node is planned again instead, and listed again if the cause stands.
    after_abort: BTreeMap<OpId, (ProblemKind, String)>,
    /// One-request uploads that may have reached Hearth and whose file
    /// changed since, with the feed round at which each began to wait
    /// for the feed to say what Hearth holds (`settle_own_upload`).
    awaiting_echo: BTreeMap<OpId, u64>,
    /// The mass-change question standing, with the items it showed,
    /// until the person answers it (`approve_mass_change`).
    mass_shown: Option<plan_pass::ShownMassChange>,
    /// The person's answer, until the next pass approves exactly what was
    /// shown (`plan_pass`, `approve_what_was_shown`).
    mass_approved: Option<plan_pass::ShownMassChange>,
    /// The operations turned back because news overtook their approved
    /// change (`turn_back_overtaken_approvals`) that are still leaving the
    /// journal (a download's temp file being cleared): no pass plans
    /// while one is there, so what overtook them is counted in one pass
    /// (the mass-change guard, point 5). In memory: a start drops or
    /// finishes them anyway.
    turned_back: BTreeSet<OpId>,
    /// A pass journaled operations since the last sweep for overtaken
    /// approvals at a counted change's first step (`run_op`, the guard's
    /// point 5). In memory: a start sweeps anyway (`start_recover`).
    sweep_before_counted: bool,
    // Timers.
    next_rescan_ns: Option<i64>,
    next_problem_retry_ns: Option<i64>,
    /// The earliest time an item listed for a lock, a full quota or a scan
    /// (`waits_for_the_slow_retry`) comes due for its slow retry, when the
    /// slow timer last fired before it was due: R46 allows each such item
    /// one write per period, counted from its last refusal (the listing's
    /// `last_ns`), so the timer's tick alone never sends one sooner. In
    /// memory: a start sets it again from the listings (G9).
    next_slow_retry_ns: Option<i64>,
    /// When free space is measured again for the items listed as waiting
    /// for space (`ProblemKind::NoSpace`); none while nothing waits. In
    /// memory: a start sets it to the start, and the first look stops it
    /// where nothing is so listed.
    next_space_check_ns: Option<i64>,
    /// The clock every timer above is read on (`timeline`).
    timeline: timeline::Timeline,
    /// A network change was reported: operations that back off are tried
    /// at the next step.
    retry_ops_now: bool,
}

impl<S: Store> Engine<S> {
    /// An engine for one sync root over its store. Nothing is read or
    /// written until the first `step`.
    ///
    /// # Errors
    ///
    /// `Config` when the settings are refused (`Config::validate`).
    pub fn new(store: S, cfg: Config) -> EngineResult<Engine<S>> {
        cfg.validate().map_err(EngineError::Config)?;
        let device = device_label(&cfg.device_name);
        let (ignore, _bad) = IgnoreRules::new(&cfg.ignore);
        Ok(Engine {
            store,
            cfg,
            device,
            ignore,
            stage: Stage::Root,
            pause: None,
            hello: None,
            ids: Counters::default(),
            root: None,
            mounts_stale: true,
            wake: BTreeSet::new(),
            remote_retry_at: None,
            remote_attempt: 0,
            acked: BTreeMap::new(),
            mount_holds: BTreeMap::new(),
            quota_full: BTreeSet::new(),
            lock_ends: BTreeMap::new(),
            lock_ended: BTreeSet::new(),
            unexplained: Vec::new(),
            scan_queue: BTreeMap::new(),
            full_scan_wanted: false,
            missing: BTreeMap::new(),
            full_scans_begun: 0,
            full_scan_running: None,
            full_scans_done: 0,
            old_places: Vec::new(),
            hash_queue: BTreeSet::new(),
            unread: BTreeMap::new(),
            refused_reads: BTreeSet::new(),
            in_use: BTreeMap::new(),
            hash_tries: BTreeMap::new(),
            changed_again: BTreeMap::new(),
            held_up_outside: BTreeSet::new(),
            creations_moved: BTreeSet::new(),
            absent_roots: BTreeSet::new(),
            mismatches: BTreeMap::new(),
            refused: BTreeMap::new(),
            refused_stored: String::new(),
            ignored: BTreeMap::new(),
            ignored_names: BTreeMap::new(),
            with_problem: BTreeSet::new(),
            durability: durable::Durability::at_start(),
            blocked_on: BTreeMap::new(),
            listed_for: BTreeMap::new(),
            watching: BTreeMap::new(),
            watched_by: BTreeMap::new(),
            stall_replanned: false,
            #[cfg(test)]
            stall_replans: 0,
            mount_roots: std::cell::RefCell::new(None),
            clash_not_decided: BTreeSet::new(),
            refused_moves: BTreeMap::new(),
            refused_against_held_rights: BTreeMap::new(),
            circle_refused_first: Vec::new(),
            orphan_temps_pending: false,
            stray_moving: BTreeSet::new(),
            orphan_retry_ns: None,
            orphan_attempt: 0,
            split_deletes: BTreeSet::new(),
            aborts_answered: BTreeSet::new(),
            runtime: BTreeMap::new(),
            swap_refused: BTreeSet::new(),
            swap_refusal: BTreeMap::new(),
            after_abort: BTreeMap::new(),
            awaiting_echo: BTreeMap::new(),
            mass_shown: None,
            mass_approved: None,
            turned_back: BTreeSet::new(),
            sweep_before_counted: false,
            next_rescan_ns: None,
            next_problem_retry_ns: None,
            next_slow_retry_ns: None,
            next_space_check_ns: None,
            timeline: timeline::Timeline::default(),
            retry_ops_now: false,
        })
    }

    /// The store, for the host's status screens and the tests.
    pub fn store(&self) -> &S {
        &self.store
    }

    /// The store, mutable: for the simulator's fault injection
    /// (`Store::fail_writes_after`), never for changing rows behind the
    /// engine's back.
    pub fn store_mut(&mut self) -> &mut S {
        &mut self.store
    }

    /// Gives the store back (the simulator keeps it across a crash).
    pub fn into_store(self) -> S {
        self.store
    }

    /// The settings in force.
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Tells the engine what the host saw happen.
    pub fn notify(&mut self, event: Event) {
        match event {
            Event::FolderChanged(path) => self.hint_folder(&path),
            Event::WatcherOverflow => self.queue_full_scan(),
            Event::RemoteHint => {
                self.wake_all_mounts();
                self.remote_retry_at = None;
            }
            // R25: a network change wakes no mount and reads nothing. What
            // backs off (Hearth's side, a mount held back, an operation's
            // retry) is tried now; a settled engine has none of those and
            // sends only its wait, which the host opens anew and which
            // answers at once when anything is new (contract 6.7).
            Event::NetworkChanged => {
                self.remote_retry_at = None;
                self.remote_attempt = 0;
                self.mount_holds.clear();
                self.retry_ops_now = true;
            }
        }
    }

    /// Does one unit of work (docs/observation.md 1).
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn step(&mut self, env: &mut Env<'_>) -> EngineResult<StepOutcome> {
        if let Some(p) = &self.pause {
            return Ok(StepOutcome::Paused(p.clone()));
        }
        self.retry_ops_now_if_asked(self.timeline.now(env.clock))?;
        let worked = match self.stage {
            Stage::Root => self.start_root(env)?,
            Stage::Recover => self.start_recover(env)?,
            Stage::Window => self.start_window(env)?,
            Stage::Hello => self.start_hello(env)?,
            Stage::Running => self.run(env)?,
        };
        if worked && self.pause.is_none() {
            return Ok(StepOutcome::Worked);
        }
        // Paused or idle, the host may sleep or stop for long: what was
        // committed is made durable now, not at the next act
        // (docs/core-design.md, "The durability boundary").
        self.make_durable()?;
        if let Some(p) = &self.pause {
            return Ok(StepOutcome::Paused(p.clone()));
        }
        Ok(StepOutcome::Idle {
            wake_at: self
                .next_wake(self.timeline.now(env.clock))?
                .map(|t| self.timeline.to_wall(t)),
        })
    }

    /// One step of the running engine: the first kind of work found.
    fn run(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let now = self.timeline.now(env.clock);
        // R24 (b): a replaced file waiting for its check is examined before
        // any other work, a request included. One whose step the disk
        // refused waits for its retry, and so does everything else: no
        // request, scan or other operation comes before its check.
        match self.window(now)? {
            startup::Window::Due(op) => {
                self.run_op(env, op)?;
                return Ok(true);
            }
            startup::Window::Waiting => return Ok(false),
            startup::Window::Clear => {}
        }
        // The person's answer to a mass-change question is taken first,
        // before anything is read or planned: it approves exactly the
        // items its question showed, and the next pass's decisions end the
        // approval of any item whose change has gone (`approvals_ended_by`).
        // Taken after a planning, an item restored by news read after the
        // answer was decided clean before it was approved, and its
        // approval was never ended (the sixth review, F2). Nothing is
        // planned on it before Hearth is read again
        // (`approve_mass_change`); a restore found then voids it with the
        // mount's guard (`resync_after_restore`, seed 23863).
        if let Some(answer) = self.mass_approved.take() {
            self.take_mass_answer(answer, env)?;
            return Ok(true);
        }
        self.fire_timers(now, env)?;
        if self.next_space_check_ns.is_some_and(|t| t <= now) {
            self.check_space(env, now)?;
        }
        let remote_ready = self.remote_retry_at.is_none_or(|t| t <= now);
        if remote_ready && self.remote_work(env)? {
            return Ok(true);
        }
        if self.resolve_departed()? {
            return Ok(true);
        }
        if self.orphan_temps_pending
            && self.root.is_some()
            && self.orphan_retry_ns.is_none_or(|t| t <= now)
        {
            self.adopt_orphan_temps(env)?;
            return Ok(true);
        }
        if self.root.is_some() && self.scan_work(env)? {
            return Ok(true);
        }
        if self.root.is_some() && !self.stray_moving.is_empty() {
            self.recover_stray_moving(env)?;
            return Ok(true);
        }
        if self.ready_to_plan()? && self.plan_pass(env)? {
            self.sweep_before_counted = true;
            return Ok(true);
        }
        if self.pause.is_some() {
            return Ok(false);
        }
        if self.op_work(env, now)? {
            return Ok(true);
        }
        Ok(false)
    }

    /// The one request an idle engine makes: Hearth's wait over every
    /// followed mount (contract 6.7). The host calls it when `step`
    /// answered `Idle`, and acts on the outcome (docs/core-design.md,
    /// "What a host must do"). Mounts with news are read on the following
    /// steps. Nothing is sent while an earlier request's retry time has
    /// not come, so a host that is offline cannot spin on it.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn wait_remote(&mut self, env: &mut Env<'_>, wait_s: u32) -> EngineResult<WaitOutcome> {
        self.remote_wait(env, wait_s)
    }

    /// Lets a paused mass change go on: the question whose token is given
    /// (from `PauseReason::MassChange`). It approves exactly the items
    /// that question counted; anything planned beyond them is counted
    /// afresh and asked about once it is over the line (`plan_pass`).
    ///
    /// The answer may come long after the question, and a paused engine
    /// reads nothing of Hearth meanwhile. So nothing is planned on it
    /// before the feed of every mount the question counted is read again
    /// to its end (`take_mass_answer`): a restore found there (410
    /// `epoch`) voids the answer with the mount's guard
    /// (`resync_after_restore`, R22 part 2). Without the read, an answer
    /// given after a restore removed on the old picture what Hearth held
    /// again (the simulator's seed 23863).
    pub fn approve_mass_change(&mut self, token: u64) {
        if let Some(PauseReason::MassChange(v)) = &self.pause
            && v.token == token
            && self.mass_shown.as_ref().is_some_and(|s| s.token == token)
        {
            self.mass_approved = self.mass_shown.take();
            self.pause = None;
        }
    }

    /// Takes the person's answer (`approve_mass_change`) at the step after
    /// it: what it approves is written, so that its count's quiet day
    /// starts now and a restart keeps it; and every mount it names reads
    /// its feed to the end before the next plan (`ready_to_plan` waits for
    /// `caught_up`), so that news since the question, a restore above all,
    /// is known before anything approved is carried out (seed 23863).
    fn take_mass_answer(
        &mut self,
        answer: plan_pass::ShownMassChange,
        env: &mut Env<'_>,
    ) -> EngineResult<()> {
        let named: BTreeSet<MountId> = answer.items.keys().map(|(m, _)| m.clone()).collect();
        self.approve_what_was_shown(answer, env.clock)?;
        let mut b = Vec::new();
        for mut m in self.store.mounts()? {
            if named.contains(&m.id) && m.cursor.is_some() {
                m.caught_up = false;
                self.wake.insert(m.id.clone());
                b.push(Write::PutMount(m));
            }
        }
        self.commit(b)
    }

    /// The mass-change guard's hold on a mount ends whole: its counts and
    /// what an approval carries (in `batch`), and a question or an answer
    /// naming it. For a mount resynced because its server past is not the
    /// device's (`resync_after_restore`): its bases are dropped, so
    /// nothing counted or approved of it still stands
    /// (R22 part 2, the lead's ruling on seed 23863); the next plan counts
    /// afresh from the resync and asks again if it must. A question or an
    /// answer that named other mounts too ends for them as well: they are
    /// counted again at the next pass, and asked about again if still over
    /// the line.
    fn void_mass_guard_of(&mut self, mount: &MountId, batch: &mut Vec<Write>) {
        for side in [crate::tree::Side::Local, crate::tree::Side::Remote] {
            batch.push(Write::DelMassCount(mount.clone(), side));
        }
        let names = |s: &Option<plan_pass::ShownMassChange>| {
            s.as_ref()
                .is_some_and(|s| s.items.keys().any(|(m, _)| m == mount))
        };
        if names(&self.mass_shown) {
            self.mass_shown = None;
        }
        if names(&self.mass_approved) {
            self.mass_approved = None;
        }
        if let Some(PauseReason::MassChange(v)) = &self.pause
            && v.items.iter().any(|i| &i.mount == mount)
        {
            self.pause = None;
        }
    }

    /// The person confirmed that the new Hearth instance is theirs: what
    /// the engine knew of the old one is forgotten, nothing is deleted on
    /// either side, and everything is compared again by content (I6, I12).
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn confirm_new_instance(&mut self) -> EngineResult<()> {
        if let Some(PauseReason::InstanceChanged { now, .. }) = self.pause.clone() {
            self.forget_remote_history(Some(now))?;
            self.make_durable()?;
            self.pause = None;
            self.stage = Stage::Root;
        }
        Ok(())
    }

    /// Tries again after a pause whose cause the person or host fixed (the
    /// disk plugged in again, signed in again). A full disk is no pause:
    /// what waits for space is tried again when space is measured
    /// (`Config::space_check_s`).
    pub fn resume(&mut self) {
        if matches!(
            self.pause,
            Some(
                PauseReason::RootUnavailable
                    | PauseReason::SignedOut(_)
                    | PauseReason::ClientRefused(_)
                    | PauseReason::Forbidden(_)
                    | PauseReason::ApiVersion
                    | PauseReason::TempFolderUnreadable(_)
                    | PauseReason::VolumeChanged(_)
            )
        ) {
            self.pause = None;
            self.stage = Stage::Root;
        }
    }

    /// "Keep in my files" for a mount that left (R6): its folder becomes an
    /// ordinary folder of the person's own files and uploads from then on.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn keep_in_my_files(&mut self, mount: &MountId) -> EngineResult<()> {
        let mounts = self.store.mounts()?;
        let Some(gone) = mounts.iter().find(|m| &m.id == mount && m.has_left()) else {
            return Ok(());
        };
        let Some(home) = mounts.iter().find(|m| m.local_path.is_empty()) else {
            return Ok(());
        };
        let mut b = Vec::new();
        for n in self.store.mount_nodes(&gone.id)? {
            b.push(Write::PutNode(n, home.id.clone()));
            b.push(Write::MarkDirty(n));
        }
        b.push(Write::Reselect(gone.root_node));
        b.push(Write::DelProblem(Subject::Node(gone.root_node)));
        b.push(Write::DelMount(gone.id.clone()));
        self.with_problem.remove(&gone.root_node);
        self.commit_now(b)?;
        self.queue_full_scan();
        Ok(())
    }

    /// "Go on" for a replaced root (3.11, R5), and for a root whose
    /// volume answers otherwise than the one it was set up on
    /// (`PauseReason::VolumeChanged`, 3.8: the facts of this start are
    /// stored as the new root's): the folder found at the sync
    /// root becomes a new root with no history. A new marker is written,
    /// what the database held of the old root's disk is forgotten, and the
    /// folder is synced as after a lost database (I12): equal contents
    /// adopted, different ones conflict copies, nothing deleted on either
    /// side because of it; every mount's folder is made again (E56). The
    /// journal goes with the old root's disk, but
    /// for an upload whose session was started: it stays, as `Aborting`,
    /// until Hearth has answered its abort (R26), so no finish of the old
    /// root's bytes can land later.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn confirm_replaced_root(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        if !matches!(
            self.pause,
            Some(PauseReason::RootUnavailable | PauseReason::VolumeChanged(_))
        ) {
            return Ok(());
        }
        let marker = format!(
            "{:016x}{:016x}",
            env.random.next_u64(),
            env.random.next_u64()
        );
        let volume = match (
            self.outside(env)?.fs.write_marker(&marker),
            self.outside(env)?.fs.volume(),
        ) {
            (Ok(()), Ok(v)) => v.to_string(),
            _ => return Ok(()),
        };
        let mut b = Vec::new();
        for op in self.store.ops()? {
            let uploading = matches!(op.kind, OpKind::Upload | OpKind::UploadNew);
            if exec::has_session(&op) || (uploading && op.state == OpState::Aborting) {
                let mut op = op;
                op.state = OpState::Aborting;
                op.next_try_ns = None;
                b.push(Write::PutOp(op));
            } else {
                b.push(Write::DelOp(op.id));
            }
        }
        // The disk's pictures, deepest first; the bases of everything. The
        // root's node is the stored one (`MetaKey::RootNode`) when this run
        // has not read the mounts yet (a start that paused for the root at
        // once): with `self.root` alone, such a start kept every picture of
        // the old disk, and a mount's folder among them was then noted gone
        // from the new one and kept back for good (E56).
        let root = match self.root {
            Some(r) => Some(r),
            None => self
                .store
                .meta(MetaKey::RootNode)?
                .and_then(|v| v.parse().ok())
                .map(NodeId),
        };
        if let Some(root) = root {
            let mut order = Vec::new();
            let mut stack = vec![root];
            while let Some(n) = stack.pop() {
                order.push(n);
                stack.extend(self.store.local_children(n)?);
            }
            for n in order.iter().rev() {
                if *n != root {
                    b.push(Write::DelLocal(*n));
                }
            }
        }
        // The hold of a mount's folder the person removed ends with the
        // old root (the ruling of 2026-12-02, point 1): its listing goes in
        // the same batch, so that no start reads it back as a folder noted
        // gone from the new root, kept back for good (E56).
        for p in self.store.problems()? {
            if p.kind == ProblemKind::MountRootMissing {
                if let Subject::Node(n) = &p.subject {
                    self.with_problem.remove(n);
                }
                b.push(Write::DelProblem(p.subject));
            }
        }
        for n in self.store.all_nodes()? {
            b.push(Write::DelSynced(n));
            b.push(Write::MarkDirty(n));
        }
        b.push(Write::PutMeta(MetaKey::RootMarker, marker));
        b.push(Write::PutMeta(MetaKey::Volume, volume));
        // The volume's facts of this start are the new root's (a folder
        // moved to another disk, `PauseReason::VolumeChanged`).
        b.push(Write::PutMeta(
            MetaKey::VolumeFacts,
            self.cfg.volume.facts().record(),
        ));
        self.commit_now(b)?;
        self.runtime.clear();
        // What the scans noted in memory of the old root's disk goes with
        // its pictures; the full scan of `Stage::Root` notes the new one.
        // A mount's folder noted gone (`absent_roots`) was kept back as
        // "missing on disk, nothing is changed" for good: with no base it
        // is a folder of Hearth's to make again, as home's are (E56).
        self.absent_roots.clear();
        self.missing.clear();
        self.unread.clear();
        self.refused_reads.clear();
        self.in_use.clear();
        self.hash_tries.clear();
        self.changed_again.clear();
        self.held_up_outside.clear();
        self.pause = None;
        self.stage = Stage::Root;
        Ok(())
    }

    /// Stops syncing a folder (3.13): what is on disk and synced leaves
    /// the device, by the person's choice and the base, with no hash check
    /// first (R56); nothing is deleted on Hearth.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn unselect(&mut self, folder: NodeId) -> EngineResult<()> {
        let mut b = vec![Write::Unselect(folder), Write::MarkDirty(folder)];
        for n in self.subtree(folder)? {
            b.push(Write::MarkDirty(n));
        }
        self.commit_now(b)
    }

    /// The person's "Remove" on an item listed `no_trash` (3.7, R52): the
    /// computer has no trash for it, so sync left it where it was. Its
    /// removal, or the replace that waited for it, now goes on and unlinks
    /// what it takes away. Only for an item so listed; the engine never
    /// chooses this itself. Between steps.
    ///
    /// The decision is stored with the hash of the content listed (the
    /// file at its name, which the trash refused), so it outlives a
    /// restart, and applies to that content alone: a file that changed
    /// since is asked about again.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn remove_without_trash(&mut self, node: NodeId) -> EngineResult<()> {
        let listed = self
            .store
            .problems()?
            .into_iter()
            .any(|p| p.subject == Subject::Node(node) && p.kind == ProblemKind::NoTrash);
        let content = self
            .store
            .node(node)?
            .and_then(|r| r.local)
            .and_then(|l| l.hash);
        let (true, Some(content)) = (listed, content) else {
            return Ok(());
        };
        // The listing stays until the removal is done (E35): until then the
        // old file is still at its name and, for a replace, Hearth's new
        // content still waits, and a judge at any moment must find why.
        self.commit_now(vec![
            Write::PutRemovalApproval(node, content),
            Write::MarkDirty(node),
        ])
    }

    /// Syncs a folder again.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn reselect(&mut self, folder: NodeId) -> EngineResult<()> {
        let mut b = vec![Write::Reselect(folder), Write::MarkDirty(folder)];
        for n in self.subtree(folder)? {
            b.push(Write::MarkDirty(n));
        }
        self.commit_now(b)?;
        self.queue_full_scan();
        Ok(())
    }

    /// Syncs a mount Hearth said to ask about (`prompt: ask`), or stops.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn select_mount(&mut self, mount: &MountId, selected: bool) -> EngineResult<()> {
        let Some(mut m) = self.store.mounts()?.into_iter().find(|m| &m.id == mount) else {
            return Ok(());
        };
        m.selected = selected;
        let root = m.root_node;
        self.commit_now(vec![Write::PutMount(m), Write::MarkDirty(root)])?;
        self.wake.insert(mount.clone());
        Ok(())
    }

    /// Every conflict copy made (I9).
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn conflict_copies(&self) -> EngineResult<Vec<ConflictRow>> {
        Ok(self.store.conflicts()?)
    }

    /// A snapshot of everything observable (docs/observation.md 2).
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn observe(&self) -> EngineResult<Observation> {
        let mut o = crate::observe::observe(
            &self.store,
            self.phase(),
            &self.absent_roots,
            &self.ignore,
            self.ignored.values().sum(),
            &self.mount_holds.keys().cloned().collect(),
        )?;
        // An operation's next try is kept on the timeline; a status
        // screen reads a wall moment.
        for op in &mut o.ops {
            op.next_try = op.next_try.map(|t| self.timeline.to_wall(t));
        }
        Ok(o)
    }

    /// Whether the nodes waiting for any operation were planned once more
    /// in the present stall (`stall_replanned`), for the tests.
    #[cfg(test)]
    pub(crate) fn stall_replanned(&self) -> bool {
        self.stall_replanned
    }

    /// How many stalls so far planned the waiting nodes again
    /// (`list_stuck`), for the tests.
    #[cfg(test)]
    pub(crate) fn stall_replans(&self) -> usize {
        self.stall_replans
    }

    /// The nodes of the ways kept in memory (`watching`, `watched_by`) that
    /// no longer stand for a wait: a watching node gone or no longer
    /// waiting, or a watched node gone. Empty at rest, for the tests.
    #[cfg(test)]
    pub(crate) fn stale_ways(&self) -> crate::store::StoreResult<Vec<NodeId>> {
        let waiting: BTreeSet<NodeId> = self.store.waiting(usize::MAX)?.into_iter().collect();
        let mut stale = Vec::new();
        for n in self.watching.keys() {
            if self.store.node(*n)?.is_none() || !waiting.contains(n) {
                stale.push(*n);
            }
        }
        for n in self.watched_by.keys() {
            if self.store.node(*n)?.is_none() {
                stale.push(*n);
            }
        }
        Ok(stale)
    }

    /// The phase for the observation.
    fn phase(&self) -> crate::observe::Phase {
        use crate::observe::Phase;
        match (&self.pause, self.stage) {
            (Some(p), _) => Phase::Paused(p.clone()),
            (None, Stage::Running) => Phase::Running,
            (None, _) => Phase::Starting,
        }
    }

    // ----- shared helpers -----

    /// Drops a node the store no longer has from every set the engine
    /// keeps in memory, once the batch that removed it is committed. A set
    /// that still named it would later write for it (a name clash's
    /// listed node woken by its holder's change is a `MarkDirty`), and the
    /// store refuses a write for a node it does not have: the engine
    /// stopped with `dirty mark on missing nN` (the simulator's E20).
    fn forget_node(&mut self, n: NodeId) {
        Self::unlist(&mut self.blocked_on, &mut self.listed_for, n);
        // The records of the nodes listed against this one go with it.
        // Equivalent to keeping them (mutant RC27, shown by a probe run
        // over the core suite that compared both answers at every reading,
        // f3-rc27-probe-core.log): the only reader is the planner's
        // `cannot_sync`, which answers alike for a holder that is gone
        // (it has no listing) and for none; and each such node is woken by
        // this removal and its record written anew at its next plan. Kept
        // so that the memory holds no node that is gone.
        for listed in self.listed_for.remove(&n).unwrap_or_default() {
            self.blocked_on.remove(&listed);
        }
        // A node that is gone watches no way; those that watched it were
        // woken by its removal and find their ways again.
        Self::unwatch(&mut self.watching, &mut self.watched_by, n);
        for waiter in self.watched_by.remove(&n).unwrap_or_default() {
            if let Some(way) = self.watching.get_mut(&waiter) {
                way.retain(|m| *m != n);
            }
        }
        self.clash_not_decided.remove(&n);
        self.scan_queue.remove(&n);
        self.missing.remove(&n);
        self.hash_queue.remove(&n);
        self.unread.remove(&n);
        self.refused_reads.remove(&n);
        self.in_use.remove(&n);
        self.hash_tries.remove(&n);
        self.changed_again.remove(&n);
        self.held_up_outside.remove(&n);
        self.creations_moved.remove(&n);
        self.absent_roots.remove(&n);
        self.ignored.remove(&n);
        self.ignored_names.remove(&n);
        self.lock_ends.remove(&n);
        self.lock_ended.remove(&n);
        self.with_problem.remove(&n);
        self.refused_moves.remove(&n);
        self.refused_against_held_rights.remove(&n);
        self.split_deletes.remove(&n);
        self.mismatches.remove(&n);
        self.refused.remove(&n);
        self.swap_refused.remove(&n);
    }

    /// A lock is on an entry: a `locked` listing ends in the batch that
    /// takes the node's entry out of Hearth's picture (deleted, gone with
    /// its folder or its mount), so that what the device sends next (an
    /// edit as a new file, by the rule for an edit meeting a delete) is not
    /// held for a lock nothing has any more (E87, the simulator's seed
    /// 22819: the edit waited a whole slow period while the device listed
    /// its file `locked` at a place nothing locked). A listing written
    /// after the entry left (a folder made again and refused 423 inside a
    /// locked folder, the fourteenth review's F7) stays. Not when the
    /// batch writes a listing for the node itself.
    fn locks_gone_with_their_entries(&self, batch: &mut Batch) -> EngineResult<()> {
        let mut ended = Vec::new();
        for w in batch.iter() {
            let Write::DelRemote(n) = w else {
                continue;
            };
            let subject = crate::tree::Subject::Node(*n);
            let relisted = batch
                .iter()
                .any(|x| matches!(x, Write::PutProblem(p) if p.subject == subject));
            if !relisted
                && self
                    .store
                    .problem(&subject)?
                    .is_some_and(|p| p.kind == crate::tree::ProblemKind::Locked)
            {
                ended.push(Write::DelProblem(subject));
            }
        }
        batch.extend(ended);
        Ok(())
    }

    /// Commits a batch, with the id counters it used, and wakes the nodes
    /// waiting for what it changes: a node marked dirty or removed wakes
    /// those waiting for it; a completed operation wakes those waiting
    /// for any (`WAIT_ANY`). The wake is in the same transaction as the
    /// change, so a crash cannot lose it.
    fn commit(&mut self, mut batch: Batch) -> EngineResult<()> {
        let mut woken = Vec::new();
        self.locks_gone_with_their_entries(&mut batch)?;
        let removed: BTreeSet<NodeId> = batch
            .iter()
            .filter_map(|w| match w {
                Write::DelNode(n) => Some(*n),
                _ => None,
            })
            .collect();
        let (listed_here, listed_clean) = listed_in(&batch);
        let mut targets: BTreeSet<NodeId> = BTreeSet::new();
        let mut changed: BTreeSet<NodeId> = BTreeSet::new();
        for w in &batch {
            match w {
                Write::MarkDirty(n) => {
                    targets.insert(*n);
                    changed.insert(*n);
                }
                Write::DelNode(n) => {
                    changed.insert(*n);
                    targets.insert(*n);
                    targets.insert(crate::store::WAIT_ANY);
                }
                Write::DelOp(_) => {
                    targets.insert(crate::store::WAIT_ANY);
                }
                // A node listed as a problem will not move: those waiting
                // for it decide again (they become problems themselves).
                // So do those waiting for any operation: their waits may
                // lead to it, and decided again they wait inside its
                // listing (`Planner::listed_on_the_way`; the twelfth
                // review's F5, scene J2: planned in the pass that listed
                // it, such a node was listed `Stuck`). Only for a new
                // listing: the same problem listed again (a planner's
                // note is written at every plan of its node) changes
                // nothing for them, and woke a node that waits for any
                // operation and carries such a note at every pass, for
                // ever (the thirteenth review's L3). Not for a `Stuck`
                // listing either, which only reports nodes that wait;
                // and a node is never woken by its own listing (below).
                Write::PutProblem(p) => {
                    targets.extend(p.subject.node());
                    let before = self.store.problem(&p.subject)?.map(|r| r.kind);
                    if p.kind != crate::tree::ProblemKind::Stuck && before != Some(p.kind) {
                        targets.insert(crate::store::WAIT_ANY);
                    }
                }
                // A node whose own listing ended may move again: the
                // nodes listed as clashing with its name decide again. A
                // listing whose only reason is another item's listing
                // ends when that item's own reason ends (seed 20556: the
                // folder listed against a file in use stayed listed when
                // the file was free, and the file was then listed
                // against it). Since the record of who is listed for
                // whom outlives the holder's waking (below), the scenes
                // end the same without this arm (mutant L2 survives):
                // it is kept for a holder whose listing ends in a pass
                // that planned the listed node before it.
                Write::DelProblem(crate::tree::Subject::Node(n)) => {
                    changed.insert(*n);
                    targets.insert(*n);
                }
                _ => {}
            }
        }
        // Waits written in this same batch count too: a node parked here on
        // something this batch changes must not sleep through it.
        let parked: Vec<(NodeId, NodeId)> = batch
            .iter()
            .filter_map(|w| match w {
                Write::Wait(n, t) => Some((*n, *t)),
                _ => None,
            })
            .collect();
        for t in &targets {
            let mut ws = self.store.waiters_on(*t)?;
            ws.extend(parked.iter().filter(|(_, pt)| pt == t).map(|(n, _)| *n));
            // Nodes listed as clashing with this one's name look again when
            // it changed or went: the clash may be over. Not when it was
            // merely listed itself: two nodes that hold each other's names
            // would then wake each other for ever.
            //
            // The record stays until the listed node is decided again
            // (`plan_pass` takes it out as it plans the node, and writes it
            // anew if the node is listed against a holder again): the
            // pass that decides the two must still know which of them
            // is listed for the other. Taken out here, a holder that
            // changed (the person's file, free again and saved once
            // more) was decided as if the node listed against it could
            // not sync for a reason of its own, and the two were listed
            // each for the other for good (the simulator's seed 20556).
            if changed.contains(t) {
                ws.extend(self.listed_for.get(t).into_iter().flatten().copied());
                ws.extend(self.watched_by.get(t).into_iter().flatten().copied());
            }
            for w in ws {
                // A node listed and taken off the dirty set by this very
                // batch does not wake itself, nor through the wake of
                // those waiting for any operation that its listing gives.
                let own_listing = *t == crate::store::WAIT_ANY && listed_here.contains(&w);
                let own_clean = w == *t && listed_clean.contains(&w);
                if !removed.contains(&w) && !own_clean && !own_listing {
                    woken.push(Write::MarkDirty(w));
                }
            }
        }
        batch.extend(woken);
        if self.ids.changed {
            batch.extend(self.counter_writes());
        }
        let refused = self.refused_entries();
        if !batch.is_empty() {
            batch.extend(self.refused_write(&refused));
        }
        if batch.is_empty() {
            return Ok(());
        }
        // A node whose local picture is written here was just seen at its
        // place (a read, or an operation's look after its own move): it is
        // no longer missing (`placed_nodes` says which writes count). Otherwise the quiet rule would later drop the
        // picture of a file that is there, and the next read would take it
        // for a new item beside its own node (review 2026-11-29, finding 1:
        // a file put back at its name while a read had missed it).
        let placed = self.placed_nodes(&batch)?;
        self.apply_batch(batch)?;
        self.ids.changed = false;
        self.refused_stored = refused;
        for n in placed {
            self.missing.remove(&n);
        }
        for n in &removed {
            self.forget_node(*n);
        }
        Ok(())
    }

    /// The id counters, as the writes that store them with a batch that
    /// used them.
    fn counter_writes(&self) -> Vec<Write> {
        let ids = &self.ids;
        vec![
            Write::PutMeta(MetaKey::NextNode, ids.node.to_string()),
            Write::PutMeta(MetaKey::NextOp, ids.op.to_string()),
            Write::PutMeta(MetaKey::NextRecovered, ids.recovered.to_string()),
            Write::PutMeta(MetaKey::NextConflict, ids.conflict.to_string()),
            Write::PutMeta(MetaKey::FeedRound, ids.round.to_string()),
            Write::PutMeta(MetaKey::NextGeneration, ids.generation.to_string()),
        ]
    }

    /// The refusals of nodes with an entry, as `MetaKey::RefusedEntries`
    /// stores them.
    fn refused_entries(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for (n, r) in &self.refused {
            if let Some(id) = r.remote() {
                let _ = writeln!(out, "{}\t{}", n.0, id.0);
            }
        }
        out
    }

    /// The write that brings `MetaKey::RefusedEntries` to `refused`, when
    /// the store does not hold that already.
    fn refused_write(&self, refused: &str) -> Option<Write> {
        if refused == self.refused_stored {
            return None;
        }
        Some(if refused.is_empty() {
            Write::DelMeta(MetaKey::RefusedEntries)
        } else {
            Write::PutMeta(MetaKey::RefusedEntries, refused.to_owned())
        })
    }

    /// At a start: the refusals the life before held (`refused`), as holds
    /// on every write of their nodes until the entry is read.
    fn load_refused(&mut self) -> EngineResult<()> {
        let stored = self
            .store
            .meta(MetaKey::RefusedEntries)?
            .unwrap_or_default();
        self.refused.clear();
        for line in stored.lines() {
            let Some((n, id)) = line.split_once('\t') else {
                continue;
            };
            let Ok(n) = n.parse::<u64>() else {
                continue;
            };
            self.refused
                .insert(NodeId(n), exec::Refused::read_back(RemoteId(id.to_owned())));
        }
        self.refused_stored = stored;
        Ok(())
    }

    fn load_counters(&mut self) -> EngineResult<()> {
        let get = |s: &S, k: MetaKey| -> EngineResult<u64> {
            Ok(s.meta(k)?.and_then(|v| v.parse().ok()).unwrap_or(1))
        };
        self.ids = Counters {
            node: get(&self.store, MetaKey::NextNode)?,
            op: get(&self.store, MetaKey::NextOp)?,
            recovered: get(&self.store, MetaKey::NextRecovered)?,
            conflict: get(&self.store, MetaKey::NextConflict)?,
            round: get(&self.store, MetaKey::FeedRound)?,
            generation: get(&self.store, MetaKey::NextGeneration)?,
            changed: false,
        };
        Ok(())
    }

    fn alloc_node(&mut self) -> NodeId {
        let n = NodeId(self.ids.node);
        self.ids.node += 1;
        self.ids.changed = true;
        n
    }

    /// Every node an operation of the journal acts on: each operation's
    /// node, and every member of a `SwapRemote` (R53 point 3: none is
    /// planned on its own while the operation is in the journal), but of
    /// one `Interrupted`, which keeps its first member alone.
    fn nodes_in_flight(&self, ops: &[OpRow]) -> EngineResult<BTreeSet<NodeId>> {
        let mut out = BTreeSet::new();
        for o in ops {
            out.insert(o.node);
            if o.kind == OpKind::SwapRemote && o.state != OpState::Interrupted {
                for m in self.store.swap_members(o.id)? {
                    out.insert(m.node);
                }
            }
        }
        Ok(out)
    }

    /// Whether one node is in flight, as `nodes_in_flight` says of the
    /// whole journal, read by the store's indexes of the journal's nodes
    /// and the circles' members (no whole read of the journal).
    fn in_flight(&self, n: NodeId) -> EngineResult<bool> {
        if !self.store.ops_of_node(n)?.is_empty() {
            return Ok(true);
        }
        for id in self.store.swaps_holding(n)? {
            if self
                .store
                .op(id)?
                .is_some_and(|o| o.kind == OpKind::SwapRemote && o.state != OpState::Interrupted)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn alloc_op(&mut self) -> OpId {
        let n = OpId(self.ids.op);
        self.ids.op += 1;
        self.ids.changed = true;
        n
    }

    fn alloc_recovered(&mut self) -> RecoveredId {
        let n = RecoveredId(self.ids.recovered);
        self.ids.recovered += 1;
        self.ids.changed = true;
        n
    }

    fn alloc_conflict(&mut self) -> ConflictId {
        let n = ConflictId(self.ids.conflict);
        self.ids.conflict += 1;
        self.ids.changed = true;
        n
    }

    /// A problem row for a node or path (I10), counted if already listed.
    fn problem_write(
        &mut self,
        subject: Subject,
        kind: ProblemKind,
        reason: String,
        now: i64,
    ) -> EngineResult<Write> {
        let old = self.store.problem(&subject)?;
        let mut last_ns = now;
        if let Subject::Node(n) = &subject {
            self.with_problem.insert(*n);
            // R46, "once more at a lock's until", across a stop (the
            // fifteenth review's F3): a lock whose end Hearth named within
            // a slow period is listed as refused one period before that
            // end, so its retry, read from the listing (`exec::
            // slow_retry_due`, `slow_retries_due`), falls due at the end.
            // A start then wakes for it as the running engine does
            // (`lock_ends`, memory). An end further off than a period
            // leaves the slow timer's own retry, which comes first.
            if kind == ProblemKind::Locked
                && let Some(until) = self.lock_ends.get(n).filter(|u| **u > now)
            {
                last_ns = now.min(until.saturating_sub(secs(self.cfg.problem_retry_s)));
            }
        }
        Ok(Write::PutProblem(ProblemRow {
            subject,
            kind,
            reason,
            first_ns: old.as_ref().map_or(now, |o| o.first_ns),
            last_ns,
            count: old.map_or(1, |o| o.count.saturating_add(1)),
        }))
    }

    /// Removes a node's problem, if it has one.
    /// Notes that a file was found changed again before anything of it
    /// was synced, and says whether that is now as many times in a row
    /// as a file is read while it changes (`Config::hash_attempts`):
    /// then it is listed `still_changing`, so that a file a program
    /// rewrites without end is on the list while nothing of it goes up
    /// (I10). Each write between two steps of the engine is read whole
    /// and planned, and the look before the step turns it back when the
    /// next write has come: without the count nothing was sent and
    /// nothing was listed, for as long as the program wrote (review of
    /// 2026-12-04, second round, finding 8). The listing ends with the
    /// file's next step that is done.
    ///
    /// Not counted: a change found after the engine's step for the
    /// last one was not taken by the outside (`held_up_outside`; the
    /// caller asks). The listing says "still being written", which must be
    /// true of the file: a file saved a few times while Hearth could
    /// not be reached was listed so, though each save was an ordinary
    /// edit waiting for the network (the third review's note N3; the
    /// lead's ruling of 2026-12-05).
    ///
    /// The test kit writes only between two steps of the engine, so
    /// there the count is what lists such a file. On a real disk a
    /// write during the read of the file is the other way to the same
    /// listing (`retry_hash`).
    fn changed_again(&mut self, n: NodeId) -> bool {
        let count = self.changed_again.entry(n).or_insert(0);
        *count = count.saturating_add(1);
        *count >= self.cfg.hash_attempts
    }

    /// Records that `n` is listed `name_clash` against `holder`, in
    /// `blocked_on` and `listed_for` (given as the two maps: the plan
    /// pass holds the store while it calls this).
    fn list_against(
        blocked_on: &mut BTreeMap<NodeId, NodeId>,
        listed_for: &mut BTreeMap<NodeId, BTreeSet<NodeId>>,
        n: NodeId,
        holder: NodeId,
    ) {
        // Untested branch (mutant RC28): every node listed here was
        // unlisted earlier in the same pass (`plan_pass`, before each
        // plan), except a node decided in the pass's count ahead, which is
        // planned for the count alone; no scene and no property case has a
        // node listed against one holder and then, in a count ahead, against
        // another (a probe over the core suite never met an old holder
        // here: f3-rc28-probe-core.log). Kept so that a node's records
        // never name two holders.
        Self::unlist(blocked_on, listed_for, n);
        blocked_on.insert(n, holder);
        listed_for.entry(holder).or_default().insert(n);
    }

    /// Records that `waiter` waits on a way of waits through `way`: a
    /// change of any node of it wakes `waiter` (`Engine::commit`).
    fn watch(
        watching: &mut BTreeMap<NodeId, Vec<NodeId>>,
        watched_by: &mut BTreeMap<NodeId, BTreeSet<NodeId>>,
        waiter: NodeId,
        way: Vec<NodeId>,
    ) {
        Self::unwatch(watching, watched_by, waiter);
        for n in &way {
            watched_by.entry(*n).or_default().insert(waiter);
        }
        watching.insert(waiter, way);
    }

    /// Ends the record of the way `waiter` watches, if any.
    fn unwatch(
        watching: &mut BTreeMap<NodeId, Vec<NodeId>>,
        watched_by: &mut BTreeMap<NodeId, BTreeSet<NodeId>>,
        waiter: NodeId,
    ) {
        for n in watching.remove(&waiter).unwrap_or_default() {
            if let Some(set) = watched_by.get_mut(&n) {
                set.remove(&waiter);
                if set.is_empty() {
                    watched_by.remove(&n);
                }
            }
        }
    }

    /// Ends the record of the holder `n` is listed against, if any.
    fn unlist(
        blocked_on: &mut BTreeMap<NodeId, NodeId>,
        listed_for: &mut BTreeMap<NodeId, BTreeSet<NodeId>>,
        n: NodeId,
    ) {
        if let Some(holder) = blocked_on.remove(&n)
            && let Some(set) = listed_for.get_mut(&holder)
        {
            set.remove(&n);
            if set.is_empty() {
                listed_for.remove(&holder);
            }
        }
    }

    /// Whether a node is a mount's root, and if so whether that mount
    /// has left (`mount_roots`).
    fn mount_root(&self, n: NodeId) -> EngineResult<Option<bool>> {
        let mut roots = self.mount_roots.borrow_mut();
        if roots.is_none() {
            *roots = Some(
                self.store
                    .mounts()?
                    .into_iter()
                    .map(|m| (m.root_node, m.has_left()))
                    .collect(),
            );
        }
        Ok(roots.as_ref().and_then(|r| r.get(&n).copied()))
    }

    /// Whether a file is counted as one that keeps changing.
    fn keeps_changing(&self, n: NodeId) -> bool {
        self.changed_again
            .get(&n)
            .is_some_and(|c| *c >= self.cfg.hash_attempts)
    }

    /// The listing of a file that keeps changing.
    fn still_changing(&mut self, n: NodeId, now: i64) -> EngineResult<Write> {
        self.problem_write(
            Subject::Node(n),
            ProblemKind::StillChanging,
            "still being written: not uploaded until it settles".into(),
            now,
        )
    }

    fn clear_problem(&mut self, n: NodeId, batch: &mut Batch) {
        if self.with_problem.remove(&n) {
            batch.push(Write::DelProblem(Subject::Node(n)));
        }
    }

    /// Every node below a folder by any picture (for selective sync).
    fn subtree(&self, folder: NodeId) -> EngineResult<Vec<NodeId>> {
        let mut out = Vec::new();
        let mut stack = vec![folder];
        let mut seen = BTreeSet::new();
        while let Some(n) = stack.pop() {
            if !seen.insert(n) {
                continue;
            }
            if n != folder {
                out.push(n);
            }
            stack.extend(self.store.local_children(n)?);
            if let Some(r) = self.store.node(n)?.and_then(|r| r.remote) {
                stack.extend(self.store.remote_children(&r.id)?);
            }
        }
        Ok(out)
    }

    /// The earliest timer still ahead. A step that answers `Idle` has done
    /// everything that was due, so a time not after `now` is a timer with
    /// nothing left behind it (a backoff whose request is no longer
    /// wanted): naming it would have the host step again for nothing.
    fn next_wake(&self, now: i64) -> EngineResult<Option<i64>> {
        let mut t: Option<i64> = None;
        let mut take = |v: Option<i64>| {
            if let Some(v) = v.filter(|v| *v > now) {
                t = Some(t.map_or(v, |x| x.min(v)));
            }
        };
        take(self.next_rescan_ns);
        take(self.next_problem_retry_ns);
        take(self.next_slow_retry_ns);
        take(self.next_space_check_ns);
        take(self.next_missing_confirm_ns());
        take(self.remote_retry_at);
        take(self.lock_ends.values().min().copied());
        if self.orphan_temps_pending {
            take(self.orphan_retry_ns);
        }
        // The journal by its indexes: its earliest retry, and the retry of
        // each hash mismatch whose download or upload waits to be tried
        // again (`Planned`); no whole read of the journal.
        if self.store.op_count()? > 0 || self.wants_feed()? {
            // A mount held back matters only while something waits for it.
            for h in self.mount_holds.values() {
                take(Some(h.until_ns));
            }
        }
        take(self.store.earliest_retry_after(now)?);
        for (n, m) in &self.mismatches {
            if self
                .store
                .ops_of_node(*n)?
                .iter()
                .any(|o| o.state == OpState::Planned)
            {
                take(Some(m.retry_at_ns));
            }
        }
        Ok(t)
    }

    /// Timers that came due put their work in the queues.
    fn fire_timers(&mut self, now: i64, env: &mut Env<'_>) -> EngineResult<()> {
        if self.next_rescan_ns.is_some_and(|t| t <= now) {
            self.next_rescan_ns = Some(now + secs(self.cfg.rescan_interval_s));
            self.queue_full_scan();
        }
        // R46: the items whose lock was to end by now are tried once more.
        let ended: Vec<NodeId> = self
            .lock_ends
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(n, _)| *n)
            .collect();
        if !ended.is_empty() {
            let mut b = Vec::new();
            for n in ended {
                self.lock_ends.remove(&n);
                self.lock_ended.insert(n);
                if self.store.node(n)?.is_some() {
                    b.push(Write::MarkDirty(n));
                }
            }
            self.commit(b)?;
        }
        let tick = self.next_problem_retry_ns.is_some_and(|t| t <= now);
        let item_due = self.next_slow_retry_ns.is_some_and(|t| t <= now);
        if tick {
            self.next_problem_retry_ns = Some(now + secs(self.cfg.problem_retry_s));
            // The mass-change counts' quiet periods are read and stored
            // (R1), so a reboot loses at most one period of quiet time.
            self.read_quiet_periods(env)?;
            // The slow timer tries again what waits for a lock or a full
            // quota, and nothing else (R25): also an upload for owners
            // whose quota was full (14.2: "until the quota or the usage
            // changes", which only a write's answer tells). A download or a
            // removal the disk refused is woken only after a look at its
            // place on the disk alone finds it open (E39, E47).
            self.quota_full.clear();
            self.read_unread_again();
        }
        if tick || item_due {
            let b = self.slow_retries_due(now, tick)?;
            self.commit(b)?;
        }
        if tick {
            self.wake_denied_writes(env)?;
        }
        Ok(())
    }

    /// The dirty marks of the slow timer (R25, R46): at its tick, every
    /// listed item it tries again; an item listed for a lock, a full quota
    /// or a scan only once a whole period has passed since its last
    /// refusal ("each listed item at most once per period of the slow
    /// timer", counting the write that was refused), the others' due time
    /// kept in `next_slow_retry_ns`. Between ticks (`tick` false), only
    /// those that came due. A listing written later than `now` (by an
    /// earlier run, whose timeline began at a wall clock since set back)
    /// is due: an early retry costs one request, a late one leaves the
    /// item waiting.
    fn slow_retries_due(&mut self, now: i64, tick: bool) -> EngineResult<Batch> {
        let period = secs(self.cfg.problem_retry_s);
        let mut next: Option<i64> = None;
        let mut b = Vec::new();
        for p in self.store.problems()? {
            let Subject::Node(n) = p.subject else {
                continue;
            };
            if !p.kind.retried_by_slow_timer() || self.store.node(n)?.is_none() {
                continue;
            }
            if p.kind.waits_for_the_slow_retry() {
                let due = p.last_ns.saturating_add(period);
                if due > now && p.last_ns <= now {
                    next = Some(next.map_or(due, |x| x.min(due)));
                    continue;
                }
            } else if !tick {
                continue;
            }
            b.push(Write::MarkDirty(n));
        }
        self.next_slow_retry_ns = next;
        Ok(b)
    }
}

impl<S: Store> Engine<S> {
    /// Acts on a reported network change (R25): every operation that
    /// backs off is tried at this step. A clock set back needs nothing
    /// here: every timer is on the timeline, which no setting of the clock
    /// moves (`timeline`, E65).
    fn retry_ops_now_if_asked(&mut self, now: i64) -> EngineResult<()> {
        if !self.retry_ops_now {
            return Ok(());
        }
        self.retry_ops_now = false;
        let mut b = Vec::new();
        for mut op in self.store.ops()? {
            if op.next_try_ns.is_some_and(|t| t > now) {
                op.next_try_ns = None;
                b.push(Write::PutOp(op));
            }
        }
        self.commit(b)
    }
}

impl<S: Store> Engine<S> {
    /// The nodes a batch places on the disk (`Engine::commit`): those whose
    /// local picture it writes, except a picture that changes nothing but
    /// the node of the folder above it. That is a merge of that folder
    /// with Hearth's folder of its name (3.5, creations; R44), bookkeeping
    /// that sees nothing on the disk: a child the reads hold as missing
    /// stays missing. Taken as seen, a folder the person had moved and
    /// then deleted stopped being missing when a restore's resync merged
    /// the folder it had been in, and was made on Hearth at its new place
    /// (E71, I8).
    fn placed_nodes(&self, batch: &Batch) -> EngineResult<Vec<NodeId>> {
        let mut placed = Vec::new();
        // Only a missing node's sighting matters, so only a missing node's
        // picture is read (none on a first sync: review 2026-12-04, note 5,
        // a store read for every local picture written).
        for w in batch {
            let Write::PutLocal(l) = w else {
                continue;
            };
            if !self.missing.contains_key(&l.node) {
                continue;
            }
            let reparented_only =
                self.store
                    .node(l.node)?
                    .and_then(|r| r.local)
                    .is_some_and(|old| {
                        old.parent != l.parent
                            && LocalRow {
                                parent: l.parent,
                                ..old
                            } == *l
                    });
            if !reparented_only {
                placed.push(l.node);
            }
        }
        Ok(placed)
    }
}

/// Seconds to nanoseconds, saturating.
fn secs(s: u64) -> i64 {
    i64::try_from(s.saturating_mul(1_000_000_000)).unwrap_or(i64::MAX)
}

/// One pending change of one node that Hearth refused for rights: the
/// kind of step and where it was to put the node. The notes of such a
/// refusal (`Engine::refused_against_held_rights`, `Engine::refused_moves`)
/// speak for this change only, and end with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RefusedChange {
    /// The kind of the refused step.
    pub(super) kind: OpKind,
    /// The folder it was to put the node in, for a step that places it.
    pub(super) target_parent: Option<NodeId>,
    /// The name it was to give the node, for a step that places it.
    pub(super) target_name: Option<String>,
}

impl RefusedChange {
    /// The change an operation carries out.
    pub(super) fn of(op: &OpRow) -> RefusedChange {
        RefusedChange {
            kind: op.kind,
            target_parent: op.target_parent,
            target_name: op.target_name.clone(),
        }
    }

    /// Whether node `n`'s planned step is this same change. A circle
    /// (R53) is noted on each member with the place it gives that member
    /// (`RefusedChange::circle`): the member the circle is journaled on may
    /// change when it is planned again, so the circle planned is the same
    /// one where it gives `n` the same place. Noted by the kind alone, a
    /// circle the person changed after a first refusal (made a circle of
    /// three) was taken for the same one and undone at its own first
    /// refusal, with no read of the mounts (the seventh review, F5).
    pub(super) fn is(&self, n: NodeId, op: &crate::plan::PlannedOp) -> bool {
        if self.kind != op.kind {
            return false;
        }
        if self.kind == OpKind::SwapRemote {
            // (Untested branch, mutant C2 of the eighth review: `m.node ==
            // n` dropped, a note outlives a circle that sends another
            // member to the noted place. Reached by
            // `rc12_rulings::n5_a_circle_planned_otherwise_in_between_has_its_own_first_try_again`
            // (f9-tr2-c2.log: the note kept where the head drops it), and
            // without effect there: the first refusal reads its notes
            // member by member, each against the place this circle gives
            // it (exec/swap.rs), and the circle planned anew matched for
            // not every member though all three were noted, so it had its
            // first try either way. A kept note tells only where the very
            // same circle is refused again before any of it is done; no
            // scene was found that plans it so.)
            return op.swap.iter().any(|m| {
                m.node == n
                    && m.to_parent == self.target_parent
                    && self.target_name.as_deref() == Some(m.to_name.as_str())
            });
        }
        self.target_parent == op.target_parent && self.target_name == op.target_name
    }

    /// The note of a circle's refusal for one member: the place the circle
    /// gives it.
    pub(super) fn circle(m: &crate::tree::SwapMemberRow) -> RefusedChange {
        RefusedChange {
            kind: OpKind::SwapRemote,
            target_parent: m.to_parent,
            target_name: Some(m.to_name.clone()),
        }
    }

    /// Notes `op`'s change in `notes`; true when it is a first note for
    /// that node and change (none was there, or one of another change,
    /// which this one replaces).
    pub(super) fn note_first(notes: &mut BTreeMap<NodeId, RefusedChange>, op: &OpRow) -> bool {
        let change = RefusedChange::of(op);
        let first = notes.get(&op.node) != Some(&change);
        notes.insert(op.node, change);
        first
    }
}

/// The nodes a batch lists (any kind), and of them those the batch also
/// takes off the dirty set (`Engine::commit`: neither wakes itself by its
/// own listing).
fn listed_in(batch: &Batch) -> (BTreeSet<NodeId>, BTreeSet<NodeId>) {
    let cleaned: BTreeSet<NodeId> = batch
        .iter()
        .filter_map(|w| match w {
            Write::ClearDirty(n) => Some(*n),
            _ => None,
        })
        .collect();
    let listed: BTreeSet<NodeId> = batch
        .iter()
        .filter_map(|w| match w {
            Write::PutProblem(p) => p.subject.node(),
            _ => None,
        })
        .collect();
    let clean = listed.intersection(&cleaned).copied().collect();
    (listed, clean)
}

#[cfg(test)]
mod tests {
    use super::Engine;
    use crate::ids::{MountId, NodeId};
    use crate::memstore::MemStore;
    use crate::names::VolumeRules;
    use crate::store::{Store, WAIT_ANY, Write};
    use crate::testkit::World;
    use crate::tree::{ProblemKind, ProblemRow, Subject};

    fn listing(n: NodeId, kind: ProblemKind) -> Write {
        Write::PutProblem(ProblemRow {
            subject: Subject::Node(n),
            kind,
            reason: "a reason".into(),
            first_ns: 1,
            last_ns: 1,
            count: 1,
        })
    }

    fn dirty(e: &Engine<MemStore>, n: NodeId) -> bool {
        e.store()
            .dirty(None, usize::MAX)
            .expect("readable")
            .contains(&n)
    }

    /// Which listings wake the nodes that wait for any operation (the
    /// twelfth review's F5, the thirteenth's L3): a new listing of another
    /// node does; the same problem listed again does not (a planner's note
    /// is written at every plan of its node, and two such nodes would wake
    /// each other for ever); a `Stuck` listing does not; and a node is
    /// never woken by its own listing.
    #[test]
    fn a_listing_wakes_those_waiting_for_any_operation_only_when_new() {
        let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::WINDOWS))
            .expect("valid settings");
        let (x, w) = (NodeId(10), NodeId(11));
        let mount = MountId("home".into());
        let wait = |e: &mut Engine<MemStore>| {
            e.commit(vec![Write::ClearDirty(w), Write::Wait(w, WAIT_ANY)])
                .expect("committed");
            assert!(!dirty(e, w));
        };
        e.commit(vec![
            Write::PutNode(x, mount.clone()),
            Write::PutNode(w, mount),
        ])
        .expect("committed");
        wait(&mut e);
        e.commit(vec![listing(x, ProblemKind::NameNotHoldable)])
            .expect("committed");
        assert!(dirty(&e, w), "a new listing wakes it");
        wait(&mut e);
        e.commit(vec![listing(x, ProblemKind::NameNotHoldable)])
            .expect("committed");
        assert!(!dirty(&e, w), "the same problem listed again does not");
        e.commit(vec![listing(x, ProblemKind::Stuck)])
            .expect("committed");
        assert!(!dirty(&e, w), "a `Stuck` listing does not");
        e.commit(vec![listing(w, ProblemKind::NameNotHoldable)])
            .expect("committed");
        assert!(!dirty(&e, w), "nor its own listing");
    }

    /// A node that waits behind a listed item is woken by a change of any
    /// node on its way (the thirteenth review's F2), and no longer once
    /// its way is dropped.
    #[test]
    fn a_wait_behind_a_listing_is_woken_by_its_way() {
        let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::LINUX))
            .expect("valid settings");
        let (listed, on_way, w) = (NodeId(10), NodeId(11), NodeId(12));
        let mount = MountId("home".into());
        e.commit(vec![
            Write::PutNode(listed, mount.clone()),
            Write::PutNode(on_way, mount.clone()),
            Write::PutNode(w, mount),
            listing(listed, ProblemKind::NameRefused),
        ])
        .expect("committed");
        e.commit(vec![Write::ClearDirty(on_way), Write::Wait(w, listed)])
            .expect("committed");
        Engine::<MemStore>::watch(&mut e.watching, &mut e.watched_by, w, vec![on_way]);
        assert!(!dirty(&e, w));
        e.commit(vec![Write::MarkDirty(on_way)]).expect("committed");
        assert!(dirty(&e, w), "a change on its way wakes it");
        e.commit(vec![Write::ClearDirty(on_way), Write::Wait(w, listed)])
            .expect("committed");
        Engine::<MemStore>::unwatch(&mut e.watching, &mut e.watched_by, w);
        e.commit(vec![Write::MarkDirty(on_way)]).expect("committed");
        assert!(!dirty(&e, w), "its way dropped, that change does not");
    }
}
