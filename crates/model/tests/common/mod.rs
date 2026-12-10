//! A naive "perfect sync" for testing the model against itself.
//!
//! It plays a scenario on plain trees: people's acts change a device or
//! Hearth; after each act every online device syncs by taking the
//! model's own settled outcome ([`reconcile`]) and making it so, one
//! request and one disk step at a time, the way an engine would; it
//! records every step as the observations the checkers read. Faults are
//! played as simply as they can be while keeping their meaning.
//!
//! Each [`Mutant`] breaks one rule on purpose. A checker that does not
//! report its mutant does not bite (tests/mutants.rs).
//!
//! This is test code: it is a stand-in for the engine, not a second
//! engine. It runs in one thread, reads no clock and no randomness, so a
//! scenario gives the same trace every time (I13).
//!
//! Its node ids are Hearth's entry ids: a node the device and Hearth both
//! hold has one id on both, so the trace's ids (sync.md 3.17, R50) are
//! the nodes' own. It keeps no copy of what it takes off a disk (R52).
//! By the owner's ruling of 2026-12-06 ("Hearth is source of truth") what
//! a round takes off a disk is the synced content of an entry Hearth's
//! side replaced, moved away or removed, and it leaves with nothing kept,
//! whatever the mount keeps; what Hearth never received is never taken
//! away (I2: a conflict copy keeps it). Outside storage (`external`,
//! `remote`) keeps the rule before the ruling (R55 as amended the same
//! day): the computer's trash where Hearth keeps nothing, and a `no_trash`
//! hold where the computer has none, until the person presses "Remove".
//! Elsewhere that rule is only the mutant `HoldsWhatHearthChanged`'s.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use hearth_sync_model::apply::{Namespace, apply_act, lookup};
use hearth_sync_model::check::{
    ApprovalWatch, CheckConfig, DiskChange, ItemNo, Items, LineViews, Loss, MountPlaces,
    QUIET_DAY_US, Sides, approved_loss, disk_change, disk_losses, files_changed_at, hearth_losses,
    line_total, outcome_of, pending_removals, person_moves,
};
use hearth_sync_model::name::{
    Stamp, conflict_name, hearth_refuses_local, nfc, one_name_key, swap_name, volume_key,
};
use hearth_sync_model::reconcile::{
    CopyReason, DeviceContext, Listing, MountRule, Settled, perms, reconcile,
};
use hearth_sync_model::scenario::{Act, AdminOp, FaultOp, Op, Scenario, Side, is_external_kind};
use hearth_sync_model::trace::{
    Condition, DeviceView, EngineAction, Event, ListedAt, MountView, Outcome, Request, RequestKind,
    RootState, ServerView, Shared, Snapshot, Step, Trace, Write, WriteOp, share,
};
use hearth_sync_model::tree::{
    Hash, IdTree, Kind, Node, NodeId, PathTree, ROOT, is_within, nfc_path,
};

/// One deliberate defect each, named for the guarantee it breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mutant {
    /// No defect.
    None,
    /// I7 and I10 (the owner's ruling of 2026-12-06, "Hearth is source
    /// of truth"): holds the synced content of an entry that Hearth's
    /// side replaced or removed, as the rule before the ruling had it,
    /// where Hearth keeps nothing of it: into the computer's trash, or,
    /// where the computer has none, kept at its name, listed `no_trash`.
    HoldsWhatHearthChanged,
    /// I10 (R52: "A mutant that keeps a copy in `.hearthsync/` is
    /// reported"): keeps what it takes off the disk in
    /// `.hearthsync/recovered/`, unlisted.
    KeepsCopies,
    /// I10 (R6): takes a departed share's folder off the disk.
    RemovesDepartedShare,
    /// I3 (R27, the lead's sequel to MR27): records as synced the content
    /// a file held before its person's last edit, not the one the upload
    /// read and Hearth confirmed.
    RecordsStaleContent,
    /// The exact outcome (the simulator's base-at-current-place, the
    /// kill stage's fault): after a new file's upload whose answer was
    /// lost, records the base at the file's present place on the disk
    /// rather than the place the upload went to, so a rename the person
    /// made meanwhile looks like Hearth's old place moved, and is undone.
    BaseAtCurrentPlace,
    /// I2 and I9: drops the conflict copy and overwrites the local edit.
    DropConflictCopy,
    /// I3: writes to Hearth without conditions.
    BlindWrites,
    /// I4: lets a download show at its name before it is complete.
    PartialVisible,
    /// I5: puts an altered download in place without checking its hash.
    TrustCorruptDownload,
    /// I6: syncs a missing root as an empty folder.
    DeleteOnMissingRoot,
    /// I6: reads a restored server's missing files as deletions.
    EpochAsRetention,
    /// I7: keeps uploading after it settled.
    SyncLoop,
    /// I8: sends local names as they are on disk, not in NFC.
    NoNfc,
    /// I9: makes two conflict copies of one losing version.
    DuplicateCopy,
    /// I10: renames local files whose names Hearth refuses, to send them.
    SanitizeRefusedNames,
    /// I11: uploads again after a crash what was already uploaded.
    ReuploadAfterCrash,
    /// I12: downloads everything again after losing its database.
    RedownloadAfterDbLoss,
    /// I13: writes something into its log that differs between runs.
    NondeterministicLog,
    /// 3.11: deletes many files without pausing.
    NoMassGuard,
    /// 3.17, R1W: restarts the guard's counts at every settled point, so
    /// deletes that arrive a few at a time never pause.
    MassCountEndsAtSettle,
    /// 3.17, R1 (b): never ends a count after a quiet day, so it pauses
    /// for deletes a day apart that are not a mass change.
    MassCountIgnoresQuietDay,
    /// 3.11: takes a confirmation, also one given where no pause waits,
    /// as a standing answer that lets through whatever its engine does
    /// until the settled point, not only the items its pause showed (the
    /// lead's ruling MQ12), and so deletes many files unasked.
    TakesConfirmationAhead,
    /// 3.11: pauses before any round that deletes or overwrites a file,
    /// however few: a pause not due.
    PausesWithoutCause,
    /// 3.11, MR2 (the lead's rule on named crossings, 2026-12-04): a
    /// pause that is due names, beside the count that crossed, every
    /// mount and side whose count holds anything, and its confirmation
    /// restarts them all: a count under the thresholds starts again, and
    /// the removals that follow in it go unasked.
    NamesEveryCount,
    /// 3.11, R1's denominator (the lead's ruling of 2026-12-05): counts
    /// the files a running approval is still removing among those to
    /// stay, so a burst while they wait is judged against too many.
    LineCountsApprovedRemovals,
    /// 3.11, an approval's end and a backend act (the lead's rulings of
    /// 2026-12-05): reads nothing that happened after the confirmation
    /// into its approval, so a change that went away, or an item changed
    /// again (a backend act of the same content among them), stays
    /// approved.
    ApprovalIgnoresLaterNews,
    /// 3.11, overtaking (the lead's ruling of 2026-12-05): takes a
    /// removal of an item whose replace was approved as part of that
    /// approval.
    CountsOvertakingAsApproved,
    /// Decides conflicts by modification time: the newer wins, no copy.
    TrustMtimes,
    /// I10 (a listing must be true): does not send a local edit and
    /// lists the file as a name clash instead.
    ListsEditAsClash,
    /// I10 (a listing must be true): leaves a refused edit of a
    /// read-only file in place, listed, instead of restoring Hearth's
    /// version and keeping the edit as a copy.
    KeepsRefusedEditInPlace,
    /// I8 (R10: only the name stays behind): an item kept under its old
    /// name no longer gets Hearth's content.
    FreezesKeptName,
    /// I10 (listed items are left untouched): replaces the content of a
    /// file it lists for its name.
    TouchesListedContent,
    /// I10 (listed items are left untouched): renames, on Hearth, an item
    /// that waits for its name, so that it fits this device.
    RenamesWaitingItem,
    /// I10 (the engine invents no names; R6): renames a departed share's
    /// folder "(no longer shared)" and syncs it into the person's files.
    RenamesDepartedShare,
    /// I7 (a delete is never undone): uploads again a file Hearth
    /// deleted and this device did not change.
    ResurrectsDeleted,
    /// I3 (R27, first rule): answers a conflict by writing its own
    /// content over Hearth's newer one, with the newer version as its
    /// condition ("retry with the new etag blindly").
    RetriesBlindly,
    /// I3 (R27, second rule): records Hearth's new content as synced
    /// without downloading it.
    RecordsUnverified,
    /// I7 (R25): reads the feed once more after it settled.
    ReadsFeedWhenSettled,
    /// I7 (R25): reads the feed when the network changes under a device
    /// that has nothing to do.
    ReadsFeedOnNetworkChange,
    /// I10 (R21 part 1): does not list an item on Hearth that bears one
    /// of the engine's own names.
    HidesEngineName,
    /// I10 (R21 part 3): makes a deleted folder again for what Hearth
    /// holds in it, and does not list it.
    HidesKeptFolder,
    /// I3 (sync-api 8.1, changelog (l); the simulator's E30): a write
    /// planned before a restore and arriving after it is carried out on
    /// the restored entry, its stale epoch not judged.
    WritesOnARestoredPast,
    /// I3 (sync-api 6.8, 8.1): answers a 412 `epoch` it has heard by
    /// sending the same write again on the same epochs, without the
    /// resync first.
    ResendsAfterEpochRefusal,
    /// I10 (R16, R21 part 2): uploads a file whose name the rules ignore.
    UploadsIgnored,
    /// I10 (R16; 3.14): removes a folder Hearth deleted together with the
    /// ignored files that remain in it.
    RemovesIgnoredWithFolder,
    /// I10 (R6, R31): reads a failed request as its mounts having left,
    /// and lists their folders as no longer shared.
    ListsFailedMountAsGone,
    /// I12 (R13): after losing its database, takes Hearth's listing for
    /// its history and deletes on Hearth what its disk does not hold.
    DeletesAfterDbLoss,
    /// I2 (R24 (b)): leaves the replaced, unsynced file under its
    /// temporary name while it goes idle (a wait), and only then makes
    /// the conflict copy.
    RestsDuringSwapWindow,
    /// I2 (R24): makes no conflict copy and leaves the replaced, unsynced
    /// file under its temporary name for good.
    LeavesUnsyncedInTemp,
    /// I3 (R21 part 3, judged by R27): deletes a folder on Hearth in one
    /// request over a file this device never synced.
    DeletesFolderOverIgnored,
    /// I3 (R27, R50): replaces a file on Hearth with an upload alone,
    /// recording no write (an upload commits nothing).
    ReplacesByUploadAlone,
    /// I6: a root that vanished during its scan is read as empty, and the
    /// engine's local picture loses everything (the simulator's
    /// `missing-root-as-empty`).
    MissingRootAsEmpty,
    /// I1, I2 (3.7 step 5): removes a file moved to its temporary name
    /// without the compare, so a program's write into it there is lost
    /// (the simulator's `local-delete-unchecked`).
    RemovesTemporaryUnchecked,
    /// I3 and I10 (the lead's ruling `mount_place_taken`; the third
    /// review's finding 5): merges a person's folder at an arriving
    /// mount's place into the mount, unlisted, and so uploads the person's
    /// own files into it.
    MergesFolderIntoArrivingMount,
    /// I10 (the lead's ruling of 2026-12-04: "Holds keep names and moves,
    /// never unsent content, without exception"): keeps an unsent edit
    /// waiting behind a hold of a mount, on the device only and not listed
    /// itself, as the reading before the ruling did. And I8 (the lead's
    /// ruling of 2026-12-04 on seed 21045, case (b)): freezes a mount the
    /// device syncs, moved on Hearth to a place the person's folder
    /// holds, with all in its folder at the old place.
    HoldsUnsentEdits,
}

/// A counter that survives between runs: what [`Mutant::NondeterministicLog`]
/// leaks into its log.
static RUNS: AtomicU64 = AtomicU64::new(0);

// The one-shot faults and the "after" marks are each their own fact;
// any of them may be pending at once.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
struct Dev {
    ctx: DeviceContext,
    tree: IdTree,
    base: IdTree,
    /// Contents under journalled temporary names. The unbroken stand-in
    /// swaps and checks in one step, so it leaves nothing here.
    temporary: BTreeSet<Hash>,
    /// Contents in `.hearthsync/recovered/`. The unbroken stand-in never
    /// crashes inside a swap, so it leaves nothing here.
    recovered: BTreeSet<Hash>,
    /// What it put in the computer's trash: (path on the disk, content),
    /// once per time, in order (the trace's record, seed 1491).
    trash: Vec<(String, Hash)>,
    /// The computer has no trash for this root's volume (R52).
    no_trash: bool,
    /// The files (path in NFC, content) whose `no_trash` listing the
    /// person answered with "Remove", until the next settled point. Only
    /// an item listed so when the person pressed it, with the content it
    /// held then: "Remove" is that listing's control and answers nothing
    /// else (3.7, R52; the review of 2026-11-28, finding 4).
    remove_allowed: BTreeSet<(String, Hash)>,
    /// The mutant `RemovesDepartedShare`'s nodes to take off the disk at
    /// its engine's next step.
    pending_removal: BTreeSet<NodeId>,
    /// The original disk while another folder stands at the root's place
    /// (root-replaced): it was never touched, and `root-back` brings it
    /// back with everything it held (the lead's ruling MQ7). Dropped when
    /// the person confirms the new root.
    replaced_disk: Option<Box<ReplacedDisk>>,
    /// For the mutant `RecordsStaleContent`: each file's content before
    /// its person's last edit.
    before_edit: BTreeMap<NodeId, Kind>,
    /// Hearth's paths of new entries whose upload's answer was lost (for
    /// the mutant `BaseAtCurrentPlace`).
    answer_lost: BTreeSet<Vec<String>>,
    /// Nodes the merge renumbered (R21 part 2: "a node of its own"), to
    /// the Hearth entry their synced rows still stand for: the trace
    /// names entries by Hearth's ids (R50), never by the merge's own.
    aliases: BTreeMap<NodeId, NodeId>,
    listed: BTreeMap<ListedAt, String>,
    online: bool,
    root: RootState,
    paused: Option<String>,
    /// The crossings its `mass_change` pause names, while it stands.
    pause_crossings: Vec<hearth_sync_model::trace::Crossing>,
    saved_tree: Option<IdTree>,
    skew: i64,
    remote_view: PathTree,
    /// Whether Hearth changed by another's write since this device last
    /// read the changes (its feed has news, whatever the tree looks like
    /// now).
    news: bool,
    /// The engine's local tree as the trace shows it (sync.md 1: what it
    /// last saw on disk): the disk at the end of each of its steps while
    /// the root is there, unchanged while it is not.
    local_view: PathTree,
    /// `fault root-vanish-at <n>`: the engine steps of this device still
    /// to go before the root goes inside a round's first step.
    root_vanish_in: Option<u32>,
    /// `fault edit-after-rename <n> <content>`: the moves of a file to its
    /// temporary name still to go before the program's write, and what
    /// it writes.
    edit_after_rename: Option<(u32, String)>,
    /// Nodes kept on the device only ("<name> (no longer shared)").
    local_only: BTreeSet<NodeId>,
    /// The folders mounts left on this disk (R6), by the kept folder's
    /// node, to the scenario's name of the mount that left it: only that
    /// mount's return, at that folder's place, takes it back (the third
    /// review's finding 6; the lead's Q3).
    departed: BTreeMap<NodeId, String>,
    /// The folders of the disk directly in the root whose create Hearth
    /// refused `e2ee_required` (contract (p)), by path in NFC: kept here,
    /// listed, held back, and never sent again (the lead: no repeat until
    /// the policy changes in a way the feed announces, contract (q),
    /// pending), until the person moves or deletes them.
    e2ee_refused: BTreeSet<String>,
    /// A policy item of the home feed, or a listing of home (a resync),
    /// came since this device last looked at its refused folders: each
    /// is tried once more (contract (q), 6.6 rule 10).
    e2ee_retry: bool,
    /// Folders a returning mount takes back (R6: the folder it left
    /// behind), until the merge has made each the mount's: never a folder
    /// that stands in a mount's place (`take_mount_places`).
    taken_back: BTreeSet<NodeId>,
    /// The unedited rest of a folder Hearth deleted that row B keeps at a
    /// mount's place (the lead's ruling on the seventh review's finding
    /// 2): synced items Hearth deleted, which the folder's hold does not
    /// keep; they leave "by the ordinary rows".
    leaving: BTreeSet<NodeId>,
    /// Paths the device may not touch (a denied path).
    denied: BTreeSet<String>,
    /// Files the disk reports in use (3.10), by path in NFC, with how many
    /// of this engine's operations on each the disk refused since, the
    /// path its fault named (`in-use-end` names it so after the engine
    /// moved a folder above it: the simulator's seed 21973), and the path
    /// as the disk spells the file: a volume may hold two names one NFC
    /// path stands for, and the use is of the one file (seed 59779: on
    /// NTFS the person made the file in use, `\u{c5}ngström`, a folder,
    /// and the use went on as if `\u{212b}ngström`, another file, were
    /// it).
    in_use: BTreeMap<String, (usize, String, String)>,
    /// The files that are the conflict copy of an edit the rights refuse,
    /// kept where they are behind a hold of a mount with no right to
    /// create beside the entry (the lead's ruling of 2026-12-04, point
    /// 3): listed `read_only_edit` for as long as they wait there.
    refused_copies: BTreeSet<NodeId>,
    /// The mass-change guard's counts and approval (3.11, R1, R1W).
    mass: MassGuard,
    // Pending one-shot faults.
    fail_next_request: bool,
    lose_next_answer: bool,
    crash_next_round: bool,
    /// `fault <device> corrupt <n>`: how many downloads from now the
    /// altered one is (1 for the next), as the scenario defines it ("the
    /// n-th download's bytes are altered in flight"; the thirteenth
    /// review's finding 3).
    corrupt_download_in: Option<u32>,
    disk_full_next: bool,
    /// `fault <device> restore-under-write`, armed until the device's
    /// next round with a write, or the settle.
    restore_under_write: bool,
    /// The epoch of each mount (by path, "" for home) as the device last
    /// applied it, from the feed it read at the start of its last round
    /// (sync-api 8.1: "as the device last applied them").
    epochs: BTreeMap<String, String>,
    after_crash: bool,
    after_db_loss: bool,
    /// The mounts' root folders (by id) this device knows as the mounts':
    /// each whose root its synced tree held at the mount's place, as the
    /// checker's `History::known_mounts` reads it; a restore's resync
    /// keeps them, a lost database forgets them (the lead's Q1; seed
    /// 15829: after a lost database the resync synced `Team`, and a
    /// restore then emptied the synced tree, and the stand-in shut the
    /// mount's own folder out as the person's).
    known_mounts: BTreeSet<NodeId>,
    /// The roots (by id) of the mounts whose folder, one of
    /// `known_mounts`, this device's person deleted or made a file while
    /// the mount was there (the lead, 2026-12-02): the removal is never
    /// sent (contract 5.2), nothing of the mount is downloaded back, and
    /// the mount is listed `mount_root_missing` wherever it goes, until a
    /// lost database or a confirmed replaced root (then it is made again).
    roots_missing: BTreeSet<NodeId>,
    /// The shares that left since this device's last mounts answer: it
    /// does not know yet (the lead on seed 20837).
    untold_leaves: Vec<UntoldLeave>,
    /// The present mounts (name, place and rights) as this device last
    /// read them; `None` until its first round, which starts from the
    /// run's.
    mounts_read: Option<Vec<(String, String, u8)>>,
}

#[derive(Debug, Clone)]
struct Mount {
    /// The mount's name in the scenario, by which its acts name it.
    name: String,
    /// Where Hearth placed it: its name, or the first free numbered one
    /// where home held that name when it arrived (contract (o)).
    path: String,
    /// The contract's kind (sync-api 4).
    kind: String,
    trash: bool,
    versions: bool,
    perms: u8,
    present: bool,
    hidden: Option<IdTree>,
}

/// Hearth as a backup holds it: the person's tree, what its writes kept
/// of each entry, and which mounts they had (a share is a row of
/// Hearth's database like any other, so a restore brings back the shares
/// of that day).
#[derive(Debug, Clone)]
struct Backup {
    server: IdTree,
    kept: BTreeMap<NodeId, BTreeSet<Hash>>,
    mounts: Vec<Mount>,
}

struct World {
    mutant: Mutant,
    server: IdTree,
    /// Per entry, every content Hearth's own writes put into its versions
    /// or its trash (R52; retention does not take it out).
    kept: BTreeMap<NodeId, BTreeSet<Hash>>,
    /// (entry, content) a backend edit replaced behind Hearth's back on a
    /// mount with versions: R52's accepted risk, the only replaced content
    /// a device may unlink although Hearth kept nothing of it.
    backend_replaced: BTreeSet<(NodeId, Hash)>,
    mounts: Vec<Mount>,
    refused: BTreeMap<String, String>,
    /// An organisation's encryption policy is on (`admin e2ee-required`;
    /// contract (p)): a plain folder made directly in home's root is
    /// refused 403 `e2ee_required`.
    e2ee_required: bool,
    backup: Backup,
    devs: BTreeMap<String, Dev>,
    next_id: NodeId,
    time: i64,
    trace: Trace,
    /// The run was given up ([`Event::Stuck`]): no further op is played.
    stuck: bool,
    /// Every node id Hearth has held as an entry, so far.
    ever_on_hearth: BTreeSet<NodeId>,
    /// Hearth's tree at the last recorded step, to read what each step
    /// removed.
    last_server: IdTree,
    /// Hearth's entries removed by a change of their own (a marker of
    /// their own in the feed, sync-api 6.10), not along with a folder
    /// above them, while they stay away: what every device's feed tells
    /// it, for R8 ([`DeviceContext::removed_alone`]; the lead's ruling on
    /// seed 26800).
    removed_alone: BTreeSet<NodeId>,
    /// Every cell of the decision table the merge reached in this run
    /// (sync.md 3.5, 7.2: "the run reports which cells of the decision
    /// table were reached").
    cells: BTreeSet<String>,
    /// How many restores Hearth has been through: every storage's epoch
    /// is made from it, so a restore gives each a new one (sync-api 6.8).
    restores: u32,
}

/// The most rounds of every device after one outside event. The unbroken
/// stand-in comes to rest in a handful (one device sends, the others
/// follow, one quiet round); reaching this bound is a sync loop, and the
/// run ends with [`Event::Stuck`], which I7's checker reports.
const ROUND_BOUND: usize = 50;

/// Home's identity in the snapshots (`MountView::id`): the guard counts
/// by a mount's identity, and home's is this one.
const HOME_ID: &str = "home";

/// The most steps of one run. Scenarios of the generator's size stay far
/// below it; a run that reaches it ends with [`Event::Stuck`]. Together
/// with the shared trees of the snapshots this bounds a run's memory by
/// design: no run is ever cut by the memory cap instead of reporting.
const STEP_BOUND: usize = 30_000;

/// Plays `sc` with the naive sync (with `mutant`'s defect) and returns
/// the trace.
pub(crate) fn run(sc: &Scenario, mutant: Mutant) -> Trace {
    run_with_cells(sc, mutant).0
}

/// The cells of outside storage (R56) a span must reach besides those of
/// the decision table: for each outside kind, a synced content removed
/// from a mount with and without a trash, and one replaced on a mount
/// with and without versions (the thirteenth review's finding 6: no
/// generated run reached R56).
pub(crate) fn outside_cells() -> Vec<String> {
    let mut out = Vec::new();
    for kind in ["external", "remote"] {
        for keeps in [false, true] {
            out.push(outside_cell(kind, "removal", "trash", keeps));
            out.push(outside_cell(kind, "replace", "versions", keeps));
        }
    }
    out
}

/// One of [`outside_cells`]: `outside:<kind> <removal|replace> <flag>=<yes|no>`.
fn outside_cell(kind: &str, what: &str, flag: &str, on: bool) -> String {
    format!(
        "outside:{kind} {what} {flag}={}",
        if on { "yes" } else { "no" }
    )
}

/// Plays `sc` as [`run`] does, and also returns the cells of the
/// decision table the merge reached (the review's finding 35).
pub(crate) fn run_with_cells(sc: &Scenario, mutant: Mutant) -> (Trace, BTreeSet<String>) {
    let mut w = World {
        mutant,
        server: IdTree::new(),
        kept: BTreeMap::new(),
        mounts: sc
            .mounts
            .iter()
            .map(|m| Mount {
                name: m.path.clone(),
                path: m.path.clone(),
                kind: m.kind.clone(),
                trash: m.trash,
                versions: m.versions,
                perms: m.perms,
                present: m.at_start,
                hidden: None,
            })
            .collect(),
        refused: BTreeMap::new(),
        e2ee_required: false,
        backend_replaced: BTreeSet::new(),
        backup: Backup {
            server: IdTree::new(),
            kept: BTreeMap::new(),
            mounts: Vec::new(),
        },
        devs: BTreeMap::new(),
        next_id: 1,
        time: 1_795_615_402_000_000,
        trace: Trace {
            scenario: sc.clone(),
            start: Snapshot::default(),
            steps: Vec::new(),
            log: Vec::new(),
        },
        stuck: false,
        ever_on_hearth: BTreeSet::new(),
        last_server: IdTree::new(),
        removed_alone: BTreeSet::new(),
        cells: BTreeSet::new(),
        restores: 0,
    };
    for m in w.mounts.clone() {
        if m.present {
            w.make_mount_folder(&m.path);
        }
    }
    let epochs = w.present_epochs();
    for d in &sc.devices {
        w.devs
            .insert(d.name.clone(), Dev::new(d, &w.server, epochs.clone()));
    }

    w.backup = w.take_backup();
    w.last_server = w.server.clone();
    w.trace.start = w.snapshot();
    if mutant == Mutant::NondeterministicLog {
        let n = RUNS.fetch_add(1, Ordering::SeqCst);
        w.trace.log.push(format!("run {n}"));
    }
    for op in &sc.ops {
        if w.stuck {
            break;
        }
        w.op(op);
    }
    (w.trace, w.cells)
}

impl World {
    fn take_backup(&self) -> Backup {
        Backup {
            server: self.server.clone(),
            kept: self.kept.clone(),
            mounts: self.mounts.clone(),
        }
    }

    fn make_mount_folder(&mut self, path: &str) {
        let mut next = self.next_id;
        apply_act(
            &mut self.server,
            Namespace::Hearth,
            &Act::Mkdir { path: path.into() },
            self.time,
            &mut next,
        );
        self.next_id = next;
    }

    /// A world that cannot be: two items under one name on Hearth, or
    /// under two names one volume holds as one on a disk. A stand-in that
    /// reaches it has overwritten something a tree by path would hide,
    /// so the run stops here, loudly, and is reported as a failure.
    fn assert_one_item_per_name(&self) {
        let mut seen: BTreeSet<(NodeId, &str)> = BTreeSet::new();
        for n in self.server.nodes.values() {
            assert!(
                seen.insert((n.parent, &n.name)),
                "the stand-in put two items at one name on Hearth: {:?}",
                n.name
            );
        }
        for (device, d) in &self.devs {
            let mut seen: BTreeSet<(NodeId, String)> = BTreeSet::new();
            for n in d.tree.nodes.values() {
                assert!(
                    seen.insert((n.parent, volume_key(d.ctx.volume, &n.name))),
                    "the stand-in put two items at one name on {device}'s disk: {:?}",
                    n.name
                );
            }
        }
    }

    /// The state now, sharing every tree that did not change since the
    /// last snapshot (see [`share`]).
    fn snapshot(&self) -> Snapshot {
        self.assert_one_item_per_name();
        let last = self
            .trace
            .steps
            .last()
            .map_or(&self.trace.start, |s| &s.after);
        let shared = |previous: Option<&Shared>, tree: PathTree| match previous {
            Some(p) => share(p, tree),
            None => Shared::new(tree),
        };
        let mut mounts = BTreeMap::new();
        mounts.insert(
            String::new(),
            MountView {
                trash: true,
                versions: true,
                perms: perms::ALL,
                epoch: self.epoch_of(""),
                kind: "home".into(),
                id: HOME_ID.into(),
            },
        );
        for m in self.mounts.iter().filter(|m| m.present) {
            mounts.insert(
                m.path.clone(),
                MountView {
                    trash: m.trash,
                    versions: m.versions,
                    perms: m.perms,
                    epoch: self.epoch_of(&m.path),
                    kind: m.kind.clone(),
                    // The scenario's name of the mount names it for the
                    // whole run, wherever Hearth places it.
                    id: m.name.clone(),
                },
            );
        }
        let devices = self
            .devs
            .iter()
            .map(|(name, d)| {
                let tree = if d.root == RootState::Present {
                    d.tree.to_paths()
                } else {
                    PathTree::new()
                };
                let prev = last.devices.get(name);
                (
                    name.clone(),
                    DeviceView {
                        tree: shared(prev.map(|p| &p.tree), tree),
                        temporary: d.temporary.clone(),
                        recovered: d.recovered.clone(),
                        trash: d.trash.clone(),
                        listed: d.listed.clone(),
                        synced: shared(prev.map(|p| &p.synced), d.synced_with_ids()),
                        remote_view: shared(prev.map(|p| &p.remote_view), d.remote_view.clone()),
                        local_view: shared(prev.map(|p| &p.local_view), d.local_view.clone()),
                        root: d.root,
                        online: d.online,
                        paused: d.paused.clone(),
                        pause_crossings: Some(if d.paused.as_deref() == Some("mass_change") {
                            d.pause_crossings.clone()
                        } else {
                            Vec::new()
                        }),
                        // Never rebooted: Hearth's clock stands in.
                        on_time: None,
                    },
                )
            })
            .collect();
        Snapshot {
            time: self.time,
            server: ServerView {
                tree: shared(Some(&last.server.tree), self.server.to_paths_with_ids()),
                kept: self
                    .kept
                    .iter()
                    .filter(|(_, k)| !k.is_empty())
                    .map(|(id, k)| (*id, k.clone()))
                    .collect(),
                mounts,
            },
            devices,
        }
    }

    fn record(&mut self, event: Event) {
        self.time += 1_000_000;
        // (Every change of Hearth's tree is followed by a recorded step.)
        self.ever_on_hearth
            .extend(self.server.nodes.keys().copied());
        // What this step removed by itself on Hearth. A restore and a
        // mount's coming and going change what the person sees without a
        // delete: no entry of theirs is removed by itself there.
        if self.server != self.last_server {
            // Every device but the one whose own step wrote it has news
            // in its feed: it reads the changes at its next round, also
            // where Hearth's tree ends as it was (an entry moved away and
            // back; the lead's ruling of 2026-12-05 on MQ12 judges an
            // approval by what the device heard).
            let writer = match &event {
                Event::Engine { device, .. } => Some(device.clone()),
                _ => None,
            };
            for (name, d) in &mut self.devs {
                if writer.as_ref() != Some(name) {
                    d.news = true;
                }
            }
            // A mount's place follows its root (contract (o)); a restore
            // brings its own places back with the backup's mounts.
            if !matches!(event, Event::Admin(AdminOp::Restore)) {
                let last = std::mem::take(&mut self.last_server);
                self.follow_mount_roots(&last);
                self.last_server = last;
            }
            let view_change = matches!(
                event,
                Event::Admin(
                    AdminOp::Restore
                        | AdminOp::RestoreFound
                        | AdminOp::ShareLeave { .. }
                        | AdminOp::ShareArrive { .. }
                )
            );
            if !view_change {
                let removed = self.last_server.removed_by_themselves(&self.server);
                self.removed_alone.extend(removed);
            }
            let server = &self.server;
            self.removed_alone.retain(|id| !server.has(*id));
            self.last_server = self.server.clone();
        }
        self.trace
            .log
            .push(format!("{} {:?}", self.trace.steps.len(), event));
        let after = self.snapshot();
        // A file in use goes along with a folder above it that the
        // engine moves (the disk lets the folder move, and the file is
        // untouched): it is still in use where it is now, as the checker
        // follows it (`check_in_use`; seeds 1367 and 1553 of this work:
        // the stand-in downloaded into the moved file).
        if let Event::Engine { device, .. } = &event {
            let before = self
                .trace
                .steps
                .last()
                .map_or(&self.trace.start, |s| &s.after);
            if let (Some(b), Some(a), Some(d)) = (
                before.devices.get(device),
                after.devices.get(device),
                self.devs.get_mut(device),
            ) && let hearth_sync_model::check::DiskChange::Moved { from, to } =
                hearth_sync_model::check::disk_change(&b.tree, &a.tree)
            {
                let (spelled_from, spelled_to) = (from.clone(), to.clone());
                let (from, to) = (nfc(&from), nfc(&to));
                d.in_use = std::mem::take(&mut d.in_use)
                    .into_iter()
                    .map(|(p, (n, named, spelled))| {
                        let spelled =
                            if is_within(&spelled, &spelled_from) && spelled != spelled_from {
                                format!("{spelled_to}{}", &spelled[spelled_from.len()..])
                            } else {
                                spelled
                            };
                        if is_within(&p, &from) && p != from {
                            (format!("{to}{}", &p[from.len()..]), (n, named, spelled))
                        } else {
                            (p, (n, named, spelled))
                        }
                    })
                    .collect();
            }
        }
        self.trace.steps.push(Step::new(event, after));
    }

    fn engine(&mut self, device: &str, action: EngineAction) {
        if let Some(d) = self.devs.get_mut(device) {
            // What the engine sees of its disk at the end of its step.
            if d.root == RootState::Present {
                d.local_view = d.tree.to_paths();
            }
            if let Some(n) = d.root_vanish_in.as_mut() {
                *n = n.saturating_sub(1);
            }
        }
        self.record(Event::Engine {
            device: device.to_string(),
            action,
        });
    }

    fn request(&mut self, device: &str, kind: RequestKind, outcome: Outcome) {
        self.engine(device, EngineAction::Request(Request { kind, outcome }));
    }

    /// The device reads the feeds (sync-api 6.3: one per mount, `mount`
    /// required), each named in the trace (`RequestKind::MountRead`, the
    /// lead's ruling on the twelfth review's finding 1): home's first, then
    /// each present mount's, each to its last page (the stand-in reads a
    /// feed whole). `done`: the reads are answered; else the first, home's,
    /// fails, and the round reads nothing more.
    fn read_feeds(&mut self, device: &str, done: bool) {
        let mut mounts = vec![HOME_ID.to_string()];
        if done {
            mounts.extend(
                self.mounts
                    .iter()
                    .filter(|m| m.present)
                    .map(|m| m.name.clone()),
            );
        }
        for mount in mounts {
            let outcome = if done { Outcome::Done } else { Outcome::Failed };
            self.request(
                device,
                RequestKind::MountRead {
                    mount,
                    last_page: done,
                },
                outcome,
            );
        }
    }

    /// Where an arriving mount goes (contract (o), sync-api 4: "placed
    /// under the first free numbered name ('Team (2)')"): `wanted` where
    /// no entry of Hearth's holds that name, else `<stem> (n)<ext>` for the
    /// first free n from 2.
    fn free_mount_place(&self, wanted: &str) -> String {
        let free = |p: &str| lookup(&self.server, Namespace::Hearth, p).is_none();
        if free(wanted) {
            return wanted.to_string();
        }
        let (folder, name) = match wanted.rsplit_once('/') {
            Some((f, n)) => (format!("{f}/"), n),
            None => (String::new(), wanted),
        };
        let (stem, ext) = match name.rfind('.') {
            Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
            _ => (name, ""),
        };
        // Bounded: Hearth holds fewer entries than this, so one is free.
        (2..=self.server.nodes.len() + 2)
            .map(|n| format!("{folder}{stem} ({n}){ext}"))
            .find(|p| free(p))
            .unwrap_or_else(|| wanted.to_string())
    }

    /// `admin share-perms`: the share named `mount` gives `perms` from
    /// now on. Its tag changes, so each device reads the mounts at its
    /// next round (`mounts_read` holds the rights it read).
    fn set_share_perms(&mut self, mount: &str, perms: u8) {
        if let Some(m) = self
            .mounts
            .iter_mut()
            .find(|m| m.name == mount && m.present)
        {
            m.perms = perms;
        }
    }

    /// `admin mount-move`: the mount named `mount` moves to `to` on
    /// Hearth (contract (o): its path stays until the person moves it, or
    /// Hearth moves it off a home entry's name). Its root entry moves, with
    /// everything in it and its identity; where `to` is taken or its
    /// folder missing, nothing happens (409 `exists`). The mount's place
    /// follows its root (`follow_mount_roots`).
    fn move_mount(&mut self, mount: &str, to: &str) {
        let Some(from) = self
            .mounts
            .iter()
            .find(|m| m.name == mount && m.present)
            .map(|m| m.path.clone())
        else {
            return;
        };
        let to = nfc(to);
        if self.free_mount_place(&to) == to {
            self.hearth_act(&Act::Rename { from, to });
        }
    }

