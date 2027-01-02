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
//!    done (contract 6.6 rule 7): a pass over dirty nodes (3.5). While
//!    more is to be done than the journal takes, it is first worked off
//!    to three quarters (E136).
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
mod late_writes;
mod memory;
mod moved;
mod noting;
mod overlay;
mod own_echoes;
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
    /// The hints come from a real disk's watcher, which can be late, or
    /// miss a folder without knowing it: silence about a folder proves
    /// nothing. From now on, for as long as this engine runs, nothing
    /// missing is confirmed gone by the quiet rule; only a full scan begun
    /// after it went missing does that (`Engine::settle_missing`). A host
    /// tells it to every engine it starts, before anything else.
    OnlyAFullScanConfirms,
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
    /// Block transfer of this operation (contract 21, `exec::blocks`):
    /// the cut, the manifest and what is still to move. Kept in memory
    /// only: after a restart the file is cut again and Hearth's status
    /// says what it still needs (21.7).
    blocks: Option<Box<exec::blocks::BlockRun>>,
    /// Block transfer was given up for this operation in this run (21.5:
    /// `blocks_unsupported`, `manifest_invalid`, `blocks_missing` twice,
    /// a manifest that fails its check): the file goes whole.
    whole: bool,
    /// For a download of a new file: where its landing stands in this
    /// run (`exec::Landing`), from the look at its name to the record of
    /// the file in place. None otherwise, and after a restart, when the
    /// file ids say what happened (`download_in_window`).
    landing: Option<exec::Landing>,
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
    /// until`), with that end on the clock: `problem_write` keeps it in the
    /// listing's time, so that the item is tried then (R46: "once more at a
    /// lock's until").
    lock_ends: BTreeMap<NodeId, i64>,
    /// The listed items tried lately, by kind of problem (`whose_turn`).
    turns: BTreeMap<ProblemKind, Turns>,
    /// 404s for held entries that the feed has not explained yet (R22).
    unexplained: Vec<Unexplained>,
    // The disk's side.
    scan_queue: BTreeMap<NodeId, bool>,
    full_scan_wanted: bool,
    /// Whether only a full scan confirms a missing item gone
    /// (`Event::OnlyAFullScanConfirms`).
    only_scans_confirm: bool,
    /// Whether the full scan queued or under way was asked for to confirm
    /// what is missing.
    confirming_scan: bool,
    /// Before this, no other full scan is begun to confirm what is missing
    /// (`Config::confirm_scan_gap_s` after the last such scan's end, or
    /// four times what that scan took, whichever is longer).
    next_confirm_scan_ns: Option<i64>,
    /// How long the reads of the last full scan took, together.
    full_scan_took_ns: i64,
    /// While a scan made to confirm what is missing runs, whether the next
    /// step is a transfer's: the two take turns, so that transfers do not
    /// stand still for a whole walk. No other operation runs then
    /// (`choose_transfer`).
    operations_turn: bool,
    /// Nor before this time, so that the walk has as long as they had.
    operations_after_ns: i64,
    /// Items a read found gone from their folder, not yet confirmed gone
    /// (`scan::Missing` says when they are).
    missing: BTreeMap<NodeId, scan::Missing>,
    /// Nothing is to be done about them until then; none after anything
    /// that may change that (`scan::settle_missing`).
    missing_rest: Option<scan::MissingRest>,
    /// Before this, the places where nothing syncs are not looked through
    /// again for missing items (`scan::hold_unplaced`).
    next_unplaced_look_ns: Option<i64>,
    /// Folders under one of the engine's moving names: a read skips them,
    /// and what is missing is looked for in them (`scan`).
    parked: BTreeSet<NodeId>,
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
    /// How many times in a row a write of an item was turned back because
    /// the folder at its mount's place is not the mount's own
    /// (`Engine::not_the_mounts_folder`). In memory, as `in_use` is.
    not_own_in_a_row: BTreeMap<NodeId, u32>,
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
    /// How often in a row Hearth refused a node's requests so, and when one
    /// listed for it is tried again (`exec::InARow`). In memory.
    refused_in_a_row: BTreeMap<NodeId, exec::InARow>,
    /// `MetaKey::RefusedEntries` as the store holds it (or will, once the
    /// batches applied are durable).
    refused_stored: String,
    /// Ignored items found on disk, per folder, for the client's count
    /// (R16; they are not problems).
    ignored: BTreeMap<NodeId, u64>,
    /// The names of the items the ignore rules leave out, and of links,
    /// special files and placeholders, per folder, by
    /// their key under the volume's rules. An ignored item holds its name
    /// on the disk like any other (R42: "ignored or not"), so the planner
    /// reads these where it asks whether a name is free. In memory: a
    /// start reads every folder before anything there is placed, and a
    /// placement that meets one unknown fails `Exists` and reads again.
    ignored_names: BTreeMap<NodeId, BTreeMap<crate::names::NameKey, String>>,
    // Planning and operations.
    /// Nodes listed as a name clash, each with the node that holds the
    /// name, as the last plan of each found it: the planner reads it to
    /// tell a listing that only waits for another's name from one with a
    /// reason of its own (`Planner::cannot_sync`). Rebuilt at a start,
    /// when every listed node is planned again (`clash_not_decided` until
    /// then).
    blocked_on: BTreeMap<NodeId, NodeId>,
    /// The nodes whose present listing is the planner's own answer for the
    /// node (a listing or a note of a planning pass, or `Stuck`), not the
    /// outcome of a step that Hearth or the disk refused. For such a node
    /// a plan that would act says the listing's reason is over; a node
    /// listed by an outcome is planned to act for as long as it is listed
    /// (`decided_otherwise_at_rest`). Kept by `problem_write` (an outcome's
    /// listing takes the node out), `write_listings` and `list_stuck` (put
    /// in) and `clear_problem`. In memory: a start plans every listed node
    /// again but those that wait for the slow retry, which an outcome
    /// listed.
    plan_listed: BTreeSet<NodeId>,
    /// Whether every waiting and every listed item was decided again since
    /// the engine last did any work, and none came out otherwise than the
    /// store records it (`plan_pass`, `decided_otherwise_at_rest`): only
    /// then does the engine rest. Any step that works ends it.
    rest_checked: bool,
    /// Where the next planning pass begins: the node whose decision ended
    /// the last one with a record (`plan_pass`).
    plan_from: Option<NodeId>,
    /// Whether the last planning pass was cut at the journal's budget.
    plan_was_cut: bool,
    /// See `Engine::nodes_planned`.
    nodes_planned: u64,
    /// The items the rest check woke since the engine last rested or did
    /// work other than planning: each is woken once in that time, so a
    /// check and a pass that disagree about an item cannot keep the engine
    /// from resting (`plan_pass`). Emptied at every rest and by any other
    /// work (`worked_otherwise`).
    rest_woken: BTreeSet<NodeId>,
    /// The items woken because a listing they waited behind ended, since
    /// the engine last rested or did work other than planning: once each,
    /// for the same reason (`wakes_of_ended_listings`).
    end_woken: BTreeSet<NodeId>,
    /// The listed items planned since the engine last rested or did work
    /// other than planning: their listings are of now, though the items may
    /// be dirty again (`Planner::to_be_decided_again`).
    decided_again: BTreeSet<NodeId>,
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
    /// A first refusal the rights held do explain is noted here too: they
    /// came after the write was planned, and it is planned again on them
    /// with no request (E143).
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
    /// The transfers the step under way advances together, their asks of
    /// the outside and the answers (`exec::group`). Empty between steps.
    group: exec::group::Group,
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
    /// Operations tried before for which the feed has been read since, so
    /// that what they made on Hearth is known; until one is sent again and
    /// loses its answer again (`exec::possibly_made`, E117). In memory:
    /// after a restart the feed is read again.
    settled_ops: BTreeSet<OpId>,
    /// The uploads whose answer was lost and which Hearth may still carry out
    /// (`late_writes`, E153). In memory: a start begins anew.
    unanswered: BTreeMap<OpId, late_writes::Unanswered>,
    /// Where batches brought something of Hearth's since the last step, while
    /// there is such an upload (`wake_late_writes`).
    late_shown: BTreeSet<late_writes::Place>,
    /// The mass-removal question standing, with the removals it showed,
    /// until the person answers it (`approve_mass_change`,
    /// `keep_mass_change`) or its mount's past is void.
    mass_shown: Option<plan_pass::MassQuestion>,
    /// The removals the person let go on, each node with the kind of its
    /// operation: the next passes journal them without asking again. Each
    /// ends with its removal done, with a plan that decides otherwise,
    /// when the engine rests, and with its node or its mount's past. In
    /// memory: after a start the question is asked again.
    mass_agreed: BTreeMap<NodeId, OpKind>,
    /// The person let a mass removal go on in this run: the rest of the
    /// run's removals, however the passes cut them, are carried by that
    /// one answer, and no second question is asked until the engine rests
    /// (as Nextcloud's client asks once per sync run). Ends at rest, with
    /// "keep", and with a mount's past (`void_mass_question`).
    mass_run_let_go: bool,
    /// The files the planning passes journalled for removal since the
    /// engine last rested or the person last answered a mass-removal
    /// question, those an answer let go on left out: the run's part of
    /// the count the next pass judges (`plan_pass`, `mass_removal`). By
    /// node, so a file whose removal is planned again and again (a
    /// refusal, a step turned back) is one file of the run, not one per
    /// plan (E31's rule, kept: counted per plan, one file sent round a
    /// hundred times asked about "a hundred removed"). A node that left
    /// the store stays counted: it was removed. In memory: a start counts
    /// from nothing.
    run_removals: BTreeSet<NodeId>,
    /// The person answered a mass-removal question: every mount's feed is
    /// read to its end before the next plan (`run`), so that news since
    /// the question, a restore above all, is known before anything is
    /// removed (the simulator's seed 23863).
    mass_answered: bool,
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
    /// When the mounts are read again because one is back whose old folder
    /// could not be set aside (`set_old_copy_aside`). In memory: a start
    /// reads the mounts anyway.
    old_copy_retry_ns: Option<i64>,
    /// By the folder: when it is tried again, and why it stays.
    old_copy_tries: BTreeMap<NodeId, remote_sync::OldCopyTry>,
    /// When the old copies just set aside are flushed and looked through
    /// (`look_in_old_copies`); none when nothing of that is left to do. In
    /// memory: a start sets it from their listings.
    old_copy_look_ns: Option<i64>,
    /// Those of them, by where they are kept, whose rename a power cut may
    /// still undo: nothing else is done before it is flushed. In memory: a
    /// start takes every one still to be looked through for such a one.
    old_copies_unflushed: BTreeSet<crate::names::LocalPath>,
    /// The clock every timer above is read on (`timeline`).
    timeline: timeline::Timeline,
    /// A network change was reported: operations that back off are tried
    /// at the next step.
    retry_ops_now: bool,
    /// Operations whose latest failure was a lost answer (no answer from
    /// Hearth, a cut line). When Hearth answers the engine's own reads
    /// again after they too had failed, these are tried at the next step
    /// instead of at the end of their backoff (`retry_lost_now`); ones
    /// Hearth itself told to wait are not among them. In memory: after a
    /// start every operation is tried at once anyway.
    lost_ops: BTreeSet<OpId>,
    /// Hearth answered again after an outage: `lost_ops` go at the next
    /// step.
    retry_lost_now: bool,
}