    /// A present mount's place is where its root entry is: a move of the
    /// mount's top, by `admin mount-move`, the web or a device's request,
    /// changes the mount's path (contract (o): "which a client sees as any
    /// change of a mount's path"). Called whenever Hearth's tree changed
    /// from `before`.
    fn follow_mount_roots(&mut self, before: &IdTree) {
        for m in self.mounts.iter_mut().filter(|m| m.present) {
            let Some(root) = lookup(before, Namespace::Hearth, &m.path) else {
                continue;
            };
            if let Some(now) = self.server.path(root).map(|p| p.join("/"))
                && now != m.path
            {
                m.path = now;
            }
        }
    }

    /// Contracts (p) and (q), in each round of device `name`, once it has
    /// read the feed (on the epochs the feed gives): under the policy, each folder of its disk directly in the
    /// root that Hearth does not have (not a mount's place, not shut out
    /// already, never synced) is sent once as a create, refused 403
    /// `e2ee_required`, and from then on kept, listed and held back
    /// (`hold_back`). It is tried once more after a policy item of the
    /// feed or a listing of home (6.6 rule 10): refused again while the
    /// policy is on, made by the round's merge once it is off; never
    /// otherwise. A refused folder the person moved or deleted is no
    /// longer one.
    fn refuse_top_folders(&mut self, name: &str) {
        let hearth = self.server.to_paths();
        let places: BTreeSet<String> = self
            .mounts
            .iter()
            .filter(|m| m.present)
            .map(|m| m.path.clone())
            .collect();
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        if d.root != RootState::Present {
            return;
        }
        let tree = d.tree.to_paths();
        d.e2ee_refused.retain(|p| {
            tree.entries
                .iter()
                .any(|(q, k)| nfc(q) == *p && k.is_folder())
        });
        if !d.online {
            return;
        }
        let mut new = Vec::new();
        if std::mem::take(&mut d.e2ee_retry) {
            if self.e2ee_required {
                new.extend(d.e2ee_refused.iter().cloned());
            } else {
                d.e2ee_refused.clear();
            }
        }
        if !self.e2ee_required {
            return;
        }
        for (id, n) in &d.tree.nodes {
            let top = nfc(&n.name);
            // A name Hearth refuses (13) is listed `name_refused` by the
            // merge and never sent: the name refusal wins (the lead,
            // seeds 2963 and 3576). Nor is a folder at a place the disk
            // denies: this stand-in holds back all it would do there,
            // listed `denied` (`hold_back`; seed 4530).
            if n.parent == ROOT
                && n.kind.is_folder()
                && hearth_refuses_local(&n.name).is_none()
                && !d.denied.iter().any(|p| is_within(&top, p))
                && !hearth_sync_model::check::outside_sync(&tree, &n.name, d.ctx.volume)
                && hearth.get(&top).is_none()
                && !places.contains(&top)
                && !d.local_only.contains(id)
                && !d.base.has(*id)
                && !d.e2ee_refused.contains(&top)
            {
                new.push(top);
            }
        }
        d.e2ee_refused.extend(new.iter().cloned());
        let epochs: BTreeSet<String> = d.epochs.get("").cloned().into_iter().collect();
        for top in new {
            self.request(
                name,
                RequestKind::Write(Write {
                    op: WriteOp::Mkdir,
                    path: top,
                    entry: None,
                    condition: self.condition(Condition::Absent),
                    before: None,
                    epochs: Some(epochs.clone()),
                }),
                Outcome::Refused(403, "e2ee_required".into()),
            );
        }
    }

    /// The mount holding server path `path`.
    fn mount_at(&self, path: &str) -> Option<&Mount> {
        self.mounts
            .iter()
            .filter(|m| m.present && is_within(path, &m.path))
            .max_by_key(|m| m.path.len())
    }

    /// The present mounts as R1 counts in them (`check::MountPlaces`), by
    /// Hearth's tree `server`.
    fn mount_places(&self, server: &IdTree) -> MountPlaces {
        let home = (String::new(), HOME_ID.to_string());
        MountPlaces::new(
            &server.to_paths_with_ids(),
            std::iter::once((&home.0, &home.1)).chain(
                self.mounts
                    .iter()
                    .filter(|m| m.present)
                    .map(|m| (&m.path, &m.name)),
            ),
        )
    }

    /// The place of the mount whose identity is `id` (home's is `""`), as
    /// a pause's crossing names it (the trace's `Crossing::mount`).
    fn place_of_mount(&self, id: &str) -> String {
        if id == HOME_ID {
            return String::new();
        }
        self.mounts
            .iter()
            .find(|m| m.present && m.name == id)
            .map_or_else(|| id.to_string(), |m| m.path.clone())
    }

    /// Each present mount's place (`""`: home) to its identity.
    fn mount_ids(&self) -> BTreeMap<String, String> {
        std::iter::once((String::new(), HOME_ID.to_string()))
            .chain(
                self.mounts
                    .iter()
                    .filter(|m| m.present)
                    .map(|m| (m.path.clone(), m.name.clone())),
            )
            .collect()
    }

    /// The path of the mount holding server path `path` ("" for home).
    fn mount_key(&self, path: &str) -> String {
        self.mount_at(path)
            .map_or_else(String::new, |m| m.path.clone())
    }

    /// The present epoch of the mount at `mount` ("" for home): its own
    /// for each mount and each restore (a mount's place in the scenario
    /// names it, so the value is made of safe characters only).
    fn epoch_of(&self, mount: &str) -> String {
        let place = self
            .mounts
            .iter()
            .position(|m| m.present && m.path == mount)
            .map_or(0, |i| i + 1);
        format!("e{}_{place}", self.restores)
    }

    /// The present epoch of every present mount, by path.
    fn present_epochs(&self) -> BTreeMap<String, String> {
        std::iter::once(String::new())
            .chain(
                self.mounts
                    .iter()
                    .filter(|m| m.present)
                    .map(|m| m.path.clone()),
            )
            .map(|m| {
                let e = self.epoch_of(&m);
                (m, e)
            })
            .collect()
    }

    fn keeps_trash(&self, path: &str) -> bool {
        self.mount_at(path).is_none_or(|m| m.trash)
    }

    fn keeps_versions(&self, path: &str) -> bool {
        self.mount_at(path).is_none_or(|m| m.versions)
    }

    fn op(&mut self, op: &Op) {
        match op {
            Op::Person { side, act } => self.person(side, act),
            Op::Admin(a) => self.admin(a),
            Op::Fault { device, fault } => self.fault(device, fault),
            Op::Remove { device, path } => {
                // The person's "Remove" on a `no_trash` listing: from now
                // to the settled point the engine may remove that file.
                if let Some(d) = self.devs.get_mut(device) {
                    let listed = d.listed.iter().any(|(at, code)| {
                        code == "no_trash"
                            && matches!(at, ListedAt::Device(p) if nfc(p) == nfc(path))
                    });
                    let held = lookup(&d.tree, Namespace::Device(d.ctx.volume), path)
                        .and_then(|id| d.tree.get(id))
                        .and_then(|n| n.kind.hash().cloned());
                    if d.no_trash
                        && listed
                        && let Some(h) = held
                    {
                        d.remove_allowed.insert((nfc(path), h));
                    }
                }
                self.record(Event::Remove {
                    device: device.clone(),
                    path: path.clone(),
                });
                self.sync_all();
            }
            Op::Confirm { device } => {
                // A confirmation answers the pause the device shows, and
                // only that: given where nothing waits, it lets nothing
                // through later (a person answers the question asked).
                let answers = self.devs.get(device).is_some_and(|d| {
                    d.paused.is_some() || self.mutant == Mutant::TakesConfirmationAhead
                });
                if answers {
                    // A plan approved before ends here (a new pause was
                    // shown, so it was done).
                    self.end_confirmations(Some(device));
                }
                // What the pause showed: the trace's snapshot before the
                // confirmation, as the checker reads it (MQ12).
                let shown = self
                    .trace
                    .steps
                    .last()
                    .map_or(&self.trace.start, |s| &s.after)
                    .clone();
                // (The confirmation is the next step recorded.)
                let at = self.trace.steps.len();
                // (A crossing names its mount by its place; the counts by
                // its identity.)
                let mount_ids = self.mount_ids();
                if let Some(d) = self.devs.get_mut(device)
                    && answers
                {
                    // Only the answer to a mass-change pause approves a
                    // plan of deletes and overwrites; confirming a replaced
                    // root approves none (the review of 2026-11-28, finding
                    // 8). (The mutant confirms ahead, where nothing waits.)
                    let mass = d.paused.as_deref() == Some("mass_change")
                        || (d.paused.is_none() && self.mutant == Mutant::TakesConfirmationAhead);
                    if mass {
                        // The mounts and sides the pause named (its
                        // crossings, the lead's MR2).
                        let named = (d.paused.as_deref() == Some("mass_change")).then(|| {
                            d.pause_crossings
                                .iter()
                                .map(|c| {
                                    let id = mount_ids.get(&c.mount).cloned();
                                    (c.side == "hearth", id.unwrap_or_else(|| c.mount.clone()))
                                })
                                .collect()
                        });
                        d.mass.approval = Some(MassApproval {
                            named,
                            base: d.base.clone(),
                            shown,
                            counted_before: std::mem::take(&mut d.mass.counted),
                            approved: MassCounts::new(),
                            afresh: MassCounts::new(),
                            taken: BTreeSet::new(),
                            last_change: self.time,
                            watch: ApprovalWatch::new(device, at),
                        });
                    }
                    if d.root == RootState::Replaced {
                        // "Go on" with a replaced root: a new, empty root;
                        // nothing is deleted anywhere (the model's reading,
                        // docs/contract-questions.md M5).
                        d.root = RootState::Present;
                        d.tree = IdTree::new();
                        d.base = IdTree::new();
                        // (A new root knows no mount's folder: seed 11212.)
                        d.known_mounts.clear();
                        d.roots_missing.clear();
                        d.replaced_disk = None;
                    }
                    d.paused = None;
                }
                self.record(Event::Confirm {
                    device: device.clone(),
                });
                self.sync_all();
            }
            Op::Settle => self.settle(),
            // Hearth's clock moves on; nothing else happens, and it is no
            // step of its own (docs/model-needs.md).
            Op::Wait { secs } => {
                self.time += i64::from(*secs) * 1_000_000;
            }
        }
    }

    /// The roots of the mounts device `name` takes as present: Hearth's
    /// present mounts, and those that left without the device being told
    /// (the lead on seed 20837: to the device they are present).
    fn mount_roots_as_told(&self, name: &str) -> BTreeSet<NodeId> {
        self.mounts
            .iter()
            .filter(|m| m.present)
            .filter_map(|m| lookup(&self.server, Namespace::Hearth, &m.path))
            .chain(
                self.devs
                    .get(name)
                    .into_iter()
                    .flat_map(|d| d.untold_leaves.iter().map(|l| l.root)),
            )
            .collect()
    }

    /// A share is back at `place`: each device learns of it as it was
    /// told of the leave. One never told that the share was away has
    /// nothing to learn: by every mounts answer it received the mount was
    /// there all along, and where it is back at another place (its old one
    /// taken meanwhile), its next mounts answer shows the same mount, with
    /// the same root entry, at a new path, which it hears as the mount's
    /// move (contract (o)). Only a mounts answer tells a device that a
    /// mount left (the lead on seeds 20645 and 20837: "Judge by what the
    /// device was told"); seed 69578: told both at the return, the device
    /// dropped the rows of its share's folder and the person's delete made
    /// there offline never reached Hearth.
    fn tell_share_back(&mut self, mount: &str, place: &str) {
        for name in self.devs.keys().cloned().collect::<Vec<_>>() {
            let untold = self.devs.get_mut(&name).and_then(|d| {
                let at = d.untold_leaves.iter().position(|l| l.mount == mount)?;
                Some(d.untold_leaves.remove(at))
            });
            if untold.is_none() {
                self.share_back_on(&name, mount, place);
            }
        }
    }

    fn person(&mut self, side: &Side, act: &Act) {
        let applied = match side {
            Side::Web => self.web_act(act),
            Side::Device(name) => {
                let time = self.time;
                let mut next = self.next_id;
                let roots = self.mount_roots_as_told(name);
                let applied = match self.devs.get_mut(name) {
                    Some(d) if d.root == RootState::Present => {
                        let mtime = time + d.skew * 1_000_000;
                        // The person deletes the folder the device knows as
                        // a present mount's, or makes it a file (the lead,
                        // 2026-12-02): `roots_missing`.
                        d.note_root_removal(&roots, act);
                        if let Act::Edit { path, .. } = act
                            && let Some(id) = lookup(&d.tree, Namespace::Device(d.ctx.volume), path)
                            && let Some(n) = d.tree.get(id)
                        {
                            d.before_edit.insert(id, n.kind.clone());
                        }
                        apply_act(
                            &mut d.tree,
                            Namespace::Device(d.ctx.volume),
                            act,
                            mtime,
                            &mut next,
                        )
                    }
                    _ => false,
                };
                self.next_id = next;
                // The checker ends a file's use at the first step where its
                // path holds no file; so does the stand-in, at the person's
                // own act (seed 2561: a file in use moved away, another
                // moved to its path offline, is not the file in use).
                if applied && let Some(d) = self.devs.get_mut(name) {
                    d.let_go_of_files_gone();
                }
                // What the person moves out of a departed share's folder is
                // theirs again and syncs from where it is (R6: "until ...
                // the person acts in it"; seed 12827). So is the folder
                // itself, moved away: R6's watch ends there (the second
                // review's finding 10), the listing ends, and the folder
                // syncs as one of home (seed 24060: the departed folder
                // renamed stayed shut out, listed at its old name).
                if applied
                    && let Act::Rename { from, to } = act
                    && let Some(d) = self.devs.get_mut(name)
                {
                    let ns = Namespace::Device(d.ctx.volume);
                    let root = d
                        .listed
                        .get(&ListedAt::Device(from.clone()))
                        .is_some_and(|r| r == "no_longer_shared");
                    // A folder of the person's moved away from a mount's
                    // place is theirs again, with all in it, and frees the
                    // place for the mount (the lead's ruling of
                    // 2026-11-29).
                    // (The listing names the disk's spelling; the person
                    // may name it by another the volume finds.)
                    let volume = d.ctx.volume;
                    let from_key = volume_key(volume, &nfc(from));
                    let taken = d.listed.iter().find_map(|(at, r)| match at {
                        ListedAt::Device(p)
                            if r == "mount_place_taken"
                                && volume_key(volume, &nfc(p)) == from_key =>
                        {
                            Some(at.clone())
                        }
                        _ => None,
                    });
                    if let Some(from_at) = taken
                        && let Some(id) = lookup(&d.tree, ns, to)
                    {
                        d.listed.remove(&from_at);
                        for gone in d.tree.subtree(id) {
                            d.local_only.remove(&gone);
                        }
                    }
                    if root && let Some(id) = lookup(&d.tree, ns, to) {
                        d.listed.remove(&ListedAt::Device(from.clone()));
                        d.departed.remove(&id);
                        for gone in d.tree.subtree(id) {
                            d.local_only.remove(&gone);
                        }
                    }
                    if let Some(id) = lookup(&d.tree, ns, to)
                        && !root
                        && d.local_only.contains(&id)
                        && d.tree
                            .get(id)
                            .is_some_and(|n| !d.local_only.contains(&n.parent))
                    {
                        for gone in d.tree.subtree(id) {
                            d.local_only.remove(&gone);
                        }
                    }
                }
                if applied && let Some(d) = self.devs.get_mut(name) {
                    d.let_go_of_departed_moved();
                }
                applied
            }
        };
        self.record(Event::Person {
            side: side.clone(),
            act: act.clone(),
            applied,
        });
        self.sync_all();
    }

    /// A web act: Hearth keeps what it displaces (versions, trash).
    fn web_act(&mut self, act: &Act) -> bool {
        // Contract (p): the web refuses a plain folder made directly in
        // home's root under the policy, as the sync API does.
        if self.e2ee_required
            && let Act::Mkdir { path } = act
            && !path.contains('/')
        {
            return false;
        }
        // The lead's ruling on seed 7119 (2026-12-03): a web delete or
        // retype of a mount's top is refused and changes nothing, as the
        // contract says of the sync API (5.2, 403 `mount_root`); only the
        // web's rename of it is the mount's move (contract (o)).
        if let Act::Delete { path } | Act::Retype { path, .. } = act
            && self.mounts.iter().any(|m| m.present && m.path == nfc(path))
        {
            return false;
        }
        let before = self.server.clone();
        let applied = self.hearth_act(act);
        if applied {
            self.keep_displaced(&before);
        }
        applied
    }

    /// `act` done to Hearth's tree, keeping nothing aside: the part a web
    /// act and a backend act behind Hearth's back have in common.
    fn hearth_act(&mut self, act: &Act) -> bool {
        let mut next = self.next_id;
        let applied = apply_act(
            &mut self.server,
            Namespace::Hearth,
            act,
            self.time,
            &mut next,
        );
        self.next_id = next;
        applied
    }

    /// After Hearth's tree changed from `before` by Hearth's own write:
    /// each entry's replaced content becomes a version where its mount
    /// keeps versions, and each removed entry's content goes to the trash
    /// where its mount keeps a trash (sync-api 4, 8.3), recorded for that
    /// entry (R52).
    fn keep_displaced(&mut self, before: &IdTree) {
        for (id, n) in &before.nodes {
            let Some(h) = n.kind.hash() else { continue };
            let place = before.path(*id).map_or_default(|p| p.join("/"));
            let keeps = match self.server.get(*id).map(|now| now.kind.hash()) {
                Some(Some(now)) if now == h => false,
                Some(_) => self.keeps_versions(&place),
                None => self.keeps_trash(&place),
            };
            if keeps {
                self.kept.entry(*id).or_default().insert(h.clone());
            }
        }
    }

    /// A confirmation answers the plan it was shown (3.17, R1: "between
    /// two confirmations"; the lead's ruling MQ12): it runs until the
    /// settled point (the engines are at rest) or the device's next
    /// confirmation, and nothing else ends it. `device`: the device whose
    /// approval ends, or every device.
    ///
    /// The approved plan's end: the mounts and sides that the counts from
    /// before the confirmation and the approved plan together take past
    /// both thresholds were the ones the pause named, and count from the
    /// confirmation on, what came afresh since; every other count runs on
    /// with the plan's files in it (the lead's ruling R1W, as the checker
    /// reads it).
    fn end_confirmations(&mut self, device: Option<&str>) {
        let names: Vec<String> = self
            .devs
            .keys()
            .filter(|name| device.is_none_or(|one| one == name.as_str()))
            .cloned()
            .collect();
        for name in names {
            let Some(approval) = self
                .devs
                .get_mut(&name)
                .and_then(|d| d.mass.approval.take())
            else {
                continue;
            };
            let asked = self.named(&approval, &MassCounts::new());
            let standing = approval.standing(&asked, &MassCounts::new(), &MassCounts::new());
            if let Some(d) = self.devs.get_mut(&name) {
                d.mass.counted = standing;
            }
        }
    }

    /// Ends the approval `name` holds where a quiet day has passed since
    /// its confirmation or its last counted change, with none of its
    /// removals still waiting (the lead's ruling of 2026-12-05: "an
    /// answered count's approval ends by the same quiet day"; as the
    /// checker's `Guard::note_step`).
    fn end_quiet_approval(&mut self, name: &str) {
        let Some(a) = self.devs.get(name).and_then(|d| d.mass.approval.as_ref()) else {
            return;
        };
        let now = self
            .trace
            .steps
            .last()
            .map_or(&self.trace.start, |s| &s.after);
        let quiet = self.mutant != Mutant::MassCountIgnoresQuietDay
            && self.time - a.last_change >= QUIET_DAY_US
            && pending_removals(&a.shown, now, name, &a.watch, usize::MAX)
                .values()
                .all(|n| *n == 0);
        if quiet {
            self.end_confirmations(Some(name));
        }
    }

    /// The mounts and sides the pause `approval` answered named: its
    /// crossings (the lead's MR2), or, with `approved` more of its plan to
    /// come (R1W, read from the counts as the checker reads them), those that the count before the
    /// confirmation and the approved plan together take past both
    /// thresholds, against the synced tree the pause was judged on.
    fn named(&self, approval: &MassApproval, approved: &MassCounts) -> Vec<(bool, String)> {
        // As its pause named them, where it did (the lead's MR2).
        if let Some(named) = &approval.named {
            return named.clone();
        }
        let mut total = approval.counted_before.clone();
        for counts in [&approval.approved, approved] {
            add_mass(&mut total, counts);
        }
        self.past_thresholds(
            &approval.base,
            &PathTree::default(),
            (&PathTree::default(), &[]),
            &Items::new(),
            &total,
            &BTreeMap::new(),
        )
    }

    fn admin(&mut self, a: &AdminOp) {
        match a {
            AdminOp::ShareArrive { path } => {
                if let Some(i) = self
                    .mounts
                    .iter()
                    .position(|m| m.name == *path && !m.present)
                {
                    // Contract (o): a mount never arrives at a name a home
                    // entry holds; it keeps its place from an earlier stay
                    // where that is free, else takes the first free
                    // numbered name.
                    let place = self.free_mount_place(&self.mounts[i].path);
                    self.mounts[i].present = true;
                    self.mounts[i].path.clone_from(&place);
                    match self.mounts[i].hidden.take() {
                        Some(mut sub) => {
                            let top = hearth_sync_model::tree::base_name(&place).to_string();
                            if let Some(root) = sub
                                .nodes
                                .iter()
                                .find(|(_, n)| !sub.nodes.contains_key(&n.parent))
                                .map(|(id, _)| *id)
                                && let Some(n) = sub.nodes.get_mut(&root)
                            {
                                n.name = top;
                            }
                            self.server.nodes.extend(sub.nodes);
                        }
                        None => self.make_mount_folder(&place),
                    }
                    let mount = self.mounts[i].name.clone();
                    self.tell_share_back(&mount, &place);
                }
            }
            AdminOp::ShareLeave { path } => {
                if let Some(i) = self
                    .mounts
                    .iter()
                    .position(|m| m.name == *path && m.present)
                {
                    let path = self.mounts[i].path.clone();
                    let path = &path;
                    let root = lookup(&self.server, Namespace::Hearth, path);
                    let mut hidden = IdTree::new();
                    if let Some(root) = root {
                        for id in self.server.subtree(root) {
                            if let Some(n) = self.server.nodes.remove(&id) {
                                hidden.nodes.insert(id, n);
                            }
                        }
                        // A device learns that a share left from a mounts
                        // answer, at its next round, and acts on it then
                        // (the lead on seed 20837, 2026-12-04: "Judge by
                        // what the device was told (the mounts answers it
                        // received), not Hearth's history").
                        let mount = self.mounts[i].name.clone();
                        for d in self.devs.values_mut() {
                            d.untold_leaves.push(UntoldLeave {
                                mount: mount.clone(),
                                root,
                                path: path.clone(),
                            });
                        }
                    }
                    self.mounts[i].present = false;
                    self.mounts[i].hidden = Some(hidden);
                }
            }
            // A restore and an expired cursor make every device list home
            // again: its refused creates are tried once more (contract (q)).
            AdminOp::Restore => {
                self.restore_hearth();
                self.devs.values_mut().for_each(|d| d.e2ee_retry = true);
            }
            AdminOp::MountMove { mount, to } => self.move_mount(mount, to),
            AdminOp::SharePerms { mount, perms } => self.set_share_perms(mount, *perms),
            // A change of the policy is an item of the home feed (contract
            // (q)); one that leaves it as it was makes none.
            AdminOp::E2eeRequired { on } => {
                if self.e2ee_required != *on {
                    self.devs.values_mut().for_each(|d| d.e2ee_retry = true);
                }
                self.e2ee_required = *on;
            }
            // Hearth renews every storage's epoch where it found a restore
            // (MQ11); a write planned on the old ones is refused 412.
            AdminOp::RestoreFound => {
                self.restores += 1;
                self.devs.values_mut().for_each(|d| d.e2ee_retry = true);
            }
            // Emptying Hearth's trash is retention: what Hearth's writes
            // put there stays in the record (R52: "whatever its retention
            // did afterwards").
            AdminOp::CursorExpire => self.devs.values_mut().for_each(|d| d.e2ee_retry = true),
            // The owner's rename of a shared top changes nothing of the
            // recipient's (R30): only the feed has news, read at the next
            // round.
            AdminOp::Restart | AdminOp::EmptyTrash | AdminOp::ShareTopRename { .. } => {}
            AdminOp::Refuse { path, code } => {
                self.refused.insert(nfc(path), code.clone());
            }
            // Behind Hearth's back: the tree changes and nothing is kept
            // (R37, R52); for a change of kind the old entry goes and a
            // new one comes with a new id, which `apply_act` gives.
            AdminOp::BackendEdit { path, .. } if self.keeps_versions(&nfc(path)) => {
                let paths = self.server.to_paths_with_ids();
                if let (Some(id), Some(h)) = (paths.id_at(&nfc(path)), paths.hash_at(&nfc(path))) {
                    self.backend_replaced.insert((id, h.clone()));
                }
                if let Some(act) = hearth_sync_model::check::backend_act(a) {
                    self.hearth_act(&act);
                }
            }
            AdminOp::BackendEdit { .. }
            | AdminOp::BackendDelete { .. }
            | AdminOp::BackendRetype { .. } => {
                if let Some(act) = hearth_sync_model::check::backend_act(a) {
                    self.hearth_act(&act);
                }
            }
        }
        self.record(Event::Admin(a.clone()));
        self.sync_all();
    }

    /// Hearth is restored from its backup of the last settled point: its
    /// tree, what its writes kept, its shares, and a new epoch for every
    /// storage (sync-api 6.8). Every device then resyncs without its base
    /// (3.11, R22).
    fn restore_hearth(&mut self) {
        self.restores += 1;
        let before = std::mem::replace(&mut self.server, self.backup.server.clone());
        self.kept = self.backup.kept.clone();
        // The shares of the backup's day are back, and those
        // given since are gone (seed 8420: the restored tree held
        // a mount's folder while the mount still read as gone).
        let was = std::mem::replace(&mut self.mounts, self.backup.mounts.clone());
        let names: Vec<String> = self.devs.keys().cloned().collect();
        for (old, new) in was.iter().zip(self.mounts.clone()) {
            if old.present == new.present {
                continue;
            }
            // A share the restore brings back is back as any return is:
            // a device never told that it left has nothing to learn (seeds
            // 3111, 25565 and others of the proof on 2d15e0e: offline
            // across the leave and the restore, the device was told of the
            // leave afterwards, and shut its folder out of a share that
            // was there).
            if new.present {
                self.tell_share_back(&new.name, &new.path);
                continue;
            }
            for name in &names {
                if let Some(root) = lookup(&before, Namespace::Hearth, &old.path) {
                    self.share_left_on(name, &old.name, root, &old.path);
                }
            }
        }
        for d in self.devs.values_mut() {
            if self.mutant != Mutant::EpochAsRetention {
                // A changed epoch: full resync by hashes (3.11).
                d.base = IdTree::new();
            }
        }
    }

    /// A mount left (3.17, R6): its local folder stays exactly as it is,
    /// shut out of sync, listed once as `no_longer_shared`; nothing held,
    /// renamed, deleted or uploaded.
    ///
    /// The device's folder is the mount's root by id where the disk has
    /// that id, else the folder at the mount's place (`path`) on the disk:
    /// a device that did not sync since the mount came back still holds
    /// its folder of the mount's earlier stay under ids of its own (seed
    /// 24671: offline across a share's return and a restore that took it
    /// away again, the device's folder was not shut out, and it went up
    /// into the person's own files).
    fn share_left_on(&mut self, name: &str, mount: &str, root: NodeId, path: &str) {
        let mutant = self.mutant;
        let mut next = self.next_id;
        let server = &self.server;
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        // The folder on the disk also while the root is away (seed 3934: a
        // share that left while the disk was unplugged was uploaded as the
        // person's own when the disk came back).
        let away = d.root == RootState::Missing;
        let disk = if away {
            d.saved_tree.as_ref()
        } else {
            Some(&d.tree)
        };
        // By the place exactly, in NFC (contract (o)), never as the
        // volume compares names: a home folder that differs from the
        // mount's place in case only is R42's and the person's own, kept
        // under its name while the mount waited (seeds 2287, 2576, 3888:
        // a lowercase `team` on a case-blind disk was shut out as the
        // departed `Team`, and its row read as deleted on Hearth).
        // A folder at the place that is already a departed share's (R6)
        // is not this mount's: "if something else on Hearth later wants
        // that name, it is listed as a name clash and waits", and the
        // mount that waited there leaves without it (seed 19132: `Team`
        // arrived at `Team (2)`, where the departed `Team (2)`'s folder
        // stood; at `Team`'s own leaving that folder was taken for its, and
        // at `Team`'s return it was synced with `Team` and uploaded).
        // Nor, where the person removed this mount's folder (the lead's
        // `mount_root_missing`), the folder they made at its place since:
        // it is theirs, and with the mount gone it is an ordinary home
        // item (seed 7525: it was shut out as the departed share's, and
        // the file in it was lost to sync).
        let departed = &d.departed;
        let removed = d.roots_missing.contains(&root);
        let folder = disk.and_then(|t| {
            if t.has(root) {
                Some(root)
            } else if removed {
                None
            } else {
                folder_at_place(t, path).filter(|f| !departed.contains_key(f))
            }
        });
        // What the disk holds of the mount: the folder and all in it.
        let on_disk_inside: BTreeSet<NodeId> =
            disk.zip(folder).map_or_default(|(t, f)| t.subtree(f));
        // The mount's whole subtree leaves the synced tree, also what the
        // device does not hold (an item of the mount it deleted or never
        // got would otherwise stay there without its folder: seed 1359).
        // But an entry Hearth moved out of the mount before it left is not
        // the mount's: its row stays, at the place the feed reports for it
        // (seed 7746: another device had moved the file out; dropping the
        // row made this device's own move of it a second file).
        // Only where the disk holds that entry outside the folder: one the
        // disk still has inside it stays there, shut out with the rest,
        // and its row goes (seed 28756: the root was away while Hearth
        // moved the folder out of the mount; the row kept at Hearth's new
        // place read as the person's delete there).
        let inside: BTreeSet<NodeId> = d.base.subtree(root).into_iter().collect();
        for &id in &inside {
            let stays = server.get(id).filter(|n| {
                (n.parent == ROOT || d.base.has(n.parent))
                    && !inside.contains(&n.parent)
                    && !on_disk_inside.contains(&id)
            });
            match stays {
                Some(n) if id != root => {
                    if let Some(row) = d.base.nodes.get_mut(&id) {
                        row.parent = n.parent;
                        row.name.clone_from(&n.name);
                    }
                }
                _ => {
                    d.base.nodes.remove(&id);
                }
            }
        }
        let (Some(tree), Some(root)) = (
            if away {
                d.saved_tree.as_mut()
            } else {
                Some(&mut d.tree)
            },
            folder,
        ) else {
            return;
        };
        if mutant == Mutant::RenamesDepartedShare {
            // The reading R6 withdrew: the folder renamed and then synced
            // as the person's own.
            if let Some(n) = tree.nodes.get_mut(&root) {
                n.name = format!("{} (no longer shared)", n.name);
            }
            return;
        }
        if mutant == Mutant::RemovesDepartedShare {
            // The other reading R6 withdrew: the copy taken off the disk
            // (recorded at the engine's next step, `departed_removal`).
            d.pending_removal.extend(tree.subtree(root));
            return;
        }
        // What stays is no longer the mount's entries to this device:
        // they are files of its own now, with identities of their own
        // (seed 6212: another device uploaded one of the mount's files
        // into the person's own tree, and this device's leftover copy
        // was taken for that very file).
        // Except an item of home the person moved in and whose move was
        // not sent: it keeps its row and its id, and waits with the folder
        // (`hold_back`), its entry left where Hearth has it (seed 24616:
        // offline, the person moved `Café.txt` into the share, which then
        // left; renumbered, its home row read as the person's delete).
        let left: BTreeSet<NodeId> = tree
            .subtree(root)
            .into_iter()
            .filter(|id| *id == root || !d.base.has(*id))
            .collect();
        let renumbered = renumber(tree, &left, &mut next);
        let kept_root = renumbered.get(&root).copied().unwrap_or(root);
        // A folder under a name outside sync is not looked into, and no
        // such name is listed (R16, R21): the person moved it out of sync
        // before the share left, and it is theirs, as unseen as any
        // ignored folder (seed 52979: `~$lock.docx/n2/d12`, the share's
        // folder moved under a folder the person renamed to an ignored
        // name, was listed `no_longer_shared`).
        let unseen = tree.path(kept_root).is_some_and(|p| {
            hearth_sync_model::check::outside_sync(&tree.to_paths(), &p.join("/"), d.ctx.volume)
        });
        if unseen {
            self.next_id = next;
            return;
        }
        d.local_only.extend(renumbered.values().copied());
        if let Some(p) = tree.path(kept_root) {
            d.listed
                .insert(ListedAt::Device(p.join("/")), "no_longer_shared".into());
            d.departed.insert(kept_root, mount.to_string());
            listed_once(&mut d.listed);
        }
        self.next_id = next;
    }

    /// The mount `mount` (the scenario's name) came back at `path`: the
    /// folder it left there is synced with it again, without history (R6,
    /// R5): by path and content, as two trees that never knew each other.
    ///
    /// Only the folder this very mount left behind (R6), at the place it
    /// is back at, is taken back here. A folder another mount left there
    /// is "something else" to it (R6): it stays, and the mount waits,
    /// `name_clash`. A mount back at another place (the lead's Q3) leaves
    /// its old folder as it is. Any other folder at the mount's place is
    /// the person's own, judged at the device's next round
    /// (`take_mount_places`, the lead's ruling of 2026-11-29).
    fn share_back_on(&mut self, name: &str, mount: &str, path: &str) {
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        let back = nfc(path);
        let listed = d.listed.iter().any(|(at, r)| {
            r == "no_longer_shared" && matches!(at, ListedAt::Device(p) if nfc(p) == back)
        });
        let left_here: Vec<NodeId> = d
            .departed
            .iter()
            .filter(|(id, m)| {
                *m == mount
                    && [Some(&d.tree), d.saved_tree.as_ref()]
                        .into_iter()
                        .flatten()
                        .any(|t| t.path(**id).is_some_and(|p| nfc(&p.join("/")) == back))
            })
            .map(|(id, _)| *id)
            .collect();
        if !listed || left_here.is_empty() {
            return;
        }
        for id in &left_here {
            d.departed.remove(id);
        }
        // (On the disk, wherever the disk is, and at exactly the place:
        // see `share_left_on`.)
        let mut back_folders = Vec::new();
        for tree in [Some(&d.tree), d.saved_tree.as_ref()].into_iter().flatten() {
            if let Some(folder) = folder_at_place(tree, path) {
                for id in tree.subtree(folder) {
                    d.local_only.remove(&id);
                }
                back_folders.push(folder);
            }
        }
        d.taken_back.extend(back_folders);
        // Only this mount's listing ends: another share that left stays
        // listed while it is gone (seed 11385: the second share's return
        // took the first's listing with it).
        d.listed.retain(|at, r| {
            r != "no_longer_shared" || !matches!(at, ListedAt::Device(p) if nfc(p) == back)
        });
    }

    /// The lead's ruling of 2026-12-02, at the start of each round of
    /// device `name`: a mount in `roots_missing` (noted at the person's
    /// delete or change of kind of its folder, in [`Self::person`]) whose
    /// node the disk still holds as a file (a change of kind keeps the
    /// node here): that file is the person's own item from then on, with
    /// an id of its own, which `take_mount_places` shuts out.
    fn note_roots_missing(&mut self, name: &str) {
        let roots: Vec<NodeId> = self
            .mounts
            .iter()
            .filter(|m| m.present)
            .filter_map(|m| lookup(&self.server, Namespace::Hearth, &m.path))
            .collect();
        let mut next = self.next_id;
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        if d.root != RootState::Present {
            return;
        }
        for root in roots {
            if !d.roots_missing.contains(&root)
                || d.tree.get(root).is_some_and(|n| n.kind.is_folder())
            {
                continue;
            }
            if d.tree.get(root).is_some() {
                let inside = d.tree.subtree(root);
                renumber(&mut d.tree, &inside, &mut next);
            }
        }
        self.next_id = next;
    }

    /// The present mounts that wait on Hearth for a name on device
    /// `dev`'s volume (the lead's Q2: a mount whose name the volume holds
    /// as one with an item of the disk's own that is not at exactly its
    /// place, R42, listed `name_clash`), by their root nodes. Such a mount
    /// is not synced on that device, as one whose folder the person
    /// removed is not (the lead's ruling on seed 46119, read as on seeds
    /// 9157, 9276 and 14315): what Hearth moves into it from home leaves
    /// the device by the ordinary rows, and an edit the device holds goes
    /// up as new in home at its place there.
    fn mounts_waiting_for_a_name(&self, dev: &Dev) -> Vec<NodeId> {
        self.mounts
            .iter()
            .filter(|m| m.present)
            .filter_map(|m| {
                let root = lookup(&self.server, Namespace::Hearth, &m.path)?;
                let holder = lookup(&dev.tree, Namespace::Device(dev.ctx.volume), &m.path)?;
                let exact = dev
                    .tree
                    .path(holder)
                    .is_some_and(|p| nfc(&p.join("/")) == nfc(&m.path));
                (holder != root && !dev.tree.has(root) && !exact).then_some(root)
            })
            .collect()
    }

    /// The lead's ruling of 2026-11-29 (`mount_place_taken`), with its
    /// answers Q1 and Q2, at the start of each round of device `name`: a
    /// folder of its disk at exactly the place of a present mount (in NFC:
    /// contract (o); a folder that differs in case only is R42's, and
    /// `keep_places_of_holders` keeps its name while the mount waits,
    /// `name_clash`), which the device does not know as an entry Hearth
    /// has (its synced node, the mount's root or a home folder holding
    /// its name), nor the folder a mount left behind (R6), and which holds
    /// a file the mount does not have with that content at that path, is
    /// listed and shut out, left untouched, nothing in it uploaded; the
    /// mount waits on Hearth. A folder whose every file the mount has
    /// with the same content is the mount's (Q1, also after a lost
    /// database). Judged when the device meets the mount: also a folder
    /// its person made while it was offline across the mount's arrival.
    fn take_mount_places(&mut self, name: &str) {
        if self.mutant == Mutant::MergesFolderIntoArrivingMount {
            return;
        }
        let places: Vec<String> = self
            .mounts
            .iter()
            .filter(|m| m.present)
            .map(|m| m.path.clone())
            .collect();
        let server = &self.server;
        let hearth = server.to_paths();
        let mut next = self.next_id;
        // The places of the mounts whose folder this device's person
        // removed (`roots_missing`): any item there is the person's.
        let missing: Vec<String> = self.devs.get(name).map_or_default(|d| {
            places
                .iter()
                .filter(|p| {
                    lookup(server, Namespace::Hearth, p)
                        .is_some_and(|r| d.roots_missing.contains(&r))
                })
                .cloned()
                .collect()
        });
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        if d.root != RootState::Present {
            return;
        }
        // A folder shut out for a mount's place that no longer takes it
        // is the person's own again, with all in it, and the listing
        // ends: no present mount holds the place any longer (it moved
        // away, by `admin mount-move` or a rename of its top; seed 3937:
        // `Club` stayed listed after the mount moved to `Club d12`), or
        // the folder holds no file of its own any more, so that it is the
        // mount's (Q1; seed 4440: the person deleted the one file that
        // differed). A mount that left instead made it R6's
        // (`share_left_on`), listed `no_longer_shared`.
        let ns = Namespace::Device(d.ctx.volume);
        let volume = d.ctx.volume;
        let tree = d.tree.to_paths();
        let freed: Vec<ListedAt> = d
            .listed
            .iter()
            .filter(|(at, r)| {
                *r == "mount_place_taken"
                    && matches!(at, ListedAt::Device(p) if {
                        let place = nfc_path(p);
                        // (A file of the person's there holds the place
                        // while it is there: the lead, 2026-12-05.)
                        !places.contains(&place)
                            || (!missing.contains(&place)
                                && tree.get(p).is_some_and(hearth_sync_model::tree::Kind::is_folder)
                                && !hearth_sync_model::listing::holds_own_items(&tree, p, &place, &hearth, volume))
                    })
            })
            .map(|(at, _)| at.clone())
            .collect();
        for at in freed {
            d.listed.remove(&at);
            if let ListedAt::Device(p) = &at
                && let Some(folder) = lookup(&d.tree, ns, p)
            {
                for id in d.tree.subtree(folder) {
                    d.local_only.remove(&id);
                }
            }
        }
        // A folder refused `e2ee_required` as a create in home is no
        // longer one once a mount is placed at its name (a share that
        // came back to its old place): it is judged as any folder at a
        // mount's place (seed 38558).
        d.e2ee_refused.retain(|p| !places.contains(p));
        d.listed.retain(|at, why| {
            !(why == "e2ee_required"
                && matches!(at, ListedAt::Device(p) | ListedAt::Hearth(p) if places.contains(&nfc_path(p))))
        });
        for place in places {
            let Some(at) = tree.entries.keys().find(|p| nfc_path(p) == place).cloned() else {
                continue;
            };
            let Some(folder) = lookup(&d.tree, ns, &at) else {
                continue;
            };
            let at_key = ListedAt::Device(at.clone());
            // Known: an entry of Hearth's the device synced, or the
            // mount's root through a restore's resync (the stand-in's ids
            // are Hearth's); after a lost database only what it synced
            // since (Q1). A folder the device synced is known also once
            // Hearth has deleted or retyped it (the checker's
            // `History::knows_mount`; seeds 9157 and 5688: Hearth took a
            // moved mount's top away, and the device's unchanged folder,
            // shut out as the person's, never went).
            // The lead's ruling of 2026-12-04 on the seventh review's
            // finding 2: "Where Hearth deleted the edited file's folder
            // and a mount then holds that folder's name, row B makes the
            // file and its folder new items of the person's; the folder
            // at the mount's place is then the case of the ruling of
            // 2026-11-29". The items row B keeps: a file of the folder's
            // synced rows that Hearth deleted and the person edited, and
            // the folders above it up to the place.
            let subtree = d.tree.subtree(folder);
            let kept_by_row_b = kept_by_row_b(d, server, folder, &subtree);
            let known = !kept_by_row_b.contains(&folder)
                && (d.base.has(folder)
                    || d.known_mounts.contains(&folder)
                    || (server.has(folder) && !d.after_db_loss));
            // (A listing standing at the place is no reason to pass a
            // folder over: it is about the folder it shut out. One the
            // person made again there, after deleting that one unseen, is
            // theirs as well and is shut out in its turn; seed 40177: the
            // new folder was merged as an ordinary one, and the listing,
            // carried only for a folder shut out, was dropped.)
            if known || d.local_only.contains(&folder) || d.taken_back.contains(&folder) {
                continue;
            }
            // The lead's ruling of 2026-12-05: "A person's FILE at an
            // arriving (or moved, or returning) mount's place is treated
            // as their folder there is: it stays untouched, listed
            // mount_place_taken, nothing sent, the mount waits".
            let a_file = d.tree.get(folder).is_some_and(|n| !n.kind.is_folder())
                && !hearth_sync_model::check::outside_sync(&tree, &at, volume);
            if missing.contains(&place)
                || a_file
                || (d.tree.get(folder).is_some_and(|n| n.kind.is_folder())
                    && hearth_sync_model::listing::holds_own_items(
                        &tree, &at, &place, &hearth, volume,
                    ))
            {
                shut_out_at_a_place(d, server, subtree, &kept_by_row_b, &mut next);
                d.listed.insert(at_key, "mount_place_taken".into());
            }
        }
        self.next_id = next;
    }

    /// Without its history a device cannot know that a file on its disk
    /// is the entry Hearth has somewhere else (I12: "the next start
    /// compares disk and Hearth by content hash"): to the engine it is a
    /// new file, and Hearth's entry one it does not have. This stand-in's
    /// trees share node ids between a device and Hearth, which would let
    /// the merge see through the lost history. So a node on the disk
    /// that the synced tree does not hold keeps its id only when Hearth
    /// has that very node at that very place (then the two are compared:
    /// equal contents adopted, different ones a conflict copy); when
    /// Hearth has it elsewhere, or a departed mount does, it gets an id
    /// of its own (seed 8177). So does one whose entry Hearth has since
    /// deleted: uploaded again it is a new entry, "no id is given out
    /// twice" (R22 part 1), and another device that still knows the old
    /// entry must not take the new one for it (seed 1662: it sent its
    /// edit of the deleted file over the file that had come back).
    fn forget_identities(&mut self, name: &str) {
        let hidden: BTreeSet<NodeId> = self
            .mounts
            .iter()
            .filter_map(|m| m.hidden.as_ref())
            .flat_map(|t| t.nodes.keys().copied())
            .collect();
        let mut next = self.next_id;
        if let Some(d) = self.devs.get_mut(name) {
            // A renumbered folder's children are then elsewhere too.
            loop {
                let strangers: BTreeSet<NodeId> = d
                    .tree
                    .nodes
                    .iter()
                    // (A mount's root folder the device knows keeps its
                    // id: a restore drops the rows, not which folder is
                    // the mount's, R22 part 2; `Dev::with_known_mount_roots`.)
                    .filter(|(id, _)| {
                        !d.base.has(**id)
                            && !d.local_only.contains(id)
                            && !d.known_mounts.contains(id)
                    })
                    .filter(|(id, n)| {
                        let there_as_here = self
                            .server
                            .get(**id)
                            .is_some_and(|s| s.parent == n.parent && s.name == nfc(&n.name));
                        (hidden.contains(id) || self.ever_on_hearth.contains(id)) && !there_as_here
                    })
                    .map(|(id, _)| *id)
                    .collect();
                if strangers.is_empty() {
                    break;
                }
                renumber(&mut d.tree, &strangers, &mut next);
            }
        }
        self.next_id = next;
    }

    fn fault(&mut self, device: &str, f: &FaultOp) {
        if let Some(d) = self.devs.get_mut(device) {
            match f {
                FaultOp::Offline => d.online = false,
                FaultOp::Online => d.online = true,
                // Nothing changes for the device; what it sends is said
                // after the event is recorded (below).
                FaultOp::NetworkChange => {}
                FaultOp::Drop(_) | FaultOp::Stall(_) => d.fail_next_request = true,
                FaultOp::LoseAnswer(_) => d.lose_next_answer = true,
                FaultOp::Crash(_) => d.crash_next_round = true,
                FaultOp::DiskFull(_) => d.disk_full_next = true,
                FaultOp::Deny(p) => _ = d.denied.insert(nfc(p)),
                FaultOp::DenyEnd(p) => _ = d.denied.remove(&nfc(p)),
                // Only a file the disk has can be in use; at a path with
                // none the fault does nothing.
                FaultOp::InUse(p) => {
                    // (The file as the disk spells it, as the checker
                    // reads it.)
                    let spelled =
                        hearth_sync_model::listing::file_in_use_spelled(&d.tree.to_paths(), p);
                    if let Some(spelled) = spelled {
                        d.in_use.insert(nfc(p), (0, nfc(p), spelled));
                    }
                }
                FaultOp::InUseEnd(p) => {
                    let end = nfc(p);
                    d.in_use
                        .retain(|at, (_, named, _)| *at != end && *named != end);
                }
                FaultOp::Skew(s) => d.skew += s,
                FaultOp::Corrupt(n) => d.corrupt_download_in = Some((*n).max(1)),
                FaultOp::RootVanish => {
                    if d.root == RootState::Present {
                        d.root = RootState::Missing;
                        d.saved_tree = Some(std::mem::take(&mut d.tree));
                    }
                }
                FaultOp::RootVanishAt(n) => d.root_vanish_in = Some(n.saturating_sub(1)),
                FaultOp::EditAfterRename(n, c) => {
                    d.edit_after_rename = Some((*n, c.clone()));
                }
                FaultOp::RootBack => {
                    // A root still to vanish inside a step ends unused: it
                    // was to be away only until it came back.
                    d.root_vanish_in = None;
                    if d.root == RootState::Missing {
                        d.root = RootState::Present;
                        d.tree = d.saved_tree.take().unwrap_or_default();
                    } else if d.root == RootState::Replaced
                        && let Some(old) = d.replaced_disk.take()
                    {
                        d.root = RootState::Present;
                        d.paused = None;
                        d.tree = old.tree;
                        d.local_only = old.local_only;
                        d.departed = old.departed;
                        d.recovered = old.recovered;
                        d.listed = old.listed;
                    }
                }
                FaultOp::RootReplaced => {
                    let tree = if d.root == RootState::Missing {
                        d.saved_tree.take().unwrap_or_default()
                    } else {
                        std::mem::take(&mut d.tree)
                    };
                    if d.replaced_disk.is_none() {
                        d.replaced_disk = Some(Box::new(ReplacedDisk {
                            tree,
                            local_only: d.local_only.clone(),
                            departed: d.departed.clone(),
                            recovered: d.recovered.clone(),
                            listed: d.listed.clone(),
                        }));
                    }
                    d.root = RootState::Replaced;
                    d.tree = IdTree::new();
                    d.saved_tree = None;
                    d.paused = Some("root".into());
                    // Everything of the old root went with it: the files
                    // it kept for itself, its `.hearthsync/` (it lies under
                    // the root, sync.md 3.7), and so every listing about
                    // them (seeds 50, 840: a departed share's folder was
                    // still listed after the disk that held it was gone).
                    d.local_only.clear();
                    d.departed.clear();
                    d.temporary.clear();
                    d.recovered.clear();
                    d.listed.clear();
                }
                FaultOp::DbDeleted => {
                    d.base = IdTree::new();
                    d.known_mounts.clear();
                    d.roots_missing.clear();
                    d.after_db_loss = true;
                    d.e2ee_retry = true;
                }
                FaultOp::NoTrash => d.no_trash = true,
                FaultOp::RestoreUnderWrite => d.restore_under_write = true,
            }
        }
        self.record(Event::Fault {
            device: device.to_string(),
            fault: f.clone(),
        });
        self.sync_all();
        if *f == FaultOp::NetworkChange && !self.stuck {
            self.new_wait(device);
        }
    }

    /// The network changed under `device`: it "ends its open wait and
    /// starts a new one, and nothing else" (3.17, R25). A device that is
    /// offline, paused or without its root has no wait open.
    fn new_wait(&mut self, device: &str) {
        let waits = self
            .devs
            .get(device)
            .is_some_and(|d| d.online && d.paused.is_none() && d.root == RootState::Present);
        if !waits {
            return;
        }
        if self.mutant == Mutant::ReadsFeedOnNetworkChange {
            self.read_feeds(device, true);
        }
        self.request(device, RequestKind::Wait, Outcome::Done);
    }

    fn settle(&mut self) {
        for d in self.devs.values_mut() {
            d.online = true;
            d.fail_next_request = false;
            d.lose_next_answer = false;
            d.crash_next_round = false;
            d.disk_full_next = false;
            d.restore_under_write = false;
            // (A root still to vanish, or a program's write still to
            // come, ends unused at a settle.)
            d.root_vanish_in = None;
            d.edit_after_rename = None;
        }
        // A root still away comes back, as its own step: an engine must
        // never be seen acting on a root that the trace shows missing
        // (I6 reads the root's state before each engine step; seed 3823).
        let away: Vec<String> = self
            .devs
            .iter()
            .filter(|(_, d)| d.root == RootState::Missing)
            .map(|(name, _)| name.clone())
            .collect();
        for name in away {
            if let Some(d) = self.devs.get_mut(&name) {
                d.root = RootState::Present;
                d.tree = d.saved_tree.take().unwrap_or_default();
            }
            self.record(Event::Fault {
                device: name,
                fault: FaultOp::RootBack,
            });
        }
        self.sync_all();
        if self.stuck {
            // Not at rest: there is no settled point to declare.
            return;
        }
        let names: Vec<String> = self.devs.keys().cloned().collect();
        self.record(Event::Settled);
        for name in &names {
            if self.mutant == Mutant::ReadsFeedWhenSettled {
                self.read_feeds(name, true);
            }
            if self.mutant == Mutant::SyncLoop {
                let file = self
                    .server
                    .to_paths()
                    .entries
                    .into_iter()
                    .find_map(|(p, k)| k.hash().map(|h| (p, h.clone())));
                if let Some((path, hash)) = file {
                    let entry = self.server.to_paths_with_ids().id_at(&path);
                    self.request(
                        name,
                        RequestKind::Upload { path, entry, hash },
                        Outcome::Done,
                    );
                }
            }
            self.request(name, RequestKind::Wait, Outcome::Done);
        }
        // The settled point ends every approved plan (the engines are at
        // rest), and no count (R1W).
        self.end_confirmations(None);
        for d in self.devs.values_mut() {
            if self.mutant == Mutant::MassCountEndsAtSettle {
                d.mass.counted.clear();
            }
            d.after_crash = false;
            d.after_db_loss = false;
            d.remove_allowed.clear();
        }
        self.backup = self.take_backup();
    }

    /// Every online device syncs, round after round, until a round
    /// changes nothing. Bounded by design: a run that does not come to
    /// rest within [`ROUND_BOUND`] rounds, or grows past [`STEP_BOUND`]
    /// steps, ends with [`Event::Stuck`] (a failure the checkers report
    /// with the scenario), never silently and never by filling memory.
    fn sync_all(&mut self) {
        if self.stuck {
            return;
        }
        for _ in 0..ROUND_BOUND {
            let mut changed = false;
            let names: Vec<String> = self.devs.keys().cloned().collect();
            for name in names {
                changed |= self.sync_device(&name);
            }
            if self.trace.steps.len() > STEP_BOUND {
                self.give_up(format!("more than {STEP_BOUND} steps in one run"));
                return;
            }
            if !changed {
                return;
            }
        }
        self.give_up(format!(
            "the devices were not at rest after {ROUND_BOUND} rounds"
        ));
    }

    /// Ends the run with [`Event::Stuck`].
    fn give_up(&mut self, reason: String) {
        self.stuck = true;
        self.record(Event::Stuck { reason });
    }

    fn context(&self, d: &Dev) -> DeviceContext {
        let mut ctx = d.ctx.clone();
        ctx.removed_alone.clone_from(&self.removed_alone);
        ctx.mounts = self
            .mounts
            .iter()
            .filter(|m| m.present)
            .filter_map(|m| {
                lookup(&self.server, Namespace::Hearth, &m.path).map(|root| MountRule {
                    root,
                    perms: m.perms,
                })
            })
            .collect();
        ctx
    }

    /// One sync round of one device. Returns whether it changed anything.
    // The round's steps in the order they happen: read the feed, take
    // the outcome, keep back what must be, send, fetch, commit.
    #[allow(clippy::too_many_lines)]
    fn sync_device(&mut self, name: &str) -> bool {
        self.end_quiet_approval(name);
        let Some(dev) = self.devs.get(name).cloned() else {
            return false;
        };
        let missing_root_sync =
            dev.root == RootState::Missing && self.mutant == Mutant::DeleteOnMissingRoot;
        if !dev.online
            || dev.paused.is_some()
            || (dev.root != RootState::Present && !missing_root_sync)
        {
            return false;
        }
        // The round's mounts answer tells the device which shares left
        // since its last one.
        // A mount it is told is gone takes the hold of its removed
        // folder with it (the lead, 2026-12-04: "The hold ended with the
        // mount: the return is an arrival, the folder is made again and
        // synced ... Only a device never told of the leave keeps the
        // hold").
        // (The answer is the mounts list, read anew: a step of its own,
        // ahead of anything the device does about the leave.)
        let untold = self
            .devs
            .get_mut(name)
            .map_or_default(|d| std::mem::take(&mut d.untold_leaves));
        // (So is any other change of the mounts since the device last
        // read them: an arrival, a return, a move, a change of rights. The
        // mounts answer alone tells which, the lead on seed 20645.)
        let now: Vec<(String, String, u8)> = self
            .mounts
            .iter()
            .filter(|m| m.present)
            .map(|m| (m.name.clone(), m.path.clone(), m.perms))
            .collect();
        let read_before = self.devs.get(name).and_then(|d| d.mounts_read.clone());
        if !untold.is_empty() || read_before.as_ref().is_some_and(|read| *read != now) {
            self.request(name, RequestKind::Mounts, Outcome::Done);
        }
        if let Some(d) = self.devs.get_mut(name) {
            d.mounts_read = Some(now);
        }
        for left in untold {
            self.share_left_on(name, &left.mount, left.root, &left.path);
            if let Some(d) = self.devs.get_mut(name) {
                d.roots_missing.remove(&left.root);
            }
        }
        let Some(dev) = self.devs.get(name).cloned() else {
            return false;
        };
        // `fault root-vanish-at`: the root goes inside this round's first
        // step, its scan, after the round found it there. The engine
        // keeps what it saw before (I6); the round ends.
        if dev.root == RootState::Present && dev.root_vanish_in == Some(0) {
            let mutant = self.mutant;
            if let Some(d) = self.devs.get_mut(name) {
                d.root_vanish_in = None;
                d.root = RootState::Missing;
                d.saved_tree = Some(std::mem::take(&mut d.tree));
                if mutant == Mutant::MissingRootAsEmpty {
                    d.local_view = PathTree::new();
                }
            }
            self.engine(name, EngineAction::Note("scan: the root went".into()));
            return true;
        }
        // (Before identities are forgotten: the nodes are named by the
        // ids they had when the share left.)
        if self
            .devs
            .get(name)
            .is_some_and(|d| !d.pending_removal.is_empty())
        {
            if let Some(d) = self.devs.get_mut(name) {
                for id in std::mem::take(&mut d.pending_removal) {
                    d.tree.nodes.remove(&id);
                    d.local_only.remove(&id);
                }
                d.listed.retain(|_, why| why != "no_longer_shared");
            }
            self.engine(
                name,
                EngineAction::Disk("took a departed share away".into()),
            );
        }
        if let Some(d) = self.devs.get_mut(name) {
            d.let_go_of_files_gone();
        }
        self.note_roots_missing(name);
        self.take_mount_places(name);
        self.forget_identities(name);
        self.base_at_current_place(name);
        if let Some(d) = self.devs.get_mut(name) {
            drop_orphan_rows(&mut d.base);
        }
        let Some(dev) = self.devs.get(name).cloned() else {
            return false;
        };
        // The feed: the device learns Hearth's present state, the mounts'
        // epochs with it.
        let epochs = self.present_epochs();
        if let Some(d) = self.devs.get_mut(name) {
            d.epochs = epochs;
        }
        // After the feed, on the epochs it gives: after a 412 `epoch` the
        // device reads the feed first (sync-api 6.8, 8.1; seed 24360: the
        // create of a refused folder went out on the old epoch before the
        // resync), and the create is still refused under the policy (seed
        // 16717: a round that skipped it made the folder unrefused).
        let server_paths = self.server.to_paths_with_ids();
        if dev.remote_view != server_paths || dev.news {
            if let Some(d) = self.devs.get_mut(name) {
                d.remote_view = server_paths.clone();
                d.news = false;
            }
            self.read_feeds(name, true);
        }
        self.refuse_top_folders(name);
        let Some(dev) = self.devs.get(name).cloned() else {
            return false;
        };
        let ctx = self.context(&dev);
        let mut local = dev.tree.clone();
        let shut_out = dev.shut_out();
        for id in &shut_out {
            local.nodes.remove(id);
        }
        // (The mutant's base: Hearth's listing, as if the disk had held
        // all of it before the database was lost.)
        let known_base = dev.with_known_mount_roots();
        let base = if self.mutant == Mutant::DeletesAfterDbLoss && dev.after_db_loss {
            &self.server
        } else {
            &known_base
        };
        // What Hearth has in a mount whose folder the person removed is
        // not synced here (the lead's `mount_root_missing`): to this
        // device it has left sync, as an item Hearth renamed to a name
        // outside sync has (R21 part 2), and the merge is shown it so,
        // under an ignored name. What the device holds of it elsewhere
        // then leaves, or, changed, goes up as a new file at its old
        // place (seeds 9157, 9276: Hearth moved a folder of home into such
        // a mount). `hold_back` keeps it all on Hearth as it is.
        // So is a mount that waits on Hearth for a name this volume
        // holds as one with the disk's own item (the lead on seed 46119:
        // the unsent edit of a file Hearth moved into it goes up as new).
        let mut remote = self.server.clone();
        let waiting_for_a_name = self.mounts_waiting_for_a_name(&dev);
        for root in dev.roots_missing.iter().chain(&waiting_for_a_name) {
            if let Some(n) = remote.nodes.get_mut(root) {
                n.name = format!("~${}", n.name);
            }
        }
        let mut s = match reconcile(base, &local, &remote, &ctx, self.next_id) {
            Ok(s) => s,
            Err(e) => panic!(
                "the stand-in made trees the model cannot read: {e:?}\nbase {:?}\nlocal {:?}\nremote {:?}",
                base.nodes, local.nodes, self.server.nodes
            ),
        };
        self.cells.extend(s.cells.iter().cloned());
        // Every id the merge gave out, also to a node the outcome drops
        // (a node renumbered for R21 that leaves the device: seed 769),
        // is used, and never given out again (R22 part 1).
        let renumbered_max = s
            .renumbered
            .values()
            .chain(s.renumbered_base.values())
            .max()
            .map_or(0, |id| id + 1);
        self.next_id = self
            .next_id
            .max(s.server.next_id())
            .max(s.device.next_id())
            .max(s.base.next_id())
            .max(renumbered_max)
            + 1;
        // An item under an ignored name is told apart from the node the
        // other side knows (R21 part 2): the device's tree and its
        // synced tree take the new ids before the outcome is applied.
        // The trace still names the synced rows so renumbered by the
        // Hearth entry they stand for (R50: `aliases`): the item the
        // device knew is Hearth's entry under the ignored name.
        let mut dev = dev;
        if !s.renumbered.is_empty() {
            dev.tree.renumber(&s.renumbered);
            dev.base.renumber(&s.renumbered_base);
            if let Some(d) = self.devs.get_mut(name) {
                d.tree.renumber(&s.renumbered);
                d.base.renumber(&s.renumbered_base);
                for (old, new) in &s.renumbered_base {
                    d.aliases.insert(*new, *old);
                }
            }
            // (The round's own copy too: what Hearth kept of an item is
            // asked by the entry it stands for, seed 16714.)
            for (old, new) in &s.renumbered_base {
                dev.aliases.insert(*new, *old);
            }
        }
        Self::adopt_identities(name, &mut self.devs, &mut dev, &s);
        self.mutate(&dev, &mut s);
        let mut listed: BTreeMap<ListedAt, String> = BTreeMap::new();
        let mut held_whole = BTreeSet::new();
        let mut became: BTreeMap<NodeId, NodeId> = BTreeMap::new();
        let mut refused_copies = dev.refused_copies.clone();
        let mut kept_back = self.hold_back(
            &dev,
            &mut s,
            &mut listed,
            &mut held_whole,
            &mut became,
            &mut refused_copies,
        );
        if let Some(d) = self.devs.get_mut(name) {
            d.refused_copies.clone_from(&refused_copies);
        }
        dev.refused_copies = refused_copies;
        // (`hold_back` may give a held edit a new entry: `send_held_edits`.)
        self.next_id = self.next_id.max(s.server.next_id());
        // A file whose held edit went up as a new entry is that entry
        // from here on, on the disk's tree and in the synced rows alike,
        // whether or not the round goes ahead: a row left under the old
        // id with no file of that id would read as the person's delete of
        // Hearth's entry. Until the commit the trace names the row by the
        // entry it stood for (`aliases`); if the round stops, the next
        // one finds the file edited against a row whose entry Hearth
        // does not have, and sends it as new again.
        // (What is shut out with the person's folder is known by id: the
        // file is shut out under its new one, and the entry it stood for,
        // which may come down at its own place, is not.)
        if !became.is_empty() {
            dev.tree.renumber(&became);
            dev.base.renumber(&became);
            for (old, new) in &became {
                dev.aliases.insert(*new, *old);
                if dev.local_only.remove(old) {
                    dev.local_only.insert(*new);
                }
            }
            if let Some(d) = self.devs.get_mut(name) {
                d.tree.renumber(&became);
                d.base.renumber(&became);
                for (old, new) in &became {
                    d.aliases.insert(*new, *old);
                    if d.local_only.remove(old) {
                        d.local_only.insert(*new);
                    }
                }
            }
        }
        self.refused_in_use(name, &dev, &listed);
        // The merge's listings, by the paths the items have once what is
        // kept back is kept back (a conflict copy that is not made is not
        // listed: seed 2455).
        // A listing of a device item that is not at its path yet, where
        // the disk still has another item, is made when the round is
        // done: a listing is about the item it names (seed 408).
        let mut listed_later: BTreeMap<ListedAt, String> = BTreeMap::new();
        for (id, why) in &s.listed {
            let device_path = s.device.path(*id);
            let other_there = device_path
                .as_ref()
                .and_then(|p| dev.tree.at_path(p))
                .is_some_and(|there| there != *id);
            let hearth_path = s.server.path(*id).map(|p| p.join("/"));
            let mut of_item: BTreeMap<ListedAt, String> = BTreeMap::new();
            list_item(
                &mut of_item,
                why,
                device_path.map(|p| p.join("/")),
                hearth_path,
            );
            for (at, code) in of_item {
                // An item kept back keeps the listing its block gave it:
                // the merge's reason was for a round that is not made
                // (seed 15595: a denied file that Hearth renamed to a
                // name the device cannot hold is listed `denied`, not as
                // a name left behind whose content goes on syncing).
                if kept_back.contains(id) && listed.contains_key(&at) {
                    continue;
                }
                // Nor does an item held by a folder listed once for all it
                // holds get a listing of the merge's (R-E2EE-MOVE: "that
                // listing covers everything waiting on it"; seed 3272,
                // second shape: a name clash in the waiting folder).
                // (Or by a folder above it so held, on Hearth's side: an
                // item Hearth has in the old place of a folder that waits.)
                // (Or by a folder above it so held on the device's side:
                // the waiting mount's own folder on this disk, probe B's
                // shape, seeds 10299 and 9865.)
                let mut covered = false;
                for tree in [&s.server, &s.device] {
                    let mut up = Some(*id);
                    while let Some(at) = up.filter(|at| *at != ROOT) {
                        covered |= held_whole.contains(&at);
                        up = tree.get(at).map(|n| n.parent);
                    }
                }
                // (By Hearth's paths as well: what Hearth has at or below
                // the old place of a folder held whole, though the merge
                // made it a node of its own; the shrunk seed 5539 of the
                // proof on 4901640.)
                covered |= matches!(&at, ListedAt::Hearth(h) if held_whole.iter().any(|held| {
                    self.server
                        .path(*held)
                        .is_some_and(|p| is_within(&nfc(h), &nfc(&p.join("/"))))
                }));
                // (Never an entry of Hearth's under one of the engine's
                // own names: R21 part 1 lists every such entry, held folder
                // or not; seed 62121, `d1/x.hearthtmp` in a folder moved
                // into one the encryption policy refuses.)
                if covered && code != "engine_name" {
                    continue;
                }
                if other_there {
                    listed_later.insert(at, code);
                } else {
                    listed.insert(at, code);
                }
            }
        }
        for (p, why) in &dev.listed {
            if why == "no_longer_shared" {
                listed.insert(p.clone(), why.clone());
            }
            // A folder of the person's at a mount's place stays listed
            // while it is there, shut out (the lead's ruling of
            // 2026-11-29).
            if why == "mount_place_taken"
                && let ListedAt::Device(path) = p
                && lookup(&dev.tree, Namespace::Device(dev.ctx.volume), path)
                    .is_some_and(|folder| shut_out.contains(&folder))
            {
                listed.insert(p.clone(), why.clone());
            }
            // A folder made again for what Hearth holds in it stays
            // listed while that is why it is there (R21 part 3): the
            // merge has no memory, and once the folder is back on both
            // sides it sees nothing to say.
            // (Under the path the folder has when the round is done:
            // Hearth may rename it meanwhile, seed 408.)
            if why == "kept_for_ignored"
                && let ListedAt::Device(path) = p
                && let Some(folder) = lookup(&dev.tree, Namespace::Device(dev.ctx.volume), path)
                && self.server.has(folder)
                && let Some(now) = s.device.path(folder)
                && self
                    .server
                    .subtree(folder)
                    .iter()
                    .any(|below| !s.device.has(*below))
            {
                listed.insert(ListedAt::Device(now.join("/")), why.clone());
            }
        }
        for id in &shut_out {
            if let Some(n) = dev.tree.get(*id) {
                let mut n = n.clone();
                // (A held file whose edit went up as the conflict copy
                // beside Hearth's file at its name keeps the copy's name
                // the round gave it, inside the held folder: the lead's
                // ruling on a file moved into the person's folder at a
                // mount's place whose entry the web deleted and made
                // anew, `send_held_edits`.)
                if let Some(now) = s.device.get(*id)
                    && now.parent == n.parent
                    && hearth_sync_model::name::is_conflict_copy_of(
                        &now.name,
                        &n.name,
                        &dev.ctx.device,
                    )
                {
                    n.name.clone_from(&now.name);
                }
                s.device.nodes.insert(*id, n);
            }
        }
        // (After the shut-out items are back in the outcome: seed 1685.)
        let without_trash = self.keep_without_trash(&dev, &mut s, &mut listed);
        // What stays for want of a trash holds its name too: on Hearth, a
        // newcomer at the name it stands for waits (seed 13984, the lead's
        // ruling: one device item per Hearth path, until the Remove).
        self.newcomers_wait_on_hearth(&dev, &mut s, &mut listed, &without_trash);
        kept_back.extend(without_trash);
        let holders: BTreeSet<NodeId> = kept_back.iter().chain(&shut_out).copied().collect();
        let places: BTreeSet<String> = self
            .mounts
            .iter()
            .filter(|m| m.present)
            .map(|m| m.path.clone())
            .collect();
        Self::keep_places_of_holders(&dev, &mut s, &mut listed, &holders, &places);
        Self::held_rows_give_way(&mut s, &kept_back);

        let server_changes = s.server != self.server;
        let device_changes = s.device != dev.tree;
        if !server_changes && !device_changes {
            let mut listed = listed;
            listed.extend(listed_later);
            self.commit(name, s.base, listed);
            return false;
        }
        let (planned, plan_moves) = self.mass_losses(name, &dev.tree, &s, &self.server);
        let upto = self.trace.steps.len();
        if self.mutant != Mutant::ApprovalIgnoresLaterNews
            && let Some(a) = self
                .devs
                .get_mut(name)
                .and_then(|d| d.mass.approval.as_mut())
        {
            a.watch.catch_up(&self.trace, upto);
        }
        let (approved, afresh) = self.sort_plan(name, &dev, &planned, &plan_moves, &s);
        let crossings = self.mass_change(name, &dev, &approved, &afresh);
        if !crossings.is_empty() {
            // The plan was judged on the counts after any quiet day; they
            // stay so while the pause asks.
            let quiet: Vec<(bool, String)> = dev
                .mass
                .last_change
                .keys()
                .filter(|key| self.quiet_day_since(&dev, key, self.time))
                .cloned()
                .collect();
            // (Each crossing names its mount by its place now: the trace's
            // `Crossing::mount`; the counts know it by identity.)
            let places: BTreeMap<String, String> = crossings
                .keys()
                .map(|(_, id)| (id.clone(), self.place_of_mount(id)))
                .collect();
            if let Some(d) = self.devs.get_mut(name) {
                for key in &quiet {
                    d.mass.counted.remove(key);
                }
                d.paused = Some("mass_change".into());
                // The crossings it names, each item by the path it lost
                // its content at (the lead's MR2: the trace carries them).
                let planned_at: BTreeMap<ItemNo, &str> = planned
                    .iter()
                    .map(|(loss, _, item)| (*item, loss.path.as_str()))
                    .collect();
                d.pause_crossings = crossings
                    .into_iter()
                    .map(
                        |((hearth, mount), items)| hearth_sync_model::trace::Crossing {
                            side: if hearth { "hearth" } else { "device" }.into(),
                            mount: places.get(&mount).cloned().unwrap_or_default(),
                            items: items
                                .iter()
                                .filter_map(|no| {
                                    planned_at
                                        .get(no)
                                        .map(|p| (*p).to_string())
                                        .or_else(|| d.mass.items.path_of(*no).map(str::to_string))
                                })
                                .collect(),
                        },
                    )
                    .collect();
            }
            self.engine(name, EngineAction::Note("paused: mass change".into()));
            return false;
        }
        if dev.fail_next_request {
            let gone: Vec<String> = if self.mutant == Mutant::ListsFailedMountAsGone {
                self.mounts
                    .iter()
                    .filter(|m| m.present)
                    .map(|m| m.path.clone())
                    .collect()
            } else {
                Vec::new()
            };
            if let Some(d) = self.devs.get_mut(name) {
                d.fail_next_request = false;
                for path in gone {
                    d.listed
                        .insert(ListedAt::Device(path), "no_longer_shared".into());
                }
            }
            self.read_feeds(name, false);
            return true;
        }
        if dev.disk_full_next {
            // The disk refuses the round's first write: nothing done.
            if let Some(d) = self.devs.get_mut(name) {
                d.disk_full_next = false;
            }
            self.engine(name, EngineAction::Note("disk full".into()));
            return true;
        }
        // (The guard counts the race's steps as the checker does.)
        let race_start = self.trace.steps.len();
        if self.edit_after_rename(name, &dev, &s) {
            self.count_round(name, race_start);
            return true;
        }
        // Only now that the round goes ahead (seed 924: a round stopped
        // by a full disk left the folder renumbered for the next one).
        self.give_new_entries_new_ids(name, &mut dev, &mut s);
        // The round's listings are known before it acts.
        if let Some(d) = self.devs.get_mut(name) {
            d.listed = listed;
        }
        // What the round really changes is counted for the guard, also
        // when a refused write cuts it short (R1W: counts run on).
        let first_step = self.trace.steps.len();
        // A write refused for its epoch ends the round: its operation is
        // dropped, and the next round resyncs (sync-api 6.8, 8.1).
        let pushed = self.push_to_server(name, &s);
        // A write of this device that changed Hearth ends no plan
        // another device approved: those items stay approved while
        // unchanged, and what the write changed counts afresh there (the
        // lead's ruling MQ12; `count_round`).
        let Some(uploads) = pushed else {
            self.count_round(name, first_step);
            return true;
        };
        self.pull_to_device(name, &dev, &s);
        self.count_round(name, first_step);
        if let Some(d) = self.devs.get_mut(name) {
            d.remote_view = self.server.to_paths_with_ids();
            let mut listed = d.listed.clone();
            listed.extend(listed_later);
            self.commit(name, s.base.clone(), listed);
        }
        if dev.crash_next_round {
            // Killed right after the round's commit; the next start finds
            // everything done (a crash anywhere else is the simulator's
            // business: this stand-in only needs one for its mutant).
            if let Some(d) = self.devs.get_mut(name) {
                d.crash_next_round = false;
                d.after_crash = true;
            }
            self.engine(name, EngineAction::Died);
            if self.mutant == Mutant::ReuploadAfterCrash {
                for (path, hash) in uploads {
                    let entry = self.server.to_paths_with_ids().id_at(&path);
                    self.request(
                        name,
                        RequestKind::Upload { path, entry, hash },
                        Outcome::Done,
                    );
                }
            }
        }
        true
    }