impl<S: Store> Engine<S> {
    /// An engine for one sync root over its store. Nothing is read or
    /// written until the first `step`.
    ///
    /// # Errors
    ///
    /// `Config` when the settings are refused (`Config::validate`).
    #[allow(clippy::too_many_lines)]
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
            turns: BTreeMap::new(),
            unexplained: Vec::new(),
            scan_queue: BTreeMap::new(),
            full_scan_wanted: false,
            only_scans_confirm: false,
            confirming_scan: false,
            next_confirm_scan_ns: None,
            full_scan_took_ns: 0,
            operations_turn: false,
            operations_after_ns: 0,
            missing: BTreeMap::new(),
            missing_rest: None,
            next_unplaced_look_ns: None,
            parked: BTreeSet::new(),
            full_scans_begun: 0,
            full_scan_running: None,
            full_scans_done: 0,
            old_places: Vec::new(),
            hash_queue: BTreeSet::new(),
            unread: BTreeMap::new(),
            refused_reads: BTreeSet::new(),
            in_use: BTreeMap::new(),
            not_own_in_a_row: BTreeMap::new(),
            hash_tries: BTreeMap::new(),
            changed_again: BTreeMap::new(),
            held_up_outside: BTreeSet::new(),
            creations_moved: BTreeSet::new(),
            absent_roots: BTreeSet::new(),
            mismatches: BTreeMap::new(),
            refused: BTreeMap::new(),
            refused_in_a_row: BTreeMap::new(),
            refused_stored: String::new(),
            ignored: BTreeMap::new(),
            ignored_names: BTreeMap::new(),
            durability: durable::Durability::at_start(),
            blocked_on: BTreeMap::new(),
            plan_listed: BTreeSet::new(),
            rest_checked: false,
            plan_from: None,
            plan_was_cut: false,
            nodes_planned: 0,
            rest_woken: BTreeSet::new(),
            end_woken: BTreeSet::new(),
            decided_again: BTreeSet::new(),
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
            group: exec::group::Group::default(),
            swap_refused: BTreeSet::new(),
            swap_refusal: BTreeMap::new(),
            after_abort: BTreeMap::new(),
            awaiting_echo: BTreeMap::new(),
            settled_ops: BTreeSet::new(),
            unanswered: BTreeMap::new(),
            late_shown: BTreeSet::new(),
            mass_shown: None,
            mass_agreed: BTreeMap::new(),
            mass_answered: false,
            run_removals: BTreeSet::new(),
            mass_run_let_go: false,
            next_rescan_ns: None,
            next_problem_retry_ns: None,
            next_slow_retry_ns: None,
            next_space_check_ns: None,
            old_copy_retry_ns: None,
            old_copy_tries: BTreeMap::new(),
            old_copy_look_ns: None,
            old_copies_unflushed: BTreeSet::new(),
            timeline: timeline::Timeline::default(),
            retry_ops_now: false,
            lost_ops: BTreeSet::new(),
            retry_lost_now: false,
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