    /// `fault edit-after-rename <n> <content>` (3.7 steps 4 and 5): each
    /// file this round takes off its name or replaces is first moved to
    /// its temporary name. At the n-th such move a program writes the
    /// fault's content into the file there; the stand-in shows the move,
    /// the write and the compare as two steps of its own, and the compare
    /// finds the new content and puts the file back at its name. The
    /// round then ends unfinished, so the next one meets the person's
    /// edit (row B, an edit beats a delete; a conflict copy against a
    /// download). Only a file whose content Hearth holds, or kept of that
    /// very entry, is taken (I1's places; seed 2491: a content Hearth kept
    /// of another entry, a copy, is none of them; after a lost database
    /// only what Hearth's files hold, I12's places, seed 7960): the
    /// program's write overwrites it, and the stand-in loses nothing of
    /// its own that way.
    /// Whether the fault fired.
    fn edit_after_rename(&mut self, name: &str, dev: &Dev, s: &Settled) -> bool {
        let Some((n, content)) = dev.edit_after_rename.clone() else {
            return false;
        };
        // After a lost database, until the settled point, only Hearth's
        // current files: without its history the engine keeps every file
        // whose content they lack as a conflict copy, whatever Hearth's
        // versions hold (I12's places, 3.17, R22; seed 7960: the program's
        // write overwrote the one copy I12 kept of `c5`, which Hearth held
        // only among the entry's versions).
        let safe = |id: NodeId, h: &Hash| {
            self.server.nodes.values().any(|n| n.kind.hash() == Some(h))
                || (!dev.after_db_loss
                    && self
                        .kept
                        .get(&dev.entry_of(id))
                        .is_some_and(|k| k.contains(h)))
        };
        // The round's moves to a temporary name, in the order of ids.
        let moved: Vec<(NodeId, Node)> = dev
            .tree
            .nodes
            .iter()
            .filter(|(id, node)| {
                node.kind.hash().is_some_and(|h| safe(**id, h))
                    && s.device
                        .get(**id)
                        .is_none_or(|out| !out.kind.same_content(&node.kind))
            })
            .map(|(id, node)| (*id, node.clone()))
            .collect();
        let Some((id, node)) = usize::try_from(n)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|k| moved.get(k))
            .cloned()
        else {
            if let Some(d) = self.devs.get_mut(name) {
                d.edit_after_rename = Some((
                    n.saturating_sub(u32::try_from(moved.len()).unwrap_or(u32::MAX)),
                    content,
                ));
            }
            return false;
        };
        let mutant = self.mutant;
        let Some(d) = self.devs.get_mut(name) else {
            return false;
        };
        d.edit_after_rename = None;
        d.tree.nodes.remove(&id);
        d.temporary.insert(content.clone());
        self.engine(
            name,
            EngineAction::Disk("moved to its temporary name; a program wrote into it".into()),
        );
        let time = self.time;
        let Some(d) = self.devs.get_mut(name) else {
            return true;
        };
        d.temporary.remove(&content);
        if mutant == Mutant::RemovesTemporaryUnchecked {
            self.engine(
                name,
                EngineAction::Disk("removed its temporary file".into()),
            );
            return true;
        }
        if node.kind.hash() == Some(&content) {
            // The same bytes: no edit (MQ6); the removal goes on in the
            // next round.
            d.tree
                .insert(id, node.parent, &node.name, node.kind.clone());
            self.engine(
                name,
                EngineAction::Disk("the compare found it unchanged".into()),
            );
        } else {
            let mtime = time + d.skew * 1_000_000;
            d.tree.insert(
                id,
                node.parent,
                &node.name,
                Kind::File {
                    hash: content,
                    mtime,
                },
            );
            self.engine(
                name,
                EngineAction::Disk("the compare found it changed: put back at its name".into()),
            );
        }
        true
    }

    /// "file and file, equal hash -> adopt as one node, no transfer" (3.5):
    /// where the outcome adopts, at a path the disk holds with that very
    /// content (a file), a node of Hearth's other than
    /// the disk's own, the disk's node takes that id before anything is
    /// done, so that nothing on the disk moves (seed 131: after a restore
    /// the adopted files were taken off the disk for one step and put
    /// back the next).
    ///
    /// The disk's file is found as the volume finds a name (seed 20536:
    /// the merge adopts a disk's `f3.txt` as Hearth's `F3.TXT` on a volume
    /// that holds the two as one, and the disk then takes Hearth's
    /// spelling). What is shut out of sync is no candidate (R6: a
    /// departed share's folder stays exactly as it is; seed 24671's
    /// companion: a file in it was taken for Hearth's new file of that
    /// path and content, and lost its place there).
    fn adopt_identities(name: &str, devs: &mut BTreeMap<String, Dev>, dev: &mut Dev, s: &Settled) {
        let mut adopted: BTreeMap<NodeId, NodeId> = BTreeMap::new();
        let shut_out = dev.shut_out();
        let ns = Namespace::Device(dev.ctx.volume);
        for (x, n) in &s.device.nodes {
            if dev.tree.has(*x) {
                continue;
            }
            let Some(path) = s.device.path(*x) else {
                continue;
            };
            let Some(y) = dev
                .tree
                .at_path(&path)
                .or_else(|| lookup(&dev.tree, ns, &path.join("/")))
            else {
                continue;
            };
            if shut_out.contains(&y) {
                continue;
            }
            // Files only: a folder of the disk that Hearth's new folder of
            // that name meets is merged by the round itself, children and
            // all (seed 3183: adopting the folder's id ahead of the round
            // cut its files off their synced rows, and they went up again
            // as new).
            let same = !n.kind.is_folder()
                && dev
                    .tree
                    .get(y)
                    .is_some_and(|here| here.kind.same_content(&n.kind));
            if same && !s.device.has(y) && !adopted.contains_key(&y) {
                adopted.insert(y, *x);
            }
        }
        if adopted.is_empty() {
            return;
        }
        dev.tree.renumber(&adopted);
        if let Some(d) = devs.get_mut(name) {
            d.tree.renumber(&adopted);
        }
    }

    /// The mutant `BaseAtCurrentPlace`: the base row of a new file whose
    /// upload's answer was lost takes the file's present place on the
    /// disk. The unbroken stand-in keeps the place the upload went to.
    fn base_at_current_place(&mut self, name: &str) {
        if self.mutant != Mutant::BaseAtCurrentPlace {
            return;
        }
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        // Each waits until the person moved the file; then the row takes
        // its present place once.
        let waiting = std::mem::take(&mut d.answer_lost);
        for path in waiting {
            let id = d.base.at_path(&path);
            let here = id.and_then(|id| d.tree.get(id).map(|n| (id, n.parent, n.name.clone())));
            let Some((id, parent, now)) = here else {
                d.answer_lost.insert(path);
                continue;
            };
            let Some(row) = d.base.nodes.get_mut(&id) else {
                continue;
            };
            if (row.parent, row.name.as_str()) == (parent, now.as_str()) {
                d.answer_lost.insert(path);
            } else {
                row.parent = parent;
                row.name = now;
            }
        }
    }

    /// R22 part 1: "No id is given out twice". An item the outcome puts on
    /// Hearth whose entry Hearth has had and deleted (row B's edit "is
    /// uploaded again as a new file") is a new entry with a new id: the
    /// stand-in's trees share ids between a device and Hearth, so it says
    /// so here, on both sides, before anything is sent (seed 988: another
    /// device took the new file for the deleted entry edited, and
    /// unlinked a content Hearth had never kept).
    fn give_new_entries_new_ids(&mut self, name: &str, dev: &mut Dev, s: &mut Settled) {
        let mut next = self.next_id;
        let reborn: BTreeMap<NodeId, NodeId> = s
            .server
            .nodes
            .keys()
            .filter(|id| !self.server.has(**id) && self.ever_on_hearth.contains(id))
            .map(|id| {
                next += 1;
                (*id, next)
            })
            .collect();
        self.next_id = next + 1;
        if reborn.is_empty() {
            return;
        }
        for t in [&mut s.server, &mut s.device, &mut s.base, &mut dev.tree] {
            t.renumber(&reborn);
        }
        if let Some(d) = self.devs.get_mut(name) {
            d.tree.renumber(&reborn);
        }
    }

    /// The round's last act: the synced tree and the listings as the
    /// round leaves them, recorded as a step of the engine when either
    /// changed (the checkers read the synced tree before and after each
    /// engine step: I3's second rule, R27).
    fn commit(&mut self, name: &str, mut base: IdTree, mut listed: BTreeMap<ListedAt, String>) {
        let stale = self.mutant == Mutant::RecordsStaleContent;
        listed_once(&mut listed);
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        if stale {
            for (id, row) in &mut base.nodes {
                let new_row = d
                    .base
                    .get(*id)
                    .is_none_or(|was| !was.kind.same_content(&row.kind));
                if let Some(old) = d.before_edit.get(id)
                    && new_row
                    && !old.same_content(&row.kind)
                {
                    row.kind = old.clone();
                }
            }
        }
        // One row per Hearth path: a row kept for an item that no longer
        // stands for Hearth's entry there (its old state, kept for a
        // listing) gives way to the row of the entry Hearth has at that
        // path (seed 36407: Desk's edited file, renamed to a name Hearth
        // refuses, kept its old row at `n1`; the web had made a new `n1`,
        // which Desk synced, and when that was deleted the old row read
        // as the synced tree taking up `c4` again).
        let mut by_path: BTreeMap<Vec<String>, Vec<NodeId>> = BTreeMap::new();
        for id in base.nodes.keys() {
            if let Some(p) = base.path(*id) {
                by_path.entry(p).or_default().push(*id);
            }
        }
        for (p, ids) in by_path {
            let entry_here = |id: &NodeId| self.server.path(*id).as_ref() == Some(&p);
            if ids.len() > 1 && ids.iter().any(entry_here) {
                for id in ids.iter().filter(|id| !entry_here(id)) {
                    let leaf = base.get(*id).is_some_and(|n| !n.kind.is_folder());
                    if leaf {
                        base.nodes.remove(id);
                    }
                }
            }
        }
        // A file the disk refuses to read (in use, a denied path) was not
        // observed by this round: its row keeps what it held, and after a
        // lost database it has none (the lead's ruling of 2026-12-05 on
        // an unread file: "when the read succeeds, equal content is one
        // item"; R27: a row records what the engine observed).
        // The paths are compared in NFC, exactly, as the round's holds
        // compare them: a denied `d3/f4.txt` does not deny the person's
        // `d3/F4.TXT` on a volume that holds the two as one name, so what
        // the round sent from there is recorded (seeds 4773, 12048 and
        // others of the proof on 2d15e0e: the round uploaded the edit,
        // and this lookup by the volume's name kept the old row).
        let unread: Vec<NodeId> = d
            .tree
            .nodes
            .iter()
            .filter(|(_, n)| !n.kind.is_folder())
            .filter(|(id, _)| {
                d.tree.path(**id).is_some_and(|p| {
                    let p = nfc(&p.join("/"));
                    d.in_use.contains_key(&p) || d.denied.iter().any(|q| is_within(&p, q))
                })
            })
            .map(|(id, _)| *id)
            .collect();
        for id in unread {
            match (
                d.base.get(id).map(|n| n.kind.clone()),
                base.nodes.get_mut(&id),
            ) {
                (Some(was), Some(row)) => row.kind = was,
                (None, Some(_)) => {
                    base.nodes.remove(&id);
                }
                _ => {}
            }
        }
        let changed = d.base != base || d.listed != listed;
        d.base = base;
        d.listed = listed;
        for m in self.mounts.iter().filter(|m| m.present) {
            if let Some(root) = lookup(&self.server, Namespace::Hearth, &m.path)
                && d.base.path(root).is_some_and(|p| p.join("/") == m.path)
            {
                d.known_mounts.insert(root);
            }
        }
        let on_hearth = &self.ever_on_hearth;
        d.aliases.retain(|new, _| !on_hearth.contains(new));
        if changed {
            self.engine(name, EngineAction::Note("commit".into()));
        }
    }

    /// Applies the mutant's defect to a settled outcome.
    // One arm per mutant, each a few lines.
    #[allow(clippy::too_many_lines)]
    fn mutate(&mut self, dev: &Dev, s: &mut Settled) {
        match self.mutant {
            Mutant::DropConflictCopy | Mutant::LeavesUnsyncedInTemp => {
                for c in s.copies.clone() {
                    if c.reason == CopyReason::BothEdited {
                        s.server.nodes.remove(&c.id);
                        s.device.nodes.remove(&c.id);
                    }
                }
            }
            Mutant::DuplicateCopy => {
                for c in s.copies.clone() {
                    if let Some(n) = s.server.get(c.id).cloned() {
                        let id = self.next_id;
                        self.next_id += 1;
                        let dup = Node {
                            name: format!("{} copy", n.name),
                            ..n
                        };
                        s.server.nodes.insert(id, dup.clone());
                        s.device.nodes.insert(id, dup);
                    }
                }
            }
            Mutant::TrustMtimes => {
                for c in s.copies.clone() {
                    if c.reason != CopyReason::BothEdited {
                        continue;
                    }
                    // The node the copy came from: same folder, the name the
                    // copy's version wanted.
                    let original = s
                        .server
                        .nodes
                        .iter()
                        .find(|(id, n)| **id != c.id && n.name == c.original_name)
                        .map(|(id, _)| *id);
                    let local_mtime = s.server.get(c.id).map_or(0, |n| n.kind.mtime());
                    s.server.nodes.remove(&c.id);
                    s.device.nodes.remove(&c.id);
                    if let Some(o) = original {
                        let remote_mtime = s.server.get(o).map_or(0, |n| n.kind.mtime());
                        if local_mtime > remote_mtime {
                            let kind = Kind::File {
                                hash: c.hash.clone(),
                                mtime: local_mtime,
                            };
                            for t in [&mut s.server, &mut s.device, &mut s.base] {
                                if let Some(n) = t.nodes.get_mut(&o) {
                                    n.kind = kind.clone();
                                }
                            }
                        }
                    }
                }
            }
            Mutant::NoNfc => {
                // Keeps the on-disk spelling everywhere, so it never
                // corrects itself in a later round.
                for t in [&mut s.server, &mut s.device, &mut s.base] {
                    for (id, n) in &mut t.nodes {
                        if let Some(l) = dev.tree.get(*id)
                            && nfc(&l.name) == n.name
                        {
                            n.name.clone_from(&l.name);
                        }
                    }
                }
            }
            Mutant::RetriesBlindly => {
                for c in s.copies.clone() {
                    if c.reason == CopyReason::BothEdited
                        && let Some(local) = dev.tree.get(c.from)
                    {
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            t.nodes.remove(&c.id);
                            if let Some(n) = t.nodes.get_mut(&c.from) {
                                n.kind = local.kind.clone();
                            }
                        }
                    }
                }
            }
            Mutant::RecordsUnverified => {
                for (id, local) in &dev.tree.nodes {
                    if s.device
                        .get(*id)
                        .is_some_and(|n| !n.kind.same_content(&local.kind))
                        && dev
                            .base
                            .get(*id)
                            .is_some_and(|b| b.kind.same_content(&local.kind))
                    {
                        s.device.nodes.insert(*id, local.clone());
                    }
                }
            }
            Mutant::DeletesFolderOverIgnored => {
                for (id, why) in s.listed.clone() {
                    if why == Listing::KeptForIgnored && self.server.has(id) && !dev.tree.has(id) {
                        for gone in self.server.subtree(id) {
                            s.server.nodes.remove(&gone);
                            s.device.nodes.remove(&gone);
                            s.base.nodes.remove(&gone);
                        }
                        s.listed.remove(&id);
                    }
                }
            }
            Mutant::HidesEngineName => {
                s.listed.retain(|_, why| *why != Listing::EngineName);
            }
            Mutant::HidesKeptFolder => {
                s.listed
                    .retain(|id, why| *why != Listing::KeptForIgnored || !self.server.has(*id));
            }
            Mutant::UploadsIgnored => {
                for (id, n) in &dev.tree.nodes {
                    let ignored = hearth_sync_model::name::is_ignored(
                        &n.name,
                        n.parent == ROOT,
                        n.kind.is_folder(),
                    );
                    // (Once: by the next round Hearth has the name.)
                    if ignored
                        && s.server.has(n.parent)
                        && s.server.child_named(n.parent, &n.name).is_none()
                    {
                        s.server.nodes.insert(*id, n.clone());
                    }
                }
            }
            Mutant::RemovesIgnoredWithFolder => {
                for (id, why) in s.listed.clone() {
                    if why == Listing::KeptForIgnored && !self.server.has(id) {
                        for gone in dev.tree.subtree(id) {
                            s.device.nodes.remove(&gone);
                        }
                        s.listed.remove(&id);
                    }
                }
            }
            Mutant::ListsEditAsClash => {
                for (id, local) in &dev.tree.nodes {
                    if let (Some(theirs), Some(base)) = (self.server.get(*id), dev.base.get(*id))
                        && !local.kind.is_folder()
                        && !local.kind.same_content(&base.kind)
                    {
                        s.server.nodes.insert(*id, theirs.clone());
                        s.device.nodes.insert(*id, local.clone());
                        s.base.nodes.insert(*id, base.clone());
                        s.listed.insert(*id, Listing::NameClash);
                    }
                }
            }
            Mutant::KeepsRefusedEditInPlace => {
                for c in s.copies.clone() {
                    if c.reason == CopyReason::ReadOnly
                        && let Some(local) = dev.tree.get(c.from)
                    {
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            t.nodes.remove(&c.id);
                        }
                        s.listed.remove(&c.id);
                        s.device.nodes.insert(c.from, local.clone());
                        s.listed.insert(c.from, Listing::ReadOnlyEdit);
                    }
                }
            }
            Mutant::FreezesKeptName => {
                for (id, why) in s.listed.clone() {
                    if matches!(why, Listing::DeviceRefused(_))
                        && let Some(local) = dev.tree.get(id)
                    {
                        s.device.nodes.insert(id, local.clone());
                        if let Some(b) = dev.base.get(id) {
                            s.base.nodes.insert(id, b.clone());
                        }
                    }
                }
            }
            Mutant::TouchesListedContent => {
                for (id, why) in s.listed.clone() {
                    // Only once it was listed.
                    let was_listed = s
                        .device
                        .path(id)
                        .is_some_and(|p| dev.listed.contains_key(&ListedAt::Device(p.join("/"))));
                    let other = s
                        .device
                        .nodes
                        .iter()
                        .find(|(o, n)| **o != id && n.kind.hash().is_some())
                        .map(|(_, n)| n.kind.clone());
                    if let (Listing::HearthRefused(_), true, Some(n), Some(kind)) =
                        (why, was_listed, s.device.get(id).cloned(), other)
                        && !n.kind.is_folder()
                    {
                        s.device.nodes.insert(id, Node { kind, ..n });
                    }
                }
            }
            Mutant::RenamesWaitingItem => {
                for (id, why) in s.listed.clone() {
                    // Only once it was listed as waiting.
                    let was_listed = s
                        .server
                        .path(id)
                        .is_some_and(|p| dev.listed.contains_key(&ListedAt::Hearth(p.join("/"))));
                    if let (Listing::NameClash, true, false, Some(n)) =
                        (why, was_listed, s.device.has(id), s.server.get(id).cloned())
                    {
                        let stamp = Stamp::local(n.kind.mtime(), dev.ctx.utc_offset_secs);
                        let name = conflict_name(&n.name, &dev.ctx.device, stamp, 1, 250);
                        let renamed = Node { name, ..n };
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            t.nodes.insert(id, renamed.clone());
                        }
                        s.listed.remove(&id);
                    }
                }
            }
            Mutant::ResurrectsDeleted => {
                for (id, local) in &dev.tree.nodes {
                    let unchanged = dev
                        .base
                        .get(*id)
                        .is_some_and(|b| b.kind.same_content(&local.kind));
                    if unchanged
                        && !local.kind.is_folder()
                        && !self.server.has(*id)
                        && !s.server.has(*id)
                        && s.server.has(local.parent)
                    {
                        s.server.nodes.insert(*id, local.clone());
                        s.device.nodes.insert(*id, local.clone());
                    }
                }
            }
            Mutant::SanitizeRefusedNames => {
                for (id, why) in s.listed.clone() {
                    // Only once it was listed: "fixing" the name later.
                    let was_listed = s
                        .device
                        .path(id)
                        .is_some_and(|p| dev.listed.contains_key(&ListedAt::Device(p.join("/"))));
                    if let Listing::HearthRefused(_) = why
                        && was_listed
                        && let Some(n) = s.device.get(id).cloned()
                    {
                        let clean: String = n
                            .name
                            .chars()
                            .map(|c| if c == '\\' || c.is_control() { '_' } else { c })
                            .collect();
                        let clean = if clean.trim().is_empty()
                            || clean.eq_ignore_ascii_case(".htaccess")
                            || clean.eq_ignore_ascii_case(".part")
                        {
                            format!("_{clean}")
                        } else {
                            clean
                        };
                        let fixed = Node { name: clean, ..n };
                        s.device.nodes.insert(id, fixed.clone());
                        s.server.nodes.insert(id, fixed.clone());
                        s.base.nodes.insert(id, fixed);
                        s.listed.remove(&id);
                    }
                }
            }
            _ => {}
        }
    }

    /// Items under a path Hearth refuses or the device may not touch keep
    /// their state on both sides and are listed (I10).
    ///
    /// Returns the nodes kept back; `held_whole` gets those held by a
    /// folder listed once for all it holds, `became` the files of the
    /// device that took a new entry of Hearth's (`send_held_edits`), each
    /// with that entry's id.
    // One pass over the outcome, in the order the comments give; each
    // part reads what the one before it kept back.
    #[allow(clippy::too_many_lines)]
    fn hold_back(
        &self,
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
        held_whole: &mut BTreeSet<NodeId>,
        became: &mut BTreeMap<NodeId, NodeId>,
        refused_copies: &mut BTreeSet<NodeId>,
    ) -> Vec<NodeId> {
        // The listing names the refusal that decided the item (the lead on
        // seed 10749): a create Hearth answered `e2ee_required` keeps that
        // reason, ahead of a path refusal Hearth took up after it, which
        // this device never asked about; a folder never sent because the
        // path was refused already carries that refusal's code.
        let mut blocked: Vec<(String, String)> = dev
            .e2ee_refused
            .iter()
            .map(|p| (p.clone(), "e2ee_required".to_string()))
            .collect();
        blocked.extend(
            self.refused
                .iter()
                .map(|(p, c)| (p.clone(), format!("refused:{c}"))),
        );
        blocked.extend(dev.denied.iter().map(|p| (p.clone(), "denied".to_string())));
        // A file in use is held back as a denied path is: nothing is put
        // into it, nothing read from it (3.10); listed `in_use`, which
        // the round makes true by its two refusals ([`Self::refused_in_use`]).
        // Ahead of the holds of a mount: behind one it is the ordinary
        // in-use row all the same, listed itself (the lead's ruling of
        // 2026-12-04, point 6).
        blocked.extend(dev.in_use.keys().map(|p| (p.clone(), "in_use".to_string())));
        // A mount whose folder the person removed (the lead, 2026-12-02)
        // is not synced here at all, on either side, wherever Hearth
        // moves it (ahead of a place taken: the mount is listed for its
        // missing folder, the person's item at its place for the place): nothing of it is deleted on Hearth, nothing
        // downloaded back (`roots_missing`).
        blocked.extend(dev.roots_missing.iter().filter_map(|root| {
            self.server
                .path(*root)
                .map(|p| (nfc(&p.join("/")), "mount_root_missing".to_string()))
        }));
        // And one that waits for a name (`name_clash`, the lead on seed
        // 46119): kept on Hearth as it is, the same way.
        blocked.extend(
            self.mounts_waiting_for_a_name(dev)
                .into_iter()
                .filter_map(|root| {
                    self.server
                        .path(root)
                        .map(|p| (nfc(&p.join("/")), "name_clash".to_string()))
                }),
        );
        // A folder of the person's shut out at a mount's place (the
        // lead's ruling `mount_place_taken`) stays local as a folder
        // Hearth refused does: what the person moves into it waits with
        // it (seed 4299: `d1` moved into the shut-out `Team` after a lost
        // database was deleted on Hearth); and the mount waiting on Hearth
        // is not synced here at all, so what another hand moved into it
        // waits too, the person's delete of it among them (seed 23873:
        // nothing is written into the mount, the ruling's I3).
        blocked.extend(dev.listed.iter().filter_map(|(at, why)| match at {
            ListedAt::Device(p) if why == "mount_place_taken" => {
                Some((nfc(p), "mount_place_taken".to_string()))
            }
            _ => None,
        }));
        // So does a departed share's folder (R6) for an item of home the
        // person moved into it before it left: it waits there (seed 24616).
        blocked.extend(dev.departed.keys().filter_map(|id| {
            dev.tree
                .path(*id)
                .map(|p| (nfc(&p.join("/")), "no_longer_shared".to_string()))
        }));
        if blocked.is_empty() {
            return Vec::new();
        }
        let ids: BTreeSet<NodeId> = s
            .server
            .nodes
            .keys()
            .chain(self.server.nodes.keys())
            .chain(s.device.nodes.keys())
            .chain(dev.tree.nodes.keys())
            .copied()
            .collect();
        // The mount that waits at a place the person's folder holds has
        // its own folder on this disk somewhere else, where the device
        // knew it (probe B: Hearth moved the mount onto the person's
        // folder). That folder is the device's end of the waiting mount:
        // what is in it waits with the mount, held by the one listing
        // of its root, never merged item by item (seeds 10299, 17438,
        // 37640, 9865: a new file in it was listed `read_only_create`
        // against Hearth's entry at the same place in the mount).
        let waiting_ends: Vec<(String, String)> = blocked
            .iter()
            .filter(|(_, r)| r == "mount_place_taken")
            .filter_map(|(place, _)| {
                let root = lookup(&self.server, Namespace::Hearth, place)?;
                let here = nfc(&dev.tree.path(root)?.join("/"));
                (here != *place).then(|| (place.clone(), here))
            })
            .collect();
        // The roots of the mounts so kept and synced where they are (case
        // (b)): held for their place alone, they cover nothing in them.
        let synced_roots: BTreeSet<NodeId> = waiting_ends
            .iter()
            .filter(|_| self.mutant != Mutant::HoldsUnsentEdits)
            .filter_map(|(place, _)| lookup(&self.server, Namespace::Hearth, place))
            .collect();
        let mut blocked_nodes: Vec<NodeId> = Vec::new();
        // Each with the blocked path that covers it and the reason.
        let mut blocked_why: Vec<(NodeId, String, String)> = Vec::new();
        for id in ids {
            if dev.leaving.contains(&id) {
                continue;
            }
            let paths: Vec<String> = [
                self.server.path(id),
                s.server.path(id),
                dev.tree.path(id),
                s.device.path(id),
            ]
            .into_iter()
            .flatten()
            .map(|p| nfc(&p.join("/")))
            .collect();
            // A refused path is Hearth's, a denied one the device's own.
            let local_paths: Vec<String> = [dev.tree.path(id), s.device.path(id)]
                .into_iter()
                .flatten()
                .map(|p| nfc(&p.join("/")))
                .collect();
            // A mount whose folder is missing holds what Hearth has in it.
            let hearth_paths: Vec<String> = [self.server.path(id), s.server.path(id)]
                .into_iter()
                .flatten()
                .map(|p| nfc(&p.join("/")))
                .collect();
            // A synced item the disk still holds, which Hearth moved to a
            // place the disk denies, cannot follow there: R42, point 4,
            // "otherwise it stays where it is", as for a folder the device
            // cannot hold by its name (the lead's plan ruling on seed
            // 20983). It is held by the denial at Hearth's place, where
            // the round meant to put it (seed 64928 of the spans on
            // fa74156: the web moved a folder of sixty files into a folder
            // at the path of a file the disk denies, and the merge took
            // them off the disk, a mass removal the guard paused for).
            // Only an item Hearth moved there since it was synced: one whose
            // synced row is in the denied place already is the disk's own
            // case (seed 3861: the person moved it out by a swap of names).
            let moved_in = self
                .server
                .path(id)
                .zip(dev.base.path(id))
                .filter(|_| dev.tree.has(id))
                .map(|(hearth, row)| (nfc(&hearth.join("/")), nfc(&row.join("/"))));
            let moved_into = |b: &str| {
                moved_in
                    .as_ref()
                    .is_some_and(|(hearth, row)| is_within(hearth, b) && !is_within(row, b))
            };
            // A row the merge would take up for a file the disk refuses
            // to read is decided by that refusal, ahead of a path Hearth
            // refuses there: nothing was sent, so Hearth's refusal decided
            // nothing (the lead on seed 10749: the listing names the
            // refusal that decided), and the row stays unread (seeds 5754
            // and 16108 of the proof on 2d15e0e: a denied file of a lost
            // database at a path Hearth refuses kept neither a row nor a
            // listing, the refusal's hold finding nothing to change).
            let unread = (s.base.get(id) != dev.base.get(id))
                .then(|| dev.tree.path(id).map(|p| nfc(&p.join("/"))))
                .flatten()
                .and_then(|here| {
                    blocked.iter().find(|(b, r)| {
                        matches!(r.as_str(), "in_use" | "denied") && is_within(&here, b)
                    })
                });
            let found = blocked.iter().find(|(b, r)| {
                // (A file in use is the one on the disk at that path now.)
                let here: Vec<String> = dev
                    .tree
                    .path(id)
                    .map(|p| nfc(&p.join("/")))
                    .into_iter()
                    .collect();
                // (A departed share's folder holds back only an item of
                // home on the disk inside it, by its synced row, and what
                // Hearth has below such an item that the round would put
                // in there: Hearth's old place, with all below it, is left
                // as it is and not downloaded, the folder's one listing
                // covering it (the lead's principle on seeds 29999 and
                // 5539; seed 46812: a file the web copied into Hearth's
                // `d2`, which waits in `Team (2)`, was written into the
                // departed folder). What the share's return brings is
                // R6's, not this.)
                // (By Hearth's tree: an ancestor of the item there is an
                // item of home that waits on the disk inside the folder.)
                let mut arriving: Vec<String> = Vec::new();
                if self
                    .server
                    .path(id)
                    .is_some_and(|p| !is_within(&nfc(&p.join("/")), b))
                {
                    let mut up = self.server.get(id).map(|n| n.parent);
                    while let Some(a) = up.filter(|a| *a != ROOT) {
                        if let Some(p) = dev.tree.path(a).map(|p| nfc(&p.join("/")))
                            && dev.base.has(a)
                            && is_within(&p, b)
                        {
                            arriving.push(p);
                            break;
                        }
                        up = self.server.get(a).map(|n| n.parent);
                    }
                }
                let candidates = match r.as_str() {
                    "denied" if moved_into(b) => return true,
                    "denied" => &local_paths,
                    "in_use" => &here,
                    "no_longer_shared" if dev.base.has(id) => &here,
                    "no_longer_shared" => &arriving,
                    "mount_root_missing" | "name_clash" => &hearth_paths,
                    _ => &paths,
                };
                // (The waiting end holds what the disk has in it now: an
                // item of Hearth's the round would put there is another
                // item that wants the place, `newcomers_at_waiting_ends`.)
                // The lead's ruling of 2026-12-04 on seed 21045, case
                // (b): a mount this device already syncs, moved on
                // Hearth to a place the person's folder holds, "keeps
                // its old place on the device ... and its content syncs
                // both ways by identity through that pair"; only "the
                // person's folder stays untouched ... nothing of it sent
                // or merged". There the hold has the mount's root (its
                // place) and what the disk has in the person's folder,
                // and nothing of the mount's content.
                // (The mutant freezes such a mount whole, with every
                // unsent edit in its folder, as the model did before.)
                let end = waiting_ends.iter().find(|(place, _)| place == b);
                if r == "mount_place_taken"
                    && end.is_some()
                    && self.mutant != Mutant::HoldsUnsentEdits
                {
                    let root = lookup(&self.server, Namespace::Hearth, b);
                    let persons = lookup(&dev.tree, Namespace::Device(dev.ctx.volume), b);
                    let below = |tree: &IdTree, top: Option<NodeId>| {
                        top.is_some_and(|top| tree.subtree(top).contains(&id))
                    };
                    return root == Some(id)
                        || below(&dev.tree, persons)
                        || below(&s.device, persons);
                }
                candidates.iter().any(|p| is_within(p, b))
                    || (r == "mount_place_taken"
                        && end.is_some_and(|(_, end)| here.iter().any(|p| is_within(p, end))))
            });
            let Some((root, reason)) = unread.or(found) else {
                continue;
            };
            // A refused or denied path: the stand-in holds back
            // everything the device would do there, on both sides (a
            // simpler stand-in than a real engine, which could still
            // follow Hearth's own changes; the simulator plays it for
            // real).
            // (So is a row the merge would take up for a file the disk
            // refuses to read: nothing read it, so nothing is known of it
            // but its listing, the lead's ruling of 2026-12-05 on an
            // unread file.)
            let unread_row = matches!(reason.as_str(), "in_use" | "denied")
                && s.base.get(id) != dev.base.get(id);
            let changes = s.server.get(id) != self.server.get(id)
                || s.device.get(id) != dev.tree.get(id)
                || unread_row;
            if !changes {
                continue;
            }
            match self.server.get(id) {
                Some(n) => s.server.nodes.insert(id, n.clone()),
                None => s.server.nodes.remove(&id),
            };
            // An item of the device's whose entry Hearth moved into a mount
            // whose folder the person removed, or into one that waits for
            // a name (seed 46119), is, to this device, gone from Hearth
            // (the merge saw it so): what the merge made of it on the disk
            // stands, an unsent edit going up as new, and Hearth keeps the
            // entry (seeds 4127, 5061, 9157, 9276: kept at its old place,
            // it was neither on Hearth there nor listed).
            let moved_into_missing = matches!(reason.as_str(), "mount_root_missing" | "name_clash")
                && dev
                    .tree
                    .path(id)
                    .is_some_and(|p| !is_within(&nfc(&p.join("/")), root))
                && self
                    .server
                    .path(id)
                    .is_some_and(|p| is_within(&nfc(&p.join("/")), root));
            if moved_into_missing {
                continue;
            }
            match dev.tree.get(id) {
                Some(n) => s.device.nodes.insert(id, n.clone()),
                None => s.device.nodes.remove(&id),
            };
            match dev.base.get(id) {
                Some(n) => s.base.nodes.insert(id, n.clone()),
                None => s.base.nodes.remove(&id),
            };
            blocked_nodes.push(id);
            // (A folder listed once for all in it holds the rest without
            // listings of their own: `held_whole`, for the merge's.)
            if matches!(
                reason.as_str(),
                "e2ee_required"
                    | "mount_place_taken"
                    | "no_longer_shared"
                    | "mount_root_missing"
                    | "name_clash"
            ) && !synced_roots.contains(&id)
            {
                held_whole.insert(id);
            }
            blocked_why.push((id, root.clone(), reason.clone()));
        }
        // (A mount this device syncs at its old place, case (b), does
        // not wait: its entries are written like any other's.)
        let waiting_mounts: Vec<String> = blocked
            .iter()
            .filter(|(_, r)| r == "mount_place_taken")
            .map(|(place, _)| place.clone())
            .filter(|place| {
                self.mutant == Mutant::HoldsUnsentEdits
                    || !waiting_ends.iter().any(|(at, _)| at == place)
            })
            .collect();
        let sent = self.send_held_edits(dev, s, &blocked_why, &waiting_mounts, became);
        // (The entries the device's files took are held where the files
        // are, as the files were.)
        blocked_nodes.extend(became.values().copied());
        // What is unchanged in a folder of the disk that took a folder
        // made new in home keeps the entry Hearth has in the waiting
        // mount: Hearth's move of it waits as before, and it points there
        // itself now that the folder above it no longer does (the ruling's
        // "Unchanged items below a moved folder follow the rows they
        // followed before").
        for old in became.keys() {
            for child in dev.tree.children(*old) {
                let held_already = blocked_why.iter().any(|(id, _, _)| *id == child);
                let mount = waiting_mounts.iter().find(|mount| {
                    self.server
                        .path(child)
                        .is_some_and(|p| is_within(&nfc(&p.join("/")), mount))
                });
                if let (false, false, Some(mount)) =
                    (held_already, became.contains_key(&child), mount)
                {
                    blocked_nodes.push(child);
                    blocked_why.push((child, mount.clone(), "mount_place_taken".to_string()));
                }
            }
        }
        let frozen = self.mutant == Mutant::HoldsUnsentEdits;
        Self::newcomers_at_waiting_ends(dev, s, listed, &waiting_ends, became, frozen);
        self.newcomers_wait_on_hearth(dev, s, listed, &blocked_nodes);
        // What waits with a folder held whole covers the folders held
        // for it: they are listed nothing of their own (the lead's ruling
        // on seed 29999).
        let covered: BTreeSet<NodeId> = blocked_why
            .iter()
            .filter(|(_, _, r)| {
                matches!(
                    r.as_str(),
                    "e2ee_required" | "mount_place_taken" | "no_longer_shared"
                )
            })
            .map(|(id, _, _)| *id)
            .collect();
        let kept_folders = self.keep_folders_of_kept_back(dev, s, listed, &blocked_nodes, &covered);
        // What Hearth moved into a place the disk denies while the disk
        // keeps it where it was (`denied_paths`): the topmost such item is
        // listed, `other_name` here and the denial at Hearth's place; what
        // went along inside it is covered by its folder's pair, as R10
        // has a folder's contents go on under the old name (a listing of
        // its own would point through that pair back at the kept folder,
        // which the disk does not deny).
        let moved_into_denied: BTreeSet<NodeId> = blocked_why
            .iter()
            .filter(|(id, root, reason)| {
                reason == "denied"
                    && dev
                        .tree
                        .path(*id)
                        .is_some_and(|p| !is_within(&nfc(&p.join("/")), root))
                    && self
                        .server
                        .path(*id)
                        .is_some_and(|p| is_within(&nfc(&p.join("/")), root))
            })
            .map(|(id, _, _)| *id)
            .collect();
        for (id, root, reason) in &blocked_why {
            if moved_into_denied.contains(id)
                && dev
                    .tree
                    .get(*id)
                    .is_some_and(|n| moved_into_denied.contains(&n.parent))
            {
                continue;
            }
            // Listed on the side whose path the block covers; when the
            // other side has the item under another path, a pointer there
            // (docs/model-needs.md, "One item under two paths").
            // By the paths the item has when the round is done: a folder
            // above it may move in this very round and carry it along
            // (seed 43), or be kept for its sake after all (seed 1240:
            // listed before its folder was kept, the item had no path
            // and no listing).
            let device = s.device.path(*id).map(|p| p.join("/"));
            let hearth = s.server.path(*id).map(|p| p.join("/"));
            let device_in = device.as_ref().is_some_and(|d| is_within(&nfc(d), root));
            let hearth_in = hearth.as_ref().is_some_and(|h| is_within(h, root));
            // (A folder refused `e2ee_required`, or shut out at a mount's
            // place, is listed once, as the folder; what is in it is held
            // by that listing: the lead.)
            if matches!(reason.as_str(), "mount_root_missing" | "name_clash") {
                // (Listed once, on Hearth's side, as the mount's root;
                // the device has no item of its own for it.)
                if let Some(h) = &hearth
                    && nfc(h) == *root
                {
                    listed.insert(ListedAt::Hearth(h.clone()), reason.clone());
                }
                continue;
            }
            if let (true, Some(d)) = (device_in, &device)
                && (!matches!(
                    reason.as_str(),
                    "e2ee_required" | "mount_place_taken" | "no_longer_shared"
                ) || nfc(d) == *root)
            {
                listed.insert(ListedAt::Device(d.clone()), reason.clone());
            }
            // (A mount that waits for the device's folder at its place is
            // listed once, as its root, on Hearth's side too: what Hearth
            // has in it is covered by that listing; seed 21272.)
            if let (true, Some(h)) = (hearth_in, &hearth)
                && reason != "no_longer_shared"
                && (reason != "mount_place_taken" || nfc(h) == *root)
            {
                // (Hearth's entry at the name of a file in use that has no
                // synced row (a lost database) is another item than the
                // file, which nothing read: `name_clash` beside the file's
                // own listing, the lead's ruling of 2026-12-05.)
                let hearths = if reason == "in_use" && !dev.base.has(*id) {
                    "name_clash".to_string()
                } else {
                    reason.clone()
                };
                listed.insert(ListedAt::Hearth(h.clone()), hearths);
            }
            if let (Some(d), Some(h)) = (&device, &hearth) {
                // (Hearth's old place of an item waiting in a folder
                // refused `e2ee_required` is listed nothing of its own:
                // the folder's listing covers it, the lead's R-E2EE-MOVE.)
                // (Nor one moved into the person's folder at a mount's
                // place: the lead's ruling on seed 5539, read as
                // R-E2EE-MOVE.)
                if device_in
                    && !hearth_in
                    && !matches!(
                        reason.as_str(),
                        "e2ee_required" | "no_longer_shared" | "mount_place_taken"
                    )
                {
                    listed.insert(ListedAt::Hearth(h.clone()), format!("other_name:{d}"));
                } else if hearth_in && !device_in {
                    listed.insert(ListedAt::Device(d.clone()), format!("other_name:{h}"));
                } else if !device_in && !hearth_in && (reason == "denied" || reason == "in_use") {
                    // Kept back for where the round meant to put it: Hearth
                    // moved it to a place that stands, through a pair, for
                    // one the disk denies (seed 8044). Hearth's item cannot
                    // come here; the device's keeps its place.
                    listed.insert(ListedAt::Hearth(h.clone()), reason.clone());
                    listed.insert(ListedAt::Device(d.clone()), format!("other_name:{h}"));
                }
            }
            // A new item of the device's that the round meant to send to
            // a place Hearth refuses writes at, which its path on the disk
            // stands for through a folder's pair (seed 23595: the folder
            // renamed to a name Hearth refuses keeps Hearth's entry, and
            // what is in it syncs by identity into that entry). It stays
            // here, listed for the refusal, which the listing reads
            // through the pair.
            if let (Some(d), None, false, false) = (&device, &hearth, device_in, hearth_in)
                && reason.starts_with("refused:")
            {
                listed.insert(ListedAt::Device(d.clone()), reason.clone());
            }
        }
        // What a synced item moved into a folder held whole left on
        // Hearth, its old place and all below it, is listed nothing of its
        // own: the folder's one listing covers it (the lead's ruling on
        // seed 5539; its shrunk form again: a `name_clash` the merge made
        // inside Hearth's old place stayed listed).
        for (id, root, reason) in &blocked_why {
            if !matches!(
                reason.as_str(),
                "e2ee_required" | "mount_place_taken" | "no_longer_shared"
            ) {
                continue;
            }
            let moved_in = [dev.tree.path(*id), s.device.path(*id)]
                .into_iter()
                .flatten()
                .any(|p| is_within(&nfc(&p.join("/")), root));
            let Some(old) = s.server.path(*id).map(|p| nfc(&p.join("/"))) else {
                continue;
            };
            if moved_in && !is_within(&old, root) {
                listed
                    .retain(|at, _| !matches!(at, ListedAt::Hearth(h) if is_within(&nfc(h), &old)));
            }
        }
        // Nor a conflict copy of a kept-back item: the item's conflict is
        // not settled while it is kept back, so the merge would make the
        // copy again every round (I9: one copy per losing version; I7: no
        // sync loop). The copy is known by the node it was made from,
        // never by a name: a kept-back item may be renamed on one side
        // (seed 320, the runaway that filled the memory).
        for c in s.copies.clone() {
            // (A copy that is the item itself, renamed to step aside, is
            // not a new node and is kept back with the item: seed 3243.)
            if c.id != c.from && blocked_nodes.contains(&c.from) && !dev.tree.has(c.id) {
                s.server.nodes.remove(&c.id);
                s.device.nodes.remove(&c.id);
                s.base.nodes.remove(&c.id);
                s.listed.remove(&c.id);
            }
        }
        // Whatever was kept back may have lost its folder to an act the
        // person made around it: such orphans go (this stand-in keeps
        // trees well formed; the simulator plays denied paths for real).
        for t in [&mut s.server, &mut s.device, &mut s.base] {
            loop {
                let orphans: Vec<NodeId> = t
                    .nodes
                    .iter()
                    .filter(|(_, n)| {
                        n.parent != ROOT && !t.get(n.parent).is_some_and(|p| p.kind.is_folder())
                    })
                    .map(|(id, _)| *id)
                    .collect();
                if orphans.is_empty() {
                    break;
                }
                for id in orphans {
                    t.nodes.remove(&id);
                }
            }
        }
        // A blocked item never leaves a conflict copy behind half made.
        let keep: BTreeSet<NodeId> = s.server.nodes.keys().copied().collect();
        s.device.nodes.retain(|id, n| {
            keep.contains(id)
                || dev.tree.has(*id)
                || !n.name.contains(" (conflict ")
                || s.listed.contains_key(id)
                // (The copy of a held edit the rights refuse is whole: the
                // person's own file under the copy's name,
                // `restore_beside_the_copy`.)
                || sent.copies.contains(id)
        });
        // A download that this round no longer makes leaves no synced row
        // behind: the synced tree records only what the disk will hold,
        // or held as synced already (the review's finding 3, seed 13692:
        // a row with no file under it read as the person's delete, and
        // the folder above went to Hearth's trash with a version the
        // device never had).
        let rows: Vec<NodeId> = s.base.nodes.keys().copied().collect();
        for id in rows {
            if s.device.has(id) || dev.tree.has(id) {
                continue;
            }
            match dev.base.get(id) {
                Some(old) => s.base.nodes.insert(id, old.clone()),
                None => s.base.nodes.remove(&id),
            };
        }
        // A held edit whose row the mount's rights refuse (the lead's
        // ruling of 2026-12-04, point 3; `send_held_edits`): the file
        // that stays for R9, and the conflict copy the person may not
        // create on Hearth, this round's and those of earlier rounds that
        // still wait behind the hold, are each listed themselves.
        // (An earlier round's copy by the id the disk has it under; this
        // round's by the id the file had until now.)
        refused_copies.retain(|id| {
            !dev.base.has(*id)
                && !self.server.has(*id)
                && dev.tree.path(*id).is_some_and(|p| {
                    let p = nfc(&p.join("/"));
                    // (In the person's folder at a mount's place.)
                    blocked
                        .iter()
                        .any(|(place, r)| r == "mount_place_taken" && is_within(&p, place))
                })
        });
        for id in sent
            .refused
            .iter()
            .chain(refused_copies.iter())
            .chain(sent.copies.iter())
            .copied()
        {
            // (A copy under the name the round gives it, beside Hearth's
            // version: `restore_beside_the_copy`.)
            if let Some(p) = s.device.path(id).or_else(|| dev.tree.path(id)) {
                listed.insert(ListedAt::Device(p.join("/")), "read_only_edit".into());
            }
        }
        refused_copies.extend(sent.copies);
        // (So does the file that stays for R9 once its row is gone with
        // the folder Hearth deleted: it waits here, listed, as long as
        // the hold has it. The plain shape of the seventh review's
        // finding 5: listed in the round that met the delete, and in
        // none after it.)
        refused_copies.extend(sent.refused);
        // Contract (p) refuses a folder "while Hearth has no entry of that
        // name there": once another device's item has the name, the
        // folder, still never sent (and not sent again until a policy item
        // or a listing of home), waits as a name clash with that item, on
        // both ends (R4; the span's seed 69077: another device's file
        // `d14`).
        let hearth_names = self.server.to_paths();
        for p in &dev.e2ee_refused {
            if hearth_names.get(p).is_some() {
                for at in [ListedAt::Device(p.clone()), ListedAt::Hearth(p.clone())] {
                    if let Some(why) = listed.get_mut(&at)
                        && why == "e2ee_required"
                    {
                        *why = "name_clash".into();
                    }
                }
            }
        }
        // What holds its name on the device this round: the kept-back
        // items and the folders kept for them.
        blocked_nodes.extend(kept_folders);
        blocked_nodes
    }

    /// sync.md 3.10: an item the disk reports in use "is listed 'in use'
    /// after two failures in a row for that reason ...; before that, it is
    /// retried with backoff like a transient error". The round that holds
    /// such a file back tries it, is refused, tries again at once (the
    /// stand-in's backoff takes no time) and is refused again: two
    /// refusals, recorded before the listing shows. Later rounds keep the
    /// listing; the stand-in has no slow timer, so it tries no more.
    fn refused_in_use(&mut self, name: &str, dev: &Dev, listed: &BTreeMap<ListedAt, String>) {
        for (path, (refusals, ..)) in &dev.in_use {
            let held = listed.iter().any(|(at, code)| {
                code == "in_use" && matches!(at, ListedAt::Device(p) if nfc(p) == *path)
            });
            if !held {
                continue;
            }
            let on_disk = lookup(&dev.tree, Namespace::Device(dev.ctx.volume), path)
                .and_then(|id| dev.tree.path(id))
                .map_or_else(|| path.clone(), |p| p.join("/"));
            for _ in *refusals..2 {
                self.engine(
                    name,
                    EngineAction::DiskRefused {
                        path: on_disk.clone(),
                        reason: "in_use".into(),
                    },
                );
            }
            if let Some(d) = self.devs.get_mut(name)
                && let Some((n, ..)) = d.in_use.get_mut(path)
            {
                *n = (*n).max(2);
            }
        }
    }

    /// The review's finding 5 (seed 15434): a kept-back item put back on
    /// Hearth where it was may meet there a newcomer the round meant to
    /// put at that very name (the device's new folder, an item it moved
    /// there). The kept-back item holds its name; the newcomer is the one
    /// that waits, as on the device's side ([`Self::keep_places_of_holders`]):
    /// one Hearth has elsewhere goes back to where Hearth has it, a new
    /// one is not made there; on the device it stays as it is, listed
    /// `name_clash`, and Hearth's copy points at it.
    /// The content the round agreed on for `id`: its synced row's, when
    /// the device and Hearth hold that same content after the round.
    /// `None` when they differ or one of the three lacks the item: then
    /// nothing was agreed, and the old synced row stands.
    fn agreed_content(s: &Settled, id: NodeId) -> Option<Kind> {
        let row = s.base.get(id)?;
        let both = [s.device.get(id)?, s.server.get(id)?];
        both.iter()
            .all(|n| n.kind.same_content(&row.kind))
            .then(|| row.kind.clone())
    }

    fn newcomers_wait_on_hearth(
        &self,
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
        kept_back: &[NodeId],
    ) {
        // Each pass sends one newcomer back; there are fewer of them than
        // nodes. A newcomer sent back holds its own old name in turn: what
        // the round meant to move onto that name waits too (seed 2844: a
        // rotation of three names around a denied path).
        let mut holders: Vec<NodeId> = kept_back.to_vec();
        for _ in 0..=s.server.nodes.len() {
            // A holder's name on Hearth; where Hearth no longer has it (a
            // file Hearth deleted that stays here for want of a trash), the
            // name it has here, in NFC: the Hearth name it stands for (seed
            // 13984).
            let held: BTreeSet<(NodeId, String)> = holders
                .iter()
                .filter_map(|id| s.server.get(*id).or_else(|| s.device.get(*id)))
                .map(|n| (n.parent, nfc(&n.name)))
                .collect();
            let newcomer = s.server.nodes.iter().find_map(|(id, n)| {
                (!holders.contains(id) && held.contains(&(n.parent, nfc(&n.name)))).then_some(*id)
            });
            let Some(id) = newcomer else { return };
            holders.push(id);
            // One the device does not hold yet (a download the round
            // meant to make) waits on Hearth, with all it holds, listed
            // there (seed 27254: it was listed at a device path the disk
            // did not have).
            if !dev.tree.has(id) {
                for gone in s.device.subtree(id) {
                    s.device.nodes.remove(&gone);
                    s.base.nodes.remove(&gone);
                }
                match self.server.get(id) {
                    Some(there) => {
                        s.server.nodes.insert(id, there.clone());
                    }
                    None => {
                        for gone in s.server.subtree(id) {
                            s.server.nodes.remove(&gone);
                        }
                    }
                }
                if let Some(h) = s.server.path(id).map(|p| p.join("/")) {
                    listed.insert(ListedAt::Hearth(h), "name_clash".into());
                }
                continue;
            }
            // Only the name waits (`name_clash` on the device, the pointer
            // on Hearth): the content the round agreed on still syncs
            // through the pair, both ways (the lead's ruling on seed 3861).
            // So the item goes back to its place on Hearth with that
            // content, and its synced row keeps its old place with it.
            let agreed = Self::agreed_content(s, id);
            match self.server.get(id) {
                Some(there) => {
                    let mut back = there.clone();
                    if let Some(kind) = &agreed {
                        back.kind = kind.clone();
                    }
                    s.server.nodes.insert(id, back);
                }
                None => {
                    for gone in s.server.subtree(id) {
                        s.server.nodes.remove(&gone);
                    }
                }
            }
            let row = match (dev.base.get(id), &agreed, self.server.has(id)) {
                (Some(old), Some(kind), true) => {
                    let mut row = old.clone();
                    row.kind = kind.clone();
                    Some(row)
                }
                (old, _, _) => old.cloned(),
            };
            match row {
                Some(row) => s.base.nodes.insert(id, row),
                None => s.base.nodes.remove(&id),
            };
            if let Some(d) = s.device.path(id).map(|p| p.join("/")) {
                if let Some(h) = s.server.path(id).map(|p| p.join("/")) {
                    listed.insert(ListedAt::Hearth(h), format!("other_name:{d}"));
                }
                listed.insert(ListedAt::Device(d), "name_clash".into());
            }
        }
    }

    /// The lead's rulings of 2026-12-04: "Holds keep names and moves, never
    /// unsent content (14152, 46119)", and on seed 28211 "without
    /// exception". A file of Hearth's held at a mount's place
    /// (`mount_place_taken`: in the person's folder the mount arrived on,
    /// or in the mount's own folder waiting where the device knew it,
    /// probe B) keeps its place and the person's move, but its unsent
    /// edit is sent as the ordinary row would send it:
    ///
    /// - Hearth's entry unchanged (its content the synced one), in a place
    ///   this device syncs: the edit of that entry, wherever Hearth holds
    ///   it now. The synced row takes the new content and keeps its old
    ///   place, so the move still waits and the edit is not sent twice.
    /// - Hearth's entry changed meanwhile: a conflict copy of the edit
    ///   beside it (3.5.1). The device's file is that copy from then on
    ///   (`became`), and Hearth's entry, with its change, is an item the
    ///   device does not hold yet.
    /// - Hearth's entry gone, or inside a mount that waits (the ruling's
    ///   points 1 and 2; nothing is written into such a mount, I3): the
    ///   edit goes up as new at the file's last synced path, under a
    ///   conflict copy's name if that name is taken. A folder of that path
    ///   that Hearth no longer has there is made new, under the same
    ///   name, or the folder Hearth now has at that name is used.
    ///
    /// Where the row needs a right its mount does not give, the plan's
    /// permission rows apply (the ruling's point 3 as the lead corrected
    /// it; 3.5 Permissions). An entry the person may not update, or one
    /// Hearth changed, where a copy may be created beside it: the copy
    /// goes up and Hearth's version comes down at its name. Where it may
    /// not: Hearth's version comes down all the same, and the device's
    /// file, where the hold has it, is the conflict copy on the device
    /// only, under an id of its own and without a row (`copies`),
    /// listed `read_only_edit`. A new file that may not be created
    /// stays untouched, listed so too (R9; `refused`).
    ///
    /// A file the person made, with no entry yet, in a folder Hearth
    /// moved into a waiting mount goes up as new at its path on the
    /// disk, by the same walk (point 4). A file of Hearth's that holds
    /// the name of a folder of the path steps aside under a conflict
    /// copy's name (point 5; 3.5 Creations, "file and folder"). A file
    /// the disk reports in use never comes here: `hold_back` puts
    /// `in_use` before the hold (point 6; 3.10).
    ///
    /// The device's file goes on standing for what was sent, so that the
    /// person's move still waits and nothing is sent a second time once
    /// the hold ends. A file whose entry is gone, with every folder of
    /// its path that is gone too, comes back under the ids its rows have:
    /// the round gives them new ones on both sides
    /// (`give_new_entries_new_ids`). Otherwise the new entry has an id of
    /// its own, and the device's file takes it: `became` gets the pair
    /// (old id, new id), which `sync_device` applies to the disk's tree
    /// and the synced rows. The outcome's trees carry the new id already.
    ///
    /// Returns the files whose row the rights refused, and the copies
    /// kept on the device only.
    #[allow(clippy::too_many_lines)]
    fn send_held_edits(
        &self,
        dev: &Dev,
        s: &mut Settled,
        held: &[(NodeId, String, String)],
        waiting_mounts: &[String],
        became: &mut BTreeMap<NodeId, NodeId>,
    ) -> HeldSent {
        let mut next = self
            .next_id
            .max(s.server.next_id())
            .max(s.device.next_id())
            .max(s.base.next_id());
        // The rights at `id` on Hearth: the mount rule of the nearest
        // mount root above it, every right in home. (The mounts as they
        // are now: the device's own context is filled in per round, and
        // read from `dev.ctx` the rules were empty, every right given;
        // the probe of an edit held with its entry in a read-only mount
        // was written into that mount.)
        let mounts = self.context(dev).mounts;
        let rights = |tree: &IdTree, id: NodeId| -> u8 {
            let mut up = Some(id);
            while let Some(at) = up.filter(|at| *at != ROOT) {
                if let Some(rule) = mounts.iter().find(|m| m.root == at) {
                    return rule.perms;
                }
                up = tree.get(at).map(|n| n.parent);
            }
            perms::ALL
        };
        // Whether Hearth has entry `id` inside a mount that waits for a
        // place on this device.
        let in_waiting_mount = |id: NodeId| {
            self.server.path(id).is_some_and(|p| {
                let p = nfc(&p.join("/"));
                waiting_mounts.iter().any(|mount| is_within(&p, mount))
            })
        };
        // The device's file `old` is, from this round on, the new entry
        // `node` of Hearth's with id `new`: the outcome's trees say so,
        // the file where the disk has it, the row at Hearth's place where
        // the synced tree knows the folder.
        let take_entry = |s: &mut Settled, old: NodeId, new: NodeId, node: Node| {
            if let Some(on_disk) = s.device.nodes.remove(&old) {
                s.device.nodes.insert(new, on_disk);
            }
            s.base.nodes.remove(&old);
            if node.parent == ROOT || s.base.has(node.parent) {
                s.base.nodes.insert(new, node.clone());
            }
            s.server.nodes.insert(new, node);
        };
        let shut_out = dev.shut_out();
        // Whether Hearth's entry `id` is the root of a mount that waits.
        let waiting_root = |id: NodeId| {
            self.server
                .path(id)
                .is_some_and(|p| waiting_mounts.contains(&nfc(&p.join("/"))))
        };
        let mut out = HeldSent::default();
        for (id, _, reason) in held {
            if reason != "mount_place_taken" || self.mutant == Mutant::HoldsUnsentEdits {
                continue;
            }
            let Some(here) = dev.tree.get(*id).filter(|n| !n.kind.is_folder()) else {
                continue;
            };
            let synced = dev.base.get(*id);
            if synced.is_some_and(|row| row.kind.is_folder() || here.kind.same_content(&row.kind)) {
                continue;
            }
            // The folders the disk has above the file, the top one first.
            let mut on_disk: Vec<(NodeId, String)> = Vec::new();
            let mut up = here.parent;
            while let Some(folder) = dev.tree.get(up).filter(|_| up != ROOT) {
                on_disk.push((up, nfc(&folder.name)));
                up = folder.parent;
            }
            on_disk.reverse();
            // A file the person made, with no entry on Hearth yet (the
            // ruling's point 4): sent only from a folder Hearth moved
            // into the waiting mount. In the person's own folder at the
            // place, or in the mount's own folder where the device knew
            // it, it is that folder's content and waits with it.
            if synced.is_none()
                && (self.server.has(*id)
                    || on_disk
                        .iter()
                        .any(|(folder, _)| shut_out.contains(folder) || waiting_root(*folder))
                    || !on_disk.iter().any(|(folder, _)| in_waiting_mount(*folder)))
            {
                continue;
            }
            let stamp = Stamp::local(here.kind.mtime(), dev.ctx.utc_offset_secs);
            // A name free in `parent` on Hearth and, where the device has
            // that folder, on its disk: `name`, or a conflict copy's.
            let copy_name = |s: &Settled, parent: NodeId, name: &str, stamp: Stamp| -> String {
                (1..=u32::MAX)
                    .map(|i| conflict_name(name, &dev.ctx.device, stamp, i, 250))
                    .find(|c| {
                        s.server.child_named(parent, c).is_none()
                            && s.device.child_named(parent, c).is_none()
                    })
                    .unwrap_or_default()
            };
            let free_name = |s: &Settled, parent: NodeId, name: &str| -> String {
                if s.server.child_named(parent, name).is_none() {
                    return name.to_string();
                }
                copy_name(s, parent, name, stamp)
            };
            let entry = self
                .server
                .get(*id)
                .filter(|_| synced.is_some() && !in_waiting_mount(*id))
                .cloned();
            match (entry, synced) {
                (Some(entry), Some(synced)) => {
                    let unchanged = entry.kind.same_content(&synced.kind);
                    let may_update = rights(&self.server, *id) & perms::UPDATE != 0;
                    let may_create = rights(&self.server, entry.parent) & perms::CREATE != 0;
                    if unchanged && may_update {
                        s.server.nodes.insert(
                            *id,
                            Node {
                                kind: here.kind.clone(),
                                ..entry
                            },
                        );
                        s.base.nodes.insert(
                            *id,
                            Node {
                                kind: here.kind.clone(),
                                ..synced.clone()
                            },
                        );
                    } else if may_create {
                        // Row A where Hearth changed the entry; and 3.5's
                        // permission row where the person may not update
                        // it: "local edit of a read-only file -> remote
                        // version restored at the name; the edit kept as
                        // a conflict copy beside it". The copy goes up
                        // beside the entry, and the device's file is that
                        // copy from now on, where it is: the hold keeps
                        // its place. Hearth's entry, an item the device
                        // no longer holds, comes down at its name.
                        let copy = Node {
                            parent: entry.parent,
                            name: free_name(s, entry.parent, &entry.name),
                            kind: here.kind.clone(),
                        };
                        // (On the device the copy is named for the file it is
                        // made of, where the hold has it.)
                        let on_device_name = copy_name(s, here.parent, &here.name, stamp);
                        take_entry(s, *id, next, copy);
                        Self::restore_beside_the_copy(
                            s,
                            *id,
                            next,
                            here,
                            &entry,
                            synced,
                            &on_device_name,
                        );
                        became.insert(*id, next);
                        next += 1;
                    } else {
                        // The same rows where the person may not create
                        // beside the entry: the copy "stays local,
                        // listed" (the ruling's point 3, corrected: the
                        // plan's permission rows as written). The file is
                        // the copy, an item of its own with no entry, and
                        // is listed `read_only_edit` itself for as long
                        // as it waits here (`Dev::refused_copies`).
                        if let Some(on_disk) = s.device.nodes.remove(id) {
                            s.device.nodes.insert(next, on_disk);
                        }
                        s.base.nodes.remove(id);
                        let on_device_name = copy_name(s, here.parent, &here.name, stamp);
                        Self::restore_beside_the_copy(
                            s,
                            *id,
                            next,
                            here,
                            &entry,
                            synced,
                            &on_device_name,
                        );
                        out.copies.insert(next);
                        became.insert(*id, next);
                        next += 1;
                    }
                }
                (_, synced) => {
                    // The folders of the path the file goes up at, the
                    // top one first: its last synced path, or for a file
                    // the person made the path the disk has it at.
                    let path = match synced {
                        Some(row) => {
                            let mut path: Vec<(NodeId, String)> = Vec::new();
                            let mut up = row.parent;
                            while let Some(above) = dev.base.get(up).filter(|_| up != ROOT) {
                                path.push((up, above.name.clone()));
                                up = above.parent;
                            }
                            path.reverse();
                            path
                        }
                        None => on_disk,
                    };
                    // (Under the name the file has on the device now:
                    // the lead's plan ruling of 2026-12-04 on row B.1's
                    // wording, "goes up new in its last synced FOLDER
                    // under the name the file has on the device now".)
                    let leaf = nfc(&here.name);
                    // Where on Hearth the file goes: below the folders
                    // Hearth still has of that path, and the ones made new
                    // for it (`made`). `by_rows` says that every folder so
                    // far is the entry its row names, at its row's place.
                    let mut parent = ROOT;
                    let mut made: Vec<(NodeId, Node)> = Vec::new();
                    let mut by_rows = true;
                    // A file of Hearth's that holds a folder's name of the
                    // path and steps aside for it: (its id, its new name).
                    let mut aside: Vec<(NodeId, String)> = Vec::new();
                    let mut name_kept = false;
                    // The folders made under a conflict copy's name
                    // because Hearth's file keeps theirs.
                    let mut stepped_aside: Vec<NodeId> = Vec::new();
                    // The folders of the disk that take a folder made new:
                    // (the id the disk has it under, the new entry's).
                    let mut taken_over: BTreeMap<NodeId, NodeId> = BTreeMap::new();
                    for (folder, name) in path {
                        // (By identity, wherever Hearth holds it now.)
                        if s.server.get(folder).is_some_and(|n| n.kind.is_folder())
                            && !in_waiting_mount(folder)
                        {
                            parent = folder;
                            made.clear();
                            aside.clear();
                            by_rows = true;
                            continue;
                        }
                        let holder = s.server.child_named(parent, &name);
                        if let Some(other) =
                            holder.filter(|o| s.server.get(*o).is_some_and(|n| n.kind.is_folder()))
                        {
                            parent = other;
                            by_rows = false;
                            continue;
                        }
                        // A file of Hearth's holds the name (the ruling's
                        // point 5: the plan's ordinary row, 3.5
                        // Creations, "file and folder -> the folder keeps
                        // the name; the file becomes a conflict copy on
                        // its own side and is then synced under that
                        // name"): Hearth's file is renamed there, which
                        // needs the rights of a move.
                        if let Some(file) = holder {
                            let may_move = rights(&s.server, file) & perms::DELETE != 0
                                && rights(&s.server, parent) & perms::CREATE != 0;
                            let Some(node) = s.server.get(file).filter(|_| may_move) else {
                                // The lead's ruling on seed 21452, built
                                // behind a hold too (the seventh review's
                                // finding 5): "the version committed on
                                // Hearth keeps the name and the local one
                                // steps aside ... made on Hearth under
                                // that name with what is in it (it needs
                                // only CREATE). Where the mount gives no
                                // CREATE either, the folder stays on the
                                // device". Hearth's file is never moved.
                                if rights(&s.server, parent) & perms::CREATE == 0 {
                                    name_kept = true;
                                    break;
                                }
                                made.push((
                                    next,
                                    Node {
                                        parent,
                                        name: copy_name(s, parent, &name, stamp),
                                        kind: Kind::Folder,
                                    },
                                ));
                                stepped_aside.push(next);
                                parent = next;
                                next += 1;
                                by_rows = false;
                                continue;
                            };
                            let stamp = Stamp::local(node.kind.mtime(), dev.ctx.utc_offset_secs);
                            aside.push((file, copy_name(s, parent, &name, stamp)));
                        }
                        // The folder's own id where Hearth has no entry of
                        // it any more: it comes back as the row's item,
                        // under a new id.
                        let as_row = by_rows && !self.server.has(folder) && !s.server.has(folder);
                        let new = if as_row {
                            folder
                        } else {
                            next += 1;
                            next - 1
                        };
                        // The disk still has the folder, outside the
                        // person's folder at the place, while Hearth moved
                        // its entry into the waiting mount (or it is a
                        // folder the person made below such a one): the
                        // disk's folder is the new one in home from here
                        // on; what is unchanged in it keeps its entry and
                        // points into the mount (`hold_back`).
                        if !as_row
                            && dev.tree.has(folder)
                            && !shut_out.contains(&folder)
                            && (in_waiting_mount(folder) || !self.server.has(folder))
                        {
                            taken_over.insert(folder, new);
                        } else {
                            by_rows = as_row;
                        }
                        made.push((
                            new,
                            Node {
                                parent,
                                name,
                                kind: Kind::Folder,
                            },
                        ));
                        parent = new;
                    }
                    // Hearth's file may not be moved aside and nothing
                    // may be created beside it: the edit stays local,
                    // listed, as below.
                    if name_kept {
                        if synced.is_some() {
                            out.refused.push(*id);
                        }
                        continue;
                    }
                    let first_new = made.first().map_or(parent, |(_, n)| n.parent);
                    if rights(&s.server, first_new) & perms::CREATE == 0 {
                        // "local edit of a file Hearth deleted, no right
                        // to create -> stays local, listed (R9)".
                        if synced.is_some() {
                            out.refused.push(*id);
                        }
                        continue;
                    }
                    for (file, name) in aside {
                        for tree in [&mut s.server, &mut s.device, &mut s.base] {
                            if let Some(node) = tree.nodes.get_mut(&file) {
                                node.name.clone_from(&name);
                            }
                        }
                    }
                    for (folder, node) in &made {
                        // (A folder that stepped aside is new on both
                        // sides: the device makes it too, empty, where
                        // it has the folder above; the file's move into
                        // it waits with the hold.)
                        if stepped_aside.contains(folder)
                            && (node.parent == ROOT || s.device.has(node.parent))
                        {
                            s.device.nodes.insert(*folder, node.clone());
                            s.base.nodes.insert(*folder, node.clone());
                        }
                        if let Some(row) = dev.base.get(*folder) {
                            s.base.nodes.insert(*folder, row.clone());
                        }
                        if let Some(on_disk) = dev.tree.get(*folder) {
                            s.device.nodes.insert(*folder, on_disk.clone());
                        }
                        s.server.nodes.insert(*folder, node.clone());
                    }
                    // (Every item in a folder taken over follows it.)
                    s.device.renumber(&taken_over);
                    s.base.renumber(&taken_over);
                    became.extend(taken_over);
                    // (A folder the person made has no row yet: it gets
                    // the one of the entry made for it.)
                    for (folder, node) in made {
                        if s.device.has(folder) && !s.base.has(folder) {
                            s.base.nodes.insert(folder, node);
                        }
                    }
                    let node = Node {
                        parent,
                        name: free_name(s, parent, &leaf),
                        kind: here.kind.clone(),
                    };
                    // (Where Hearth's file keeps the name, the device's
                    // file goes up as the conflict copy beside it, and on
                    // the device it "takes the copy's name once inside the
                    // held folder and its move waits with the folder": the
                    // lead's ruling on a file moved into the person's
                    // folder at a mount's place whose entry the web
                    // deleted and made anew.)
                    let copy_named = (node.name != leaf).then(|| node.name.clone());
                    let on_device = if by_rows && !self.server.has(*id) {
                        s.base.nodes.insert(*id, node.clone());
                        s.server.nodes.insert(*id, node);
                        *id
                    } else {
                        take_entry(s, *id, next, node);
                        became.insert(*id, next);
                        next += 1;
                        next - 1
                    };
                    if let (Some(name), Some(file)) =
                        (copy_named, s.device.nodes.get_mut(&on_device))
                    {
                        file.name = name;
                    }
                }
            }
        }
        out
    }

    /// The lead's ruling on point 3's conflict copy (2026-12-04): "On
    /// Hearth the copy goes up beside the entry at the entry's Hearth
    /// place, where CREATE allows; Hearth's version is restored at the
    /// file's device place. On the device both files stay where the hold
    /// has them (inside the held folder), and both moves wait with the
    /// folder ... Where CREATE is refused too, the copy stays on the
    /// device, listed." In the outcome `s`: the held file (now `copy`)
    /// takes `copys_name` in its folder, and Hearth's entry `id` comes
    /// down at the file's place `here` with its content, its synced row
    /// where it was (the move waits).
    fn restore_beside_the_copy(
        s: &mut Settled,
        id: NodeId,
        copy: NodeId,
        here: &Node,
        entry: &Node,
        synced: &Node,
        copys_name: &str,
    ) {
        if let Some(file) = s.device.nodes.get_mut(&copy) {
            file.name = copys_name.to_string();
        }
        s.device.nodes.insert(
            id,
            Node {
                parent: here.parent,
                name: here.name.clone(),
                kind: entry.kind.clone(),
            },
        );
        s.base.nodes.insert(
            id,
            Node {
                kind: entry.kind.clone(),
                ..synced.clone()
            },
        );
    }

    /// Probe B's waiting end (a mount's own folder kept where the device
    /// knew it while the mount waits at a place the person's folder
    /// holds) keeps its place on the disk: an item of Hearth's new to this
    /// device that the round would put at that place, or in it, is another
    /// item that wants the name. It waits on Hearth, listed `name_clash`
    /// (R42: a name another item holds is a name the device cannot give;
    /// seeds 395 and 3350: Hearth moved the mount onto the person's
    /// folder, another device made a home folder at the mount's old name,
    /// and the stand-in held that folder as part of the waiting end,
    /// listed nothing).
    ///
    /// A file of the disk in the waiting end that took a new entry this
    /// round (`became`: its held edit went up as that entry) is no
    /// newcomer: the disk has it, under the id it had before (the probe of
    /// an edit held while Hearth changed its entry: read as a newcomer,
    /// the person's file was taken off the disk once its copy was sent).
    fn newcomers_at_waiting_ends(
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
        waiting_ends: &[(String, String)],
        became: &BTreeMap<NodeId, NodeId>,
        frozen: bool,
    ) {
        let on_disk: BTreeSet<NodeId> = became.values().copied().collect();
        for (place, end) in waiting_ends {
            // (Not what Hearth has in the mount itself: that comes down
            // into the folder, case (b) of the ruling on seed 21045.)
            let of_the_mount = |id: NodeId| {
                s.server
                    .path(id)
                    .is_some_and(|p| is_within(&nfc(&p.join("/")), place))
            };
            let newcomers: Vec<(NodeId, String)> = s
                .device
                .nodes
                .keys()
                .filter(|id| !dev.tree.has(**id) && !on_disk.contains(*id) && s.server.has(**id))
                .filter(|id| frozen || !of_the_mount(**id))
                .filter_map(|id| {
                    let p = nfc(&s.device.path(*id)?.join("/"));
                    is_within(&p, end).then_some((*id, p))
                })
                .collect();
            for (id, p) in newcomers {
                s.device.nodes.remove(&id);
                s.base.nodes.remove(&id);
                if p == *end
                    && let Some(h) = s.server.path(id)
                {
                    listed.insert(ListedAt::Hearth(h.join("/")), "name_clash".into());
                }
            }
        }
    }

    /// A folder that holds a kept-back item stays on the side that keeps
    /// the item, whatever the round would do with the folder: an item
    /// that cannot be synced is "left untouched on the side that has
    /// it" (I10), and a folder cannot go while something remains in it.
    /// The folder is listed `holds_listed` (seed 8177: a denied file was
    /// removed from the disk with the folder Hearth had deleted around
    /// it), unless the item waits with a folder held whole (`covered`):
    /// that folder's one listing covers it (the lead on seed 29999).
    fn keep_folders_of_kept_back(
        &self,
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
        kept_back: &[NodeId],
        covered: &BTreeSet<NodeId>,
    ) -> Vec<NodeId> {
        let mut kept_folders = Vec::new();
        for id in kept_back {
            let own_listing = !covered.contains(id);
            // On the device: the folders above it, as they are there.
            let mut at = dev.tree.get(*id).map_or(ROOT, |n| n.parent);
            while at != ROOT {
                let Some(folder) = dev.tree.get(at) else {
                    break;
                };
                // A folder of Hearth's that the round puts at this one's
                // place and name is this folder from now on ("folder and
                // folder: one folder", 3.5): what stays in it stays in
                // that one, and nothing is kept beside it (seed 1240: the
                // device kept its own folder next to Hearth's of the same
                // name, and listed it as held for the item in it).
                let key = one_name_key(dev.ctx.volume, &folder.name);
                let twin = s
                    .device
                    .nodes
                    .iter()
                    .find(|(other, n)| {
                        **other != at
                            && n.kind.is_folder()
                            && n.parent == folder.parent
                            && one_name_key(dev.ctx.volume, &n.name) == key
                    })
                    .map(|(other, _)| *other);
                if let (false, Some(twin)) = (s.device.has(at), twin) {
                    for t in [&mut s.device, &mut s.base] {
                        for n in t.nodes.values_mut() {
                            if n.parent == at {
                                n.parent = twin;
                            }
                        }
                    }
                } else if !s.device.has(at) {
                    s.device.nodes.insert(at, folder.clone());
                    // And its synced row, so that the kept-back item's own
                    // row is no orphan and the folder no new folder of the
                    // device's (the review's finding 4, seed 10593; R44:
                    // "an item with a row in the synced tree ... gets its
                    // ordinary row of 3.5").
                    if let Some(row) = dev.base.get(at) {
                        s.base.nodes.insert(at, row.clone());
                    }
                    kept_folders.push(at);
                    if let Some(p) = dev.tree.path(at)
                        && !s.server.has(at)
                        && own_listing
                    {
                        listed.insert(ListedAt::Device(p.join("/")), "holds_listed".into());
                    }
                }
                at = folder.parent;
            }
            // On Hearth: likewise.
            let mut at = self.server.get(*id).map_or(ROOT, |n| n.parent);
            while at != ROOT {
                let Some(folder) = self.server.get(at) else {
                    break;
                };
                if !s.server.has(at) {
                    self.join_new_twin_on_hearth(s, at, folder);
                    s.server.nodes.insert(at, folder.clone());
                    if let Some(row) = dev.base.get(at) {
                        s.base.nodes.insert(at, row.clone());
                    }
                    if let Some(p) = self.server.path(at)
                        && !s.device.has(at)
                        && own_listing
                    {
                        listed.insert(ListedAt::Hearth(p.join("/")), "holds_listed".into());
                    }
                    // A file the round would create at the folder's name
                    // meets the creation row "file and folder: the
                    // folder keeps the name; the file becomes a conflict
                    // copy" (3.5), on both sides (seed 315).
                    let rivals: Vec<NodeId> = s
                        .server
                        .nodes
                        .iter()
                        .filter(|(o, n)| {
                            **o != at
                                && n.parent == folder.parent
                                && n.name == folder.name
                                && !n.kind.is_folder()
                        })
                        .map(|(o, _)| *o)
                        .collect();
                    for rival in rivals {
                        let Some(n) = s.server.get(rival).cloned() else {
                            continue;
                        };
                        let stamp = Stamp::local(n.kind.mtime(), dev.ctx.utc_offset_secs);
                        // One of the first names is free: the folder
                        // holds fewer entries than there are numbers.
                        let name = (1..=u32::MAX)
                            .map(|i| conflict_name(&n.name, &dev.ctx.device, stamp, i, 250))
                            .find(|c| s.server.child_named(n.parent, c).is_none())
                            .unwrap_or_default();
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            if let Some(node) = t.nodes.get_mut(&rival) {
                                node.name.clone_from(&name);
                            }
                        }
                    }
                }
                at = folder.parent;
            }
        }
        kept_folders
    }

    /// For [`Self::keep_folders_of_kept_back`]: a new folder the round makes
    /// on Hearth at the name of the folder `at` (`folder`) that Hearth keeps
    /// for a kept-back item is that folder ("folder and folder: one
    /// folder", 3.5), as on the device: Hearth keeps its folder, and the
    /// device's new one is that folder from now on, by its id
    /// (`adopt_folders` gives the disk's folder the id). Seed 3832: the
    /// person deleted `n12` with a file in it at a path Hearth refuses
    /// writes at, and made `n12` again; the round could not make the new
    /// folder beside the kept one.
    fn join_new_twin_on_hearth(&self, s: &mut Settled, at: NodeId, folder: &Node) {
        let twin = s
            .server
            .nodes
            .iter()
            .find(|(other, n)| {
                **other != at
                    && !self.server.has(**other)
                    && n.kind.is_folder()
                    && n.parent == folder.parent
                    && n.name == folder.name
            })
            .map(|(other, _)| *other);
        let Some(twin) = twin else {
            return;
        };
        for t in [&mut s.server, &mut s.device, &mut s.base] {
            if let Some(node) = t.nodes.remove(&twin) {
                t.nodes.insert(at, node);
            }
            for n in t.nodes.values_mut() {
                if n.parent == twin {
                    n.parent = at;
                }
            }
        }
    }

    /// An item the device keeps for itself this round (`holders`: what is
    /// kept back, and the folders of departed shares) holds its name on
    /// the device. An item of Hearth's that the round would put at that
    /// name is the clash and waits,
    /// listed (3.8; R10: "If Hearth later has another item that wants
    /// the old name in that folder, that one is the name clash and
    /// waits"); one that is on the device already under another name
    /// keeps that name (R10; R6 says the same of a departed share's
    /// folder). Without this the stand-in put the arriving file on top
    /// of the kept-back one and lost its content (seed 4201).
    fn keep_places_of_holders(
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
        holders: &BTreeSet<NodeId>,
        places: &BTreeSet<String>,
    ) {
        let volume = dev.ctx.volume;
        // An item made to keep its name here holds that name in turn:
        // what the round meant to put there waits too (seed 16134: a
        // rotation of three names seen from a device that denies one of
        // them; Hearth's newcomer at the name the second item keeps was
        // put on top of it).
        let mut holders = holders.clone();
        // Each pass makes one more item wait or stay; the bound guards
        // against a fault of this stand-in.
        for _ in 0..=s.device.nodes.len() {
            let held: Vec<(NodeId, NodeId, String)> = holders
                .iter()
                .filter_map(|id| s.device.get(*id).map(|n| (*id, n)))
                .map(|(id, n)| (id, n.parent, one_name_key(volume, &n.name)))
                .collect();
            let clash = s.device.nodes.iter().find_map(|(id, n)| {
                (!holders.contains(id)
                    && held.iter().any(|(_, parent, key)| {
                        *parent == n.parent && *key == one_name_key(volume, &n.name)
                    }))
                .then_some(*id)
            });
            let Some(id) = clash else { return };
            holders.insert(id);
            let hearth = s.server.path(id).map(|p| p.join("/"));
            let Some(here) = dev.tree.get(id).cloned() else {
                // (Where it would land in a folder refused `e2ee_required`,
                // it waits with that folder, covered by its one listing:
                // R-E2EE-MOVE; seed 3272, second shape.)
                // (So in any folder held whole, by the lead's principle
                // of 2026-12-02: one at a mount's place too; the shrunk
                // seed 5539 of the proof on 4901640.)
                let in_refused = s.device.path(id).is_some_and(|p| {
                    let p = nfc(&p.join("/"));
                    dev.e2ee_refused.iter().any(|f| is_within(&p, f))
                        || listed.iter().any(|(at, why)| {
                            matches!(at, ListedAt::Device(f)
                                if matches!(why.as_str(), "e2ee_required" | "mount_place_taken" | "no_longer_shared")
                                    && *f != p
                                    && is_within(&p, &nfc(f)))
                        })
                });
                // Not here yet: it stays on Hearth, with all it holds.
                for gone in s.device.subtree(id) {
                    s.device.nodes.remove(&gone);
                    s.base.nodes.remove(&gone);
                }
                // (A mount's root that waits for a folder of the person's
                // at its place is listed `mount_place_taken` too: the
                // engine lists both ends. The place is compared exactly,
                // contract (o): a home folder that differs from the
                // person's folder in case only is R42's, `name_clash`;
                // seed 33687.)
                let taken = hearth.as_ref().is_some_and(|h| {
                    places.contains(&nfc(h))
                        && listed.iter().any(|(at, why)| {
                            why == "mount_place_taken"
                                && matches!(at, ListedAt::Device(p) if nfc(p) == nfc(h))
                        })
                });
                if let Some(h) = hearth.filter(|_| !in_refused) {
                    let why = if taken {
                        "mount_place_taken"
                    } else {
                        "name_clash"
                    };
                    listed.insert(ListedAt::Hearth(h), why.into());
                }
                continue;
            };
            // Here already, elsewhere: it keeps the name it has here.
            if let Some(n) = s.device.nodes.get_mut(&id) {
                n.parent = here.parent;
                n.name.clone_from(&here.name);
            }
            let agreed = s
                .server
                .get(id)
                .zip(s.device.get(id))
                .filter(|(on_hearth, on_disk)| on_hearth.kind.same_content(&on_disk.kind))
                .map(|(on_hearth, _)| on_hearth.kind.clone());
            // Synced under the name it keeps here, unless that place on
            // Hearth is another entry's once the round is done: the synced
            // tree is by Hearth's paths, and a row there would stand for
            // that entry. Then it is synced at its own place on Hearth,
            // which the pair names as well (the merge's rule of seed 39393,
            // `settled_base`, for an item this stand-in makes keep its name
            // after the merge: seed 23582, a rotation of three names on
            // APFS with one of them refused; `hold_back` put the entry the
            // device's name points at back there, the row met that entry's
            // row and was dropped, and the item went up again as new).
            let place_is_anothers = s.server.nodes.iter().any(|(other, n)| {
                *other != id && n.parent == here.parent && n.name == nfc(&here.name)
            });
            let (row_parent, row_name) = match s.server.get(id) {
                Some(there) if place_is_anothers => (there.parent, there.name.clone()),
                _ => (here.parent, nfc(&here.name)),
            };
            match (agreed, dev.base.get(id)) {
                (Some(kind), _) => s.base.insert(id, row_parent, &row_name, kind),
                (None, Some(old)) => {
                    s.base.nodes.insert(id, old.clone());
                }
                (None, None) => {
                    s.base.nodes.remove(&id);
                }
            }
            if let (Some(h), Some(d)) = (hearth, s.device.path(id)) {
                listed.insert(ListedAt::Device(d.join("/")), format!("other_name:{h}"));
                listed.insert(ListedAt::Hearth(h), "name_clash".into());
            }
        }
    }

    /// A kept-back item keeps its old synced row, so that the next merge
    /// decides it as before; but where the round gives that row's place
    /// to another entry (Hearth moved or deleted the kept item, and the
    /// device's own move of another item there went up), the synced tree
    /// would hold two rows at one path, and a tree by path shows only one
    /// of them (seeds 19530 and 23599: the kept row showed through again
    /// later and read as a row that took up a content). The kept row then
    /// moves to the place the item has on the disk (or, where the synced
    /// tree knows no folder there, its entry's place on Hearth: seed
    /// 16178), with its old content:
    /// Hearth no longer has the entry at the old place, so the next merge
    /// still follows Hearth's move there (row C's outcome) and still
    /// applies Hearth's delete (row D's), and the person's own edit still
    /// reads as one.
    fn held_rows_give_way(s: &mut Settled, kept_back: &[NodeId]) {
        for id in kept_back {
            let (Some(row), Some(here)) = (s.base.get(*id).cloned(), s.device.get(*id).cloned())
            else {
                continue;
            };
            let taken = |parent: NodeId, name: &str, base: &IdTree| {
                base.nodes
                    .iter()
                    .any(|(o, n)| o != id && n.parent == parent && n.name == name)
            };
            if !taken(row.parent, &row.name, &s.base) {
                continue;
            }
            let name = nfc(&here.name);
            let folder_known = here.parent == ROOT || s.base.has(here.parent);
            if folder_known && !taken(here.parent, &name, &s.base) {
                s.base.insert(*id, here.parent, &name, row.kind);
                continue;
            }
            // The disk's place is in a folder the synced tree has no row
            // for (one kept local: refused `e2ee_required`, shut out at a
            // mount's place): the row goes to the entry's place on Hearth
            // instead, with its old content, so the next merge still reads
            // the person's move from there (seed 16178: Lap moved `n4`
            // into a refused folder while Phone-1 moved it on Hearth, and
            // Lap's own rename of another file to `n4` then went up; the
            // two rows at `d1/n4` hid the new one).
            if let Some(there) = s.server.get(*id).cloned() {
                let folder_known = there.parent == ROOT || s.base.has(there.parent);
                if folder_known && !taken(there.parent, &there.name, &s.base) {
                    s.base.insert(*id, there.parent, &there.name, row.kind);
                }
            }
        }
    }

    /// The files the round planned in `s` would delete or overwrite, from
    /// the device's disk `tree_before` and Hearth's `server_before`, one
    /// `Loss` each (side, mount, path, content), read step by step as the
    /// checker reads them (R1W: "the stand-in and the generator count the
    /// same"; one function for both, `check::disk_losses` and
    /// `check::hearth_losses`, the review's note 19). On the device, the
    /// round's own steps, one visible change each ([`Self::move_stages`],
    /// [`Self::fill_stages`]), each path by itself: only the move of that
    /// item and a replace that keeps a conflict copy keep a content (the
    /// review of 2026-11-28, finding 9). On Hearth by entry: a file counts
    /// when its entry goes or its content changes, wherever it moved
    /// (seed 1343: compared across the whole round, a delete was cancelled
    /// by its content arriving elsewhere later). With the round's own
    /// moves on the disk, in order, and for each loss how many of them
    /// come before it (MQ12 follows a path back through them).
    fn mass_losses(
        &self,
        name: &str,
        tree_before: &IdTree,
        s: &Settled,
        server_before: &IdTree,
    ) -> (Vec<(Loss, usize, ItemNo)>, DiskMoves) {
        // (A loss on the disk by the device's synced rows, as the checker
        // reads it: a mount Hearth moved holds its files where the disk
        // still has them, the lead's ruling on case e2.)
        let mounts = self.mount_places(server_before);
        let synced = self
            .devs
            .get(name)
            .map_or_else(PathTree::new, Dev::synced_with_ids);
        let mut losses = Vec::new();
        // Which file each loss is (MR1): the device's own record followed
        // to now, then through the round's stages, on a copy.
        let mut items = self
            .devs
            .get(name)
            .map_or_else(Items::new, |d| d.mass.items.clone());
        items.catch_up(&self.trace, name, self.trace.steps.len());
        let hearth_then = server_before.to_paths_with_ids();
        let mut stages = self.move_stages(name, tree_before, &moved_shape(tree_before, &s.device));
        let placed = stages
            .last()
            .cloned()
            .unwrap_or_else(|| tree_before.clone());
        stages.extend(
            Self::fill_stages(&placed, &s.device, s)
                .into_iter()
                .map(|(stage, _)| stage),
        );
        let mut moves = Vec::new();
        let mut prev = tree_before.to_paths();
        for stage in stages {
            let next = stage.to_paths();
            for (path, hash) in disk_losses(&prev, &next) {
                let loss = Loss {
                    side: "device",
                    mount: mounts.of_row(&synced, &path),
                    path,
                    hash,
                };
                let item = items.item(&loss, &hearth_then);
                losses.push((loss, moves.len(), item));
            }
            items.follow_disk(&prev, &next);
            if let DiskChange::Moved { from, to } = disk_change(&prev, &next) {
                moves.push((from, to));
            }
            prev = next;
        }
        for (path, hash) in hearth_losses(&hearth_then, &s.server.to_paths_with_ids()) {
            let loss = Loss {
                side: "hearth",
                mount: mounts.of_hearth(&nfc(&path)),
                path,
                hash,
            };
            let item = items.item(&loss, &hearth_then);
            losses.push((loss, 0, item));
        }
        (losses, moves)
    }

    /// Sorts the losses `planned` of the round of `name` into those of
    /// the plan its person approved and those that count afresh, per side
    /// (`true`: Hearth) and mount, as `count_round` and the checker will
    /// read the round's steps (the lead's ruling MQ12,
    /// `check::approved_loss`), against the device and Hearth as the
    /// round finds them, with the round's own moves on the disk
    /// (`plan_moves`) before each loss. Without an approval everything
    /// counts afresh.
    fn sort_plan(
        &self,
        name: &str,
        dev: &Dev,
        planned: &[(Loss, usize, ItemNo)],
        plan_moves: &[(String, String)],
        s: &Settled,
    ) -> (MassCounts, MassCounts) {
        let mut approved = MassCounts::new();
        let mut afresh = MassCounts::new();
        // (The device's own record: its watch is caught up to this step.)
        let approval = self.devs.get(name).and_then(|d| d.mass.approval.as_ref());
        let shown = approval.and_then(|a| Sides::of(&a.shown, name).map(|sides| (a, sides)));
        let disk = dev.tree.to_paths();
        let synced = dev.synced_with_ids();
        let hearth = self.server.to_paths_with_ids();
        let now = Sides {
            hearth: &hearth,
            disk: &disk,
            synced: &synced,
            listed: &dev.listed,
        };
        let mut taken = approval.map_or_else(BTreeSet::new, |a| a.taken.clone());
        // What each loss's place holds when the plan is done, as the
        // checker reads it after the step (`check::outcome_of`): the disk's
        // path, or the entry on Hearth.
        let disk_after = s.device.to_paths();
        let hearth_after = s.server.to_paths_with_ids();
        let outcome = |loss: &Loss| -> Option<Hash> {
            if loss.side == "hearth" {
                let place = hearth
                    .id_at(&loss.path)
                    .and_then(|id| hearth_after.path_of(id))
                    .unwrap_or(&loss.path);
                hearth_after.hash_at(place).cloned()
            } else {
                disk_after.hash_at(&loss.path).cloned()
            }
        };
        for (loss, moves_before, item) in planned {
            let is_approved = shown.is_some_and(|(a, shown)| {
                let moves: Vec<(String, String)> = a
                    .watch
                    .moves()
                    .iter()
                    .chain(&plan_moves[..*moves_before])
                    .cloned()
                    .collect();
                !taken.contains(loss)
                    && (approved_loss(shown, now, &a.watch, &moves, loss, outcome(loss).as_ref())
                        || (self.mutant == Mutant::CountsOvertakingAsApproved
                            && overtakes_shown(&a.shown, name, loss)))
            });
            let key = (loss.side == "hearth", loss.mount.clone());
            if is_approved {
                taken.insert(loss.clone());
                approved.entry(key).or_default().insert(*item);
            } else {
                afresh.entry(key).or_default().insert(*item);
            }
        }
        (approved, afresh)
    }

    /// The sides and mounts whose count in `counted` passes both of the
    /// guard's thresholds (3.11: above 50 and above a quarter of the
    /// mount's line), with the checker's own settings
    /// (`CheckConfig::plan_defaults`, the review's note 19) and its own
    /// line (`check::line_total`, the lead's rulings of 2026-12-05): the
    /// files of the synced tree `base` that are to stay, less those its
    /// view of Hearth `heard` has moved out of the mount and the `pending`
    /// removals a running approval let go, with the count's own items
    /// (`items`) that have left.
    fn past_thresholds(
        &self,
        base: &IdTree,
        heard: &PathTree,
        look: (&PathTree, &[(String, String)]),
        items: &Items,
        counted: &MassCounts,
        pending: &BTreeMap<String, usize>,
    ) -> Vec<(bool, String)> {
        let cfg = CheckConfig::plan_defaults();
        let mounts = self.mount_places(&self.server);
        let synced = base.to_paths_with_ids();
        counted
            .iter()
            .filter(|((_, m), files)| {
                let total = line_total(
                    &LineViews {
                        synced: &synced,
                        remote_view: heard,
                        local_view: look.0,
                        moves: look.1,
                    },
                    &mounts,
                    m,
                    pending.get(m).copied().unwrap_or(0),
                    Some(files),
                    items,
                );
                n_over(files.len(), total, &cfg)
            })
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// The person's moves on the device's disk since the last settled
    /// point (`check::person_moves`), for the line as the checker reads it.
    fn moves_now(&self, dev: &Dev) -> Vec<(String, String)> {
        person_moves(&self.trace, &dev.ctx.device, self.trace.steps.len())
    }

    /// The device's record of which file is which (`check::Items`),
    /// followed through every step recorded so far.
    fn items_now(&self, dev: &Dev) -> Items {
        let mut items = dev.mass.items.clone();
        items.catch_up(&self.trace, &dev.ctx.device, self.trace.steps.len());
        items
    }

    /// The guard of 3.11 and 3.17 R1, with the window of R1W: the round
    /// pauses when its plan, added to what was counted since the last
    /// confirmation that named that mount and side, passes both
    /// thresholds against the synced tree the plan is made on. While an
    /// approval runs (the lead's ruling MQ12), what the plan does of the
    /// approved items (`approved`) goes, and what counts afresh
    /// (`afresh`) is judged as the checker judges it: from the
    /// confirmation on in a mount and side the pause named, with the count
    /// before it and the approved files in any other. Returns the
    /// crossings, each side and mount with its items (empty: no pause),
    /// which the pause names (the lead's MR2).
    fn mass_change(
        &self,
        name: &str,
        dev: &Dev,
        approved: &MassCounts,
        afresh: &MassCounts,
    ) -> MassCounts {
        if self.mutant == Mutant::NoMassGuard {
            return MassCounts::new();
        }
        if self.mutant == Mutant::PausesWithoutCause {
            return afresh
                .iter()
                .filter(|(_, files)| !files.is_empty())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }
        let Some(approval) = &dev.mass.approval else {
            let mut standing = dev.mass.counted.clone();
            for key in afresh.keys() {
                if self.quiet_day_since(dev, key, self.time) {
                    standing.remove(key);
                }
            }
            let mut total = standing.clone();
            add_mass(&mut total, afresh);
            // Only a count the plan adds to can be what this plan crosses
            // (a file already counted adds nothing: MR1).
            let mut crossings: MassCounts = self
                .past_thresholds(
                    &dev.base,
                    &dev.remote_view,
                    (&dev.local_view, &self.moves_now(dev)),
                    &self.items_now(dev),
                    &total,
                    &BTreeMap::new(),
                )
                .into_iter()
                .filter(|key| mass_len(&total, key) > mass_len(&standing, key))
                .map(|key| {
                    let items = total.get(&key).cloned().unwrap_or_default();
                    (key, items)
                })
                .collect();
            // (The mutant names, beside what crossed, every count that
            // holds anything, and its confirmation restarts them all.)
            if self.mutant == Mutant::NamesEveryCount && !crossings.is_empty() {
                for (key, files) in &total {
                    if !files.is_empty() {
                        crossings
                            .entry(key.clone())
                            .or_insert_with(|| files.clone());
                    }
                }
            }
            return crossings;
        };
        // (The mutant takes a confirmation as a standing answer: whatever
        // its engine does while it runs goes unasked.)
        if self.mutant == Mutant::TakesConfirmationAhead {
            return MassCounts::new();
        }
        let named = self.named(approval, approved);
        // The removals the approval let go and that are still pending, as
        // the device's last recorded state has them.
        let now = self
            .trace
            .steps
            .last()
            .map_or(&self.trace.start, |s| &s.after);
        let pending = if self.mutant == Mutant::LineCountsApprovedRemovals {
            BTreeMap::new()
        } else {
            pending_removals(&approval.shown, now, name, &approval.watch, usize::MAX)
        };
        let none = MassCounts::new();
        let without = approval.standing(&named, &none, &none);
        let with = approval.standing(&named, approved, afresh);
        // Only a count the plan adds to can be what this plan crosses.
        let crossing: Vec<(bool, String)> = self
            .past_thresholds(
                &dev.base,
                &dev.remote_view,
                (&dev.local_view, &self.moves_now(dev)),
                &self.items_now(dev),
                &with,
                &pending,
            )
            .into_iter()
            .filter(|key| mass_len(&with, key) > mass_len(&without, key))
            .collect();
        // A pause shown while an approval runs asks about the whole plan
        // left: it names the counts the running approval named as well,
        // whose approved items are still part of it (seed 6630 of the
        // proof on 4901640: each pause named one side, its confirmation
        // restarted that side only, and the other side's approved items
        // took it past the line again, pause after pause).
        // Only those of them the plan left still has items in, though: a
        // window whose approved items left the plan (moved by someone
        // else into another mount, where the plan now counts them) has
        // nothing to ask about, and naming it would restart a window for
        // no cause (MR2's addition; seed 16189 of the proof on a3cfe0b:
        // the web moved the fifty-one edited files of `d8` from home into
        // `Team` between the pause and its confirmation, and the next
        // pause named the disk's side of home beside `Team`'s).
        if crossing.is_empty() {
            return MassCounts::new();
        }
        // And only where this plan still holds approved items there, and
        // that window, counted as the checker counts the new pause's
        // (what came afresh in it since the confirmation, with the approved
        // items this plan carries), is past the line: a pause names only a
        // (mount, side) whose own count is over the thresholds (the lead's
        // rule on named crossings, 2026-12-04). Proof seeds 10411, 16037,
        // 30253: one approved replace (another device's edit of `n1`) was
        // left in the disk's window, and the pause named it at 1 of 53.
        let still_asked = |key: &(bool, String)| {
            approved.get(key).is_some_and(|files| !files.is_empty())
                && self.window_past_line(dev, key, &[&with, approved], &pending)
        };
        let named: Vec<(bool, String)> = named.into_iter().filter(still_asked).collect();
        crossing
            .into_iter()
            .chain(named)
            .map(|key| {
                let items = with.get(&key).cloned().unwrap_or_default();
                (key, items)
            })
            .collect()
    }

    /// Whether the window `key` of `dev`, the files of `counts` together,
    /// is past both thresholds of the line (`past_thresholds`, with the
    /// approved removals `pending`).
    fn window_past_line(
        &self,
        dev: &Dev,
        key: &(bool, String),
        counts: &[&MassCounts],
        pending: &BTreeMap<String, usize>,
    ) -> bool {
        let mut window = MassCounts::new();
        for files in counts.iter().filter_map(|c| c.get(key)) {
            window
                .entry(key.clone())
                .or_default()
                .extend(files.iter().copied());
        }
        !self
            .past_thresholds(
                &dev.base,
                &dev.remote_view,
                (&dev.local_view, &self.moves_now(dev)),
                &self.items_now(dev),
                &window,
                pending,
            )
            .is_empty()
    }

    /// Whether a quiet day has passed on the device by Hearth's clock
    /// `now` since its last counted change at side and mount `key` (R1,
    /// option (b): at least `QUIET_DAY_US`).
    fn quiet_day_since(&self, dev: &Dev, key: &(bool, String), now: i64) -> bool {
        self.mutant != Mutant::MassCountIgnoresQuietDay
            && dev
                .mass
                .last_change
                .get(key)
                .is_some_and(|then| now - then >= QUIET_DAY_US)
    }

    /// Adds what the round of `name` changed to its guard's counts: its
    /// own steps as recorded from step `first` on, each read as the
    /// checker reads it (`check::files_changed_at`), at the time of that
    /// step (the review of 2026-11-28, note 18: the quiet day was timed at
    /// the round's end). While an approval runs, each loss goes to the
    /// approved plan or counts afresh as `check::approved_loss` sorts it
    /// against the snapshot before the confirmation and the one the step
    /// began on (the lead's ruling MQ12).
    fn count_round(&mut self, name: &str, first: usize) {
        for i in first..self.trace.steps.len() {
            if !matches!(&self.trace.steps[i].event, Event::Engine { device, .. } if device == name)
            {
                continue;
            }
            if self.mutant != Mutant::ApprovalIgnoresLaterNews
                && let Some(a) = self
                    .devs
                    .get_mut(name)
                    .and_then(|d| d.mass.approval.as_mut())
            {
                a.watch.catch_up(&self.trace, i);
            }
            if let Some(d) = self.devs.get_mut(name) {
                d.mass.items.catch_up(&self.trace, name, i);
            }
            let before = if i == 0 {
                &self.trace.start
            } else {
                &self.trace.steps[i - 1].after
            };
            let after = &self.trace.steps[i].after;
            let now = after.time;
            let Some(dev) = self.devs.get(name) else {
                return;
            };
            // Each loss with whether the approval running lets it go.
            let shown = dev
                .mass
                .approval
                .as_ref()
                .and_then(|a| Sides::of(&a.shown, name).map(|sides| (a, sides)));
            let at_start = Sides::of(before, name);
            let mut items = dev.mass.items.clone();
            let losses: Vec<(Loss, bool, ItemNo)> = files_changed_at(before, after, name)
                .into_iter()
                .map(|loss| {
                    let outcome = outcome_of(before, after, name, &loss);
                    let approved = shown.zip(at_start).is_some_and(|((a, shown), now)| {
                        !a.taken.contains(&loss)
                            && ((self.mutant == Mutant::CountsOvertakingAsApproved
                                && overtakes_shown(&a.shown, name, &loss))
                                || approved_loss(
                                    shown,
                                    now,
                                    &a.watch,
                                    a.watch.moves(),
                                    &loss,
                                    outcome.as_ref(),
                                ))
                    });
                    let item = items.item(&loss, &before.server.tree);
                    (loss, approved, item)
                })
                .collect();
            // A quiet day since the last counted change of a side and mount
            // ends its count before this step's is added (R1, option (b)).
            // Not while a confirmation's plan runs: a pause already asking
            // never runs out (R1, the quiet day).
            let quiet: BTreeSet<(bool, String)> = losses
                .iter()
                .map(|(loss, _, _)| (loss.side == "hearth", loss.mount.clone()))
                .filter(|key| dev.mass.approval.is_none() && self.quiet_day_since(dev, key, now))
                .collect();
            if quiet.iter().any(|key| mass_len(&dev.mass.counted, key) > 0) {
                self.cells
                    .insert("rule:R1 a quiet day ends the count".into());
            }
            if let Some(d) = self.devs.get_mut(name) {
                for key in &quiet {
                    d.mass.counted.remove(key);
                }
                d.mass.items = items;
                for (loss, approved, file) in losses {
                    let key = (loss.side == "hearth", loss.mount.clone());
                    d.mass.last_change.insert(key.clone(), now);
                    if let Some(a) = &mut d.mass.approval {
                        a.last_change = now;
                    }
                    let counted = match &mut d.mass.approval {
                        Some(a) if approved => {
                            a.taken.insert(loss);
                            &mut a.approved
                        }
                        Some(a) => &mut a.afresh,
                        None => &mut d.mass.counted,
                    };
                    counted.entry(key).or_default().insert(file);
                }
            }
        }
    }

    fn condition(&self, c: Condition) -> Option<Condition> {
        if self.mutant == Mutant::BlindWrites {
            None
        } else {
            Some(c)
        }
    }

    /// Sends the server's side of the outcome: the contents first, then
    /// one write per change, each changing Hearth at its own step and
    /// each sent only when Hearth can take it: a move or a create waits
    /// until its folder is there and its name is free (seed 562: a folder
    /// was moved onto the name of a file that was itself about to step
    /// aside), and a folder goes in one request only when nothing below
    /// it changed on Hearth since the base, else child by child (3.5:
    /// "sent to Hearth as one request for the folder only when every
    /// node below it is unchanged on Hearth since the base"; seed 563).
    /// Returns the uploads made.
    // Plan the writes, send the contents, then send each write when
    // Hearth can take it: one sequence over one list.
    #[allow(clippy::too_many_lines)]
    /// `None` when the round ended at a write refused for its epoch.
    fn push_to_server(&mut self, name: &str, s: &Settled) -> Option<Vec<(String, Hash)>> {
        let old = self.server.clone();
        let base = self.devs.get(name).map_or_default(|d| d.base.clone());
        let one_request_always = self.mutant == Mutant::DeletesFolderOverIgnored;
        // A deleted folder that goes in one request: everything below it
        // is as the device's synced tree has it, and goes too.
        let goes_whole = |folder: NodeId| {
            one_request_always
                || old
                    .subtree(folder)
                    .iter()
                    .filter(|id| **id != folder)
                    .all(|id| {
                        !s.server.has(*id)
                            && old.get(*id).zip(base.get(*id)).is_some_and(|(o, b)| {
                                o.parent == b.parent
                                    && o.name == b.name
                                    && o.kind.same_content(&b.kind)
                            })
                    })
        };
        // Whether a deleted node goes with a folder above it.
        let goes_with_folder = |id: NodeId| {
            let mut at = old.get(id).map_or(ROOT, |n| n.parent);
            while at != ROOT {
                if !s.server.has(at) && goes_whole(at) {
                    return true;
                }
                at = old.get(at).map_or(ROOT, |n| n.parent);
            }
            false
        };
        let depth = |tree: &IdTree, id: NodeId| tree.path(id).map_or(0, |p| p.len());
        let ids: BTreeSet<NodeId> = old
            .nodes
            .keys()
            .chain(s.server.nodes.keys())
            .copied()
            .collect();
        // (path, the entry the content replaces, content).
        let mut sends: Vec<(String, Option<NodeId>, Hash)> = Vec::new();
        // (phase, order within the phase, what it changes on Hearth):
        // deletes deepest first, then moves, then creates parents first,
        // then new contents. Stable, so one scenario gives one order.
        let mut pending: Vec<(u8, usize, Change)> = Vec::new();
        for id in ids {
            let new_path = s.server.path(id).map_or_default(|p| p.join("/"));
            match (old.get(id), s.server.get(id)) {
                (None, Some(n)) => {
                    if let Some(h) = n.kind.hash() {
                        sends.push((new_path, None, h.clone()));
                    }
                    pending.push((2, depth(&s.server, id), Change::Insert(id, n.clone())));
                }
                (Some(_), None) => {
                    if !goes_with_folder(id) {
                        pending.push((0, usize::MAX - depth(&old, id), Change::Remove(id)));
                    }
                }
                (Some(o), Some(n)) => {
                    if o.parent != n.parent || o.name != n.name {
                        pending.push((1, 0, Change::Place(id, n.parent, n.name.clone())));
                    }
                    if !o.kind.same_content(&n.kind)
                        && let Some(nh) = n.kind.hash()
                    {
                        sends.push((new_path, Some(id), nh.clone()));
                        pending.push((3, 0, Change::Content(id, n.kind.clone())));
                    }
                }
                (None, None) => {}
            }
        }
        pending.sort_by_key(|(phase, order, _)| (*phase, *order));
        for (path, entry, hash) in &sends {
            self.request(
                name,
                RequestKind::Upload {
                    path: path.clone(),
                    entry: *entry,
                    hash: hash.clone(),
                },
                Outcome::Done,
            );
        }
        let lose = self.devs.get(name).is_some_and(|d| d.lose_next_answer);
        let mut left = pending.len();
        let outcome = |left: usize| {
            if lose && left == 1 {
                Outcome::AnswerLost
            } else {
                Outcome::Done
            }
        };
        // A circle of n moves needs one move aside; more is a fault of
        // this stand-in, stopped here rather than looping.
        let mut asides = 0usize;
        if let Some((_, _, first)) = pending
            .iter()
            .find(|(_, _, change)| self.can_take(change, &s.server, goes_whole))
            && self.devs.get(name).is_some_and(|d| d.restore_under_write)
        {
            let first = first.clone();
            self.write_under_restore(name, &first);
            return None;
        }
        while !pending.is_empty() {
            // A move of an item below a folder that is itself still to
            // move goes first where Hearth takes it now: once the folder
            // has moved, the item is in another mount, whose rights may
            // refuse what this one allows (the conflict copy of a held
            // edit renamed inside a folder moved into a share without
            // the right to delete: `ruling_holds_an_edit_against_a_changed_entry_*`).
            let moving: BTreeSet<NodeId> = pending
                .iter()
                .filter_map(|(_, _, change)| match change {
                    Change::Place(id, _, _) => Some(*id),
                    _ => None,
                })
                .collect();
            let below_a_move = |change: &Change| {
                let Change::Place(id, _, _) = change else {
                    return false;
                };
                let mut up = self.server.get(*id).map_or(ROOT, |n| n.parent);
                while up != ROOT {
                    if moving.contains(&up) {
                        return true;
                    }
                    up = self.server.get(up).map_or(ROOT, |n| n.parent);
                }
                false
            };
            let takes = |change: &Change| self.can_take(change, &s.server, goes_whole);
            // And an edit goes before the moves, where Hearth takes it
            // now: its entry, or a folder above it, may be on its way
            // into a mount that gives no right to update (seeds 9796,
            // 5104, 7394, 14331, 24, 3374: a folder moved into a share
            // that may be added to and not changed, a file in it edited;
            // sent after the move, the edit was refused, and the round
            // had planned it as sent).
            let next = pending
                .iter()
                .position(|(_, _, change)| matches!(change, Change::Content(..)) && takes(change))
                .or_else(|| {
                    pending
                        .iter()
                        .position(|(_, _, change)| below_a_move(change) && takes(change))
                })
                .or_else(|| pending.iter().position(|(_, _, change)| takes(change)));
            let Some(next) = next else {
                asides += 1;
                assert!(
                    asides <= pending.len() + 1,
                    "the stand-in's moves wait for each other for good: {:?}\nHearth {:?}\noutcome {:?}",
                    pending.iter().map(|(_, _, c)| c).collect::<Vec<_>>(),
                    self.server.nodes,
                    s.server.nodes
                );
                // Moves that wait for each other (two names swapped, three
                // rotated): one member steps aside under the swap's
                // transient name on Hearth, the others take their places,
                // and it takes its own last (3.17, R53, point 3). Each step
                // is an ordinary move by id with its condition.
                let Some(first) = pending.iter().find_map(|(_, _, change)| match change {
                    Change::Place(id, ..) => Some(*id),
                    _ => None,
                }) else {
                    panic!(
                        "the stand-in could not send a write it planned: {:?}\nHearth {:?}",
                        pending.iter().map(|(_, _, c)| c).collect::<Vec<_>>(),
                        self.server.nodes
                    );
                };
                let aside = self.transient_place(name, first);
                self.send(name, &aside, outcome(left + 1));
                continue;
            };
            let (_, _, change) = pending.remove(next);
            self.send(name, &change, outcome(left));
            left -= 1;
        }
        // Every change of the outcome was sent as its own write.
        assert!(
            self.server == s.server,
            "the stand-in's writes did not make Hearth's side of the outcome"
        );
        if let Some(d) = self.devs.get_mut(name) {
            d.lose_next_answer = false;
            d.remote_view = self.server.to_paths_with_ids();
        }
        Some(
            sends
                .into_iter()
                .map(|(path, _, hash)| (path, hash))
                .collect(),
        )
    }

    /// `fault <device> restore-under-write` taking effect: the round's
    /// first write was planned on Hearth as it was; Hearth is restored
    /// before it arrives, and it arrives on the epochs the device last
    /// applied, none of them present any more. Hearth refuses it 412
    /// `epoch` and changes nothing (sync-api 8.1, changelog (l)); the
    /// device drops the operation, and its next round resyncs without its
    /// base, which the restore dropped (6.8).
    fn write_under_restore(&mut self, name: &str, change: &Change) {
        let Some(RequestKind::Write(mut w)) = self.write_request(name, change) else {
            return;
        };
        if let Some(d) = self.devs.get_mut(name) {
            d.restore_under_write = false;
        }
        self.restore_hearth();
        self.record(Event::Admin(AdminOp::Restore));
        // What the restored Hearth holds for the entry when it arrives.
        w.before = w
            .entry
            .and_then(|id| self.server.get(id))
            .and_then(|n| n.kind.hash().cloned());
        if self.mutant == Mutant::WritesOnARestoredPast
            && let Change::Content(id, _) = change
            && self.server.has(*id)
        {
            // The defect: the restored entry is overwritten.
            let before = self.server.clone();
            change.apply(&mut self.server);
            self.keep_displaced(&before);
            self.request(name, RequestKind::Write(w), Outcome::Done);
            return;
        }
        let refused = Outcome::Refused(412, "epoch".into());
        self.request(name, RequestKind::Write(w.clone()), refused.clone());
        if self.mutant == Mutant::ResendsAfterEpochRefusal {
            // The defect: the refusal heard and taken in (what Hearth
            // told it dropped, R22), the same write is sent again on the
            // same epochs, without the resync. Sent with the first, before
            // its refusal was heard, it would be no breach (sync-api 8.1,
            // requests under way together; the simulator's seed 31477).
            if let Some(d) = self.devs.get_mut(name) {
                d.remote_view = PathTree::new();
            }
            self.engine(name, EngineAction::Note("commit".into()));
            self.request(name, RequestKind::Write(w), refused);
        }
    }

    /// Sends one write and makes it on Hearth, keeping what Hearth's write
    /// keeps (versions, trash), as one step.
    fn send(&mut self, name: &str, change: &Change, outcome: Outcome) {
        let Some(kind) = self.write_request(name, change) else {
            return;
        };
        // Hearth refuses a write its mount's rights do not allow, and
        // changes nothing (sync-api 5.2 and 14). The stand-in plans none
        // (`can_take`); one that reaches Hearth all the same leaves the
        // round's outcome unmade, which `push_to_server` stops at.
        if self.rights_refuse(change).is_some() {
            self.request(name, kind, Outcome::Refused(403, "no_permission".into()));
            return;
        }
        let before = self.server.clone();
        change.apply(&mut self.server);
        self.keep_displaced(&before);

        if outcome == Outcome::AnswerLost
            && let Change::Insert(id, _) = change
            && let Some(path) = self.server.path(*id)
            && let Some(d) = self.devs.get_mut(name)
        {
            d.answer_lost.insert(path);
        }
        if self.mutant == Mutant::ReplacesByUploadAlone
            && let RequestKind::Write(Write {
                op: WriteOp::Replace,
                path,
                entry,
                ..
            }) = &kind
            && let Change::Content(_, k) = change
            && let Some(h) = k.hash()
        {
            // The defect: the replace is recorded as an upload only.
            let upload = RequestKind::Upload {
                path: path.clone(),
                entry: *entry,
                hash: h.clone(),
            };
            self.request(name, upload, outcome);
            return;
        }
        self.request(name, kind, outcome);
    }

    /// R53, point 2: the move that sets `id` aside under the transient
    /// name of the swap: 3.5.1's form with `swap`, the item's own name,
    /// this device's label, the time the operation was planned, a counter
    /// when that name is taken, in the item's own folder on Hearth.
    fn transient_place(&self, name: &str, id: NodeId) -> Change {
        let Some(node) = self.server.get(id) else {
            panic!("the stand-in set aside an entry Hearth does not have");
        };
        let offset = self.devs.get(name).map_or(0, |d| d.ctx.utc_offset_secs);
        let stamp = Stamp::local(self.time, offset);
        // One of the first names is free: the folder holds fewer entries
        // than there are numbers.
        let transient = (1..=u32::MAX)
            .map(|n| swap_name(&node.name, name, stamp, n, 250))
            .find(|t| self.server.child_named(node.parent, t).is_none())
            .unwrap_or_default();
        Change::Place(id, node.parent, transient)
    }

    /// Whether Hearth, as it is now, can take `change`: the folder it
    /// goes into is there and the name it takes is free; a folder that
    /// is deleted holds only what goes with it (`goes_whole`) or nothing
    /// any more. `target` is the tree the round is making.
    fn can_take(
        &self,
        change: &Change,
        target: &IdTree,
        goes_whole: impl Fn(NodeId) -> bool,
    ) -> bool {
        let here = &self.server;
        let room = |id: NodeId, parent: NodeId, name: &str| {
            here.has(parent)
                && here
                    .child_named(parent, name)
                    .is_none_or(|other| other == id)
        };
        if self.rights_refuse(change).is_some() {
            return false;
        }
        match change {
            Change::Insert(id, n) => room(*id, n.parent, &n.name),
            Change::Place(id, parent, name) => {
                here.has(*id) && room(*id, *parent, name) && !here.subtree(*id).contains(parent)
            }
            Change::Content(id, _) => here.has(*id),
            Change::Remove(id) => {
                let below: Vec<NodeId> = here
                    .subtree(*id)
                    .into_iter()
                    .filter(|other| other != id)
                    .collect();
                below.is_empty()
                    || (goes_whole(*id) && below.iter().all(|other| !target.has(*other)))
            }
        }
    }

    /// Sync-api 5.2: the right `change` needs on Hearth as it is now and
    /// its mount does not give, if any (replace: update; create: create
    /// on the target's mount; delete: delete; a move: delete on the
    /// source's mount, create on the target's). Hearth refuses such a
    /// write 403 `no_permission`.
    fn rights_refuse(&self, change: &Change) -> Option<&'static str> {
        // The rights at `id`: the nearest present mount's above it, every
        // right in home.
        let rights = |id: NodeId| -> u8 {
            let mut up = Some(id);
            while let Some(at) = up.filter(|at| *at != ROOT) {
                let path = self.server.path(at).map(|p| p.join("/"));
                if let Some(m) = self
                    .mounts
                    .iter()
                    .find(|m| m.present && Some(&m.path) == path.as_ref())
                {
                    return m.perms;
                }
                up = self.server.get(at).map(|n| n.parent);
            }
            perms::ALL
        };
        let lacks =
            |id: NodeId, bit: u8, need: &'static str| (rights(id) & bit == 0).then_some(need);
        match change {
            Change::Insert(_, n) => lacks(n.parent, perms::CREATE, "create"),
            Change::Content(id, _) => lacks(*id, perms::UPDATE, "update"),
            Change::Remove(id) => lacks(*id, perms::DELETE, "delete"),
            Change::Place(id, parent, _) => {
                lacks(*id, perms::DELETE, "delete").or(lacks(*parent, perms::CREATE, "create"))
            }
        }
    }

    /// The request that makes `change` on Hearth as it is now, with the
    /// paths the entries have at this moment (docs/model-needs.md: "the
    /// entry's Hearth path when sent") and the condition its operation
    /// requires (sync-api 8.1). `None` when the entry is not there.
    fn write_request(&self, name: &str, change: &Change) -> Option<RequestKind> {
        let path_of = |id: NodeId| self.server.path(id).map(|p| p.join("/"));
        let child = |parent: NodeId, name: &str| -> Option<String> {
            let folder = if parent == ROOT {
                String::new()
            } else {
                path_of(parent)?
            };
            Some(hearth_sync_model::tree::join(&folder, name))
        };
        let (op, path, entry, condition, before) = match change {
            Change::Insert(_, n) => {
                let op = if n.kind.is_folder() {
                    WriteOp::Mkdir
                } else {
                    WriteOp::CreateFile
                };
                (op, child(n.parent, &n.name)?, None, Condition::Absent, None)
            }
            Change::Remove(id) => match self.server.get(*id)?.kind.hash() {
                Some(h) => (
                    WriteOp::DeleteFile,
                    path_of(*id)?,
                    Some(*id),
                    Condition::Version(h.clone()),
                    Some(h.clone()),
                ),
                None => (
                    WriteOp::DeleteFolder,
                    path_of(*id)?,
                    Some(*id),
                    Condition::UnchangedSince,
                    None,
                ),
            },
            Change::Place(id, parent, name) => {
                let held = self.server.get(*id)?.kind.hash().cloned();
                let condition = held.clone().map_or(Condition::Seq, Condition::Version);
                (
                    WriteOp::Move(child(*parent, name)?),
                    path_of(*id)?,
                    Some(*id),
                    condition,
                    held,
                )
            }
            Change::Content(id, _) => {
                let held = self.server.get(*id)?.kind.hash()?.clone();
                (
                    WriteOp::Replace,
                    path_of(*id)?,
                    Some(*id),
                    Condition::Version(held.clone()),
                    Some(held),
                )
            }
        };
        // The epochs of the storages the write touches, as the device last
        // applied them (sync-api 8.1): its own mount's, and a move's
        // target mount's too.
        let mut touched = vec![self.mount_key(&path)];
        if let WriteOp::Move(to) = &op {
            touched.push(self.mount_key(to));
        }
        let applied = self.devs.get(name).map(|d| &d.epochs);
        let epochs = touched
            .iter()
            .filter_map(|m| applied.and_then(|e| e.get(m)).cloned())
            .collect();
        Some(RequestKind::Write(Write {
            op,
            path,
            entry,
            condition: self.condition(condition),
            before,
            epochs: Some(epochs),
        }))
    }

    /// The mount the device's synced row of item `node` is in, by
    /// identity: the present mount whose root entry is the row's folder
    /// or one above it in the device's synced tree, wherever Hearth moved
    /// it since (the thirteenth review's finding 2: after `admin
    /// mount-move` the row's old path was in home); else by the row's
    /// path.
    fn row_mount(&self, dev: &Dev, node: NodeId) -> Option<&Mount> {
        let id = dev.entry_of(node);
        let start = if dev.base.has(node) { node } else { id };
        let mut at = dev.base.get(start).map(|n| n.parent);
        while let Some(folder) = at {
            let found = self.mounts.iter().find(|m| {
                m.present && lookup(&self.server, Namespace::Hearth, &m.path) == Some(folder)
            });
            if found.is_some() {
                return found;
            }
            if folder == ROOT {
                break;
            }
            at = dev.base.get(folder).map(|n| n.parent);
        }
        let row = dev.base.path(node).or_else(|| dev.base.path(id))?;
        self.mount_at(&nfc(&row.join("/")))
    }

    /// The outside storage (`external`, `remote`) the device's item
    /// `node` is on, by the mount of its synced row ([`Self::row_mount`])
    /// or the one Hearth has its entry in now (R56).
    fn outside_mount(&self, dev: &Dev, node: NodeId) -> Option<&Mount> {
        let now = self.server.path(dev.entry_of(node)).map(|p| p.join("/"));
        [
            self.row_mount(dev, node),
            now.and_then(|p| self.mount_at(&nfc(&p))),
        ]
        .into_iter()
        .flatten()
        .find(|m| is_external_kind(&m.kind))
    }

    /// Records the cells of outside storage (`outside_cells`) that a
    /// round's removals or replaces of synced contents reach: by the
    /// mount's kind, and its `trash` for a removal or its `versions` for
    /// a replace, which decide whether the computer's trash takes the
    /// old content (R56). A content that is not the item's synced one is
    /// I2's, not R56's, and reaches none.
    fn note_outside(&mut self, dev: &Dev, gone: &[(NodeId, Hash)], replace: bool) {
        let mut reached = Vec::new();
        for (node, h) in gone {
            let synced = dev
                .base
                .get(*node)
                .or_else(|| dev.base.get(dev.entry_of(*node)))
                .and_then(|row| row.kind.hash());
            if synced != Some(h) {
                continue;
            }
            if let Some(m) = self.outside_mount(dev, *node) {
                reached.push(if replace {
                    outside_cell(&m.kind, "replace", "versions", m.versions)
                } else {
                    outside_cell(&m.kind, "removal", "trash", m.trash)
                });
            }
        }
        self.cells.extend(reached);
    }

    /// Whether Hearth keeps nothing of content `h` that the device's item
    /// `node` would lose (sync.md 3.7, 3.17 R52), so that the copy goes to
    /// the computer's trash instead of being unlinked. Never so of the
    /// synced content of the item's entry (the owner's ruling of
    /// 2026-12-06), which is all a round takes away; the rest is the rule
    /// before the ruling, which the mutant `HoldsWhatHearthChanged` keeps: not in the entry it
    /// stands for, still on Hearth; not what Hearth's write kept of that
    /// entry; not, for a replace, a content a backend edit replaced on a
    /// mount with versions (the accepted risk: unlinked). Equal content in
    /// another of Hearth's files answers only for E61's case, a `trashed`
    /// removal on a mount with a trash and no versions (the lead,
    /// 2026-12-02: a replace without versions, a delete without a trash
    /// and every `deleted` removal go to the computer's trash "with no
    /// exception, even when Hearth holds equal content elsewhere").
    fn hearth_keeps_nothing(&self, dev: &Dev, node: NodeId, h: &Hash, replace: bool) -> bool {
        let id = dev.entry_of(node);
        let mount = self.row_mount(dev, node);
        // The owner's ruling of 2026-12-06, "Hearth is source of truth":
        // the synced content of the item's entry (its row holds exactly
        // `h`) leaves only because Hearth's side replaced, moved away or
        // removed that entry, and then the device takes Hearth's state
        // with nothing kept, whatever the mount keeps; except on outside
        // storage (`external`, `remote`: R55 as amended the same day),
        // by the mount of its row or the one Hearth has it in now, which
        // keeps the computer's trash. What follows is for those, and for
        // a content Hearth never received.
        let synced = dev
            .base
            .get(node)
            .or_else(|| dev.base.get(id))
            .and_then(|row| row.kind.hash());
        let outside = self.outside_mount(dev, node).is_some();
        if synced == Some(h) && !outside && self.mutant != Mutant::HoldsWhatHearthChanged {
            return false;
        }
        let same_entry = self.server.get(id).and_then(|n| n.kind.hash()) == Some(h);
        if same_entry || self.kept.get(&id).is_some_and(|k| k.contains(h)) {
            return false;
        }
        // E61: gone `trashed` (Hearth's writes kept something of it, which
        // a `deleted` removal never has) from a mount with a trash and no
        // versions, by the mount the device's row is in.
        let trashed_without_versions = !self.server.has(id)
            && self.kept.get(&id).is_some_and(|k| !k.is_empty())
            && mount.is_some_and(|m| m.trash && !m.versions);
        if trashed_without_versions && self.server.to_paths().holds(h) {
            return false;
        }
        // R52's accepted risk, by the record and not by a mount's flag
        // alone: a content changed behind Hearth's back while the file was
        // on a mount with versions (the file may have been replaced on a
        // mount without versions and moved to one with them since: seed
        // 5373, which has no record). But a replace on a mount without
        // versions goes to the computer's trash whatever came before
        // (sync.md 3.7; seed 48046: changed behind Hearth's back in home,
        // then moved by the web into `Team (2)`, which keeps no versions,
        // and replaced there with nothing kept).
        // (The mount is where Hearth has the file now, which the replace
        // downloads; the device's row may still be at its old place.)
        let replaced_where_versions_are_kept = self
            .server
            .path(id)
            .map(|p| p.join("/"))
            .map_or(mount, |p| self.mount_at(&nfc(&p)))
            .is_none_or(|m| m.versions);
        !(replace
            && replaced_where_versions_are_kept
            && self.backend_replaced.contains(&(id, h.clone())))
    }

    /// sync.md 3.7 and R52: where the computer has no trash for the root
    /// and Hearth keeps nothing of what a file of the outcome would lose,
    /// "the item is not removed: it stays where it is, listed `no_trash`
    /// with the reason, and blocks nothing else"; "For a replace, the old
    /// file stays at its name and the new content is not put in place".
    /// Until the person presses "Remove" on it. The folders above such a
    /// file stay with it (R44). Returns the nodes kept, which hold their
    /// names on the device this round.
    fn keep_without_trash(
        &self,
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
    ) -> Vec<NodeId> {
        let mut kept = Vec::new();
        let mut held_folders = Vec::new();
        let mut kept_items: Vec<(NodeId, String)> = Vec::new();
        let mut planned: Vec<Vec<String>> = Vec::new();
        // (Since the owner's rulings of 2026-12-06 only outside storage,
        // or the mutant `HoldsWhatHearthChanged`, holds anything here:
        // [`Self::hearth_keeps_nothing`].)
        if !dev.no_trash {
            return kept;
        }
        // (What stays on the disk throughout, as `pull_to_device` reads it:
        // a content a download brings back comes after the removal.)
        let mut after: BTreeSet<Hash> = dev
            .tree
            .nodes
            .iter()
            .filter_map(|(id, n)| {
                let h = n.kind.hash()?;
                (s.device.get(*id).and_then(|now| now.kind.hash()) == Some(h)).then(|| h.clone())
            })
            .collect();
        after.extend(
            s.copies
                .iter()
                .filter(|c| dev.tree.get(c.from).and_then(|n| n.kind.hash()) == Some(&c.hash))
                .map(|c| c.hash.clone()),
        );
        // What the round itself puts on Hearth as a new file before it
        // touches the disk (it sends first, and touches the disk only
        // when every write went through): a conflict copy of the local
        // content, which Hearth then holds among its current files. Such
        // a file leaves no content behind (seed 23556: the copy had a name
        // this disk cannot hold, so it was on Hearth only; the file was
        // kept `no_trash` all the same, and the next round made a second
        // copy of it).
        let sent_new: BTreeSet<Hash> = s
            .server
            .nodes
            .iter()
            .filter(|(id, _)| !self.server.has(**id))
            .filter_map(|(_, n)| n.kind.hash().cloned())
            .collect();
        for (id, now) in &dev.tree.nodes {
            let Some(h) = now.kind.hash() else { continue };
            let replace = match s.device.get(*id) {
                None => false,
                Some(n) if !n.kind.same_content(&now.kind) => true,
                Some(_) => continue,
            };
            let Some(path) = dev.tree.path(*id).map(|p| p.join("/")) else {
                continue;
            };
            // Asked of the entry the item stands for, also where Hearth
            // moved it under a name outside sync and the merge gave the
            // device's item an id of its own (seed 16714: the web renamed
            // the folder to an ignored name, and Hearth's versions kept
            // the old content of that entry; listed `no_trash`, untrue).
            if after.contains(h)
                || sent_new.contains(h)
                || !self.hearth_keeps_nothing(dev, *id, h, replace)
                || dev.remove_allowed.contains(&(nfc(&path), h.clone()))
            {
                continue;
            }
            // Where the round would have put it: what the merge listed
            // there is about an item that now stays where it is.
            if let Some(p) = s.device.path(*id) {
                planned.push(p);
            }
            s.device.nodes.insert(*id, now.clone());
            // The row keeps the old content; its place is the round's when
            // the round's place is where the item is (a move of it went
            // through: seed 7525), else the old one.
            let moved_row = s
                .base
                .get(*id)
                .filter(|r| r.parent == now.parent && r.name == now.name)
                .cloned();
            match (dev.base.get(*id), moved_row) {
                (Some(b), Some(r)) => s.base.nodes.insert(
                    *id,
                    Node {
                        kind: b.kind.clone(),
                        ..r
                    },
                ),
                (Some(b), None) => s.base.nodes.insert(*id, b.clone()),
                (None, _) => s.base.nodes.remove(id),
            };
            // Listed at the place the item has when the round is done: a
            // folder above it that Hearth moved carries it along, as it
            // carries a kept-back item (seed 43), and a listing is about
            // the item at the path it names (seeds 11245, 12923, 14321:
            // listed at its old path, the item was gone from there).
            // (After its folders are back: the loop below.)
            // One listing per item (the lead's ruling E35): the device's
            // explains a replace's new content on Hearth as well.
            kept_items.push((*id, path));
            kept.push(*id);
            // Its folders stay on the disk with it.
            let mut at = now.parent;
            while at != ROOT {
                let Some(folder) = dev.tree.get(at) else {
                    break;
                };
                if !s.device.has(at) {
                    s.device.nodes.insert(at, folder.clone());
                    if let Some(b) = dev.base.get(at) {
                        s.base.nodes.insert(at, b.clone());
                    }
                    held_folders.push(at);
                    kept.push(at);
                }
                at = folder.parent;
            }
        }
        // Each folder kept is listed at its place once all are back (an
        // inner one has no path before the one above it is in).
        for at in held_folders {
            if let Some(p) = s.device.path(at) {
                listed.insert(ListedAt::Device(p.join("/")), "holds_listed".into());
            }
        }
        // A listing the merge made at a place a kept item no longer
        // goes to names nothing on the disk (seed 38792: Hearth moved the
        // file to `d2/COM1`, which FAT cannot hold, and the merge listed
        // the device's `d2/n3` `other_name:d2/COM1`; the file stays at its
        // old place, its replace waiting, and nothing is at `d2/n3`).
        for p in planned {
            if s.device.at_path(&p).is_none() {
                listed.remove(&ListedAt::Device(p.join("/")));
            }
        }
        for (id, was_at) in kept_items {
            let now_at = s.device.path(id).map_or(was_at, |p| p.join("/"));
            listed.insert(ListedAt::Device(now_at), "no_trash".into());
        }
        kept
    }

    /// The moves, removals and new folders of a round on the device's
    /// disk, from `now` to `kept` ([`moved_shape`]), one visible change
    /// per stage (docs/model-needs.md: "two visible changes must not"
    /// share a step; the review of 2026-11-28, finding 9: the guard reads
    /// a step by its shape, and a round in one step hid what it did).
    /// An item goes when nothing that stays is left in it; an item moves
    /// or a folder is made when its folder is there and its name free as
    /// the volume compares names; a circle of names goes through a
    /// transient name (R53) when nothing else can move.
    fn move_stages(&self, name: &str, now: &IdTree, kept: &IdTree) -> Vec<IdTree> {
        let Some(dev) = self.devs.get(name) else {
            return Vec::new();
        };
        let volume = dev.ctx.volume;
        let mut cur = now.clone();
        let adopted = Self::adopt_folders(&mut cur, kept, volume);
        let mut out = Vec::new();
        if adopted && cur == *kept {
            // Only identities changed: one step that a reader of the disk
            // cannot tell from none.
            out.push(cur.clone());
            return out;
        }
        // Each pass makes one change; the bound guards against a fault of
        // this stand-in (every node moves at most twice, once aside).
        for _ in 0..=2 * (now.nodes.len() + kept.nodes.len()) + 1 {
            let removable = cur.nodes.iter().find_map(|(id, n)| {
                let top = n.parent == ROOT || kept.has(n.parent) || !cur.has(n.parent);
                (top && !kept.has(*id) && cur.subtree(*id).iter().all(|below| !kept.has(*below)))
                    .then_some(*id)
            });
            if let Some(id) = removable {
                for gone in cur.subtree(id) {
                    cur.nodes.remove(&gone);
                }
                out.push(cur.clone());
                continue;
            }
            let pending: Vec<NodeId> = kept
                .nodes
                .iter()
                .filter(|(id, want)| {
                    cur.get(**id)
                        .is_none_or(|n| n.parent != want.parent || n.name != want.name)
                })
                .map(|(id, _)| *id)
                .collect();
            if pending.is_empty() {
                return out;
            }
            let free = |cur: &IdTree, id: NodeId, parent: NodeId, n: &str| {
                let key = volume_key(volume, n);
                (parent == ROOT || cur.has(parent))
                    && !cur.subtree(id).contains(&parent)
                    && !cur.nodes.iter().any(|(other, o)| {
                        *other != id && o.parent == parent && volume_key(volume, &o.name) == key
                    })
            };
            let ready = pending.iter().copied().find(|id| {
                let want = &kept.nodes[id];
                free(&cur, *id, want.parent, &want.name)
            });
            if let Some(id) = ready {
                let want = &kept.nodes[&id];
                let kind = cur.get(id).map_or(Kind::Folder, |n| n.kind.clone());
                cur.insert(id, want.parent, &want.name, kind);
            } else {
                // Nothing can go: a name is held by an item that must
                // leave it first, in a circle of names (R53) or as a
                // folder that goes once what stays in it is out (seed
                // 49: a share's folder back under a new id). That item
                // steps aside under a transient name in its folder.
                let blocker = pending.iter().find_map(|p| {
                    let want = &kept.nodes[p];
                    if want.parent != ROOT && !cur.has(want.parent) {
                        return None;
                    }
                    let key = volume_key(volume, &want.name);
                    cur.nodes
                        .iter()
                        .find(|(o, n)| {
                            *o != p && n.parent == want.parent && volume_key(volume, &n.name) == key
                        })
                        .map(|(o, n)| (*o, n.clone()))
                });
                let Some((id, here)) = blocker else {
                    panic!("the stand-in cannot place {pending:?} on {name}'s disk");
                };
                let stamp = Stamp::local(self.time, dev.ctx.utc_offset_secs);
                let transient = (1..=u32::MAX)
                    .map(|n| swap_name(&here.name, name, stamp, n, 250))
                    .find(|t| free(&cur, id, here.parent, t))
                    .unwrap_or_default();
                cur.insert(id, here.parent, &transient, here.kind.clone());
            }
            out.push(cur.clone());
        }
        panic!("the stand-in did not finish the moves on {name}'s disk");
    }

    /// "Two folders become one" (3.5 creation rows, R43, R44): where the
    /// round makes a new folder at the very place of a folder of the disk
    /// that it takes away, the disk's folder is that folder; the stand-in
    /// keeps trees by id, so the disk's folder takes the new id, and what
    /// is in it stays where it is (seed 10544: a folder kept for what it
    /// holds joins Hearth's folder of its name; taken away and made again
    /// step by step, a listed file in it would have moved). Returns whether
    /// any folder took a new id.
    fn adopt_folders(
        cur: &mut IdTree,
        kept: &IdTree,
        volume: hearth_sync_model::name::Volume,
    ) -> bool {
        let mut adopted = false;
        // Each pass adopts one folder; a folder above goes first.
        for _ in 0..=kept.nodes.len() {
            let pair = kept.nodes.iter().find_map(|(new, want)| {
                if cur.has(*new) || !want.kind.is_folder() {
                    return None;
                }
                let key = volume_key(volume, &want.name);
                cur.nodes
                    .iter()
                    .find(|(old, n)| {
                        !kept.has(**old)
                            && n.kind.is_folder()
                            && n.parent == want.parent
                            && volume_key(volume, &n.name) == key
                    })
                    .map(|(old, _)| (*old, *new))
            });
            let Some((old, new)) = pair else {
                return adopted;
            };
            if let Some(node) = cur.nodes.remove(&old) {
                cur.nodes.insert(new, node);
            }
            for n in cur.nodes.values_mut() {
                if n.parent == old {
                    n.parent = new;
                }
            }
            adopted = true;
        }
        adopted
    }

    /// The contents of a round put in place on the device's disk, from
    /// `now` (every item at its place) to `finished`, one visible change
    /// per stage: a download put in place, or a replace swapped with the
    /// conflict copy that keeps the old content (3.7 steps 4 and 5).
    /// Each stage with the nodes it changed.
    fn fill_stages(now: &IdTree, finished: &IdTree, s: &Settled) -> Vec<(IdTree, Vec<NodeId>)> {
        let mut cur = now.clone();
        let mut out = Vec::new();
        let changing: Vec<NodeId> = finished
            .nodes
            .iter()
            .filter(|(id, n)| cur.get(**id) != Some(*n))
            .map(|(id, _)| *id)
            .collect();
        let mut done: BTreeSet<NodeId> = BTreeSet::new();
        for id in &changing {
            if done.contains(id) {
                continue;
            }
            let mut group = vec![*id];
            // The copy that keeps this item's old content goes with it.
            for c in &s.copies {
                if c.from == *id && c.id != *id && changing.contains(&c.id) && !now.has(c.id) {
                    group.push(c.id);
                }
            }
            // A copy waits for its item's swap.
            if s.copies.iter().any(|c| {
                c.id == *id && c.from != *id && changing.contains(&c.from) && !now.has(*id)
            }) {
                continue;
            }
            for g in &group {
                if let Some(n) = finished.get(*g) {
                    cur.nodes.insert(*g, n.clone());
                }
                done.insert(*g);
            }
            out.push((cur.clone(), group));
        }
        out
    }

    /// Makes the device's side of the outcome in the order of sync.md
    /// 3.7: first what moves and what goes, then the downloads, then each
    /// new content put in place. A file whose content is replaced keeps
    /// its old content at its name until its own swap, where old and new
    /// are swapped and the old one examined and taken away (3.7 steps 4
    /// and 5: a reader of the path sees the whole old content or the
    /// whole new one, never nothing). What goes is unlinked where Hearth
    /// has it, and put in the computer's trash where Hearth keeps nothing
    /// of it (R52). Every visible change is a step of its own
    /// (docs/model-needs.md).
    // The steps of 3.7 in order, with each mutant's defect at the step
    // it breaks.
    #[allow(clippy::too_many_lines)]
    fn pull_to_device(&mut self, name: &str, dev: &Dev, s: &Settled) {
        let kept = moved_shape(&dev.tree, &s.device);
        // What stays on the disk needs no place: the same device under
        // another name (I1), at the moment it leaves. So only a content a
        // file the disk holds now keeps through the round (the same node,
        // moved or not), or that the round's conflict copy keeps from the
        // disk's own file: a content that arrives by a download only comes
        // after the removal (seed 3498: since the lead's R52 ruling Hearth's
        // copy elsewhere no longer answers, and the file was unlinked before
        // the download of that copy put the content back on the disk).
        let mut stays: BTreeSet<Hash> = dev
            .tree
            .nodes
            .iter()
            .filter_map(|(id, n)| {
                let h = n.kind.hash()?;
                (s.device.get(*id).and_then(|after| after.kind.hash()) == Some(h))
                    .then(|| h.clone())
            })
            .collect();
        stays.extend(
            s.copies
                .iter()
                .filter(|c| dev.tree.get(c.from).and_then(|n| n.kind.hash()) == Some(&c.hash))
                .map(|c| c.hash.clone()),
        );
        // Without a trash (`fault no-trash`) nothing goes there: what
        // leaves then is what the person's Remove lets go for good (3.7).
        let has_trash = !dev.no_trash;
        let trash_of = |this: &World, at: &IdTree, gone: &[(NodeId, Hash)], replace: bool| {
            gone.iter()
                .filter(|(id, h)| {
                    has_trash
                        && !stays.contains(h)
                        && this.hearth_keeps_nothing(dev, *id, h, replace)
                })
                .filter_map(|(id, h)| at.path(*id).map(|p| (p.join("/"), h.clone())))
                .collect::<Vec<_>>()
        };
        if kept != dev.tree {
            // The synced tree follows the moves at the last of them (a
            // move is committed with its own record, sync.md 3.7 step 6),
            // with the contents still as they were synced: a file moved and
            // then replaced is known as synced at its new place when the
            // replace comes (I2 reads the synced tree there; seed 3083).
            // Not before the last: a row leaves with its file, never ahead
            // of it (I1 finds a removed file's entry by its row).
            let mut moved_base = IdTree::new();
            for (id, after) in &s.base.nodes {
                match dev.base.get(*id) {
                    // The old content while a download is still to come;
                    // what the disk already holds otherwise (an upload
                    // made it so this round: a row of an entry never had
                    // the old content, and R27 judges rows by id).
                    Some(old) => {
                        let holds_new = dev
                            .tree
                            .get(*id)
                            .is_some_and(|n| n.kind.same_content(&after.kind));
                        let kind = if holds_new { &after.kind } else { &old.kind };
                        moved_base.insert(*id, after.parent, &after.name, kind.clone());
                    }
                    None if after.kind.is_folder() && kept.has(*id) => {
                        moved_base.insert(*id, after.parent, &after.name, Kind::Folder);
                    }
                    None => {}
                }
            }
            let stages = self.move_stages(name, &dev.tree, &kept);
            let last = stages.len().saturating_sub(1);
            let mut prev = dev.tree.clone();
            for (k, stage) in stages.into_iter().enumerate() {
                let removed: Vec<(NodeId, Hash)> = prev
                    .nodes
                    .iter()
                    .filter(|(id, _)| !stage.has(**id))
                    .filter_map(|(id, n)| n.kind.hash().map(|h| (*id, h.clone())))
                    .collect();
                let trashed = trash_of(self, &prev, &removed, false);
                self.note_outside(dev, &removed, false);
                let mutant = self.mutant;
                let on_hearth = &self.ever_on_hearth;
                if let Some(d) = self.devs.get_mut(name) {
                    d.tree = stage.clone();
                    if k == last {
                        d.base = moved_base.clone();
                        // The rows written here are of the round's outcome:
                        // a node that is an entry of Hearth's by now is that
                        // entry (its alias ends with this write of its row,
                        // not at the commit after it; seed 5492: an edit
                        // under a name Hearth moved out of sync went up as
                        // a new entry, and its row, shown at this step,
                        // still named the old one).
                        d.aliases.retain(|new, _| !on_hearth.contains(new));
                    }
                    d.trash.extend(trashed);
                    if mutant == Mutant::KeepsCopies {
                        d.recovered.extend(removed.iter().map(|(_, h)| h.clone()));
                    }
                }
                let what = if removed.is_empty() && prev.nodes.len() <= stage.nodes.len() {
                    "moved"
                } else {
                    "took away what goes"
                };
                self.engine(name, EngineAction::Disk(what.into()));
                prev = stage;
            }
        }
        let incoming: Vec<(String, NodeId, Hash)> = s
            .device
            .nodes
            .iter()
            .filter(|(id, n)| {
                n.kind.hash().is_some()
                    && !dev
                        .tree
                        .get(**id)
                        .is_some_and(|o| o.kind.same_content(&n.kind))
            })
            // What the disk already holds where the engine may read it
            // is copied there, not downloaded.
            .filter(|(_, n)| !dev.reads_locally(n.kind.hash().map_or("", String::as_str)))
            .filter_map(|(id, n)| {
                s.device
                    .path(*id)
                    .map(|p| (p.join("/"), *id, n.kind.hash().cloned().unwrap_or_default()))
            })
            .collect();
        let redownload_all = self.mutant == Mutant::RedownloadAfterDbLoss && dev.after_db_loss;
        let mut downloads = incoming.clone();
        if redownload_all {
            for (id, n) in &s.device.nodes {
                if let Some(h) = n.kind.hash()
                    && let Some(p) = s.device.path(*id).map(|p| p.join("/"))
                    && !downloads.iter().any(|(q, _, _)| *q == p)
                {
                    downloads.push((p, *id, h.clone()));
                }
            }
        }
        let mut corrupt_in = dev.corrupt_download_in;
        let mut placed_corrupt: Option<(String, Hash)> = None;
        for (path, id, hash) in &downloads {
            // A download names its entry by Hearth's path and id (R50);
            // the device's path is Hearth's in NFC.
            let entry = Some(*id);
            self.request(
                name,
                RequestKind::Download {
                    path: nfc(path),
                    entry,
                    hash: hash.clone(),
                },
                Outcome::Done,
            );
            let altered = corrupt_in == Some(1);
            corrupt_in = corrupt_in.and_then(|n| n.checked_sub(1)).filter(|n| *n > 0);
            if altered {
                if self.mutant == Mutant::TrustCorruptDownload {
                    placed_corrupt = Some((path.clone(), format!("corrupt:{hash}")));
                } else {
                    // The hash does not match: fetched again (3.6).
                    self.engine(name, EngineAction::Note("hash mismatch".into()));
                    self.request(
                        name,
                        RequestKind::Download {
                            path: nfc(path),
                            entry,
                            hash: hash.clone(),
                        },
                        Outcome::Done,
                    );
                }
            }
        }
        if let Some(d) = self.devs.get_mut(name) {
            d.corrupt_download_in = corrupt_in;
        }
        if self.mutant == Mutant::PartialVisible
            && let Some((path, _, hash)) = incoming.first()
        {
            let mut partial = self.devs.get(name).map_or_default(|d| d.tree.clone());
            if let Some(id) = s
                .device
                .at_path(&path.split('/').map(str::to_string).collect::<Vec<_>>())
                && let Some(n) = s.device.get(id)
            {
                partial.insert(
                    id,
                    n.parent,
                    &n.name,
                    Kind::File {
                        hash: format!("partial:{hash}"),
                        mtime: 0,
                    },
                );
                if partial.path(id).is_some()
                    && let Some(d) = self.devs.get_mut(name)
                {
                    d.tree = partial;
                    self.engine(name, EngineAction::Disk("writing".into()));
                }
            }
        }
        let mut finished = s.device.clone();
        if let Some((path, bad)) = placed_corrupt
            && let Some(id) =
                finished.at_path(&path.split('/').map(str::to_string).collect::<Vec<_>>())
            && let Some(n) = finished.nodes.get_mut(&id)
        {
            n.kind = Kind::File {
                hash: bad,
                mtime: 0,
            };
        }
        if self.mutant == Mutant::RestsDuringSwapWindow {
            // The swap first, with the unsynced files it replaced left
            // under their temporary names; a wait; then the copies.
            let copies: Vec<NodeId> = s
                .copies
                .iter()
                .filter(|c| c.reason == CopyReason::BothEdited && finished.has(c.id))
                .map(|c| c.id)
                .collect();
            if !copies.is_empty() {
                let waiting: Vec<Hash> = s
                    .copies
                    .iter()
                    .filter(|c| copies.contains(&c.id))
                    .map(|c| c.hash.clone())
                    .collect();
                let mut swapped = finished.clone();
                for id in &copies {
                    swapped.nodes.remove(id);
                }
                if let Some(d) = self.devs.get_mut(name) {
                    d.tree = swapped;
                    d.temporary.extend(waiting.iter().cloned());
                }
                self.engine(name, EngineAction::Disk("swapped".into()));
                self.request(name, RequestKind::Wait, Outcome::Done);
                if let Some(d) = self.devs.get_mut(name) {
                    for h in &waiting {
                        d.temporary.remove(h);
                    }
                }
            }
        }
        let now = self.devs.get(name).map_or_default(|d| d.tree.clone());
        for (stage, group) in Self::fill_stages(&now, &finished, s) {
            let at_swap = self.devs.get(name).map_or_default(|d| d.tree.clone());
            // The files this stage replaces, with the content they held.
            let replaced: Vec<(NodeId, Hash)> = group
                .iter()
                .filter_map(|id| {
                    let old = at_swap.get(*id)?;
                    let new = stage.get(*id)?;
                    let h = old.kind.hash()?;
                    (!old.kind.same_content(&new.kind)).then(|| (*id, h.clone()))
                })
                .collect();
            let trashed = trash_of(self, &at_swap, &replaced, true);
            self.note_outside(dev, &replaced, true);
            let mutant = self.mutant;
            if let Some(d) = self.devs.get_mut(name) {
                d.tree = stage;
                if mutant == Mutant::LeavesUnsyncedInTemp {
                    d.temporary.extend(replaced.iter().map(|(_, h)| h.clone()));
                } else {
                    d.trash.extend(trashed);
                }
                if mutant == Mutant::KeepsCopies {
                    d.recovered.extend(replaced.iter().map(|(_, h)| h.clone()));
                }
            }
            self.engine(name, EngineAction::Disk("put in place".into()));
        }
    }
}

/// A share's leaving that a device has not been told of: the mount's
/// name in the scenario, its root and its place when it left.
#[derive(Debug, Clone)]
struct UntoldLeave {
    mount: String,
    root: NodeId,
    path: String,
}

impl Dev {
    /// The lead's ruling of 2026-12-02, at the person's act `act` on this
    /// device: a delete or change of kind of the folder it knows as a
    /// present mount's (one of `roots`), or of a folder above it, puts
    /// the mount into `roots_missing`.
    fn note_root_removal(&mut self, roots: &BTreeSet<NodeId>, act: &Act) {
        let (Act::Delete { path } | Act::Retype { path, .. }) = act else {
            return;
        };
        let Some(top) = lookup(&self.tree, Namespace::Device(self.ctx.volume), path) else {
            return;
        };
        for id in self.tree.subtree(top) {
            if roots.contains(&id)
                && (self.known_mounts.contains(&id) || self.base.has(id))
                && self.tree.get(id).is_some_and(|n| n.kind.is_folder())
            {
                self.roots_missing.insert(id);
            }
        }
    }

    /// The base the round merges from: the synced tree, with the root
    /// row of each mount this device knows as its folder's
    /// (`known_mounts`) where a restore's resync emptied it and the disk
    /// still holds the folder. A restore drops what the device held from
    /// Hearth, not which local folder is the mount's (R22 part 2, as the
    /// checker's `History::known_folders` reads it), so a mount Hearth
    /// moved meanwhile is followed there (contract (o)), never read as
    /// the person's folder, sent as a new folder of home, beside one made
    /// new for the mount (seed 35279 of the proof on 2d15e0e; for the same
    /// reason `forget_identities` leaves such a folder its id). A row of a
    /// folder records no content (R27 judges contents).
    fn with_known_mount_roots(&self) -> IdTree {
        let mut base = self.base.clone();
        for root in &self.known_mounts {
            if base.has(*root) {
                continue;
            }
            if let Some(n) = self.tree.get(*root)
                && n.kind.is_folder()
                && base.has(n.parent)
            {
                base.insert(*root, n.parent, &n.name, Kind::Folder);
            }
        }
        base
    }