    /// How many nodes the planner was asked about since the engine was made:
    /// for a host's trace, and for the tests that a large pile of changes
    /// is not planned over and over (E136).
    pub fn nodes_planned(&self) -> u64 {
        self.nodes_planned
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
            Event::OnlyAFullScanConfirms => {
                self.only_scans_confirm = true;
                self.missing_rest = None;
            }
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
        self.retry_lost_ops_if_asked(self.timeline.now(env.clock))?;
        self.wake_late_writes()?;
        let worked = match self.stage {
            Stage::Root => self.start_root(env)?,
            Stage::Recover => self.start_recover(env)?,
            Stage::Window => self.start_window(env)?,
            Stage::Hello => self.start_hello(env)?,
            Stage::Running => self.run(env)?,
        };
        if worked {
            self.rest_checked = false;
        }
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
    /// What `run` answers for work other than a planning pass: the
    /// engine moved on, so an item the rest check woke may be woken again
    /// at the next rest (`rest_woken`; the review of the simplification,
    /// note 4). Always true.
    fn worked_otherwise(&mut self) -> bool {
        self.rest_woken.clear();
        self.end_woken.clear();
        self.decided_again.clear();
        true
    }

    fn run(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let now = self.timeline.now(env.clock);
        // R24 (b): a replaced file waiting for its check is examined before
        // any other work, a request included. One whose step the disk
        // refused waits for its retry, and so does everything else: no
        // request, scan or other operation comes before its check.
        match self.window(now)? {
            startup::Window::Due(op) => {
                self.run_op(env, op)?;
                return Ok(self.worked_otherwise());
            }
            startup::Window::Waiting => return Ok(false),
            startup::Window::Clear => {}
        }
        // An old copy just set aside: its rename made durable first, then
        // what went along with it let go of.
        if self.old_copy_look_ns.is_some_and(|t| t <= now) {
            if self.flush_old_copies(env)? {
                self.look_in_old_copies(env)?;
            }
            return Ok(self.worked_otherwise());
        }
        if !self.old_copies_unflushed.is_empty() {
            return Ok(false);
        }
        // The person's answer to a mass-removal question: Hearth is read
        // again before anything is planned on it (`read_before_the_answer`).
        if self.mass_answered {
            self.mass_answered = false;
            self.read_before_the_answer()?;
            return Ok(self.worked_otherwise());
        }
        self.fire_timers(now, env)?;
        if self.next_space_check_ns.is_some_and(|t| t <= now) {
            self.check_space(env, now)?;
        }
        let remote_ready = self.remote_retry_at.is_none_or(|t| t <= now);
        if remote_ready && self.remote_work(env)? {
            return Ok(self.worked_otherwise());
        }
        if self.resolve_departed()? {
            return Ok(self.worked_otherwise());
        }
        if self.orphan_temps_pending
            && self.root.is_some()
            && self.orphan_retry_ns.is_none_or(|t| t <= now)
        {
            self.adopt_orphan_temps(env)?;
            return Ok(self.worked_otherwise());
        }
        if self.confirming_scan {
            // The files' transfers alone (`choose_transfer` says why).
            // Half the time each, and one step of the walk at least
            // between two operations: a slow line makes the walk twice as
            // long at most.
            let turn = self.operations_turn && now >= self.operations_after_ns;
            self.operations_turn = !turn;
            if turn {
                let stepped = self.transfer_work(env, now)?;
                let took = self.timeline.now(env.clock).saturating_sub(now).max(0);
                // With no transfer among them, the look for one went over
                // every operation that can run, thousands at times: then
                // it has a twentieth of the time, not half.
                let share = if stepped { 2 } else { 20 };
                self.operations_after_ns = now.saturating_add(took.saturating_mul(share));
                if stepped {
                    return Ok(self.worked_otherwise());
                }
            }
        }
        if self.root.is_some() && self.scan_work(env)? {
            return Ok(self.worked_otherwise());
        }
        if self.root.is_some() && !self.stray_moving.is_empty() {
            self.recover_stray_moving(env)?;
            return Ok(self.worked_otherwise());
        }
        // With more to do than the journal takes, it is worked off to three
        // quarters before it is filled again: a pass after each operation
        // looked at everything left for the one that fits (E136).
        let max = self.cfg.max_ops_in_flight;
        let room = !self.plan_was_cut || self.ops_in_budget()? <= max - max / 4;
        if room && self.ready_to_plan()? && self.plan_pass(env)? {
            return Ok(true);
        }
        if self.pause.is_some() {
            return Ok(false);
        }
        if self.op_work(env, now)? {
            return Ok(self.worked_otherwise());
        }
        // None of them can run now: what else there is to plan is planned.
        Ok(!room && self.ready_to_plan()? && self.plan_pass(env)?)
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

    /// "Go on" for a paused mass removal: the question whose token is
    /// given (from `PauseReason::MassChange`). It lets exactly the removals
    /// that question showed go on; anything else the plan removes later is
    /// counted afresh and asked about once it is over the line
    /// (`plan_pass`).
    ///
    /// The answer may come long after the question, and a paused engine
    /// reads nothing of Hearth meanwhile. So nothing is planned on it
    /// before every mount's feed is read again to its end
    /// (`read_before_the_answer`): a restore found there (410 `epoch`)
    /// voids the answer (`void_mass_question`, R22 part 2).
    pub fn approve_mass_change(&mut self, token: u64) {
        if let Some(question) = self.answered_question(token) {
            self.mass_run_let_go = true;
            // Added to what earlier answers let go, never in place of it:
            // their removals may still be on their way, cut into passes by
            // the journal's budget (the end-to-end run of 2026-12-08: two
            // answers that replaced each other asked for ever).
            self.mass_agreed.extend(question.removals);
        }
    }

    /// "Keep the files" for a paused mass removal (as Nextcloud's "restore
    /// files"): nothing the question showed is removed on either side; the
    /// base of each is dropped, so what one side lost is made there again
    /// from the other (`keep_what_would_be_removed`).
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn keep_mass_change(&mut self, token: u64) -> EngineResult<()> {
        if let Some(question) = self.answered_question(token) {
            self.keep_what_would_be_removed(&question)?;
            self.make_durable()?;
        }
        Ok(())
    }

    /// Takes the standing mass-removal question when `token` is its own:
    /// the pause ends, and Hearth is read before the next plan.
    fn answered_question(&mut self, token: u64) -> Option<plan_pass::MassQuestion> {
        let asked = matches!(&self.pause, Some(PauseReason::MassChange(v)) if v.token == token)
            && self.mass_shown.as_ref().is_some_and(|s| s.token == token);
        if !asked {
            return None;
        }
        self.pause = None;
        self.mass_answered = true;
        self.run_removals.clear();
        self.mass_shown.take()
    }

    /// At the step after the person's answer to a mass-removal question:
    /// every followed mount reads its feed to the end before the next
    /// plan (`ready_to_plan` waits for `caught_up`), so that news since
    /// the question is known before anything is removed (seed 23863).
    fn read_before_the_answer(&mut self) -> EngineResult<()> {
        let mut b = Vec::new();
        for mut m in self.store.mounts()? {
            if m.cursor.is_some() {
                m.caught_up = false;
                self.wake.insert(m.id.clone());
                b.push(Write::PutMount(m));
            }
        }
        self.commit(b)
    }

    /// A mass-removal question, and an answer to one, end with a mount's
    /// past (`resync_after_restore`: its bases are dropped, so nothing
    /// shown or agreed of it still stands; R22 part 2, the lead's ruling
    /// on seed 23863). The count is of the root, so the whole question
    /// ends: the next plan counts afresh and asks again if it must.
    fn void_mass_question(&mut self) {
        self.mass_shown = None;
        self.mass_agreed.clear();
        self.run_removals.clear();
        self.mass_run_let_go = false;
        if matches!(self.pause, Some(PauseReason::MassChange(_))) {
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
    /// side because of it; every mount's folder is made again (E56). Where
    /// the database is itself new, and the folder holds the marker of an
    /// earlier one, the loss is noted here as the start notes it
    /// (`root_is_ours`): it paused for the root before it could, and the
    /// marker written here would hide it, so that a share's folder, the
    /// same as on Hearth, was listed `mount_place_taken` and the share
    /// stopped syncing (E108, seeds 216383 and 215285; Q1). The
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
        let database_lost = self.store.meta(MetaKey::RootMarker)?.is_none()
            && matches!(self.outside(env)?.fs.read_marker(), Ok(Some(_)));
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
                b.push(Write::DelProblem(p.subject));
            }
        }
        for n in self.store.all_nodes()? {
            b.push(Write::DelSynced(n));
            b.push(Write::MarkDirty(n));
        }
        b.push(Write::PutMeta(MetaKey::RootMarker, marker));
        b.push(Write::PutMeta(MetaKey::Volume, volume));
        if database_lost {
            b.push(Write::PutMeta(MetaKey::LostDatabaseMounts, String::new()));
        }
        // The volume's facts of this start are the new root's (a folder
        // moved to another disk, `PauseReason::VolumeChanged`).
        b.push(Write::PutMeta(
            MetaKey::VolumeFacts,
            self.cfg.volume.facts().record(),
        ));
        self.commit_now(b)?;
        // What the scans noted in memory of the old root's disk goes with
        // its pictures; the full scan of `Stage::Root` notes the new one.
        // A mount's folder noted gone (`absent_roots`) was kept back as
        // "missing on disk, nothing is changed" for good: with no base it
        // is a folder of Hearth's to make again, as home's are (E56).
        self.forget(&memory::Void::DiskPast);
        self.pause = None;
        self.stage = Stage::Root;
        Ok(())
    }

    /// Stops syncing a folder (3.13): what is on disk and synced leaves
    /// the device, by the person's choice and the base, with no hash check
    /// first; nothing is deleted on Hearth.
    ///
    /// # Errors
    ///
    /// `Store` when the state database fails; its last committed state stands.
    pub fn unselect(&mut self, folder: NodeId) -> EngineResult<()> {
        // A folder left out that cannot be read holds nothing up any more.
        self.missing_rest = None;
        let mut b = vec![Write::Unselect(folder), Write::MarkDirty(folder)];
        for n in self.subtree(folder)? {
            b.push(Write::MarkDirty(n));
        }
        self.commit_now(b)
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
        self.observed(true)
    }

    /// The observation without the nodes (`nodes` is empty): the phase,
    /// the mounts, the operations, the listings, the recovered items and
    /// a waiting mass change. What a status screen asks for, often: its
    /// cost does not grow with the number of files beyond the listed ones
    /// (phase 2's budget at 200,000 files). Counts of synced items come
    /// from `synced_counts`.
    ///
    /// # Errors
    ///
    /// `Store` when the state database cannot be read.
    pub fn summary(&self) -> EngineResult<Observation> {
        self.observed(false)
    }

    /// How many synced files and synced folders there are (mount roots
    /// among the folders).
    ///
    /// # Errors
    ///
    /// `Store` when the state database cannot be read.
    pub fn synced_counts(&self) -> EngineResult<(u64, u64)> {
        Ok(self.store.synced_counts()?)
    }

    /// `observe` with or without the nodes.
    fn observed(&self, with_nodes: bool) -> EngineResult<Observation> {
        let mut o = crate::observe::observe(
            &self.store,
            self.phase(),
            &self.absent_roots,
            &self.ignore,
            self.ignored.values().sum(),
            &self.mount_holds.keys().cloned().collect(),
            with_nodes,
        )?;
        // An operation's next try is kept on the timeline; a status
        // screen reads a wall moment.
        for op in &mut o.ops {
            op.next_try = op.next_try.map(|t| self.timeline.to_wall(t));
        }
        Ok(o)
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

    /// An item under one of the engine's moving names whose entry leaves
    /// Hearth's picture: its base, which has the moving name too, takes the
    /// name Hearth had it by. Nothing else would know that name when the
    /// item is to have one of its own again (E133,
    /// `Planner::back_to_a_name_of_its_own`).
    fn names_of_items_on_their_way(&self, batch: &mut Batch) -> EngineResult<()> {
        let mut named = Vec::new();
        for w in batch.iter() {
            let Write::DelRemote(n) = w else {
                continue;
            };
            let gone = batch
                .iter()
                .any(|x| matches!(x, Write::DelSynced(m) | Write::DelNode(m) if m == n));
            let Some(rec) = self.store.node(*n)? else {
                continue;
            };
            let (false, Some(r), Some(held)) = (gone, rec.remote, rec.synced) else {
                continue;
            };
            // The batch's own picture of the base, if it writes one (what
            // Hearth put in its trash is noted there).
            let written = batch.iter().rev().find_map(|x| match x {
                Write::PutSynced(s) if s.node == *n => Some(s.clone()),
                _ => None,
            });
            let mut base = written.unwrap_or(held);
            if crate::names::is_moving_name(&base.name) {
                base.name = r.name;
                named.push(Write::PutSynced(base));
            }
        }
        batch.extend(named);
        Ok(())
    }

    /// The listings by path below a folder follow that folder's listing
    /// for the encryption policy (I10: such a folder is listed once, as
    /// the folder; E97, the simulator's seed 90935, where a second
    /// spelling in it stayed listed `name_clash` beside it).
    ///
    /// - A batch that lists a folder `e2ee_required` takes away what is
    ///   listed by path below it: an item there with no node (a second
    ///   spelling, a link, a special file) waits with the folder.
    /// - A batch that ends such a listing has the folder read through
    ///   again, so that what the reads held back meanwhile
    ///   (`scan::below_a_folder_listed_for_the_policy`) is listed.
    ///
    /// Done here, where every batch passes, because a listing is written
    /// and ended in several places and each would have to remember.
    fn path_listings_follow_a_policy_listing(&mut self, batch: &mut Batch) -> EngineResult<()> {
        use crate::tree::{ProblemKind, Subject};
        let mut ended = Vec::new();
        for w in batch.iter() {
            let (node, listed_now) = match w {
                Write::PutProblem(p) => match p.subject {
                    Subject::Node(n) => (n, p.kind == ProblemKind::E2eeRequired),
                    Subject::Path(_) => continue,
                },
                Write::DelProblem(Subject::Node(n)) => (*n, false),
                _ => continue,
            };
            let listed_before = self
                .store
                .problem(&Subject::Node(node))?
                .is_some_and(|p| p.kind == ProblemKind::E2eeRequired);
            if listed_now && !listed_before {
                let Some(folder) = crate::view::local_path(&self.store, node)? else {
                    continue;
                };
                for p in self.store.path_problems()? {
                    if let Subject::Path(at) = &p.subject
                        && at.0.len() > folder.0.len()
                        && at.0.starts_with(&folder.0)
                    {
                        ended.push(Write::DelProblem(p.subject.clone()));
                    }
                }
            } else if listed_before && !listed_now {
                let listed_again = batch.iter().any(|x| {
                    matches!(x, Write::PutProblem(p)
                        if p.subject == Subject::Node(node) && p.kind == ProblemKind::E2eeRequired)
                });
                if !listed_again && self.store.node(node)?.is_some_and(|r| r.local.is_some()) {
                    self.scan_queue.insert(node, true);
                }
            }
        }
        batch.extend(ended);
        Ok(())
    }

    /// The wakes of a batch that ends listings: a node whose listing ends
    /// may move now, so those waiting for it decide again (E130: a hold that
    /// ended by one folder's read woke nobody). Each is woken so once until
    /// the engine rests or does other work (`end_woken`): two items of which
    /// each is listed while the other waits would wake each other for ever.
    fn wakes_of_ended_listings(
        &mut self,
        batch: &Batch,
        removed: &BTreeSet<NodeId>,
        parked: &[(NodeId, NodeId)],
    ) -> EngineResult<Vec<Write>> {
        let mut woken = Vec::new();
        for w in batch {
            let Write::DelProblem(Subject::Node(ended)) = w else {
                continue;
            };
            let mut waiters = self.store.waiters_on(*ended)?;
            waiters.extend(parked.iter().filter(|(_, t)| t == ended).map(|(n, _)| *n));
            for n in waiters {
                if n != *ended && !removed.contains(&n) && self.end_woken.insert(n) {
                    woken.push(Write::MarkDirty(n));
                }
            }
        }
        Ok(woken)
    }

    /// Commits a batch, with the id counters it used, and wakes the nodes
    /// waiting for what it changes: a node marked dirty, listed, no longer
    /// listed (`wakes_of_ended_listings`) or removed
    /// wakes those waiting for it; a completed operation wakes those
    /// waiting for any (`WAIT_ANY`). The wake is in the same transaction as
    /// the change, so a crash cannot lose it.
    ///
    /// This is the fast path only. Whatever else may change what a waiting
    /// or a listed item should do (a way of waits that changed elsewhere, a
    /// holder's listing that ended, a mount's folder gone) is found when
    /// the engine would rest: every such item is decided again there
    /// (`plan_pass`, `decided_otherwise_at_rest`), so no wake has to be
    /// placed by hand for it.
    fn commit(&mut self, mut batch: Batch) -> EngineResult<()> {
        let mut woken = Vec::new();
        self.locks_gone_with_their_entries(&mut batch)?;
        self.names_of_items_on_their_way(&mut batch)?;
        self.path_listings_follow_a_policy_listing(&mut batch)?;
        self.one_went_through(&batch)?;
        self.note_for_late_writes(&batch);
        let removed: BTreeSet<NodeId> = batch
            .iter()
            .filter_map(|w| match w {
                Write::DelNode(n) => Some(*n),
                _ => None,
            })
            .collect();
        let listed_clean = listed_and_cleaned(&batch);
        let mut targets: BTreeSet<NodeId> = BTreeSet::new();
        for w in &batch {
            match w {
                Write::MarkDirty(n) => {
                    targets.insert(*n);
                }
                Write::DelNode(n) => {
                    targets.insert(*n);
                    targets.insert(crate::store::WAIT_ANY);
                    // Those listed for its name are decided again now: until
                    // then their listing would read as a reason to stay (E130).
                    let listed = self.blocked_on.iter().filter(|(_, holder)| *holder == n);
                    woken.extend(
                        listed
                            .filter(|(l, _)| !removed.contains(l))
                            .map(|(l, _)| Write::MarkDirty(*l)),
                    );
                }
                Write::DelOp(_) => {
                    targets.insert(crate::store::WAIT_ANY);
                }
                // A node listed as a problem will not move: those waiting
                // for it decide again.
                Write::PutProblem(p) => {
                    targets.extend(p.subject.node());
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
            for w in ws {
                // A node listed and taken off the dirty set by this very
                // batch does not wake itself.
                let own_clean = w == *t && listed_clean.contains(&w);
                if !removed.contains(&w) && !own_clean {
                    woken.push(Write::MarkDirty(w));
                }
            }
        }
        woken.extend(self.wakes_of_ended_listings(&batch, &removed, &parked)?);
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
        // Seen at its place, it is not held any more either. Ahead of the
        // batch's own writes: one of them may list it for something else.
        let mut ends = Vec::new();
        for n in &placed {
            self.end_hold(*n, &mut ends)?;
        }
        ends.append(&mut batch);
        self.apply_batch(ends)?;
        self.ids.changed = false;
        self.refused_stored = refused;
        for n in placed {
            self.missing_rest = None;
            self.missing.remove(&n);
        }
        // A set that still named a removed node would later write for it,
        // and the store refuses a write for a node it does not have (the
        // simulator's E20).
        for n in &removed {
            self.forget(&memory::Void::Item(*n));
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
            // Listed by whoever calls: a planning pass says so afterwards
            // (`write_listings`).
            self.plan_listed.remove(n);
            // R46, "once more at a lock's until": a lock whose end Hearth
            // named within a period is listed as refused one period before
            // that end, so its retry, read from the listing (`exec::
            // slow_retry_due`, `slow_retries_due`), falls due at the end,
            // after a start too (the fifteenth review's F3). An end
            // further off leaves the retry a period on, which comes first
            // and is told the end again.
            if kind == ProblemKind::Locked
                && let Some(until) = self.lock_ends.get(n).filter(|u| **u > now)
            {
                last_ns = now.min(until.saturating_sub(self.retry_after(*n, kind)?));
            }
            if self.tries_a_period(kind).is_some() {
                let due = last_ns.saturating_add(self.retry_after(*n, kind)?);
                self.next_slow_retry_ns = Some(self.next_slow_retry_ns.map_or(due, |x| x.min(due)));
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

    /// Whether a node is listed, as the store has it.
    fn is_listed(&self, n: NodeId) -> EngineResult<bool> {
        Ok(self.store.problem(&Subject::Node(n))?.is_some())
    }

    /// Ends a node's listing, if it has one.
    fn clear_problem(&mut self, n: NodeId, batch: &mut Batch) -> EngineResult<()> {
        self.plan_listed.remove(&n);
        if self.is_listed(n)? {
            batch.push(Write::DelProblem(Subject::Node(n)));
        }
        Ok(())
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
        take(
            self.refused_in_a_row
                .values()
                .filter_map(|r| r.try_at_ns)
                .min(),
        );
        take(self.old_copy_retry_ns);
        take(self.old_copy_look_ns);
        take(self.next_missing_confirm_ns(now));
        take(
            self.missing_rest
                .map(|r| r.until_ns)
                .filter(|t| *t < i64::MAX),
        );
        take(self.remote_retry_at);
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
        if self.old_copy_retry_ns.is_some_and(|t| t <= now) {
            self.old_copy_retry_ns = None;
            self.mounts_stale = true;
        }
        self.refused_tried_again(now)?;
        let tick = self.next_problem_retry_ns.is_some_and(|t| t <= now);
        let item_due = self.next_slow_retry_ns.is_some_and(|t| t <= now);
        if tick {
            self.next_problem_retry_ns = Some(now + secs(self.cfg.problem_retry_s));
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

    /// The items refused again and again whose time came are planned once
    /// more: `REFUSED_AT_ONCE` of them, the longest waiting first, and the
    /// rest as many at a time, a period apart.
    fn refused_tried_again(&mut self, now: i64) -> EngineResult<()> {
        let mut due: Vec<(i64, NodeId)> = self
            .refused_in_a_row
            .iter()
            .filter_map(|(n, r)| r.try_at_ns.filter(|t| *t <= now).map(|t| (t, *n)))
            .collect();
        due.sort_unstable();
        let mut b = Vec::new();
        let mut at = now;
        for some in due.chunks(REFUSED_AT_ONCE) {
            for (_, n) in some {
                if let Some(r) = self.refused_in_a_row.get_mut(n) {
                    r.try_at_ns = (at > now).then_some(at);
                }
                if at == now {
                    b.push(Write::MarkDirty(*n));
                }
            }
            at = at.saturating_add(secs(REFUSED_RETRY_S));
        }
        self.commit(b)
    }

    /// The dirty marks of the slow timer (R25, R46): at its tick, every
    /// listed item it tries again; an item listed for a lock, a full quota
    /// or a scan only once a whole period has passed since its last
    /// refusal ("each listed item at most once per period of the slow
    /// timer", counting the write that was refused; a lock's period is the
    /// shorter `lock_retry_s`, `retry_period`), the others' due time kept
    /// in `next_slow_retry_ns`. Between ticks (`tick` false), only
    /// those that came due. A listing written later than `now` (by an
    /// earlier run, whose timeline began at a wall clock since set back)
    /// is due: an early retry costs one request, a late one leaves the
    /// item waiting.
    fn slow_retries_due(&mut self, now: i64, tick: bool) -> EngineResult<Batch> {
        let mut next: Option<i64> = None;
        let mut b = Vec::new();
        let mut in_turn: BTreeMap<ProblemKind, Vec<(i64, NodeId)>> = BTreeMap::new();
        for p in self.store.problems()? {
            let Subject::Node(n) = p.subject else {
                continue;
            };
            if !p.kind.retried_by_slow_timer() || self.store.node(n)?.is_none() {
                continue;
            }
            if p.kind.waits_for_the_slow_retry() {
                let due = p.last_ns.saturating_add(self.retry_after(n, p.kind)?);
                if due > now && p.last_ns <= now {
                    next = Some(next.map_or(due, |x| x.min(due)));
                    continue;
                }
                if self.tries_a_period(p.kind).is_some() {
                    in_turn.entry(p.kind).or_default().push((p.last_ns, n));
                    continue;
                }
            } else if !tick {
                continue;
            }
            b.push(Write::MarkDirty(n));
        }
        for (kind, due) in in_turn {
            let (tried, more_at) = self.whose_turn(kind, due, now);
            b.extend(tried.into_iter().map(Write::MarkDirty));
            if let Some(at) = more_at {
                next = Some(next.map_or(at, |x| x.min(at)));
            }
        }
        self.next_slow_retry_ns = next;
        Ok(b)
    }

    /// How long after its refusal an item listed for `kind` is tried again.
    pub(super) fn retry_period(&self, kind: ProblemKind) -> i64 {
        secs(if kind == ProblemKind::Locked {
            self.cfg.lock_retry_s
        } else {
            self.cfg.problem_retry_s
        })
    }

    /// `retry_period` for this item. A new or changed file too large for one
    /// request is read whole before Hearth is asked (the list of its blocks
    /// is cut first), so at a lock it waits five times as long.
    pub(super) fn retry_after(&self, n: NodeId, kind: ProblemKind) -> EngineResult<i64> {
        let period = self.retry_period(kind);
        let large = kind == ProblemKind::Locked
            && self.store.node(n)?.is_some_and(|r| {
                r.local.is_some_and(|l| {
                    l.size > self.cfg.small_file_max && r.synced.is_none_or(|s| s.hash != l.hash)
                })
            });
        Ok(if large {
            period.saturating_mul(5).min(secs(self.cfg.problem_retry_s))
        } else {
            period
        })
    }

    /// How many items listed for `kind` are tried in one `retry_period`;
    /// `None`: each one that is due.
    fn tries_a_period(&self, kind: ProblemKind) -> Option<usize> {
        (kind == ProblemKind::Locked).then_some(self.cfg.locks_a_period)
    }

    /// Which of the items `due`, listed for `kind` (each with the time of
    /// its listing), are tried now, and when the rest may be:
    /// `tries_a_period` in one period, those refused longest ago first. The
    /// listing is durable, so a start goes on with the turn. A refusal does
    /// not say where its lock stands, so nothing tells a thousand files
    /// below one locked folder from a thousand locks: a few are tried, and
    /// the first that goes through frees the next (`one_went_through`).
    fn whose_turn(
        &mut self,
        kind: ProblemKind,
        mut due: Vec<(i64, NodeId)>,
        now: i64,
    ) -> (Vec<NodeId>, Option<i64>) {
        let period = self.retry_period(kind);
        let most = self.tries_a_period(kind).unwrap_or(usize::MAX);
        let t = self.turns.entry(kind).or_default();
        if now >= t.since.saturating_add(period) {
            t.since = now;
            t.count = 0;
        }
        // A listing later than now (the clock was set back since) counts as
        // the oldest, or it came after every other for as long. One tried and not refused again (it waits for something else)
        // keeps its old listing: it goes behind the others all the same.
        let before = std::mem::take(&mut t.tried);
        for (at, n) in &mut due {
            if *at > now {
                *at = i64::MIN;
            }
            if let Some(x) = before.get(n) {
                *at = (*at).max(*x);
                t.tried.insert(*n, *x);
            }
        }
        due.sort_unstable();
        let room = most.saturating_sub(t.count);
        let more_at = (due.len() > room).then(|| t.since.saturating_add(period));
        due.truncate(room);
        t.count += due.len();
        let turn: Vec<NodeId> = due.into_iter().map(|(_, n)| n).collect();
        t.tried.extend(turn.iter().map(|n| (*n, now)));
        (turn, more_at)
    }

    /// The listing of an item that waited ends in this batch while others
    /// of its kind wait for their turn: the next ones are tried now.
    fn one_went_through(&mut self, batch: &Batch) -> EngineResult<()> {
        let full: Vec<ProblemKind> = self
            .turns
            .iter()
            .filter(|(k, t)| self.tries_a_period(**k).is_some_and(|most| t.count >= most))
            .map(|(k, _)| *k)
            .collect();
        if full.is_empty() {
            return Ok(());
        }
        for w in batch {
            if let Write::DelProblem(s) = w
                && let Some(p) = self.store.problem(s)?
                && full.contains(&p.kind)
                && let Some(t) = self.turns.get_mut(&p.kind)
            {
                t.count = 0;
                self.next_slow_retry_ns = Some(i64::MIN);
            }
        }
        Ok(())
    }
}

impl<S: Store> Engine<S> {
    /// Acts on a reported network change (R25): every operation that
    /// backs off is tried at this step. A clock set back needs nothing
    /// here: every timer is on the timeline, which no setting of the clock
    /// moves (`timeline`, E65).
    /// After an outage: the operations that waited only for Hearth to
    /// answer again (`lost_ops`) are tried now; any other's time stands.
    fn retry_lost_ops_if_asked(&mut self, now: i64) -> EngineResult<()> {
        if !std::mem::take(&mut self.retry_lost_now) {
            return Ok(());
        }
        let lost = std::mem::take(&mut self.lost_ops);
        let mut b = Vec::new();
        for id in lost {
            if let Some(mut op) = self.store.op(id)?
                && op.next_try_ns.is_some_and(|t| t > now)
            {
                op.next_try_ns = None;
                b.push(Write::PutOp(op));
            }
        }
        self.commit(b)
    }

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
            // Its name taken by another, it was seen gone, not seen.
            if !self.missing.contains_key(&l.node) || scan::is_displaced_key(&l.key) {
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

/// How long an item refused again and again waits before it is tried once
/// more, in seconds, and how many are tried in that time.
const REFUSED_RETRY_S: u64 = 120;
const REFUSED_AT_ONCE: usize = 20;

/// The items listed for one kind of problem that were tried in the present
/// period (`Engine::whose_turn`). In memory: a start begins a new one.
#[derive(Debug, Default)]
struct Turns {
    /// When the period began.
    since: i64,
    /// How many were tried in it.
    count: usize,
    /// When each of those still due was last tried.
    tried: BTreeMap<NodeId, i64>,
}

/// Seconds to nanoseconds, saturating.
fn secs(s: u64) -> i64 {
    i64::try_from(s.saturating_mul(1_000_000_000)).unwrap_or(i64::MAX)
}

/// Hearth's code and words for a refusal 403 `kept_folder` (changelog
/// (v)), as the item is listed with them; none for any other answer.
pub(super) fn kept_folder_words(e: &crate::remote::RemoteError) -> Option<String> {
    match e {
        crate::remote::RemoteError::Api(a) if a.code == crate::remote::ErrorCode::KeptFolder => {
            Some(format!("kept_folder: {}", a.message))
        }
        _ => None,
    }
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
    /// Hearth's code and words where the refusal says why with a code of
    /// its own (403 `kept_folder`): the item is listed with them if its
    /// move cannot be undone. None for a refusal for rights, listed as
    /// the folder's rights (the review of kept-folders, 2026-12-10, S3).
    pub(super) words: Option<String>,
}

impl RefusedChange {
    /// The change an operation carries out.
    pub(super) fn of(op: &OpRow) -> RefusedChange {
        RefusedChange {
            kind: op.kind,
            target_parent: op.target_parent,
            target_name: op.target_name.clone(),
            words: None,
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
            words: None,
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

/// The nodes a batch lists and also takes off the dirty set
/// (`Engine::commit`: such a node is not woken by its own listing).
fn listed_and_cleaned(batch: &Batch) -> BTreeSet<NodeId> {
    let cleaned: BTreeSet<NodeId> = batch
        .iter()
        .filter_map(|w| match w {
            Write::ClearDirty(n) => Some(*n),
            _ => None,
        })
        .collect();
    batch
        .iter()
        .filter_map(|w| match w {
            Write::PutProblem(p) => p.subject.node(),
            _ => None,
        })
        .filter(|n| cleaned.contains(n))
        .collect()
}