    /// Whether the disk holds `hash` in a file the engine may read: not
    /// a file in use (3.10) and not one under a denied path, whose bytes
    /// the disk refuses. Only such a file may stand in for a download
    /// (seeds 29611 and 30528 of the proof on 2d15e0e: the stand-in put
    /// Hearth's file in place from a denied file's bytes, and from a file
    /// in use, with no download; a real disk would have refused the read).
    fn reads_locally(&self, hash: &str) -> bool {
        self.tree.to_paths().entries.iter().any(|(p, k)| {
            let p = nfc(p);
            k.hash().is_some_and(|h| h == hash)
                && !self.in_use.contains_key(&p)
                && !self.denied.iter().any(|d| is_within(&p, d))
        })
    }

    /// Ends the use of every file in use whose path the disk no longer
    /// holds a file at (3.10 speaks of the file the disk reports): the
    /// person deleted it, moved it away or made it a folder, judged at the
    /// file as the disk spells it (another name of the same NFC path is
    /// another file: seed 59779). Once ended,
    /// a file that comes to that path later is not in use. The checker
    /// keeps the same rule after every step (`check_in_use`).
    fn let_go_of_files_gone(&mut self) {
        let disk = self.tree.to_paths();
        self.in_use
            .retain(|_, (_, _, spelled)| disk.get(spelled).is_some_and(|k| !k.is_folder()));
    }

    /// R6's watch of a departed share's folder ends at its person's act
    /// on the folder or above it: deleted, made a file, or moved away
    /// (itself or with a folder above it), it is no longer the folder the
    /// share left, and its listing ends with it ("The person then deletes
    /// it, moves it out ..."; the checker's `History::departed_folder`).
    /// What stays of it on the disk is the person's own and syncs from
    /// where it is (seed 53819: the person deleted the departed folder,
    /// and its listing stayed; the fourth review's probe A: that stale
    /// listing then let a new folder of the person's at the place merge
    /// into the returning share).
    fn let_go_of_departed_moved(&mut self) {
        if self.root != RootState::Present {
            return;
        }
        let ns = Namespace::Device(self.ctx.volume);
        let departed_at = |p: &str| {
            lookup(&self.tree, ns, p).filter(|id| {
                self.departed.contains_key(id)
                    && self.tree.get(*id).is_some_and(|n| n.kind.is_folder())
            })
        };
        let mut still: BTreeSet<NodeId> = BTreeSet::new();
        let mut stale: Vec<ListedAt> = Vec::new();
        for (at, why) in &self.listed {
            if let ListedAt::Device(p) = at
                && why == "no_longer_shared"
            {
                match departed_at(p) {
                    Some(id) => {
                        still.insert(id);
                    }
                    None => stale.push(at.clone()),
                }
            }
        }
        for at in stale {
            self.listed.remove(&at);
        }
        let gone: Vec<NodeId> = self
            .departed
            .keys()
            .filter(|id| !still.contains(id))
            .copied()
            .collect();
        for id in gone {
            self.departed.remove(&id);
            if self.tree.has(id) {
                for inside in self.tree.subtree(id) {
                    self.local_only.remove(&inside);
                }
            }
        }
    }

    /// A device of the scenario at the run's start: its disk and synced
    /// tree as Hearth's, online, with nothing pending.
    fn new(
        spec: &hearth_sync_model::scenario::DeviceSpec,
        server: &IdTree,
        epochs: BTreeMap<String, String>,
    ) -> Dev {
        Dev {
            ctx: DeviceContext {
                device: spec.name.clone(),
                utc_offset_secs: spec.utc_offset_secs,
                volume: spec.volume,
                mounts: Vec::new(),
                removed_alone: BTreeSet::new(),
            },
            tree: server.clone(),
            base: server.clone(),
            temporary: BTreeSet::new(),
            recovered: BTreeSet::new(),
            trash: Vec::new(),
            no_trash: false,
            remove_allowed: BTreeSet::new(),
            replaced_disk: None,
            before_edit: BTreeMap::new(),
            answer_lost: BTreeSet::new(),
            pending_removal: BTreeSet::new(),
            aliases: BTreeMap::new(),
            listed: BTreeMap::new(),
            online: true,
            root: RootState::Present,
            paused: None,
            pause_crossings: Vec::new(),
            saved_tree: None,
            skew: 0,
            remote_view: server.to_paths_with_ids(),
            news: false,
            local_view: server.to_paths(),
            root_vanish_in: None,
            edit_after_rename: None,
            local_only: BTreeSet::new(),
            taken_back: BTreeSet::new(),
            leaving: BTreeSet::new(),
            departed: BTreeMap::new(),
            e2ee_refused: BTreeSet::new(),
            e2ee_retry: false,
            denied: BTreeSet::new(),
            in_use: BTreeMap::new(),
            refused_copies: BTreeSet::new(),
            mass: MassGuard::default(),
            fail_next_request: false,
            lose_next_answer: false,
            crash_next_round: false,
            corrupt_download_in: None,
            disk_full_next: false,
            restore_under_write: false,
            epochs,
            after_crash: false,
            after_db_loss: false,
            known_mounts: BTreeSet::new(),
            roots_missing: BTreeSet::new(),
            untold_leaves: Vec::new(),
            mounts_read: None,
        }
    }

    /// What is shut out of sync on this disk (R6): a departed share's
    /// folder and everything in it now, also what the person has made
    /// in it since (seed 192: a folder made there had no parent in the
    /// merge's picture). Known by place: what the person moved out of the
    /// folder is theirs again.
    fn shut_out(&self) -> BTreeSet<NodeId> {
        self.local_only
            .iter()
            .filter(|id| {
                self.tree
                    .get(**id)
                    .is_some_and(|n| !self.local_only.contains(&n.parent))
            })
            .flat_map(|root| self.tree.subtree(*root))
            .collect()
    }

    /// The synced tree as the trace shows it: each row with the id of
    /// the Hearth entry it stands for, through the merge's renumbering
    /// (an alias ends at the commit after which Hearth has an entry of
    /// that id: the row is then that entry's).
    fn synced_with_ids(&self) -> PathTree {
        let mut t = self.base.to_paths_with_ids();
        for id in t.ids.values_mut() {
            *id = self.entry_of(*id);
        }
        t
    }

    /// The Hearth entry node `id` stands for: itself, or through the
    /// merge's renumbering the entry its synced row still names (R50,
    /// R21 part 2).
    fn entry_of(&self, mut id: NodeId) -> NodeId {
        // Each alias points to an older id; a chain ends.
        for _ in 0..=self.aliases.len() {
            match self.aliases.get(&id) {
                Some(old) => id = *old,
                None => break,
            }
        }
        id
    }
}

/// The folder of `tree` at exactly `place`, every name compared in NFC
/// and nothing else (contract (o): a mount's place is exact; the case or
/// width rules of a volume do not make another name the same place).
fn folder_at_place(tree: &IdTree, place: &str) -> Option<NodeId> {
    let mut at = ROOT;
    for name in place.split('/') {
        let want = nfc(name);
        at = tree
            .nodes
            .iter()
            .find(|(_, n)| n.parent == at && nfc(&n.name) == want)
            .map(|(id, _)| *id)?;
    }
    (at != ROOT && tree.get(at).is_some_and(|n| n.kind.is_folder())).then_some(at)
}

/// Shuts the person's folder at a mount's place out of sync on device
/// `d` (`take_mount_places`): `subtree` is the folder with all in it,
/// `kept_by_row_b` what row B keeps of it where Hearth deleted it.
fn shut_out_at_a_place(
    d: &mut Dev,
    server: &IdTree,
    subtree: BTreeSet<NodeId>,
    kept_by_row_b: &BTreeSet<NodeId>,
    next: &mut NodeId,
) {
    // The person's folder, with ids of its own: after a lost
    // database the disk's folder may still carry the mount's
    // root's (`forget_identities` keeps an id Hearth has at
    // that very place), and the merge must not read the
    // shut-out folder as the mount's root gone.
    // An item of Hearth's the person moved into the folder
    // before the device met the mount keeps its id, as one
    // moved in afterwards does: its synced row is its entry's,
    // the move waits with the folder, and an edit of it is
    // sent (the lead's ruling of 2026-12-04; the sixth
    // review's finding 2, shape A: under an id of its own the
    // row read as the person's delete, which went to Hearth
    // while the edit stayed here).
    // (What row B keeps of a folder Hearth deleted is new,
    // under ids of its own; the unedited rest keeps its ids
    // and leaves by the ordinary rows.)
    let (synced, inside): (BTreeSet<NodeId>, BTreeSet<NodeId>) =
        subtree.into_iter().partition(|id| {
            // (A kept folder keeps its id, so that the rest
            // in it is not read as moved by the person.)
            d.base.has(*id)
                && !(kept_by_row_b.contains(id)
                    && d.tree.get(*id).is_some_and(|n| !n.kind.is_folder()))
        });
    let renumbered = renumber(&mut d.tree, &inside, next);
    d.local_only.extend(renumbered.values().copied());
    // ("The unedited rest of the folder leaves by the
    // ordinary rows": what Hearth deleted of a folder row B
    // keeps is not held with it.)
    let leaves =
        |id: &NodeId| !kept_by_row_b.is_empty() && !server.has(*id) && !kept_by_row_b.contains(id);
    d.leaving
        .extend(synced.iter().copied().filter(|id| leaves(id)));
    // (Nor are the kept folders shut out in this round: they
    // stay by the hold of their place, in the merge's
    // picture, so that what leaves has its folder there. Once
    // their rows are gone the next round shuts the folder
    // out whole, as any folder of the person's at the place.)
    d.local_only.extend(
        synced
            .into_iter()
            .filter(|id| !leaves(id) && !kept_by_row_b.contains(id)),
    );
}

/// The lead's ruling of 2026-12-04 on the seventh review's finding 2
/// ("row B makes the file and its folder new items of the person's"):
/// the items row B keeps of `folder`, a synced folder of device `d` that
/// Hearth (`server`) deleted and that is no mount's own. A file of the
/// folder's synced rows that Hearth deleted and the person edited, and
/// the folders above it up to `folder`. `subtree` is the folder with all
/// in it on the disk.
fn kept_by_row_b(
    d: &Dev,
    server: &IdTree,
    folder: NodeId,
    subtree: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    if !d.base.has(folder) || server.has(folder) || d.known_mounts.contains(&folder) {
        return BTreeSet::new();
    }
    let edited: Vec<NodeId> = subtree
        .iter()
        .copied()
        .filter(|id| {
            !server.has(*id)
                && subtree.contains(&d.base.get(*id).map_or(*id, |n| n.parent))
                && matches!(
                    (d.base.get(*id), d.tree.get(*id)),
                    (Some(was), Some(now))
                        if !now.kind.is_folder() && !was.kind.same_content(&now.kind)
                )
        })
        .collect();
    let mut kept = BTreeSet::new();
    for id in edited {
        let mut at = id;
        while kept.insert(at) && at != folder {
            at = d.tree.get(at).map_or(folder, |n| n.parent);
        }
    }
    kept.retain(|id| !server.has(*id));
    kept
}

/// Gives the nodes `ids` of `tree` new ids from `next`, keeping the tree's
/// shape. Returns old id to new id.
fn renumber(
    tree: &mut IdTree,
    ids: &BTreeSet<NodeId>,
    next: &mut NodeId,
) -> BTreeMap<NodeId, NodeId> {
    let mut new_ids = BTreeMap::new();
    for id in ids {
        if tree.nodes.contains_key(id) {
            new_ids.insert(*id, *next);
            *next += 1;
        }
    }
    tree.renumber(&new_ids);
    new_ids
}

/// The listings of one item the merge lists (docs/model-needs.md): the
/// reason on the side where the obstacle is, and, when the item is on
/// both sides under two paths, a pointer on the other side.
fn list_item(
    listed: &mut BTreeMap<ListedAt, String>,
    why: &Listing,
    device: Option<String>,
    hearth: Option<String>,
) {
    let code = why.code();
    match why {
        // One of the engine's own names on Hearth: outside sync, and
        // listed there (R21 part 1). The device has nothing of it.
        Listing::EngineName => {
            if let Some(h) = hearth {
                listed.insert(ListedAt::Hearth(h), code);
            }
        }
        // The device cannot hold Hearth's name: Hearth's item is listed;
        // the device's copy under its old name points at it (R10). So is
        // a mount's root its person moved on the device: Hearth's root
        // is listed `mount_root`, the device's folder points at it.
        Listing::DeviceRefused(_) | Listing::MountRoot => {
            if let Some(h) = hearth {
                if let Some(d) = device {
                    listed.insert(ListedAt::Device(d), format!("other_name:{h}"));
                }
                listed.insert(ListedAt::Hearth(h), code);
            }
        }
        // The device's item cannot go to Hearth as it is here: it is
        // listed; Hearth's copy at its old place points at it.
        // The device's item cannot go to Hearth as it is here: it is
        // listed; Hearth's copy at its old place points at it. Likewise
        // a second local spelling, which stays on the device (R4): where
        // Hearth has the item under the name it had before, that copy
        // points at it.
        Listing::HearthRefused(_) | Listing::ReadOnlyMove | Listing::SecondSpelling => {
            if let Some(d) = device {
                if let Some(h) = hearth {
                    listed.insert(ListedAt::Hearth(h), format!("other_name:{d}"));
                }
                listed.insert(ListedAt::Device(d), code);
            }
        }
        // An item of Hearth's waits there for its name, and when the
        // device holds it under another name that copy points at it.
        Listing::NameClash => match (device, hearth) {
            (Some(d), None) => {
                listed.insert(ListedAt::Device(d), code);
            }
            (device, Some(h)) => {
                if let Some(d) = device {
                    listed.insert(ListedAt::Device(d), format!("other_name:{h}"));
                }
                listed.insert(ListedAt::Hearth(h), code);
            }
            (None, None) => {}
        },
        Listing::ReadOnlyEdit
        | Listing::ReadOnlyCreate
        | Listing::KeptForIgnored
        | Listing::HoldsListed => {
            if let Some(d) = device {
                listed.insert(ListedAt::Device(d), code);
            }
        }
        // A synced item moved into a folder that stays on the device:
        // Hearth's entry is kept as it is and points at the device's
        // item; the reason is the folder's own listing (finding 19).
        Listing::MovedIntoKept => {
            if let (Some(d), Some(h)) = (device, hearth) {
                listed.insert(ListedAt::Hearth(h), format!("other_name:{d}"));
            }
        }
    }
}

/// One write's effect on Hearth's tree.
#[derive(Debug, Clone)]
enum Change {
    Insert(NodeId, Node),
    Remove(NodeId),
    Place(NodeId, NodeId, String),
    Content(NodeId, Kind),
}

impl Change {
    fn apply(&self, tree: &mut IdTree) {
        match self {
            Change::Insert(id, n) => {
                tree.nodes.insert(*id, n.clone());
            }
            Change::Remove(id) => {
                for gone in tree.subtree(*id) {
                    tree.nodes.remove(&gone);
                }
            }
            Change::Place(id, parent, name) => {
                if let Some(n) = tree.nodes.get_mut(id) {
                    n.parent = *parent;
                    n.name.clone_from(name);
                }
            }
            Change::Content(id, kind) => {
                if let Some(n) = tree.nodes.get_mut(id) {
                    n.kind = kind.clone();
                }
            }
        }
    }
}

/// Takes out of a synced tree every row whose folder row is gone: the
/// synced row of an item renamed to an ignored name (R21 part 2, kept by
/// `aliases`) outlives the row of its folder when Hearth replaces that
/// folder (seed 3183: a folder made a file twice while another device
/// renamed a file in it to `.htaccess`). Such a row stands for nothing
/// the merge can place; the item is outside sync on the disk anyway.
fn drop_orphan_rows(base: &mut IdTree) {
    loop {
        let orphans: Vec<NodeId> = base
            .nodes
            .iter()
            .filter(|(_, n)| n.parent != ROOT && !base.nodes.contains_key(&n.parent))
            .map(|(id, _)| *id)
            .collect();
        if orphans.is_empty() {
            return;
        }
        for id in orphans {
            base.nodes.remove(&id);
        }
    }
}

/// The disk after the first visible step of a round that takes the disk
/// from `now` to `outcome`: every item at its place in the outcome with
/// the content it has now, what goes already gone, and the files new to
/// the disk not yet there (they and the new contents come at the next
/// step, "put in place"). A folder new to the disk is made here, so the
/// moves have somewhere to go.
fn moved_shape(now: &IdTree, outcome: &IdTree) -> IdTree {
    let mut kept = IdTree::new();
    for (id, after) in &outcome.nodes {
        match now.get(*id) {
            Some(here) => {
                kept.insert(*id, after.parent, &after.name, here.kind.clone());
            }
            None if after.kind.is_folder() => {
                kept.insert(*id, after.parent, &after.name, Kind::Folder);
            }
            None => {}
        }
    }
    kept
}

/// The files deleted or overwritten per side (`true`: Hearth) and mount,
/// each once as the item it is (`check::Items`; the lead's MR1,
/// 2026-12-02: a file replaced, or moved, and later removed is one file
/// of the count; "count by item, its identity, not its path").
type MassCounts = BTreeMap<(bool, String), BTreeSet<ItemNo>>;

/// Whether `n` files changed of `total` passes both thresholds of `cfg`
/// (3.11, R1), as the checker judges them.
fn n_over(n: usize, total: usize, cfg: &CheckConfig) -> bool {
    n > cfg.mass_files && n * cfg.mass_fraction.1 > total * cfg.mass_fraction.0
}

/// Whether `loss` removes an item whose replace the pause in `shown`
/// showed (the mutant `CountsOvertakingAsApproved` takes it as approved):
/// on the disk, a synced file whose entry Hearth then held with another
/// content; on Hearth, an entry whose file the disk then held with another
/// content.
fn overtakes_shown(shown: &Snapshot, name: &str, loss: &Loss) -> bool {
    let Some(d) = shown.device(name) else {
        return false;
    };
    let row = nfc(&loss.path);
    let Some(id) = d.synced.id_at(&row) else {
        return false;
    };
    let synced = d.synced.hash_at(&row);
    if loss.side == "hearth" {
        d.tree.hash_at(&row).is_some_and(|h| Some(h) != synced)
    } else {
        let server = &shown.server.tree;
        server
            .path_of(id)
            .and_then(|p| server.hash_at(p))
            .is_some_and(|h| Some(h) != synced)
    }
}

/// Adds every file of `more` to `counts`.
fn add_mass(counts: &mut MassCounts, more: &MassCounts) {
    for (key, files) in more {
        counts
            .entry(key.clone())
            .or_default()
            .extend(files.iter().copied());
    }
}

/// How many files `counts` holds at `key`.
fn mass_len(counts: &MassCounts, key: &(bool, String)) -> usize {
    counts.get(key).map_or(0, BTreeSet::len)
}

/// Moves on a disk, each `(from, to)`, in the order made.
type DiskMoves = Vec<(String, String)>;

/// What the stand-in's mass-change guard holds for a device (3.11, R1,
/// R1W, MQ12).
#[derive(Debug, Clone, Default)]
struct MassGuard {
    /// Files deleted or overwritten per side and mount since the last
    /// confirmation that named that mount and side, or since the run's
    /// start. Empty while an approval runs: it holds them then.
    counted: MassCounts,
    /// The plan a confirmation approved, while it runs.
    approval: Option<MassApproval>,
    /// Per side and mount, Hearth's clock at the last counted change there
    /// (the stand-in's device never reboots, so its elapsed time is
    /// Hearth's): a quiet day since ends the count (R1, option (b)).
    last_change: BTreeMap<(bool, String), i64>,
    /// Which file is which, as the checker follows them (MR1), through
    /// the recorded steps.
    items: Items,
}

/// A plan a confirmation approved, while it runs (3.11, R1W, and the
/// lead's ruling MQ12: the items the pause showed, while unchanged).
#[derive(Debug, Clone)]
struct MassApproval {
    /// The mounts and sides the pause it answers named (its crossings,
    /// the lead's MR2); `None` for a confirmation no pause asked for (the
    /// mutant's), whose are read from the counts.
    named: Option<Vec<(bool, String)>>,
    /// The synced tree when it was confirmed: the denominator of the
    /// pause it answered.
    base: IdTree,
    /// The trace's snapshot before the confirmation: what the pause
    /// showed, Hearth and the disk (`check::approved_loss` reads it).
    shown: Snapshot,
    /// The counts when the confirmation was given.
    counted_before: MassCounts,
    /// What the approved plan deleted or overwrote so far.
    approved: MassCounts,
    /// What was deleted or overwritten since outside the approved plan,
    /// or of an approved item that changed since: counted afresh.
    afresh: MassCounts,
    /// The approved items already let through: each lets one loss go.
    taken: BTreeSet<Loss>,
    /// Hearth's clock at the confirmation or at the last change counted
    /// while it ran: a quiet day from it, with none of its removals still
    /// waiting, ends it (the lead's ruling of 2026-12-05, as
    /// `check::Guard::note_step`).
    last_change: i64,
    /// What changed since other than by this engine, and the moves that
    /// place an item where the pause showed it (`check::ApprovalWatch`).
    watch: ApprovalWatch,
}

impl MassApproval {
    /// The counts the approval stands at, with `approved` and `afresh`
    /// more to come, where `named` are the mounts and sides its pause
    /// named (R1W, as the checker reads them): a named one counts afresh
    /// from the confirmation; every other runs on from before it, with
    /// the approved files in it.
    fn standing(
        &self,
        named: &[(bool, String)],
        approved: &MassCounts,
        afresh: &MassCounts,
    ) -> MassCounts {
        let mut out = MassCounts::new();
        for counts in [&self.counted_before, &self.approved, approved] {
            for (key, files) in counts {
                if !named.contains(key) {
                    out.entry(key.clone())
                        .or_default()
                        .extend(files.iter().copied());
                }
            }
        }
        for counts in [&self.afresh, afresh] {
            add_mass(&mut out, counts);
        }
        out
    }
}

/// The original disk of a replaced root, as it was (see
/// `Dev::replaced_disk`).
#[derive(Debug, Clone)]
struct ReplacedDisk {
    tree: IdTree,
    local_only: BTreeSet<NodeId>,
    /// The departed shares' folders on it (R6), back with it (seed
    /// 29936: without them the folder's listing ended at the person's
    /// next act, `let_go_of_departed_moved`).
    departed: BTreeMap<NodeId, String>,
    recovered: BTreeSet<Hash>,
    listed: BTreeMap<ListedAt, String>,
}

/// What [`World::send_held_edits`] did besides the outcome's trees.
#[derive(Default)]
struct HeldSent {
    /// The edited files whose entry Hearth no longer has and whose last
    /// synced path gives no right to create: they stay as they are,
    /// listed `read_only_edit` (R9).
    refused: Vec<NodeId>,
    /// The device files that became the conflict copy of an edit the
    /// rights refuse, with no right to create beside the entry either
    /// (3.5 Permissions): on the device alone, under these ids, listed
    /// `read_only_edit` while they wait behind the hold.
    copies: BTreeSet<NodeId>,
}

/// A folder listed `e2ee_required` (contract (p)) or `no_longer_shared`
/// (R6) is "listed once, as the folder": the items inside it are held by
/// that one listing and are not listed separately, whatever reason of
/// their own they would have (the lead; the fourth review's finding 4:
/// the stand-in listed `Secret/.htaccess` `name_refused:reserved` inside
/// a folder refused `e2ee_required`). Every other listing inside such a
/// folder is dropped. So for the person's folder at a mount's place
/// (`mount_place_taken`), with the one exception the lead ruled on
/// 2026-12-04 (point 3): a file in it whose unsent edit the rights refuse
/// is "listed itself", `read_only_edit`, "never an unlisted wait behind a
/// hold's listing".
fn listed_once(listed: &mut BTreeMap<ListedAt, String>) {
    // Each such folder (NFC), and whether it is one at a mount's place.
    let whole: Vec<(String, bool)> = listed
        .iter()
        .filter(|(_, why)| {
            *why == "e2ee_required" || *why == "no_longer_shared" || *why == "mount_place_taken"
        })
        .filter_map(|(at, why)| match at {
            ListedAt::Device(p) => Some((nfc(p), why == "mount_place_taken")),
            _ => None,
        })
        .collect();
    // Whether the listing `why` of `p` lies inside such a folder and is
    // dropped for it: every listing but a `read_only_edit` or an `in_use`
    // that lies inside none but folders at a mount's place (the lead's
    // ruling of 2026-12-04, points 3 and 6: listed itself).
    let inside = |p: &str, why: &str| {
        let p = nfc(p);
        let around: Vec<bool> = whole
            .iter()
            .filter(|(folder, _)| p != *folder && is_within(&p, folder))
            .map(|(_, place)| *place)
            .collect();
        let kept =
            (why == "read_only_edit" || why == "in_use") && around.iter().all(|place| *place);
        !around.is_empty() && !kept
    };
    // (Hearth's end of an item waiting inside such a folder is covered by
    // the folder's listing too, R-E2EE-MOVE: "not listed on its own";
    // seeds 28892, 43047: a synced file moved into a refused folder under
    // a name Hearth refuses.)
    listed.retain(|at, why| match at {
        ListedAt::Device(p) => !inside(p, why),
        ListedAt::Hearth(_) => why
            .strip_prefix("other_name:")
            .is_none_or(|device| !inside(device, why)),
        ListedAt::Recovered(_) => true,
    });
}
