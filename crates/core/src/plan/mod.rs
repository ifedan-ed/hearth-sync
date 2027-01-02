//! The planner: from the three pictures of a node, the next single thing to
//! do for it (docs/sync.md 3.5).
//!
//! It is a pure function of the store's rows and a few sets the engine
//! keeps: it reads no clock, disk or network. For each dirty node it
//! answers one `Decision`: nothing, wait, a change of the store alone
//! (record an agreement, forget a node, merge or split nodes), one
//! operation with its condition, or a problem to list.
//!
//! Why one step per node and pass: a composite cell of the table ("move,
//! then download") is done as its first step; when that completes the base
//! records the part both sides now agree on, the node is dirty again, and
//! the next pass finds it in a simpler cell. Each step's precondition is
//! then checked against the world as it is after the previous one, never
//! against a plan made before it. Conditions on every remote write (I3)
//! make a stale step fail safely rather than act on old facts.
//!
//! The table itself is `table`: data, exhaustive. This module checks what
//! the table assumes before a step may run: the target folder exists on
//! that side, the name is free (or who keeps it, by "server keeps the
//! name"), the device can hold the name and Hearth accepts it, the mount's
//! rights allow it, no cycle would be made, and nothing is excluded by
//! selective sync, ignore rules or end-to-end encryption.
//!
//! A name Hearth gives an item that this device cannot give it (R10: the
//! volume cannot hold it; R42: another item that stays holds it under the
//! volume's rules) is never taken on the disk: the item keeps its name
//! here, is listed with Hearth's name (`other_name`), and syncs on by
//! identity; no holder is ever renamed or moved to make room. A place
//! Hearth gives an item inside a folder this device cannot hold is the
//! same: the item stays where the base has it, listed `other_name` with
//! Hearth's place, and syncs on by identity (seed 20983).
//!
//! No decision leaves a node waiting for a fact that only another
//! node's change brings without naming that node: `Decision::NotReady`
//! is for the node's own hash alone. An entry of Hearth's whose name a
//! file holds that the disk will not let the engine read is the listed
//! clash, planned again when that file is read (seed 20925); and a
//! listed node whose listing an arriving entry made stale is planned
//! again by the entry that finds it (`stale_read_only_holder`, seed
//! 21177).
//!
//! What the planner's input is (R21): the three pictures, with Hearth's
//! side left out for an entry whose name the root's rules ignore or that
//! bears one of the engine's own names. Such an entry keeps a node of its
//! own, with Hearth's picture alone, that is never planned for anything
//! (and, for an engine name, is listed); a linked node whose entry takes
//! such a name loses its Hearth side to that node and is from then on, by
//! the ordinary rows, "deleted on Hearth". The disk's side is left out by
//! the scanner, which makes no picture for an ignored name. No cell and no
//! state is added for either.
//!
//! What every decision keeps true: an operation that removes content from
//! Hearth (a replace, a delete, a folder's delete) is planned only for
//! content the base holds for that entry (I3 as R27 states it); a folder
//! goes from Hearth in one request only when everything the remote
//! picture holds below it, unfiltered, is in the base unchanged (R21);
//! a circle of waits is broken, never waited out: on disk by a parking
//! name of the engine's own (R15), on Hearth by a conditioned move to
//! R53's transient name, the only name the planner invents there besides
//! a conflict copy's; a folder of the device becomes a mount's root only
//! when it holds nothing the person made, or (after a lost database, Q1)
//! when every item in it is the mount's at the same path with the same
//! known hash, so nothing of the person's ever goes into a mount; and a
//! mount's place is its exact name, so a case twin of it here is R42's
//! clash (Q2).
//!
//! A folder kept on the device only for ignored items it holds, or for an
//! item that cannot sync (R44, E72), never blocks a folder of Hearth's
//! that comes to its name: one Hearth made
//! there, or (R44 widened, the lead's ruling of 2026-11-30) a synced
//! folder Hearth moved onto it. The kept folder becomes that folder, and
//! Hearth's contents come into it by the creation rows. A moved folder's
//! old place on the device passes to a node of its own with the base and
//! no entry, so it reads as deleted on Hearth and goes once empty
//! (`leave_old_place`): files left as synced pass with it and meet the
//! kept folder as creations; a changed file and a folder follow by a move
//! on the disk; an item the person put in it keeps the folder there (made
//! again on Hearth, as any folder Hearth deleted that still holds one).

mod echoes;
#[cfg(test)]
mod entries_tests;
pub mod table;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use crate::config::Config;
use crate::ids::{Hash, Kind, MountId, NodeId, Perms, RemoteId};
use crate::ignore::IgnoreRules;
use crate::names::{
    HoldRefusal, LocalPath, NameKey, RemoteRefusal, hold_refusal, key_of_str, remote_refusal,
    to_nfc,
};
use crate::store::{MetaKey, Store, StoreResult, Write};
use crate::tree::{
    Condition, MountKind, MountRow, NodeRecord, OpKind, ProblemKind, Subject, SwapAt,
    SwapMemberRow, SwapStep, SyncedRow,
};
use crate::view::{self, Place};
pub use echoes::OwnEchoes;
use table::{
    FileCell, FileChange, FileStep, FolderCell, FolderChange, file_cell, file_step, folder_cell,
};

/// The words of a new item on the device in a folder it may not add to:
/// kept here, never uploaded (3.5's permission rows). The leading word is
/// the listing's code, as docs/observation.md has it for the read-only
/// listings.
pub(crate) const READ_ONLY_CREATE: &str = "read_only_create: not uploaded: the folder is read-only";

/// The words of an edit of the device's that the entry's mount gives no
/// right to send (3.5's permission rows).
const READ_ONLY_EDIT: &str = "not uploaded: read-only";

/// One operation the planner asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedOp {
    /// What it does.
    pub kind: OpKind,
    /// The condition of its remote write, when it writes to Hearth.
    pub condition: Option<Condition>,
    /// The folder it puts something in.
    pub target_parent: Option<NodeId>,
    /// The name it gives.
    pub target_name: Option<String>,
    /// The content it moves.
    pub expect_hash: Option<Hash>,
    /// A problem to list with it (a read-only restore says why).
    pub problem: Option<(ProblemKind, String)>,
    /// The members of a `SwapRemote`, in the order of their steps (R53).
    /// Their `op` is filled in when the operation is journalled.
    pub swap: Vec<SwapMemberRow>,
}

impl PlannedOp {
    fn new(kind: OpKind) -> PlannedOp {
        PlannedOp {
            kind,
            condition: None,
            target_parent: None,
            target_name: None,
            expect_hash: None,
            problem: None,
            swap: Vec::new(),
        }
    }

    fn cond(mut self, c: Condition) -> PlannedOp {
        self.condition = Some(c);
        self
    }

    fn to(mut self, place: &Place) -> PlannedOp {
        self.target_parent = place.parent;
        self.target_name = Some(place.name.clone());
        self
    }

    fn expect(mut self, h: Option<Hash>) -> PlannedOp {
        self.expect_hash = h;
        self
    }

    fn listing(mut self, kind: ProblemKind, why: &str) -> PlannedOp {
        self.problem = Some((kind, why.to_owned()));
        self
    }
}

/// The planner's answer for one node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Converged, or nothing this engine may do: no longer dirty.
    Clean,
    /// Something else must happen first (a parent made, a name freed, a
    /// child moved away): planned again when the node named changes, or,
    /// with none named, when any operation completes.
    Wait(Option<NodeId>),
    /// A fact is missing that only a change will bring (a file not yet
    /// hashed at rest): no longer dirty; the change that brings the fact
    /// makes it dirty again.
    NotReady,
    /// A change of the store alone; the node is planned again after it.
    Record(Vec<Write>),
    /// One operation.
    Op(PlannedOp),
    /// List it (I10) and leave it alone until something changes.
    Problem(ProblemKind, String),
}

/// The words of `mount_place_taken` for a folder. They promise no more
/// than is so (E112, 2026-12-22): what the person makes in it is not sent,
/// but what was synced already goes on following Hearth there, a delete
/// included (R55: Hearth is the source of truth).
fn folder_where_a_mount_goes(m: &MountRow) -> String {
    format!(
        "a folder of yours stands where {:?} would go: new items in it are not sent to \
         Hearth; changes made on Hearth to what was already synced still arrive",
        m.local_path.join("/")
    )
}

/// A side of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// The disk.
    Local,
    /// Hearth.
    Remote,
}

/// Whether a local-only item and a Hearth-only entry whose names are
/// equal only under this volume's rules (case or normalisation) are one
/// item, to be made one node (R42's last point): two folders, two files of
/// one content, or a file here not hashed yet (the pairing then waits for
/// its hash). Otherwise they are two items, which Hearth, comparing names
/// exactly, holds side by side: neither is renamed to a conflict copy's
/// name for it, that being for names equal on Hearth itself (3.5; E41, the
/// lead's ruling: R42 and I10 win). Hearth's entry is then listed
/// `name_clash` here and the device's goes up under its own name.
fn same_item_by_volume_rules(local: &NodeRecord, remote: &NodeRecord) -> bool {
    let (Some(l), Some(r)) = (&local.local, &remote.remote) else {
        return false;
    };
    l.kind == r.kind && (l.kind == Kind::Folder || l.hash.is_none() || l.hash == r.hash)
}

/// E40 (the lead's ruling): `holder`, the device's own item, never synced,
/// holds on the disk another spelling of the name `name` Hearth gives
/// `hearth`'s entry (one name in NFC, other bytes: a decomposed form, the
/// Ångström sign), in a folder of `mount` the device may not add to. Two
/// items, unless the volume's rules make them one
/// (`same_item_by_volume_rules`: then they are paired as one).
///
/// The holder can never go up there, not even as a conflict copy, and it
/// is the person's content: it is never renamed, moved or removed for
/// this. So no conflict copy is planned; either Hearth's file comes down
/// beside it (`comes_down_beside`) or Hearth's entry is listed
/// `name_clash` until the holder's name is free.
pub(crate) fn other_spelling_in_read_only(
    holder: &NodeRecord,
    hearth: &NodeRecord,
    name: &str,
    mount: &MountRow,
) -> bool {
    let Some(l) = &holder.local else {
        return false;
    };
    holder.remote.is_none()
        && holder.synced.is_none()
        && hearth.local.is_none()
        && hearth.synced.is_none()
        && !mount.perms.allows(Perms::CREATE)
        && l.name.0 != name.as_bytes()
        && l.name.as_str().is_some_and(|n| to_nfc(n) == name)
        && !same_item_by_volume_rules(holder, hearth)
}

/// E40 on a volume that holds both spellings side by side
/// (`VolumeRules::forms_distinct`, ext4): Hearth's file comes down under
/// its own spelling beside the device's file. The disk's picture holds
/// one item per name key, so the holder gives up its node at the moment
/// Hearth's file is recorded in place (`exec`'s new download) and stays
/// on the disk untouched, listed `read_only_create` by its path, as the
/// scanner then lists it (R4: the synced spelling keeps the node). Files
/// only: a folder holds what a node's removal cannot leave behind.
pub(crate) fn comes_down_beside(
    holder: &NodeRecord,
    hearth: &NodeRecord,
    name: &str,
    mount: &MountRow,
    rules: &crate::names::VolumeRules,
) -> bool {
    rules.forms_distinct
        && holder.local.as_ref().is_some_and(|l| l.kind == Kind::File)
        && hearth.remote.as_ref().is_some_and(|r| r.kind == Kind::File)
        && other_spelling_in_read_only(holder, hearth, name, mount)
}

/// Why a node cannot take its place yet, on disk (for a step that follows
/// Hearth) or on Hearth (for a step that follows the disk).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blocked {
    /// Another node holds the name there.
    Name,
    /// The folder there is not on that side yet.
    NoFolder,
    /// The folder there is, on that side, inside the node itself.
    Inside,
    /// It is a folder the person removed, which Hearth still has for this
    /// item in it alone: the person moved the item out, and it has not left
    /// there yet (`Planner::last_out_of_removed`).
    Holds,
}

/// How the person's own item holds the place of a mount that waits for
/// one (`Planner::place_holder`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaceHeld {
    /// For as long as the item stays: the mount is not synced on this
    /// device.
    ForGood,
    /// Not to be told yet, and what decides it (`Taken::NotYet`).
    NotYet(Option<NodeId>),
}

/// Whether a folder at a mount's place is that mount's (the ruling on E49
/// and Q1, `Planner::mount_place_taken`).
enum Taken {
    /// It may be the mount's folder: empty, or not at a mount's place.
    Free,
    /// It is the mount's folder after a lost database (Q1): every item in
    /// it is the mount's at the same path, each file by the same known
    /// hash. The pairs, each local node with its Hearth node, below the
    /// folder itself; all are linked, with their bases, in one batch.
    Adopt(Vec<(NodeId, NodeId)>),
    /// It holds what the person made: listed `mount_place_taken`, why.
    Listed(String),
    /// Not to be told yet: a file in it is not hashed (that file, whose
    /// hash wakes the decision), or the mount's listing is not whole.
    NotYet(Option<NodeId>),
}

/// What a check of a target found.
enum Target {
    /// Free: go ahead.
    Free,
    /// Not yet: wait (for this node, when known).
    Wait(Option<NodeId>),
    /// The decision to take instead.
    Instead(Decision),
}

/// The planner for one pass. Built by the engine with the sets it keeps;
/// read-only over the store.
pub struct Planner<'a> {
    /// The state database.
    pub store: &'a dyn Store,
    /// The settings.
    pub cfg: &'a Config,
    /// Every mount, by id.
    pub mounts: &'a BTreeMap<MountId, MountRow>,
    /// Folders the person chose not to sync.
    pub unselected: &'a BTreeSet<NodeId>,
    /// Mount roots found missing on disk (their mounts are left alone).
    pub absent_roots: &'a BTreeSet<NodeId>,
    /// Items a read found gone from their folder and not yet confirmed
    /// gone (the scanner's "missing, not yet confirmed"): neither they,
    /// nor what is below them, nor what would go into them on disk is
    /// planned until they are found or confirmed gone.
    pub unconfirmed: &'a BTreeSet<NodeId>,
    /// The compiled ignore rules.
    pub ignore: &'a IgnoreRules,
    /// The names the ignored items on the disk hold, per folder, by key
    /// under the volume's rules (the scanner's): an ignored item holds its
    /// name like any other (R42), and so does a link, a special file or a
    /// placeholder.
    pub ignored_names: &'a BTreeMap<NodeId, BTreeMap<NameKey, String>>,
    /// The nodes listed `name_clash` for another node's name, each with
    /// that node (the engine's `blocked_on`, as of the pass's start), for
    /// `Planner::cannot_sync`. Empty where the caller gives none.
    pub listed_against: BTreeMap<NodeId, NodeId>,
    /// The nodes listed `name_clash` since before the engine's start
    /// whose plan has not run again yet (the engine's
    /// `clash_not_decided`): whether one is listed against a holder is
    /// not known until it has.
    pub clash_not_decided: BTreeSet<NodeId>,
    /// The listed nodes planned since the engine last did other work (the
    /// engine's `decided_again`).
    pub decided_again: BTreeSet<NodeId>,
    /// The folders listed only because the disk will not let them be read
    /// (`Engine::stays_unreadable`): they can still be moved, so they hold
    /// up nobody who wants their name (`Planner::cannot_sync`).
    pub only_unreadable: BTreeSet<NodeId>,
    /// Where an entry of Hearth's may be this device's own creation,
    /// heard before its answer was, each with the creating node
    /// (`Engine::possible_own_echoes`). Empty where the caller gives none.
    pub own_echoes: OwnEchoes,
    /// Nodes with an operation in flight, and those given one in this
    /// pass.
    in_flight: RefCell<BTreeSet<NodeId>>,
    /// Folders whose one-request delete Hearth refused: delete child by
    /// child.
    pub split_deletes: &'a BTreeSet<NodeId>,
    /// Hearth's longest name.
    pub name_bytes_max: usize,
    /// Nodes listed as problems, with the kind (they will not move until
    /// something changes).
    pub problems: &'a BTreeMap<NodeId, ProblemKind>,
    /// Nodes whose move Hearth refused for lack of rights (a 403 after the
    /// rights changed): their local move is undone (R18).
    pub refused_moves: &'a BTreeSet<NodeId>,
    /// The sync root's node.
    pub root: NodeId,
    /// The next node id to give (for splits); the engine stores it after.
    pub next_node: &'a Cell<u64>,
    deletable: RefCell<BTreeMap<NodeId, bool>>,
    /// Per pass: `local_child_survives`'s answers. A pass changes no row
    /// before it ends (a `Record` ends it), so an answer holds for the
    /// pass; the circle walk on Hearth's side asks it for every folder
    /// on its way, and a big folder is then walked once.
    survives: RefCell<BTreeMap<NodeId, Option<bool>>>,
    /// Per pass: `local_move_is_sent`'s answers, for the same reason. The
    /// question asks itself of every folder below on Hearth's way
    /// (`remote_cycle`); unremembered, a chain of `k` folders cost `2^k`
    /// (the twelfth review's F2: 24.8 s for one pass at `k` = 24).
    sent: RefCell<BTreeMap<NodeId, bool>>,
    /// Per pass: what Hearth holds in a folder, by each name's key under
    /// the volume's rules (`entries_by_key`), so that a folder with many
    /// new items is read once, not once for each of them (E151).
    entries: RefCell<BTreeMap<RemoteId, BTreeMap<NameKey, Vec<NodeId>>>>,
    /// Has `entries_by_key` give every entry of the folder, as the check
    /// of a place on Hearth read it before E151: the test compares the two.
    #[cfg(test)]
    whole_folders: bool,
    /// Per pass: each folder's exclusion and its path on Hearth, so a
    /// first sync of a million files reads each folder once, not once per
    /// file below it.
    excluded: RefCell<BTreeMap<NodeId, view::Exclusion>>,
    /// Per pass: a node that keeps its name on the device while Hearth
    /// calls it otherwise (R10, R42), or its place while Hearth has it in
    /// a folder this device cannot hold, with what it is listed as. Only
    /// what the node's own planning noted (`plan` starts it afresh).
    notes: RefCell<BTreeMap<NodeId, (ProblemKind, String)>>,
    remote_paths: RefCell<BTreeMap<NodeId, Option<Vec<String>>>>,
    /// Per pass, read on first use: the folders on disk that hold an item
    /// listed by its path (a symbolic link, a special file, a name that is
    /// not UTF-8, the second of two names that are one on Hearth). Such an
    /// item has no node, so a folder's children do not show it; R44 keeps
    /// the folder for it.
    path_listed_in: RefCell<Option<BTreeSet<LocalPath>>>,
    /// Per pass, read on first use: the places on disk of the mounts whose
    /// root has no local picture yet: a folder there, its exact name (NFC),
    /// and the root's node. Few or none: a mount the device holds has its
    /// folder.
    mount_places: RefCell<Option<Vec<(NodeId, String, NodeId)>>>,
    /// Names on disk that an operation in flight, or one decided in this
    /// pass, is about to take: folder and key, and the node taking it. Two
    /// entries whose names are one name on this volume must not both be
    /// placed (R7): the second waits for the first and then finds the
    /// clash.
    claimed: RefCell<BTreeMap<(NodeId, NameKey), NodeId>>,
    /// The names the operations in flight take, as given at the making:
    /// what `drop_claims` goes back to.
    claimed_in_flight: BTreeMap<(NodeId, NameKey), NodeId>,
    /// Nodes listed in this pass because another node holds their name,
    /// or is the folder they cannot go into, with that node: the engine
    /// plans them again when it changes.
    blockers: RefCell<BTreeMap<NodeId, NodeId>>,
    /// Per pass, read on first use: the nodes that wait, directly or
    /// through others, for a listed node, as the store holds the waits
    /// at the pass's start (`observe::waiting_inside_listings`).
    inside_listings: RefCell<Option<BTreeSet<NodeId>>>,
    /// How many nodes this planner was asked about (`Engine::nodes_planned`).
    pub(crate) asked: Cell<u64>,
    /// The engine's own names under this volume's rules.
    engine_names: crate::names::EngineNames,
    /// When this pass plans, in seconds of local time: the time in a
    /// transient name on Hearth (R53, point 2). Passed in, because the
    /// planner reads no clock.
    planned_local_s: i64,
    /// Members of circles whose last carrying through Hearth refused at
    /// their move: the next one steps aside first (R53 point 3: "after a
    /// refusal the member that was refused"), so a member that is still
    /// locked is refused at the first move, before anything else moved.
    aside_first: BTreeSet<NodeId>,
    /// Hearth's code and words for a refused move that has a code of its
    /// own (403 `kept_folder`), by node: an item whose move cannot be
    /// undone is listed with them, not as a read-only folder's (the
    /// engine's `RefusedChange::words`). Empty where the caller gives none.
    refused_words: BTreeMap<NodeId, String>,
}

/// The words of a folder Hearth deleted that stays on the device because
/// ignored files remain in it, or below it (3.14).
pub const KEPT_FOR_IGNORED: &str = "kept: ignored files remain in it";

/// The words of a mount that left (R6), on its folder.
pub const NO_LONGER_SHARED: &str =
    "no_longer_shared: the local folder is kept as it is and not synced";

/// The words where such a mount is back and its old folder could not be set
/// aside yet, before why.
pub const OLD_COPY_IN_THE_WAY: &str = "no_longer_shared: shared again, and comes from Hearth \
     once the old copy here is moved away or deleted; sync could not move it";

/// The words of the old copy set aside because its mount is back.
pub const OLD_COPY_KEPT: &str =
    "shared again: this is the old copy from before, kept here and never uploaded";

/// The words of the same from before its rename until what went along with
/// it unseen has been looked for, before why that waits: the record of what
/// is still to be done (`Engine::look_in_old_copies`).
pub const OLD_COPY_NOT_LOOKED_THROUGH: &str = "shared again: this is the old copy from before, \
     kept here and never uploaded; it is still to be looked through";

/// Whether an entry in a folder deleted locally stays on Hearth
/// (`Planner::remote_child_stays`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stays {
    /// It goes with the folder.
    No,
    /// It looks new or changed on Hearth, but an operation of this device
    /// on this node has not ended: the change may be the device's own.
    InDoubt(NodeId),
    /// It stays.
    Yes,
}

/// The words of an item of a mount still synced that the person moved
/// into a folder of a mount that left, where that folder has no listing
/// to cover it (the ruling of 2026-12-16 on R6): held, never deleted on
/// Hearth.
pub const HELD_IN_A_DEPARTED_FOLDER: &str = "no_longer_shared: moved into a folder of a share that is no longer shared; \
     kept here and not synced, and kept on Hearth where it was";

/// Why Hearth's side of a node is left out of the planner's input (R21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filtered {
    /// The root's rules ignore the name at its place on Hearth.
    Ignored,
    /// One of the engine's own names (R14), which no list switches off.
    EngineName,
    /// Below a folder whose name is one of the engine's own: that
    /// folder's one listing covers it (R14, R21; the lead's ruling on the
    /// simulator's seed 24062).
    InsideEngineName,
}

impl<'a> Planner<'a> {
    /// A planner for one pass.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: &'a dyn Store,
        cfg: &'a Config,
        mounts: &'a BTreeMap<MountId, MountRow>,
        unselected: &'a BTreeSet<NodeId>,
        absent_roots: &'a BTreeSet<NodeId>,
        unconfirmed: &'a BTreeSet<NodeId>,
        ignore: &'a IgnoreRules,
        ignored_names: &'a BTreeMap<NodeId, BTreeMap<NameKey, String>>,
        in_flight: BTreeSet<NodeId>,
        split_deletes: &'a BTreeSet<NodeId>,
        name_bytes_max: usize,
        problems: &'a BTreeMap<NodeId, ProblemKind>,
        refused_moves: &'a BTreeSet<NodeId>,
        root: NodeId,
        next_node: &'a Cell<u64>,
        claimed: BTreeMap<(NodeId, NameKey), NodeId>,
        planned_local_s: i64,
    ) -> Planner<'a> {
        Planner {
            store,
            cfg,
            mounts,
            unselected,
            absent_roots,
            unconfirmed,
            ignore,
            ignored_names,
            listed_against: BTreeMap::new(),
            clash_not_decided: BTreeSet::new(),
            decided_again: BTreeSet::new(),
            only_unreadable: BTreeSet::new(),
            own_echoes: OwnEchoes::default(),
            in_flight: RefCell::new(in_flight),
            split_deletes,
            name_bytes_max,
            problems,
            refused_moves,
            root,
            next_node,
            deletable: RefCell::new(BTreeMap::new()),
            survives: RefCell::new(BTreeMap::new()),
            sent: RefCell::new(BTreeMap::new()),
            entries: RefCell::new(BTreeMap::new()),
            #[cfg(test)]
            whole_folders: false,
            excluded: RefCell::new(BTreeMap::new()),
            notes: RefCell::new(BTreeMap::new()),
            remote_paths: RefCell::new(BTreeMap::new()),
            path_listed_in: RefCell::new(None),
            mount_places: RefCell::new(None),
            claimed_in_flight: claimed.clone(),
            claimed: RefCell::new(claimed),
            blockers: RefCell::new(BTreeMap::new()),
            inside_listings: RefCell::new(None),
            asked: Cell::new(0),
            engine_names: crate::names::EngineNames::new(&cfg.volume),
            planned_local_s,
            aside_first: BTreeSet::new(),
            refused_words: BTreeMap::new(),
        }
    }

    /// Hearth's words for refused moves that have a code of their own
    /// (`Planner::refused_words`).
    #[must_use]
    pub fn with_refused_words(mut self, words: BTreeMap<NodeId, String>) -> Planner<'a> {
        self.refused_words = words;
        self
    }

    /// The members of circles that Hearth refused last time (R53 point 3):
    /// in a circle they are in, one of them steps aside first.
    #[must_use]
    pub fn with_aside_first(mut self, nodes: BTreeSet<NodeId>) -> Planner<'a> {
        self.aside_first = nodes;
        self
    }

    /// The missing, not yet confirmed node that this node waits for: the
    /// node itself or a folder above it on disk; or, for where a step from
    /// Hearth's side would put it, the item holding its name on disk, the
    /// folder on disk its entry on Hearth is in, or one above that. Its
    /// local picture still stands for a place the disk may no longer have,
    /// so nothing is decided from it (a clash with a missing holder would
    /// wait for that holder's hash, which never comes once it is gone).
    fn unconfirmed_on_the_way(&self, rec: &NodeRecord) -> StoreResult<Option<NodeId>> {
        if self.unconfirmed.is_empty() {
            return Ok(None);
        }
        let mut starts = vec![rec.node];
        if let Some(r) = &rec.remote
            && let Some(p) = &r.parent
            && let Some(pn) = self.store.node_by_remote(p)?
        {
            if let Some(holder) = self
                .store
                .local_child_by_key(pn, &crate::names::key_of_str(&r.name, &self.cfg.volume))?
                && holder != rec.node
                && self.unconfirmed.contains(&holder)
            {
                return Ok(Some(holder));
            }
            starts.push(pn);
        }
        for start in starts {
            if let Some(m) = view::local_ancestor_in(self.store, start, self.unconfirmed)? {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }

    /// The nodes listed in this pass because of another node's name, each
    /// with that node.
    pub fn take_blockers(&self) -> BTreeMap<NodeId, NodeId> {
        std::mem::take(&mut self.blockers.borrow_mut())
    }

    /// Whether the holder `o` of a name `me` wants is listed as an item
    /// that cannot sync, for a reason of its own. The rule: a listing
    /// whose only reason is another item's wait is no reason for a third
    /// to be listed, so no ring of items, of any length, holds itself
    /// up, in one run of the engine or across a stop.
    ///
    /// - `name_clash` against a holder (`listed_against`) says the item
    ///   waits for that holder's name: the question passes to the
    ///   holder, along the chain. Where the chain comes round (to `me`,
    ///   or to itself) nothing in it has a reason of its own: the
    ///   holder is waited for like any other, and the planner's cycle
    ///   break applies. Where it ends at an item listed for something
    ///   else, or at one that is not listed (it holds its name and
    ///   stays), the clash stands.
    /// - `name_clash` with no holder (two of Hearth's names that are
    ///   one name on this device) is a reason of its own.
    /// - The chain is memory. After a start an item listed `name_clash`
    ///   whose plan has not run again (`clash_not_decided`) may be
    ///   either: it is waited for, and its plan, which lists it again
    ///   with its holder or without, wakes the items waiting for it.
    /// - `Stuck` is the engine's word for a wait that nothing can end,
    ///   not a reason of the item's own: an item that wants a stuck
    ///   item's name waits for it too. Counted as a reason, two items
    ///   listed `Stuck` were each planned again and listed `name_clash`
    ///   for the other, which hid the engine's fault word behind two
    ///   listings that told the person to rename a file.
    /// - A folder that cannot be read is no such item either: what is in
    ///   it does not sync, and the folder itself is moved like any other
    ///   (E140). Where the move is refused, that is listed in its place.
    ///
    /// Before, only a holder listed against `me` itself was excused:
    /// three names turned round on Hearth while one file was in use
    /// stayed listed, each for the next, after the file was free, and a
    /// pair listed for each other before a stop stayed so after the
    /// start (review of 2026-12-04, second round, finding 3; the pair
    /// was the simulator's seed 20556).
    fn cannot_sync(&self, o: NodeId, me: NodeId) -> bool {
        let mut cur = o;
        // No chain is longer than the nodes listed against another.
        for _ in 0..=self.listed_against.len() {
            let listed = self.problems.get(&cur);
            match listed.filter(|_| !self.only_unreadable.contains(&cur)) {
                // The holder itself is not listed; the end of a chain
                // from a listed one holds its name and stays.
                None => return cur != o,
                Some(ProblemKind::Stuck) => return false,
                Some(ProblemKind::NameClash) => {}
                Some(_) => return true,
            }
            if self.clash_not_decided.contains(&cur) {
                return false;
            }
            match self.listed_against.get(&cur) {
                // Listed for a clash with no holder: the rule as it was
                // (a listed holder is a clash). No scene has another
                // item want such an item's name (mutant CS4 survives).
                None => return true,
                Some(next) if *next == me => return false,
                Some(next) => cur = *next,
            }
        }
        // A chain that came round without meeting `me`. No scene builds
        // one (mutant CS7 survives): the planner breaks a ring as it
        // forms, so its listings do not stand to be asked about. The
        // answer is the one that cannot keep a listing alive.
        false
    }

    /// Whether `holder` is a synced file the person deleted in a folder
    /// whose mount refuses deletes, listed for that, and coming back to its
    /// name by a download (R18; `FileStep::DeleteRemote`). Its listing
    /// says the delete is undone, not that the item cannot sync: a new
    /// item of the person's at that name is another item (the scan gave it
    /// a node of its own: the volume showed it is not the synced file),
    /// and it steps aside under a conflict copy's name for the holder,
    /// going up there where the mount allows creating (the lead's ruling
    /// on the simulator's seed 23103). Taken for a holder that cannot
    /// sync, the new item was listed `name_clash` and kept the name, and
    /// Hearth's file, waiting for it, never came back.
    ///
    /// The listing and the mount's rights are both asked (the review's
    /// mutants `refused-delete-no-problem` and `refused-delete-no-perm`,
    /// which widen the test): widened past the ruled case (a delete the
    /// mount forbids, listed so), a new item would step aside as a
    /// conflict copy for a holder whose delete is not known to be undone.
    /// That harm is argued, not shown: no scene builds it.
    fn refused_delete_comes_back(&self, holder: &NodeRecord) -> bool {
        holder.local.is_none()
            && holder.synced.as_ref().is_some_and(|s| s.kind == Kind::File)
            && holder.remote.as_ref().is_some_and(|r| r.kind == Kind::File)
            && self.problems.get(&holder.node) == Some(&ProblemKind::ReadOnly)
            && self
                .mounts
                .get(&holder.mount)
                .is_some_and(|m| !m.perms.allows(Perms::DELETE))
    }

    /// A name clash with the node that holds the name: listed, and looked
    /// at again when that node changes or goes.
    fn clash(&self, me: NodeId, holder: NodeId, why: String) -> Target {
        self.blockers.borrow_mut().insert(me, holder);
        Target::Instead(Decision::Problem(ProblemKind::NameClash, why))
    }

    /// Forgets the names nodes took in this planner (`claim`), keeping
    /// those the operations in flight take: for the engine's rest check,
    /// which asks about each node by itself and journals nothing, so no
    /// node's answer may rest on a name an earlier one of the same check
    /// took (the review of the engine's simplification, finding 3: a node
    /// asked after another got a wait the pass that plans it alone would
    /// not give), while an operation that waits for its retry still holds
    /// the name it is about to take (finding 2: the check runs with such
    /// operations in the journal).
    pub fn drop_claims(&self) {
        self.claimed
            .borrow_mut()
            .clone_from(&self.claimed_in_flight);
    }

    /// Takes a name on disk for a node, unless another node is already
    /// taking it: then that node.
    fn claim(&self, parent: NodeId, key: NameKey, me: NodeId) -> Option<NodeId> {
        let mut c = self.claimed.borrow_mut();
        match c.get(&(parent, key.clone())) {
            Some(o) if *o != me => Some(*o),
            _ => {
                c.insert((parent, key), me);
                None
            }
        }
    }

    /// Records that a node was given an operation in this pass, so later
    /// decisions of the pass treat it as busy.
    pub fn mark_busy(&self, n: NodeId) {
        self.in_flight.borrow_mut().insert(n);
    }

    fn busy(&self, n: NodeId) -> bool {
        self.in_flight.borrow().contains(&n)
    }

    /// The decision for one node.
    ///
    /// # Errors
    ///
    /// The store's, from its reads (`Io`, `Corrupt`).
    // The filters before the table (mount, exclusion, R21, retype), in the
    // order they must apply.
    #[allow(clippy::too_many_lines)]
    pub fn plan(&self, n: NodeId) -> StoreResult<Decision> {
        self.asked.set(self.asked.get() + 1);
        // A node's note is of its own decision: one left by the planning
        // of another node of this pass (asking where this one goes, as a
        // holder of that one's name) is not. Taken for this node's own, it
        // listed a node whose operation was in flight in a pass where the
        // other was planned first, and not in the next, where it was
        // planned alone; each listing woke the other, and the two passes
        // took turns for ever with the download never run (the property
        // seed 4871314954049569935, a sync loop: I7).
        self.notes.borrow_mut().remove(&n);
        if self.busy(n) {
            // Its own operation's end makes it dirty again.
            return Ok(Decision::Wait(Some(n)));
        }
        let Some(rec) = self.store.node(n)? else {
            return Ok(Decision::Clean);
        };
        if rec.local.is_none() && rec.remote.is_none() && rec.synced.is_none() {
            return self.drop_node(&rec);
        }
        if let Some(m) = self.unconfirmed_on_the_way(&rec)? {
            // Found again or confirmed gone, that node is marked dirty,
            // which wakes this one.
            return Ok(Decision::Wait(Some(m)));
        }
        let Some(mount) = self.mounts.get(&rec.mount) else {
            return Ok(Decision::Clean);
        };
        // The disk's picture has the item inside another mount, whose
        // folder the person has removed from the device since (the
        // pictures below a removed mount's folder are kept, so that
        // nothing in it reads as deleted). By the ruling of 2026-12-02
        // that mount is not synced here: nothing is sent into it, the
        // move included, and the item waits with the mount, inside its
        // one listing (`mount_root_missing`), until the folder is back or
        // the share is asked for again. Planned as a move into the share,
        // the step found nothing at the place and the same move was
        // planned again at once, without end (E98's review, finding 1;
        // I7).
        if let Some(root) = self.moved_into_a_removed_mount(&rec)? {
            return Ok(Decision::Wait(Some(root)));
        }
        if let Some(back) = self.back_to_a_name_of_its_own(&rec, mount)? {
            return Ok(back);
        }
        // A mount that left is shut out by R6 below, also when its folder
        // is gone from the disk: then nothing of it is listed (E55).
        let absent = self.root_absent(mount)?;
        // A mount whose folder never came to this device because its place
        // is a listed name clash (the lead's ruling on seed 46119) is not
        // synced here either: Hearth moving an item of the person's into
        // it is the same move to a place this device leaves out, split off
        // as below. The rest of such a mount waits with its listed root.
        // Nor is a mount that waits for a place: the person's own item
        // stands where its folder would go, listed `mount_place_taken`
        // (the lead's ruling on seed 28211, B.1). Its holder is asked for
        // only when the folder is not on the disk and was never synced.
        let holder = if absent {
            None
        } else {
            self.place_holder(mount)?
        };
        let away = absent || self.root_held_off(mount)? || holder == Some(PlaceHeld::ForGood);
        if (away || holder.is_some()) && !mount.has_left() {
            // Hearth moved an item of the person's into this mount, whose
            // folder the person removed here (the lead's ruling of
            // 2026-12-03): the mount is not synced on this device, so the
            // move is to a place this device leaves out, as R21 (b) has
            // it. Hearth's entry gets a node of its own, which waits with
            // the mount, unlisted (nothing comes down into the removed
            // folder); the device's picture stays where it is, a node of
            // the mount around it on the disk again, and reads as what
            // Hearth deleted: left as synced it goes from the device by the
            // ordinary rows (Hearth holds the content, R21 part 2), edited
            // it goes up there as new (row B).
            if n != mount.root_node
                && let Some(p) = rec.local.as_ref().and_then(|l| l.parent)
                && let Some(prec) = self.store.node(p)?
                && prec.mount != rec.mount
                && view::local_ancestor_in(
                    self.store,
                    p,
                    &std::iter::once(mount.root_node).collect(),
                )?
                .is_none()
            {
                // Whether the item at the mount's place is the person's
                // own cannot be told yet (a file in it is not hashed, the
                // mount's listing is not whole): decided when what it
                // waits for changes, as the item at the place itself
                // waits (`pair`).
                if !away && let Some(PlaceHeld::NotYet(on)) = holder {
                    return Ok(Decision::Wait(on));
                }
                // Only Hearth's move in: the base's place is outside this
                // mount. A base inside it means the person moved the item
                // out of the mount on the device (then removed the
                // mount's folder): that is E58's cross-mount move, a copy
                // at the new place. The device's picture becomes a node of
                // its own, which goes up new in the mount it sits in; the
                // mount's node keeps its entry and base and waits with the
                // absent root, so nothing is deleted at the old place
                // (review 2026-12-04, finding 1: the split read the
                // person's move as Hearth's, and the file left home).
                // The base's folder's mount is read as it is now: where
                // Hearth moved that folder into this mount and the person
                // moved a child of it elsewhere, the answer depends on
                // which of the two is planned first. Both are safe (a
                // new file in home, or the file leaving with Hearth's
                // move), and no order of planning is relied on. A base
                // whose folder is no longer known reads as the person's
                // move: the safe side, a second copy, never a removal.
                if let Some(s) = &rec.synced
                    && self.base_mount(s)?.is_none_or(|bm| bm == rec.mount)
                {
                    return self.split_local(&rec);
                }
                // An item the person made inside a moved folder has no
                // entry to split off: it only goes back to that mount.
                let mut w = match self.split_remote(&rec)? {
                    Decision::Record(w) => w,
                    _ => vec![Write::MarkDirty(n)],
                };
                w.push(Write::PutNode(n, prec.mount.clone()));
                for c in self.store.local_children(n)? {
                    w.push(Write::MarkDirty(c));
                }
                return Ok(Decision::Record(w));
            }
        }
        if absent && !mount.has_left() {
            return Ok(if n == mount.root_node {
                Decision::Problem(
                    ProblemKind::MountRootMissing,
                    "the folder of this mount is missing on disk; nothing is changed".into(),
                )
            } else {
                Decision::Wait(Some(mount.root_node))
            });
        }
        let local_only = rec.local.is_some() && rec.remote.is_none() && rec.synced.is_none();
        let remote_only = rec.remote.is_some() && rec.local.is_none() && rec.synced.is_none();
        if mount.has_left() {
            // E27: a file the person moved out of the share's folder into
            // another mount's, before the share left, is the person's
            // content in the mount it now sits in, and is uploaded there as
            // new (4.3: a move across mounts is a copy and a delete). The
            // share's leaving dropped its base, so it is only on the
            // device; outside the share's folder on disk it is not the
            // share's to shut out. Its local children, if it is a folder,
            // are planned again with it and follow it the same way.
            if local_only
                && n != mount.root_node
                && let Some(p) = rec.local.as_ref().and_then(|l| l.parent)
                && let Some(prec) = self.store.node(p)?
                && prec.mount != rec.mount
                && self.mounts.get(&prec.mount).is_some_and(|m| !m.has_left())
                && view::local_ancestor_in(
                    self.store,
                    p,
                    &std::iter::once(mount.root_node).collect(),
                )?
                .is_none()
            {
                let mut w = vec![Write::PutNode(n, prec.mount), Write::MarkDirty(n)];
                for c in self.store.local_children(n)? {
                    w.push(Write::MarkDirty(c));
                }
                return Ok(Decision::Record(w));
            }
            // R6: the folder of a mount that left is listed once, at its
            // top; what is in it is shut out of sync and not listed item
            // by item.
            return Ok(
                if n == mount.root_node && rec.local.is_some() && !self.absent_roots.contains(&n) {
                    Decision::Problem(ProblemKind::MountGone, NO_LONGER_SHARED.into())
                } else {
                    Decision::Clean
                },
            );
        }
        if !mount.selected {
            return Ok(if local_only {
                Decision::Problem(ProblemKind::NotSelected, "in a mount not synced".into())
            } else {
                Decision::Clean
            });
        }
        // Moved by the person into the folder of a mount that has left
        // since (the lead's ruling on the fourteenth review's F5): the item
        // stays where the person put it, in a folder that is the person's
        // own now (R6: shut out of sync, listed once at its top), and its
        // content left this mount: here that is a removal like any item's
        // that left (the mass-removal question counts it). The device's picture becomes a node of
        // its own in that folder; this node keeps its entry and base, with
        // no picture on the disk, and the ordinary rows remove it on
        // Hearth. Taken for a move by id below the departed folder, it
        // waited for a place in a mount no longer synced and was listed
        // `Stuck` (the review's largest class).
        // A folder of the departed mount's folder may belong to another
        // mount itself (one the person had moved in there, or one of a
        // mount still synced that Hearth removed), so the departed folder
        // is looked for up the disk's folders, not only as the folder
        // the item is in (`inside_departed_folder`; the fourteenth
        // review's search, seed 220727: `a/p/q` moved into `Team/s/v`,
        // which the person had moved into `Club`, then `Club` left; `q`
        // waited for `v` to be made on Hearth, and was listed `Stuck`).
        // Only the person's move: the base was in the node's own mount. A
        // node whose entry Hearth moved out of the share (feed rule 4: its
        // mount is home's, its base still in the share's folder) and that
        // the person renamed there follows Hearth, planned as any item
        // (98ddfe5's rule for `Departed`); taken for a move into the
        // departed share, its entry in home was deleted, the only live
        // copy left in a folder no longer synced (the fifteenth review's
        // F1, `tests::rc21_leaving`). As for a move across mounts below.
        if let (Some(l), Some(s)) = (&rec.local, &rec.synced)
            && let Some(p) = l.parent
            && let Some(prec) = self.store.node(p)?
            && ((prec.mount != rec.mount
                && self.mounts.get(&prec.mount).is_some_and(MountRow::has_left))
                || self.left_with_a_departed_folder(&rec)?)
            && self.local_place(&rec) != view::base_place(&rec)
            && self.base_mount(s)?.is_none_or(|bm| bm == rec.mount)
        {
            // The ruling of 2026-12-16 on R6 (Hearth docs/sync.md, after
            // R6), which withdraws the paragraph above for this case: a
            // person's move of a synced item into a departed mount's
            // folder never becomes a delete on Hearth because the place
            // it landed in is not synced. The folder holds the move, as
            // a folder listed `e2ee_required` or `mount_place_taken`
            // does: the item keeps its node, its entry and its base,
            // nothing of it is sent or brought down again, and it waits
            // inside the folder's one listing (`no_longer_shared`). It is
            // decided again when the person moves it out (the same item,
            // moved on Hearth), when the folder becomes an ordinary one
            // (the move is sent), or when it is deleted there or set
            // aside with the folder because the mount is back (E144): its
            // base is dropped, and Hearth's entry comes down again
            // (`scan`'s `deleted_in_a_departed_folder`).
            //
            // Below the departed mount's folder itself, the item waits
            // on that folder, inside its listing. A folder of the
            // departed mount may also stand elsewhere, with no listing
            // above it: Hearth had moved a folder of home into the share
            // before the share left and the device had not yet followed,
            // so the folder stands in home still, kept and not synced;
            // or a folder of the share stands below one Hearth moved out
            // of it whose new name the volume cannot hold. An item moved
            // into such a folder is held the same way, under a listing
            // of its own of the same kind (no folder's listing covers
            // it, and a wait nothing covers would be listed as a fault).
            //
            // With the entry gone from Hearth there is nothing to hold
            // and nothing that could be deleted there: the item is a
            // file of the folder's, and the rule above stands.
            if rec.remote.is_some() {
                if let Some(folder) = self.departed_folder_above(&rec)? {
                    return Ok(Decision::Wait(Some(folder)));
                }
                return Ok(Decision::Problem(
                    ProblemKind::MountGone,
                    HELD_IN_A_DEPARTED_FOLDER.into(),
                ));
            }
            return self.split_local(&rec);
        }
        match self.exclusion(&rec)? {
            view::Exclusion::None => {}
            view::Exclusion::E2ee => {
                return Ok(if local_only {
                    Decision::Problem(
                        ProblemKind::E2eeUnsupported,
                        "end-to-end encrypted folders are not yet supported on this device".into(),
                    )
                } else {
                    Decision::Clean
                });
            }
            view::Exclusion::Unselected => return self.plan_unselected(&rec, mount),
            // Below a departed share's folder by one of its pictures'
            // parents, and not on Hearth: that folder's, shut out (E51).
            // Held by Hearth in a mount this device syncs, it is planned
            // as any item, below: its copy is under the departed
            // folder only because the device has not followed Hearth yet
            // (Hearth moved its folder out of the share before the share
            // left), or its folder on Hearth is such an item. Taken for an
            // unselected item, its synced copy was removed from the device
            // and Hearth's entry never came back down, unlisted (the rc20
            // family at 150,000, 749 cases: case 2433).
            // An item only on the device takes its folder's mount first,
            // as anywhere (below): counted in another mount, it was not
            // planned again when the share came back (only the share's
            // own nodes are), and stayed on the device unsent and
            // unlisted. The person's folder moved into the share's
            // folder before the share left is split off into a node of
            // the share (F5), and what is in it keeps its node in the
            // mount it came from (the rc20 family at 150,000 on
            // ff0b46d: case 57730, `known_share_back_cases`).
            view::Exclusion::Departed => {
                if local_only && let Some(d) = self.pass_to_its_folders_mount(&rec)? {
                    return Ok(d);
                }
                if rec.remote.is_none() {
                    return self.plan_unselected(&rec, mount);
                }
            }
        }
        // R21: an entry on Hearth under an ignored name, or under one of
        // the engine's own, is left out of the planner's input.
        if n != mount.root_node
            && let Some(why) = self.remote_filtered(&rec)?
        {
            if !remote_only {
                return self.split_remote(&rec);
            }
            return Ok(match why {
                Filtered::Ignored | Filtered::InsideEngineName => Decision::Clean,
                // Somebody's file on Hearth that will not arrive here:
                // said, not hidden (R14, R21 part 1).
                Filtered::EngineName => Decision::Problem(
                    ProblemKind::NameNotHoldable,
                    "engine_name: the name is the sync engine's own; not downloaded".into(),
                ),
            });
        }
        // A local picture of another kind than the others: the name changed
        // kind on disk. It becomes a node of its own (3.5, retype).
        if let Some(l) = &rec.local {
            let other = rec
                .remote
                .as_ref()
                .map(|r| r.kind)
                .or(rec.synced.as_ref().map(|s| s.kind));
            if other.is_some_and(|k| k != l.kind) {
                return self.split_local(&rec);
            }
        }
        if n == mount.root_node {
            return self.plan_mount_root(&rec, mount);
        }
        // An item that is only on the device belongs to the mount of the
        // folder it is in. The scanner gives a new item its folder's
        // mount, but the folder may pass to another mount afterwards (it
        // was moved into a share on the device, which makes it a new
        // folder there): what is new inside it goes with it, or it would
        // be created under the wrong mount's rights and its neighbours
        // moved across storages, which Hearth refuses.
        //
        // But for one: a conflict copy the engine made, in a folder held
        // out of sync, of a file whose entry is in another mount (the
        // person moved a share's file into the held folder; row A at the
        // entry kept their content as the copy). The copy's node is made
        // in the entry's mount, and there it stays: held content never
        // waits behind a hold, and the copy belongs beside its entry. It
        // is sent there under that mount's rights (`place_onto_hearth`),
        // or listed `read_only_create` where it is when the mount gives
        // no right to create (the lead's ruling on review-core7's A8).
        // Its place on the device then reads as the person's move into
        // the held folder, which waits with the folder, as its
        // original's does. Given home's mount here, it waited behind the
        // hold, unsent.
        // (The test of the mounts first: it is false for nearly every
        // item, and the other walks up through the folders above.)
        if local_only && let Some(d) = self.pass_to_its_folders_mount(&rec)? {
            return Ok(d);
        }
        // A local move into another mount's folder (4.3 at Hearth 79c1a8ac).
        // Inside the primary store it is one move by id, carrying both
        // mounts' epochs (`Engine::write_epochs`): the entry keeps its id,
        // shares and versions (contract 9.5), and the ordinary rows plan it
        // as any move the person made. To or from external or remote
        // storage, by the mount's `kind` alone (never its trash or
        // versions), Hearth refuses such a move: it is a copy there and a
        // delete here, so the local picture becomes a new node (E36 across
        // mounts, the lead's ruling).
        //
        // Only when the device moved it: its place on disk is not the
        // base's, and Hearth still has it in the base's mount. An entry
        // that Hearth moved into another mount (contract 6.6 rule 4: the
        // node went there with its id) sits on disk under its old mount's
        // folder too, with the two pictures' mounts differing, and that is
        // Hearth's move, followed on the device by the ordinary rows.
        if let (Some(l), Some(s)) = (&rec.local, &rec.synced)
            && let Some(p) = l.parent
            && let Some(prec) = self.store.node(p)?
            && prec.mount != rec.mount
            && self.local_place(&rec) != view::base_place(&rec)
            && self.base_mount(s)?.is_none_or(|bm| bm == rec.mount)
        {
            // Hearth no longer has the entry (it deleted it; a retype is
            // a delete and a create, 3.5): there is nothing to move, to
            // undo or to copy. An item that leaves by the rows leaves by
            // them (row D; a folder that keeps nothing). One that stays
            // (edited, or holding something that stays) is the person's
            // item where it stands: the node passes to the mount around
            // it and goes up new there by the ordinary rows (row B; a
            // kept folder is made again, and the unedited rest of it,
            // still at its base's place in it, leaves). Undone into the
            // mount it left, a folder went back for a name Hearth's new
            // file held, each waited for the other, listed `Stuck`, and
            // what the person made in it was listed `read_only_create`
            // outside the read-only share (the simulator's seed 20841).
            let gone = if rec.remote.is_none() {
                match self.local_child_survives(n)? {
                    // Also below a folder held out of sync: a hold never
                    // keeps unsent content, and the rows send the item up
                    // new in its last synced folder, under the rights of
                    // that folder's mount, whichever mount the node is
                    // counted in (`place_onto_hearth`; the lead's ruling
                    // on finding 5 of the second review of 2026-12-04).
                    // A branch that kept such a node in the mount it
                    // left changed no end and was told by no scene; it
                    // is gone (third review, must fix 2).
                    Some(true) => {
                        let mut w =
                            vec![Write::PutNode(n, prec.mount.clone()), Write::MarkDirty(n)];
                        for c in self.store.local_children(n)? {
                            w.push(Write::MarkDirty(c));
                        }
                        return Ok(Decision::Record(w));
                    }
                    Some(false) => true,
                    None => return Ok(Decision::NotReady),
                }
            } else {
                false
            };
            if !gone {
                let into = self.mounts.get(&prec.mount);
                // Out of a mount without the right to delete, or into one
                // without the right to create: undone on the device (R18),
                // so the file's synced place is never the one it left.
                if !mount.perms.allows(Perms::DELETE)
                    || into.is_none_or(|m| !m.perms.allows(Perms::CREATE))
                {
                    return self.undo_move(&rec);
                }
                let outside =
                    |m: &MountRow| matches!(m.kind, MountKind::External | MountKind::Remote);
                if outside(mount) || into.is_some_and(outside) {
                    return self.split_local(&rec);
                }
            }
        }
        match &rec.synced {
            Some(s) => self.plan_with_base(&rec, s, mount),
            None => self.plan_creation(&rec, mount),
        }
    }

    /// The mount of the folder the base has a node in, when that folder
    /// is still known.
    fn base_mount(&self, s: &SyncedRow) -> StoreResult<Option<MountId>> {
        Ok(match s.parent {
            Some(p) => self.store.node(p)?.map(|r| r.mount),
            None => None,
        })
    }

    // ----- exclusions -----

    /// Whether `n` is the folder of a mount that has left (R6), which
    /// stays on the disk unselected.
    fn departed_root(&self, n: NodeId) -> bool {
        self.mounts
            .values()
            .any(|m| m.root_node == n && m.has_left())
    }

    /// Whether a node is out of sync by selection or encryption (the same
    /// answer as `view::exclusion`), with each folder's answer kept for the
    /// pass.
    fn exclusion(&self, rec: &NodeRecord) -> StoreResult<view::Exclusion> {
        if self.unselected.contains(&rec.node) {
            return Ok(view::Exclusion::Unselected);
        }
        let mut parents = Vec::new();
        if let Some(p) = rec.local.as_ref().and_then(|l| l.parent) {
            parents.push(p);
        }
        if let Some(p) = rec.remote.as_ref().and_then(|r| r.parent.clone())
            && let Some(pn) = self.store.node_by_remote(&p)?
        {
            parents.push(pn);
        }
        for p in parents {
            let e = self.folder_exclusion(p, 0)?;
            if e != view::Exclusion::None {
                return Ok(e);
            }
        }
        Ok(view::Exclusion::None)
    }

    /// A folder's exclusion for what is below it: unselected, the top of
    /// an end-to-end folder, or below either.
    fn folder_exclusion(&self, n: NodeId, depth: usize) -> StoreResult<view::Exclusion> {
        if let Some(e) = self.excluded.borrow().get(&n) {
            return Ok(*e);
        }
        // A provisional answer first: the two pictures' parents can form a
        // cycle for a moment (a local move against a remote one), and the
        // walk must end there instead of recursing for ever.
        self.excluded.borrow_mut().insert(n, view::Exclusion::None);
        let e = if depth > 1_000 {
            view::Exclusion::None
        } else if self.unselected.contains(&n) && self.departed_root(n) {
            view::Exclusion::Departed
        } else if self.unselected.contains(&n) {
            view::Exclusion::Unselected
        } else {
            match self.store.node(n)? {
                None => view::Exclusion::None,
                Some(rec)
                    if rec
                        .remote
                        .as_ref()
                        .is_some_and(|r| r.crypt == crate::tree::Crypt::E2ee) =>
                {
                    view::Exclusion::E2ee
                }
                Some(rec) => {
                    let mut out = view::Exclusion::None;
                    let mut parents = Vec::new();
                    if let Some(p) = rec.local.as_ref().and_then(|l| l.parent) {
                        parents.push(p);
                    }
                    if let Some(p) = rec.remote.as_ref().and_then(|r| r.parent.clone())
                        && let Some(pn) = self.store.node_by_remote(&p)?
                    {
                        parents.push(pn);
                    }
                    for p in parents {
                        if p == n {
                            continue;
                        }
                        let x = self.folder_exclusion(p, depth + 1)?;
                        if x != view::Exclusion::None {
                            out = x;
                            break;
                        }
                    }
                    // A folder Hearth holds in a mount this device syncs is
                    // planned as any item though a departed share's folder
                    // is above one of its pictures (`plan`): so is what is
                    // in it. Passed down, `Departed` shut out what the
                    // person put in such a folder on the device, never sent
                    // (the rc20 family, case 128151).
                    if out == view::Exclusion::Departed
                        && rec.remote.is_some()
                        && self.mounts.get(&rec.mount).is_some_and(|m| m.selected)
                    {
                        out = view::Exclusion::None;
                    }
                    out
                }
            }
        };
        self.excluded.borrow_mut().insert(n, e);
        Ok(e)
    }

    /// Whether Hearth's side of a node is left out of the planner's input
    /// (R21): the engine's own names first, which no list can switch off,
    /// then the ignore rules at its path on Hearth (a folder above it that
    /// is ignored ignores it too). Each folder's path is kept for the
    /// pass.
    fn remote_filtered(&self, rec: &NodeRecord) -> StoreResult<Option<Filtered>> {
        let Some(r) = &rec.remote else {
            return Ok(None);
        };
        let Some(p) = &r.parent else {
            return Ok(None);
        };
        let Some(pn) = self.store.node_by_remote(p)? else {
            return Ok(None);
        };
        let parts = self.folder_remote_path(pn)?;
        // A folder above with one of the engine's names is listed once,
        // as itself; what is below it is not listed again (seed 24062:
        // `n2.hearthtmp/n3.hearthtmp` was listed beside `n2.hearthtmp`).
        if parts.as_ref().is_some_and(|p| {
            p.iter()
                .enumerate()
                .any(|(i, part)| self.engine_names.matches(part, i == 0))
        }) {
            return Ok(Some(Filtered::InsideEngineName));
        }
        // A folder above that the ignore rules leave out leaves this entry
        // out with it, whatever its own name: nothing below an ignored
        // folder is synced, so nothing there is listed either (R16). An
        // entry bearing one of the engine's names in such a folder was
        // listed `engine_name`, a listing inside what the device ignores
        // (E93, the simulator's seed 90132: `.DS_Store/n2.hearthtmp`).
        if let Some(above) = &parts
            && !above.is_empty()
        {
            let refs: Vec<&str> = above.iter().map(String::as_str).collect();
            if self.ignore.is_ignored(&refs, true) {
                return Ok(Some(Filtered::Ignored));
            }
        }
        if self.engine_names.matches(&r.name, pn == self.root) {
            return Ok(Some(Filtered::EngineName));
        }
        let Some(mut parts) = parts else {
            return Ok(None);
        };
        parts.push(r.name.clone());
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        Ok(self
            .ignore
            .is_ignored(&refs, r.kind == Kind::Folder)
            .then_some(Filtered::Ignored))
    }

    /// Gives Hearth's picture of a linked node a node of its own, because
    /// the entry now bears a name this device leaves out (R21 part 2). The
    /// entry stays held, so a folder above it is never deleted over it
    /// (part 3); the node it leaves is, for the table, deleted on Hearth.
    /// Nothing under the ignored name is touched on either side.
    ///
    /// A folder's entries on Hearth are below the ignored name now too, and
    /// are each split the same way when planned: they are planned again
    /// here, as the feed brought news of the folder alone (E10: a synced
    /// folder the web renamed into an ignored name kept its files linked to
    /// the entries below it, waiting to follow it there, and the folder
    /// stayed on the device, listed `Stuck` for good).
    fn split_remote(&self, rec: &NodeRecord) -> StoreResult<Decision> {
        let Some(r) = &rec.remote else {
            return Ok(Decision::Clean);
        };
        let new = NodeId(self.next_node.get());
        self.next_node.set(new.0 + 1);
        let mut moved = r.clone();
        moved.node = new;
        let mut w = vec![
            Write::PutNode(new, r.mount.clone()),
            Write::DelRemote(rec.node),
            Write::PutRemote(moved),
            Write::MarkDirty(new),
            Write::MarkDirty(rec.node),
        ];
        if r.kind == Kind::Folder {
            for c in self.store.remote_children(&r.id)? {
                w.push(Write::MarkDirty(c));
            }
        }
        Ok(Decision::Record(w))
    }

    /// The entry at or below an entry on Hearth that this device does not
    /// sync, if there is one: an ignored name, one of the engine's own, a
    /// listed item, or something shut out by selection or encryption (R21
    /// part 3's list).
    fn unsynced_at(&self, n: NodeId, depth: usize) -> StoreResult<Option<NodeId>> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(None);
        };
        let Some(r) = &rec.remote else {
            return Ok(None);
        };
        // Of the listed items, the ones that are listed because this
        // device cannot take them: a name it cannot hold, a name clash,
        // an encrypted folder. Not one that merely waits (a lock, a
        // retry): that one syncs later.
        let cannot_take = matches!(
            self.problems.get(&n),
            Some(
                ProblemKind::NameNotHoldable
                    | ProblemKind::NameClash
                    | ProblemKind::E2eeUnsupported
            )
        );
        if cannot_take
            || self.remote_filtered(&rec)?.is_some()
            || self.exclusion(&rec)? != view::Exclusion::None
            || r.crypt == crate::tree::Crypt::E2ee
        {
            return Ok(Some(n));
        }
        if r.kind == Kind::Folder && depth < 1_000 {
            for c in self.store.remote_children(&r.id)? {
                if let Some(found) = self.unsynced_at(c, depth + 1)? {
                    return Ok(Some(found));
                }
            }
        }
        Ok(None)
    }

    /// The words of a folder kept because of what Hearth holds in it.
    const KEPT_ON_HEARTH: &'static str =
        "kept_for_ignored: Hearth holds items in it that this device does not sync";

    fn folder_remote_path(&self, n: NodeId) -> StoreResult<Option<Vec<String>>> {
        if let Some(p) = self.remote_paths.borrow().get(&n) {
            return Ok(p.clone());
        }
        let p = view::remote_path(self.store, self.mounts, n)?;
        self.remote_paths.borrow_mut().insert(n, p.clone());
        Ok(p)
    }

    /// Whether a node is below (not at) a folder listed `no_longer_shared`
    /// that is shut out of sync: the folder of a mount that left. A folder
    /// the person unselected is not one (its items are listed
    /// `not_selected`, 3.13). The walk up is capped like the planner's
    /// others: a cycle in the rows is the consistency checker's to report.
    fn inside_departed_folder(&self, rec: &NodeRecord) -> StoreResult<bool> {
        let mut cur = rec.local.as_ref().and_then(|l| l.parent);
        for _ in 0..10_000 {
            let Some(c) = cur else {
                return Ok(false);
            };
            if self.unselected.contains(&c)
                && self.problems.get(&c) == Some(&ProblemKind::MountGone)
            {
                return Ok(true);
            }
            cur = self
                .store
                .node(c)?
                .and_then(|r| r.local)
                .and_then(|l| l.parent);
        }
        Ok(false)
    }

    /// The folder of a mount that left that the item is in on the disk:
    /// the nearest folder above it, by the disk's pictures, that is one
    /// (`departed_root`, or listed `no_longer_shared` and shut out).
    fn departed_folder_above(&self, rec: &NodeRecord) -> StoreResult<Option<NodeId>> {
        let mut cur = rec.local.as_ref().and_then(|l| l.parent);
        for _ in 0..10_000 {
            let Some(c) = cur else {
                return Ok(None);
            };
            if self.departed_root(c)
                || (self.unselected.contains(&c)
                    && self.problems.get(&c) == Some(&ProblemKind::MountGone))
            {
                return Ok(Some(c));
            }
            cur = self
                .store
                .node(c)?
                .and_then(|r| r.local)
                .and_then(|l| l.parent);
        }
        Ok(None)
    }

    /// Whether a node stays, on the disk, in the folder of a share that has
    /// left (`inside_departed_folder`), and not only for now: no folder
    /// between it and the departed folder is one Hearth holds in a mount
    /// this device syncs. Such a folder follows Hearth's place, out of the
    /// departed folder, and takes the node with it (Hearth moved it out of
    /// the share before the share left): a move by the person into it is a
    /// move into that synced folder (the rc20 family at 150,000: 279 cases
    /// taken for moves into the departed share, the item's copy kept there
    /// and listed nowhere, when the folder they were in went home).
    fn left_with_a_departed_folder(&self, rec: &NodeRecord) -> StoreResult<bool> {
        let mut cur = rec.local.as_ref().and_then(|l| l.parent);
        for _ in 0..10_000 {
            let Some(c) = cur else {
                return Ok(false);
            };
            if self.unselected.contains(&c)
                && self.problems.get(&c) == Some(&ProblemKind::MountGone)
            {
                return Ok(true);
            }
            let crec = self.store.node(c)?;
            if crec
                .as_ref()
                .and_then(|r| r.remote.as_ref())
                .and_then(|r| self.mounts.get(&r.mount))
                .is_some_and(|m| m.selected && !m.has_left())
            {
                return Ok(false);
            }
            cur = crec.and_then(|r| r.local).and_then(|l| l.parent);
        }
        Ok(false)
    }

    /// A node inside a folder the person chose not to sync (3.13): what is
    /// on disk and synced leaves the device (R52: Hearth holds it); what is only
    /// local is listed; what is only on Hearth stays there.
    fn plan_unselected(&self, rec: &NodeRecord, mount: &MountRow) -> StoreResult<Decision> {
        match (&rec.local, &rec.remote, &rec.synced) {
            // The folder of a mount that left and whose id another mount
            // took keeps its own listing (R6).
            (Some(_), None, None)
                if self.problems.get(&rec.node) == Some(&ProblemKind::MountGone) =>
            {
                Ok(Decision::Problem(
                    ProblemKind::MountGone,
                    NO_LONGER_SHARED.into(),
                ))
            }
            // E51: an item inside the folder of a mount that left is that
            // folder's (R6 lists the folder once, as the folder); once the
            // folder's nodes passed to the home mount (Q3: the mount came
            // back elsewhere), they are shut out like a folder the person
            // unselected, but nobody switched syncing off here.
            (Some(_), None, None) if self.inside_departed_folder(rec)? => Ok(Decision::Clean),
            (Some(_), None, None) => Ok(Decision::Problem(
                ProblemKind::NotSelected,
                "a local item where syncing is switched off; not uploaded".into(),
            )),
            (Some(l), Some(r), Some(s)) => {
                let same_place = self.local_place(rec) == self.remote_place(rec)?;
                if l.kind == Kind::Folder {
                    if !same_place {
                        return self.plan_with_base(rec, s, mount);
                    }
                    if self.store.local_children(rec.node)?.is_empty() {
                        Ok(Decision::Op(PlannedOp::new(OpKind::RemoveLocalFolder)))
                    } else {
                        Ok(Decision::Wait(None))
                    }
                } else if l.hash.is_none() {
                    Ok(Decision::NotReady)
                } else if same_place
                    && l.hash == s.hash
                    && let Some(h) = r.hash.filter(|h| Some(*h) == s.hash)
                {
                    // The removal names the content Hearth holds, so the
                    // step can tell that Hearth's side is still the one
                    // this plan was made on (`op_delete_local`).
                    Ok(Decision::Op(
                        PlannedOp::new(OpKind::DeleteLocal)
                            .cond(Condition::IfHash(h))
                            .expect(l.hash),
                    ))
                } else {
                    // Not yet the same on both sides: sync it first.
                    self.plan_with_base(rec, s, mount)
                }
            }
            _ => Ok(Decision::Clean),
        }
    }

    // ----- places -----

    // A method, so the planner asks every place one way (`self.`), as it
    // asks Hearth's (`remote_place`, which reads the store).
    #[allow(clippy::unused_self)]
    fn local_place(&self, rec: &NodeRecord) -> Option<Place> {
        view::local_place(rec)
    }

    /// The place on this device of a node that has none here, given
    /// Hearth's place `p`: Hearth's place as it is. But for an item the
    /// device held and holds no more (the person deleted it here) that
    /// is to come back (its delete is not sent: the mount gives no right
    /// to delete, or Hearth changed it) while Hearth's name is one this
    /// volume cannot hold: it comes back as an item that never left
    /// would stand, in Hearth's folder under the name it had, listed
    /// with Hearth's name (R10). Given Hearth's name, an entry Hearth
    /// had moved into a share without the right to delete, under such a
    /// name, while the person deleted the file, was listed as a name
    /// that cannot be held and never brought back (the simulator's seed
    /// 21045).
    fn place_with_no_place_here(&self, rec: &NodeRecord, p: Place) -> Place {
        let at_root = p.parent == Some(self.root);
        if let (Some(r), Some(base), Some(_)) =
            (rec.remote.as_ref(), view::base_place(rec), p.parent)
            && hold_refusal(&p.name, &self.cfg.volume, at_root).is_some()
        {
            self.notes.borrow_mut().insert(
                rec.node,
                (
                    ProblemKind::NameNotHoldable,
                    format!(
                        "other_name: Hearth calls it {:?}, which this device cannot hold",
                        r.name
                    ),
                ),
            );
            return Place {
                parent: p.parent,
                name: base.name,
            };
        }
        p
    }

    /// Hearth's place of a node as this device can follow it. When Hearth
    /// gives an item a name this device cannot hold, only the name stays
    /// behind (R10): the item keeps its local name in Hearth's folder, its
    /// content (and a folder's contents) go on syncing by identity, and the
    /// name is noted so the pass lists it (`other_name`). A name that
    /// another item here holds is one this device cannot give (R42): the
    /// same, listed `name_clash`, as long as the holder stays (an item
    /// that is itself to take another place Hearth gave it holds the name
    /// only until it goes, and is waited for as before); the holder's
    /// change or departure plans the item again.
    fn remote_place(&self, rec: &NodeRecord) -> StoreResult<Option<Place>> {
        let Some(p) =
            view::remote_place(self.store, self.mounts, self.root, &self.cfg.volume, rec)?
        else {
            return Ok(None);
        };
        let Some(lp) = self.local_place(rec) else {
            return Ok(Some(self.place_with_no_place_here(rec, p)));
        };
        // Hearth moved an item the device keeps where the base has it
        // into a folder this device cannot hold (3.8: such a folder is
        // listed and never made here), or into one below it. The move
        // cannot be followed, and nothing else about the item depends on
        // it: only the place stays behind (I10; R10, and R42's fourth
        // point for a move: "otherwise it stays where it is, listed the
        // same"). The item stays where it is, listed `other_name` with
        // Hearth's place, and its content, a folder's contents and its
        // delete sync by identity. The folder it would go into stands as
        // its blocker: made here (the folder above renamed on Hearth, or
        // itself moved out), it is marked dirty, which plans the item
        // again, and the move is followed. Hearth's own next change of
        // the item plans it as ever. A move the person made too is left to
        // the ordinary rows. (Seed 20983: the file waited for the folder,
        // unlisted, at a place where Hearth has nothing.) The test of the
        // two folders only spares the walk for the common item, whose
        // folder on Hearth is its folder here.
        if let Some(parent) = p.parent
            && p.parent != lp.parent
            && view::base_place(rec).as_ref() == Some(&lp)
            && self.below_not_holdable(parent)?
        {
            let at = view::remote_path(self.store, self.mounts, rec.node)?
                .map_or_else(|| p.name.clone(), |parts| parts.join("/"));
            self.blockers.borrow_mut().insert(rec.node, parent);
            self.notes.borrow_mut().insert(
                rec.node,
                (
                    ProblemKind::NameNotHoldable,
                    format!(
                        "other_name: Hearth has it at {at:?}, in a folder this device cannot hold"
                    ),
                ),
            );
            return Ok(Some(lp));
        }
        let at_root = p.parent == Some(self.root);
        match (rec.remote.as_ref(), p.parent) {
            (Some(r), Some(_)) if hold_refusal(&p.name, &self.cfg.volume, at_root).is_some() => {
                self.notes.borrow_mut().insert(
                    rec.node,
                    (
                        ProblemKind::NameNotHoldable,
                        format!(
                            "other_name: Hearth calls it {:?}, which this device cannot hold",
                            r.name
                        ),
                    ),
                );
                Ok(Some(Place {
                    parent: p.parent,
                    name: lp.name,
                }))
            }
            // R42 is Hearth's rename of an item the device keeps where the
            // base has it: the device's own moves, and Hearth's place when
            // it is the base's, go by the ordinary rows.
            (Some(r), Some(parent))
                if p.name != lp.name
                    && view::base_place(rec).as_ref() == Some(&lp)
                    && view::base_place(rec).as_ref() != Some(&p) =>
            {
                match self.staying_holder(rec, parent, &p.name)? {
                    Some((holder, holder_name)) => {
                        self.blockers.borrow_mut().insert(rec.node, holder);
                        self.notes.borrow_mut().insert(
                            rec.node,
                            (
                                ProblemKind::NameClash,
                                format!(
                                    "other_name: Hearth calls it {:?}, a name {:?} holds on \
                                     this device",
                                    r.name, holder_name
                                ),
                            ),
                        );
                        // Moved to another folder as well: there under the
                        // name it has here when that name is free there;
                        // otherwise it stays where it is, listed the same.
                        let key = key_of_str(&lp.name, &self.cfg.volume);
                        let taken_there = p.parent != lp.parent
                            && (self
                                .store
                                .local_child_by_key(parent, &key)?
                                .is_some_and(|o| o != rec.node)
                                || self.ignored_holder(parent, &key).is_some());
                        if taken_there {
                            return Ok(Some(lp));
                        }
                        Ok(Some(Place {
                            parent: p.parent,
                            name: lp.name,
                        }))
                    }
                    None => Ok(Some(p)),
                }
            }
            _ => Ok(Some(p)),
        }
    }

    /// Whether `folder`, by Hearth's picture, is a folder this device does
    /// not have because its volume cannot hold a name on the way to it
    /// (3.8): the folder's own name, or that of a folder above it that is
    /// not on the disk either. A folder on the disk ends the walk: what is
    /// below it can be made in it (one kept under its old name by R10
    /// among them).
    fn below_not_holdable(&self, folder: NodeId) -> StoreResult<bool> {
        let mut cur = Some(folder);
        // A tree deeper than this is a circle in Hearth's parents, which
        // the consistency check reports: never loop on it.
        for _ in 0..100_000 {
            let Some(rec) = cur.map(|n| self.store.node(n)).transpose()?.flatten() else {
                return Ok(false);
            };
            if rec.local.is_some() {
                return Ok(false);
            }
            let Some(place) =
                view::remote_place(self.store, self.mounts, self.root, &self.cfg.volume, &rec)?
            else {
                return Ok(false);
            };
            let at_root = place.parent == Some(self.root);
            if hold_refusal(&place.name, &self.cfg.volume, at_root).is_some() {
                return Ok(true);
            }
            cur = place.parent;
        }
        Ok(false)
    }

    /// The item on the disk that holds `name` in the folder `parent` under
    /// the volume's rules only (not exactly: two items that want exactly
    /// one name are 3.5's) and stays there (R42): not `rec` itself (a case
    /// or normalisation rename of its own name is an ordinary rename), and
    /// not an item Hearth gives another place it is to take. Staying: an
    /// item only the device has, one that is listed, or one whose place on
    /// Hearth is its place here. Hearth's place of the holder is read as
    /// Hearth gives it (not through this rule), so two items that want
    /// each other's names (a swap on Hearth) are no holders of each other.
    fn staying_holder(
        &self,
        rec: &NodeRecord,
        parent: NodeId,
        name: &str,
    ) -> StoreResult<Option<(NodeId, String)>> {
        let key = key_of_str(name, &self.cfg.volume);
        let Some(o) = self.store.local_child_by_key(parent, &key)? else {
            // An ignored item stays where it is, whatever happens: it is
            // not Hearth's at all. Its folder stands for it as the blocker
            // (the read that finds its name changed plans the folder).
            return Ok(self
                .ignored_holder(parent, &key)
                .map(|n| (parent, n.to_owned())));
        };
        if o == rec.node {
            return Ok(None);
        }
        let Some(orec) = self.store.node(o)? else {
            return Ok(None);
        };
        let Some(o_place) = self.local_place(&orec) else {
            return Ok(None);
        };
        if crate::names::to_nfc(&o_place.name) == crate::names::to_nfc(name) {
            // Exactly Hearth's name: Hearth cannot hold both either, and
            // the rows of 3.5 for a name wanted twice decide (the holder
            // leaves, steps aside or pairs).
            return Ok(None);
        }
        let stays = orec.remote.is_none()
            || self.problems.contains_key(&o)
            || view::remote_place(self.store, self.mounts, self.root, &self.cfg.volume, &orec)?
                .as_ref()
                == Some(&o_place);
        Ok(stays.then_some((o, o_place.name)))
    }

    /// The name of an ignored item that holds `key` in the folder `parent`
    /// on the disk, if one does (R42: who holds a name is any item on the
    /// disk, "ignored or not").
    fn ignored_holder(&self, parent: NodeId, key: &NameKey) -> Option<&str> {
        self.ignored_names
            .get(&parent)
            .and_then(|names| names.get(key))
            .map(String::as_str)
    }

    /// The name note R10 or R42 made for a node in this pass, if any.
    pub fn take_note(&self, n: NodeId) -> Option<(ProblemKind, String)> {
        self.notes.borrow_mut().remove(&n)
    }

    // ----- the table -----

    /// How the local side changed against the base; none while the local
    /// content is not known yet.
    fn local_file_change(&self, rec: &NodeRecord, s: &SyncedRow) -> Option<FileChange> {
        let Some(l) = &rec.local else {
            return Some(FileChange::Delete);
        };
        let moved = self.local_place(rec) != view::base_place(rec);
        let edited = Some(l.hash?) != s.hash;
        Some(combine(edited, moved))
    }

    /// How Hearth's side changed against the base.
    fn remote_file_change(&self, rec: &NodeRecord, s: &SyncedRow) -> StoreResult<FileChange> {
        let Some(r) = &rec.remote else {
            return Ok(FileChange::Delete);
        };
        let moved = self.remote_place(rec)? != view::base_place(rec);
        let edited = match r.hash {
            Some(h) => Some(h) != s.hash,
            None => r.etag != s.remote_etag,
        };
        Ok(combine(edited, moved))
    }

    fn plan_with_base(
        &self,
        rec: &NodeRecord,
        s: &SyncedRow,
        mount: &MountRow,
    ) -> StoreResult<Decision> {
        match s.kind {
            Kind::File => self.plan_file(rec, s, mount),
            Kind::Folder => self.plan_folder(rec, s, mount),
        }
    }

    fn plan_file(
        &self,
        rec: &NodeRecord,
        s: &SyncedRow,
        mount: &MountRow,
    ) -> StoreResult<Decision> {
        let Some(lc) = self.local_file_change(rec, s) else {
            return Ok(Decision::NotReady);
        };
        let rc = self.remote_file_change(rec, s)?;
        let cell = file_cell(lc, rc);
        let lp = self.local_place(rec);
        let rp = self.remote_place(rec)?;
        let same_place = lp.is_some() && lp == rp;
        let l_hash = rec.local.as_ref().and_then(|l| l.hash);
        let r_hash = rec.remote.as_ref().and_then(|r| r.hash);
        let same_content = l_hash.is_some() && l_hash == r_hash;
        let step = file_step(cell, same_place, same_content);
        // R8: deleted on one side only because its folder was, after the
        // other side moved it out of that folder: it survives there.
        if step == FileStep::DeleteLocal
            && let Some(d) = self.kept_by_a_move_out(rec, Side::Remote)?
        {
            return Ok(d);
        }
        if step == FileStep::DeleteRemote
            && let Some(d) = self.kept_by_a_move_out(rec, Side::Local)?
        {
            return Ok(d);
        }
        match step {
            FileStep::Nothing => {
                // The etag may have moved without a change of content (a
                // touch on Hearth): record it, so a file Hearth has not
                // hashed is not taken for edited later.
                let r = rec.remote.as_ref();
                if r.is_some_and(|r| r.etag != s.remote_etag) {
                    let mut s2 = s.clone();
                    s2.remote_etag = r.and_then(|r| r.etag.clone());
                    Ok(Decision::Record(vec![Write::PutSynced(s2)]))
                } else {
                    Ok(Decision::Clean)
                }
            }
            FileStep::Adopt => Ok(self.adopt(rec, s)),
            FileStep::Download => Ok(self.download(rec, None)),
            FileStep::DownloadNew => self.download_new(rec),
            FileStep::Upload => {
                if !mount.perms.allows(Perms::UPDATE) {
                    return Ok(self.read_only_edit(rec));
                }
                Ok(Self::upload_to_the_entry(rec, l_hash))
            }
            FileStep::UploadNew => self.upload_new(rec, mount),
            FileStep::MoveLocal => self.move_local(rec),
            FileStep::MoveRemote => {
                // The lead's ruling on seed 14152: holds keep names and
                // moves, never unsent content. The device's content is not
                // Hearth's (the cells "move and upload" and "A at the
                // local place"), and the move cannot be sent, because the
                // folder the person moved the file into is not on Hearth.
                let unsent = l_hash.is_some()
                    && !same_content
                    && matches!(cell, FileCell::MoveAndUpload | FileCell::AAtLocalPlace);
                // A move the rights refuse, or Hearth refused before, is
                // not a held move: it takes its own rows (undone on the
                // device, R18; `refused_moves`), and the edit then goes up
                // from where the file stands. (The content step first
                // would end the same, `rv7_a9_*`: the test keeps the two
                // paths apart in the code, no scene tells them apart.)
                let sendable = mount.perms.allows(Perms::DELETE | Perms::CREATE)
                    && !self.refused_moves.contains(&rec.node);
                let hold = if unsent && sendable {
                    self.hold_above(rec)?
                } else {
                    None
                };
                match hold {
                    // That folder is held out of sync, listed: the content
                    // step goes first, at the entry the file was synced
                    // from, wherever Hearth holds it; only the move waits.
                    Some((_, true)) => Ok(self.content_at_the_entry(rec, mount, cell, l_hash)),
                    // Not listed (it may be made in a moment): the move
                    // waits for the topmost folder not on Hearth, whose
                    // listing, if it comes, wakes this file to decide
                    // again. Parked on a folder between, it slept through
                    // that listing, its edit held unlisted behind it.
                    Some((top, false)) => {
                        Ok(Self::wait_at(rec, top, self.move_remote(rec, mount)?))
                    }
                    None => {
                        let d = self.move_remote(rec, mount)?;
                        Ok(self.content_before_stepping_aside(rec, cell, d))
                    }
                }
            }
            FileStep::DeleteLocal => Ok(Decision::Op(
                PlannedOp::new(OpKind::DeleteLocal).expect(s.hash),
            )),
            FileStep::DeleteRemote => {
                if !mount.perms.allows(Perms::DELETE) {
                    // A delete in a read-only folder: the file comes back.
                    return Ok(match self.download_new(rec)? {
                        Decision::Op(op) => Decision::Op(op.listing(
                            ProblemKind::ReadOnly,
                            "deleted locally in a read-only folder",
                        )),
                        other => other,
                    });
                }
                if self.under_whole_delete(rec)? {
                    return Ok(Decision::Wait(None));
                }
                if let Some(copy) = self.moved_copy_not_sent(rec)? {
                    return Ok(Decision::Wait(Some(copy)));
                }
                let Some(cond) = rec.remote.as_ref().and_then(file_condition) else {
                    return Ok(Decision::Wait(None));
                };
                Ok(Decision::Op(
                    PlannedOp::new(OpKind::DeleteRemote).cond(cond),
                ))
            }
            FileStep::Drop => self.drop_node(rec),
        }
    }

    /// "A, at the local's new place", where the entry's new name is held
    /// on Hearth by another entry that keeps it: row A comes first, then
    /// the clash (the lead's ruling on the simulator's seed 21101).
    /// Hearth's version comes down at the file's place on the device and
    /// the device's losing content becomes the one conflict copy beside
    /// it, which takes the first conflict name; only then does the entry
    /// step aside for the name's holder, under the next free one, and its
    /// move go up. Stepping aside first gave the entry the name the
    /// losing copy needed, and the copy became a copy of a copy (I9).
    fn content_before_stepping_aside(
        &self,
        rec: &NodeRecord,
        cell: FileCell,
        d: Decision,
    ) -> Decision {
        match d {
            Decision::Op(op)
                if op.kind == OpKind::ConflictAsideLocal && cell == FileCell::AAtLocalPlace =>
            {
                self.download(rec, None)
            }
            other => other,
        }
    }

    /// An edit of a file its mount gives no right to update (3.5's
    /// permission rows): Hearth's version comes back at the name, the edit
    /// is kept beside it as a conflict copy by the replace (3.5.1), and
    /// the file is listed.
    fn read_only_edit(&self, rec: &NodeRecord) -> Decision {
        match self.download(rec, None) {
            Decision::Op(op) => Decision::Op(op.listing(ProblemKind::ReadOnly, READ_ONLY_EDIT)),
            other => other,
        }
    }

    /// An upload of the device's content onto the node's entry on Hearth,
    /// by its id and under the condition of the version last seen (I3):
    /// the entry's place plays no part in it.
    fn upload_to_the_entry(rec: &NodeRecord, l_hash: Option<Hash>) -> Decision {
        let Some(cond) = rec.remote.as_ref().and_then(file_condition) else {
            return Decision::Wait(None);
        };
        Decision::Op(PlannedOp::new(OpKind::Upload).cond(cond).expect(l_hash))
    }

    /// The content step of a file whose move is held back by a folder held
    /// out of sync (the lead's rulings of 2026-12-04 on seeds 14152 and
    /// 28211): the unsent edit goes onto the entry the file was synced
    /// from, where Hearth holds it now, and the move alone stays held.
    ///
    /// - The entry is as the base has it (`MoveAndUpload`): an upload to
    ///   its id, with the version condition. Where its mount gives no
    ///   right to update, that is the ordinary refused write of 3.5's
    ///   permission rows, as anywhere (`read_only_edit`; B.3): the file
    ///   is listed itself, never left waiting unlisted behind the
    ///   folder's listing.
    /// - The entry changed too (`AAtLocalPlace`): A. Hearth's version
    ///   comes down at the file's place on the device and the device's is
    ///   kept beside it as a conflict copy by the replace (3.5.1); that
    ///   copy goes up beside the entry (`place_onto_hearth`).
    fn content_at_the_entry(
        &self,
        rec: &NodeRecord,
        mount: &MountRow,
        cell: FileCell,
        l_hash: Option<Hash>,
    ) -> Decision {
        if cell == FileCell::AAtLocalPlace {
            return self.download(rec, None);
        }
        if !mount.perms.allows(Perms::UPDATE) {
            return self.read_only_edit(rec);
        }
        Self::upload_to_the_entry(rec, l_hash)
    }

    /// The folder that holds back a step onto Hearth at a node's place on
    /// the device, and whether it is held out of sync: the topmost of the
    /// folders above the node, on the disk, that Hearth does not have
    /// (folders are made on Hearth from the top, so that one is made, or
    /// refused, first). Held: it is listed, and not for a reason the slow
    /// timer tries again (the person's folder at a mount's place, a name
    /// Hearth refuses). A folder Hearth refused `e2ee_required` is not
    /// held in this sense: contract (p) keeps an edit made inside it on
    /// the device with the move, so it never goes up unencrypted to the
    /// place it left (R-E2EE-MOVE); it is waited for like a folder not
    /// yet made. None when the folder the node is in is on Hearth.
    fn hold_above(&self, rec: &NodeRecord) -> StoreResult<Option<(NodeId, bool)>> {
        let mut top = None;
        let mut cur = rec.local.as_ref().and_then(|l| l.parent);
        // Capped like the planner's other walks up: a cycle in the rows is
        // the consistency checker's to report.
        for _ in 0..10_000 {
            let Some(p) = cur else {
                break;
            };
            let Some(prec) = self.store.node(p)? else {
                break;
            };
            if prec.remote.is_some() {
                break;
            }
            top = Some(p);
            cur = prec.local.as_ref().and_then(|l| l.parent);
        }
        Ok(top.map(|t| {
            let held = self
                .problems
                .get(&t)
                .is_some_and(|k| *k != ProblemKind::E2eeRequired && !k.retried_by_slow_timer());
            (t, held)
        }))
    }

    /// A wait for the folder a node is in, not on Hearth, of a node that
    /// carries unsent content, is a wait for the topmost such folder
    /// (`hold_above`): its listing wakes the node, which a wait for a
    /// folder between the two slept through. Any other decision stands,
    /// a wait for anything else (the holder of a name, a circle) too.
    fn wait_at(rec: &NodeRecord, top: NodeId, d: Decision) -> Decision {
        let parent = rec.local.as_ref().and_then(|l| l.parent);
        match d {
            Decision::Wait(Some(on)) if Some(on) == parent => Decision::Wait(Some(top)),
            other => other,
        }
    }

    /// Where a step that puts a node with unsent content onto Hearth (a
    /// new upload, a folder made again) sends it: its place on the device,
    /// the ordinary case; or, when that place is inside a folder held out
    /// of sync (`hold_above`), the place Hearth is to hold it at instead
    /// (the lead's rulings of 2026-12-04, A and B.2: an unsent edit never
    /// waits behind a hold).
    /// For an item with a base whose entry Hearth deleted or moved away
    /// that is the folder of its last synced place; and for
    /// a conflict copy the engine made of a file waiting in the held
    /// folder (A at the entry, `content_at_the_entry`), the folder of
    /// that file's entry, so the copy stands beside it; in both cases
    /// under the name the item has on the device, under the rights of
    /// that folder's mount. The base then
    /// records the place sent (`exec`), and the item's place on the device
    /// reads as the person's move, which waits with the held folder. With
    /// it the folder to wait at when the step must wait for one not on
    /// Hearth (`wait_at`), if any.
    fn place_onto_hearth(&self, rec: &NodeRecord) -> StoreResult<Option<(Place, Option<NodeId>)>> {
        let Some(here) = self.local_place(rec) else {
            return Ok(None);
        };
        let Some((top, held)) = self.hold_above(rec)? else {
            return Ok(Some((here, None)));
        };
        if !held {
            // A new item of the device's waits for its own folder, as
            // ever; one with a base carries what Hearth has not got.
            return Ok(Some((here, rec.synced.is_some().then_some(top))));
        }
        // The folder of the last synced place, under the name the item
        // has on the device now, never the base's: when Hearth holds
        // another entry at that name the item steps aside by a new name
        // on the device, and the name sent must follow it. Aimed at the
        // base's name, the next pass met the same clash and renamed the
        // person's file again, for ever (review 2026-12-04, review-core7).
        let folder = match &rec.synced {
            Some(s) => s.parent,
            None => self.folder_of_the_original(rec)?,
        };
        let there = folder.map(|parent| Place {
            parent: Some(parent),
            name: here.name.clone(),
        });
        // That folder's mount decides the rights, whichever mount the
        // node is counted in: a held conflict copy is a node of its
        // entry's mount (`is_a_held_copy_beside_an_entry`), and an
        // item with a base passed to the mount around it (`plan`),
        // before or after the folder above came to be held, is sent to
        // its base's folder all the same, or listed there where that
        // mount gives no right to create (`rv8_q5_...`, all four
        // halves). The check that kept
        // such an item where it stood (mutant A8) is gone with its
        // reason: it made the item wait behind the hold.
        if let Some(there) = there
            && there.parent != here.parent
        {
            return Ok(Some((there, None)));
        }
        Ok(Some((here, None)))
    }

    /// Whether `rec` is a conflict copy the engine made, of a file that
    /// has an entry, that waits in a folder held out of sync. The engine
    /// makes such a copy's node in its entry's mount. Only below a hold:
    /// a copy made in a folder that is on Hearth is an item of that
    /// folder's mount and goes up there under that mount's rights,
    /// beside the file the person moved.
    ///
    /// The two halves are each what the ruling names (a hold; a copy of
    /// a file with an entry), and no scene tells either from the other
    /// alone (mutants AB3 and AB5 survive; the two together are killed):
    /// outside a hold the copy is sent before anything differs, and
    /// below a hold nothing else that is new stands in another mount's
    /// node than such a copy.
    fn is_a_held_copy_beside_an_entry(&self, rec: &NodeRecord) -> StoreResult<bool> {
        Ok(matches!(self.hold_above(rec)?, Some((_, true)))
            && self.folder_of_the_original(rec)?.is_some())
    }

    /// For a conflict copy the engine made (3.5.1), the folder the entry
    /// of the file it was made beside is in on Hearth, when that file
    /// still has one.
    fn folder_of_the_original(&self, rec: &NodeRecord) -> StoreResult<Option<NodeId>> {
        for c in self.store.conflicts()? {
            if c.copy != rec.node {
                continue;
            }
            let Some(parent) = self
                .store
                .node(c.node)?
                .and_then(|o| o.remote)
                .and_then(|r| r.parent)
            else {
                return Ok(None);
            };
            return self.store.node_by_remote(&parent);
        }
        Ok(None)
    }

    fn plan_folder(
        &self,
        rec: &NodeRecord,
        s: &SyncedRow,
        mount: &MountRow,
    ) -> StoreResult<Decision> {
        let bp = view::base_place(rec);
        let lc = match &rec.local {
            None => FolderChange::Delete,
            Some(_) if self.local_place(rec) != bp => FolderChange::Move,
            Some(_) => FolderChange::None,
        };
        let rc = match &rec.remote {
            None => FolderChange::Delete,
            Some(_) if self.remote_place(rec)? != bp => FolderChange::Move,
            Some(_) => FolderChange::None,
        };
        match folder_cell(lc, rc) {
            // A folder made again on the device because Hearth keeps in it
            // what this device does not sync stays listed while that is so
            // (R21 part 3).
            FolderCell::Nothing
                if self.problems.get(&rec.node) == Some(&ProblemKind::KeptForIgnored)
                    && rec.local.is_some() =>
            {
                Ok(match self.unsynced_below(rec)? {
                    Some(kept_for) => {
                        // Looked at again when that entry changes or goes.
                        self.blockers.borrow_mut().insert(rec.node, kept_for);
                        Decision::Problem(ProblemKind::KeptForIgnored, Self::KEPT_ON_HEARTH.into())
                    }
                    None => Decision::Clean,
                })
            }
            FolderCell::Nothing => Ok(Decision::Clean),
            FolderCell::MoveLocally => self.move_local(rec),
            FolderCell::MoveOnHearth => self.move_remote(rec, mount),
            FolderCell::C => {
                if self.local_place(rec) == self.remote_place(rec)? {
                    Ok(self.adopt(rec, s))
                } else {
                    self.move_local(rec)
                }
            }
            FolderCell::RemoveLocallyF | FolderCell::GLocalMoveRemoteDelete => {
                if let Some(d) = self.kept_by_a_move_out(rec, Side::Remote)? {
                    return Ok(d);
                }
                self.folder_deleted_on_hearth(rec, mount)
            }
            FolderCell::DeleteOnHearthF | FolderCell::GLocalDeleteRemoteMove => {
                if let Some(d) = self.kept_by_a_move_out(rec, Side::Local)? {
                    return Ok(d);
                }
                self.folder_deleted_locally(rec, mount)
            }
            FolderCell::DropNode => self.drop_node(rec),
        }
    }

    /// The first entry below a folder on Hearth that this device does not
    /// sync.
    fn unsynced_below(&self, rec: &NodeRecord) -> StoreResult<Option<NodeId>> {
        let Some(r) = &rec.remote else {
            return Ok(None);
        };
        for c in self.store.remote_children(&r.id)? {
            if let Some(found) = self.unsynced_at(c, 0)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// R8's decision for a node gone on side `gone` (`moved_out_of_deleted`):
    /// it survives where the other side moved it to, or waits for the
    /// device's own move that is still in the journal. None: R8 does not
    /// speak of it.
    fn kept_by_a_move_out(&self, rec: &NodeRecord, gone: Side) -> StoreResult<Option<Decision>> {
        Ok(match self.moved_out_of_deleted(rec, gone)? {
            Stays::Yes => Some(self.forget_bases_below(rec, gone)?),
            Stays::InDoubt(on) => Some(Decision::Wait(Some(on))),
            Stays::No => None,
        })
    }

    /// R8: whether a node gone on side `gone` is gone only because a folder
    /// was deleted there after the other side had moved it (or a folder
    /// above it) out of that folder. Walks up the base: every node on the
    /// way is gone on that side; the first that the other side moved must
    /// have had, in the base, a folder that is itself gone on that side.
    /// A node deleted by itself is not covered: cell D stands. On Hearth's
    /// side that is read from the feed, not the pictures: when a marker of
    /// its own removed the item, or any folder on the way up from it to
    /// the one the device moved (`SyncedRow::removed_alone`), that was a
    /// delete by itself, even when the folder above left after it.
    ///
    /// "Moved out" is a move into another folder that is not inside the
    /// deleted one (E45, the lead's ruling): a rename within the folder,
    /// or a move into a folder below it, keeps the item in what was
    /// deleted, and it goes with it (3.5 row F keeps only what the other
    /// side edited or created there, rows B and E).
    fn moved_out_of_deleted(&self, rec: &NodeRecord, gone: Side) -> StoreResult<Stays> {
        let mut cur = rec.clone();
        for _ in 0..10_000 {
            let present = match gone {
                Side::Remote => cur.remote.is_some(),
                Side::Local => cur.local.is_some(),
            };
            if present {
                return Ok(Stays::No);
            }
            // Hearth's feed removed this one by a marker of its own: the
            // web deleted it by itself, and cell D stands for it and for
            // what is below it (review 2026-11-29 delta, F6).
            if gone == Side::Remote && cur.synced.as_ref().is_some_and(|s| s.removed_alone) {
                return Ok(Stays::No);
            }
            let base = view::base_place(&cur);
            let Some(p) = base.as_ref().and_then(|b| b.parent) else {
                return Ok(Stays::No);
            };
            // The folder the other side holds it in now, if it has it.
            let there = match gone {
                Side::Remote => cur.local.is_some().then(|| self.local_place(&cur)),
                Side::Local => match cur.remote {
                    Some(_) => Some(self.remote_place(&cur)?),
                    None => None,
                },
            };
            let moved = match there {
                Some(Some(place)) => {
                    place.parent != Some(p) && !self.below_on(place.parent, p, gone)?
                }
                // On the other side at a place this device cannot follow:
                // moved, as before (the planner's other rules decide it).
                Some(None) => true,
                None => false,
            };
            let Some(prec) = self.store.node(p)? else {
                return Ok(if moved { Stays::Yes } else { Stays::No });
            };
            let parent_gone = match gone {
                Side::Remote => prec.remote.is_none(),
                Side::Local => prec.local.is_none(),
            };
            if moved {
                return Ok(if !parent_gone {
                    Stays::No
                } else if gone == Side::Local && self.busy(cur.node) {
                    // The move may be the device's own, sent and not yet
                    // recorded in the base (its answer is out, or it is
                    // one of a circle's): then nobody moved anything out,
                    // and what the person removed after it goes (E120).
                    Stays::InDoubt(cur.node)
                } else {
                    Stays::Yes
                });
            }
            if !parent_gone {
                return Ok(Stays::No);
            }
            cur = prec;
        }
        Ok(Stays::No)
    }

    /// Whether the folder `start` is `folder` or below it in the tree of
    /// the side other than `gone` (where the item still is): for R8, a
    /// move that stays inside a deleted folder is no move out of it.
    fn below_on(&self, start: Option<NodeId>, folder: NodeId, gone: Side) -> StoreResult<bool> {
        let mut cur = start;
        for _ in 0..10_000 {
            let Some(n) = cur else {
                return Ok(false);
            };
            if n == folder {
                return Ok(true);
            }
            let Some(r) = self.store.node(n)? else {
                return Ok(false);
            };
            cur = match gone {
                Side::Remote => r.local.and_then(|l| l.parent),
                Side::Local => match r.remote.and_then(|x| x.parent) {
                    Some(id) => self.store.node_by_remote(&id)?,
                    None => None,
                },
            };
        }
        Ok(false)
    }

    /// A survivor by R8 becomes new on the side it is gone from: its base,
    /// and that of everything below it that is gone on that side too, is
    /// forgotten, so the next pass uploads (or downloads) it as a creation.
    /// Safe by construction: an item with nothing on one side and no base
    /// is only ever copied to that side, never deleted from the other.
    fn forget_bases_below(&self, rec: &NodeRecord, gone: Side) -> StoreResult<Decision> {
        Ok(match self.bases_below(rec, gone)? {
            Ok(w) => Decision::Record(w),
            Err(busy) => Decision::Wait(Some(busy)),
        })
    }

    /// The writes of `forget_bases_below`, or the node whose operation has
    /// to end first.
    fn bases_below(&self, rec: &NodeRecord, gone: Side) -> StoreResult<Result<Vec<Write>, NodeId>> {
        let mut w = Vec::new();
        let mut stack = vec![rec.node];
        let mut seen = BTreeSet::new();
        while let Some(n) = stack.pop() {
            if !seen.insert(n) || seen.len() > 1_000_000 {
                continue;
            }
            let Some(r) = self.store.node(n)? else {
                continue;
            };
            let gone_here = match gone {
                Side::Remote => r.remote.is_none(),
                Side::Local => r.local.is_none(),
            };
            if !gone_here || r.synced.is_none() {
                continue;
            }
            if self.busy(n) {
                return Ok(Err(n));
            }
            w.push(Write::DelSynced(n));
            w.push(Write::MarkDirty(n));
            stack.extend(self.store.synced_children(n)?);
        }
        Ok(Ok(w))
    }

    /// F, Hearth's side gone: the folder leaves the disk only when empty;
    /// if anything in it survives, it is made again on Hearth.
    ///
    /// A folder kept on the device only for what it does not sync keeps
    /// its base row, wherever the person moves it: the row is the last
    /// agreed place, history, and what tells this step the folder is not
    /// new. It is no claim about that path now (a file of Hearth's may
    /// stand there with a base of its own; the simulator's seed 21407).
    fn folder_deleted_on_hearth(
        &self,
        rec: &NodeRecord,
        mount: &MountRow,
    ) -> StoreResult<Decision> {
        let kids = self.store.local_children(rec.node)?;
        let holds_by_path = self.holds_path_listed(rec.node)?;
        if kids.is_empty() && !holds_by_path {
            // B.2 (the lead's ruling of 2026-12-04): the folder is the
            // last synced place of an item with unsent content that now
            // waits inside a folder held out of sync. That content goes up
            // here (`place_onto_hearth`), so the folder is made again on
            // Hearth for it, under its name, and stays on the device.
            match self.last_place_of_a_held_edit(rec.node)? {
                Some(Ok(())) => return self.mkdir_remote(rec, mount),
                Some(Err(unknown)) => return Ok(Decision::Wait(Some(unknown))),
                None => {}
            }
            return Ok(Decision::Op(PlannedOp::new(OpKind::RemoveLocalFolder)));
        }
        if let Some(d) = self.gives_its_name_over(rec)? {
            return Ok(d);
        }
        let mut unknown = None;
        let mut leaving = None;
        let mut held = None;
        // Whether every held item is a folder kept for ignored files: then
        // this folder too stays for ignored files below it (3.14), and is
        // listed as such.
        let mut only_ignored_below = !holds_by_path;
        for c in kids {
            if self.held_by_device(c)? {
                held = held.or(Some(c));
                only_ignored_below &= self.problems.get(&c) == Some(&ProblemKind::KeptForIgnored);
                continue;
            }
            match self.local_child_survives(c)? {
                Some(true) => return self.mkdir_remote(rec, mount),
                Some(false) => leaving = leaving.or(Some(c)),
                None => unknown = unknown.or(Some(c)),
            }
        }
        // Wait for a child whose content is not known yet (its hash, or
        // its going before it was hashed, wakes this folder: "not ready"
        // would wake nothing, and the folder was left on the device for
        // ever): it may be a creation, which makes the folder again.
        if unknown.is_some() {
            return Ok(Decision::Wait(unknown));
        }
        // R44: the folder holds an item sync cannot take. It stays on the
        // device alone, holding just that, listed, and is never made again
        // on Hearth; what else is in it leaves by its own rows meanwhile.
        // The held item's change or going plans the folder again (a node
        // as its blocker; an item listed by path through the read of this
        // folder, which marks it).
        if held.is_some() || holds_by_path {
            if let Some(h) = held {
                self.blockers.borrow_mut().insert(rec.node, h);
            }
            if only_ignored_below {
                return Ok(Decision::Problem(
                    ProblemKind::KeptForIgnored,
                    KEPT_FOR_IGNORED.into(),
                ));
            }
            return Ok(Decision::Problem(
                ProblemKind::HoldsListed,
                Self::HOLDS_LISTED.into(),
            ));
        }
        // Else wait for a child that leaves: its going (or its being
        // listed) wakes this folder.
        Ok(Decision::Wait(leaving))
    }

    /// The step aside of a folder Hearth deleted whose name an item in it
    /// waits for, directly or through others (E137): Hearth moved the item
    /// out, deleted the folder and gave its name to the item, or to a new
    /// folder the item goes into. The folder goes when the item has left it,
    /// and the item can leave only when the folder has gone: `local_blocker`
    /// ends at a folder with no place on Hearth, so no pass saw the circle.
    /// Both were listed `stuck`, a listed item counts as one that stays, and
    /// the folder was made again on Hearth.
    ///
    /// The folder takes a conflict copy's name, a name the person sees, for
    /// it may have to stay after all (an ignored file further down that only
    /// its removal finds). Its base goes with it (`op_move_local`), so it
    /// stays what Hearth deleted and is removed once empty.
    ///
    /// Only where nothing else is left to do in it: an item to be removed, on
    /// its way or free to go comes first, by itself.
    fn gives_its_name_over(&self, rec: &NodeRecord) -> StoreResult<Option<Decision>> {
        let Some(leaving) = self.only_leaving_in_deleted(rec.node)? else {
            return Ok(None);
        };
        let mut circle = false;
        let mut seen = BTreeSet::new();
        for c in leaving {
            if self.local_blocker(c)?.is_none() && !self.problems.contains_key(&c) {
                return Ok(None);
            }
            circle = circle || self.waits_on_the_disk_for(c, rec.node, &mut seen)?;
        }
        let (true, Some(l)) = (circle, &rec.local) else {
            return Ok(None);
        };
        let (Some(parent), Some(name)) = (l.parent, l.name.as_str()) else {
            return Ok(None);
        };
        let folder = view::local_path(self.store, parent)?.unwrap_or_else(|| LocalPath(Vec::new()));
        let folder: Vec<&str> = folder
            .0
            .iter()
            .filter_map(crate::names::LocalName::as_str)
            .collect();
        let device = crate::names::device_label(&self.cfg.device_name);
        let volume_max = self.cfg.volume.max_name_bytes.unwrap_or(usize::MAX);
        for k in 1..100 {
            let Some(name) = crate::names::conflict_name(
                &to_nfc(name),
                &device,
                l.mtime_ns.div_euclid(1_000_000_000),
                k,
                self.name_bytes_max.min(volume_max),
            ) else {
                break;
            };
            let mut path = folder.clone();
            path.push(&name);
            let key = key_of_str(&name, &self.cfg.volume);
            if hold_refusal(&name, &self.cfg.volume, parent == self.root).is_none()
                && !self.ignore.is_ignored(&path, true)
                && self.store.local_child_by_key(parent, &key)?.is_none()
                && self.ignored_holder(parent, &key).is_none()
                && self.claim(parent, key, rec.node).is_none()
            {
                let place = Place {
                    parent: Some(parent),
                    name,
                };
                return Ok(Some(Decision::Op(
                    PlannedOp::new(OpKind::MoveLocal).to(&place),
                )));
            }
        }
        Ok(None)
    }

    /// The items Hearth moved out of the deleted folder `n` that are still in
    /// it on the disk, when all else in it is folders that go with it and
    /// what stays on this device alone (`held_by_device`, ignored files, items
    /// listed by path), which goes wherever the folder goes. None for anything
    /// else: `n` is no such folder, or something in it is still to be removed,
    /// is on its way, or goes up to Hearth.
    fn only_leaving_in_deleted(&self, n: NodeId) -> StoreResult<Option<Vec<NodeId>>> {
        let mut leaving = Vec::new();
        let mut folders = vec![n];
        while let Some(f) = folders.pop() {
            let Some(rec) = self.store.node(f)? else {
                return Ok(None);
            };
            // Listed for what is in it, or for a file that was open: what is
            // in it now is looked at here, and the step is tried again.
            let listed_for_more = self.problems.get(&f).is_some_and(|k| {
                !k.retried_by_slow_timer()
                    && !matches!(
                        k,
                        ProblemKind::Stuck | ProblemKind::HoldsListed | ProblemKind::KeptForIgnored
                    )
            });
            if rec.remote.is_some()
                || rec.synced.is_none()
                || rec.local.as_ref().is_none_or(|l| l.kind != Kind::Folder)
                || listed_for_more
                || self.busy(f)
                || self.mounts.values().any(|m| m.root_node == f)
            {
                if f != n && !self.busy(f) && self.held_by_device(f)? {
                    continue;
                }
                return Ok(None);
            }
            for c in self.store.local_children(f)? {
                let Some(crec) = self.store.node(c)? else {
                    return Ok(None);
                };
                if crec.remote.is_none() {
                    // Told when its turn comes: a folder that goes too, or
                    // something else.
                    folders.push(c);
                    continue;
                }
                // Not one the person moved in.
                let leaves = self.local_place(&crec) == view::base_place(&crec)
                    && self.remote_place(&crec)?.is_some();
                if !leaves || self.busy(c) {
                    return Ok(None);
                }
                leaving.push(c);
            }
        }
        Ok(Some(leaving))
    }

    /// Whether `start` waits, on the disk, directly or through others, for
    /// the name `target` has. A wait for `target` for another reason (a folder
    /// it holds that should leave it) does not end with its name: counted, it
    /// had the folder renamed again and again. A folder Hearth deleted on the way waits
    /// for what still has to leave it. What is in `seen` was followed before
    /// and does not lead there.
    fn waits_on_the_disk_for(
        &self,
        start: NodeId,
        target: NodeId,
        seen: &mut BTreeSet<NodeId>,
    ) -> StoreResult<bool> {
        let mut todo = vec![start];
        while let Some(cur) = todo.pop() {
            if !seen.insert(cur) || seen.len() > 100_000 {
                continue;
            }
            match self.local_blocker(cur)? {
                Some((next, Blocked::Name)) if next == target => return Ok(true),
                Some((next, _)) if next == target => {}
                Some((next, _)) => todo.push(next),
                None => todo.extend(self.only_leaving_in_deleted(cur)?.unwrap_or_default()),
            }
        }
        Ok(false)
    }

    /// Whether a folder Hearth deleted is the last synced place of an
    /// item the person moved, on the device, into a folder held out of
    /// sync (`hold_above`), which Hearth has no entry of any more and
    /// which stays (`local_child_survives`: an edited file, a folder
    /// holding one). `Err`: not known yet for that item (a file not
    /// hashed), whose change decides. None: no such item. (No scene
    /// reaches the `Err`: where the edit, the move and Hearth's delete
    /// are seen in one look, `rv7_a7b_*`, the file is hashed before the
    /// folder is planned. It is the same wait every other use of
    /// `local_child_survives` takes for a content not yet known.)
    fn last_place_of_a_held_edit(&self, folder: NodeId) -> StoreResult<Option<Result<(), NodeId>>> {
        for c in self.store.synced_children(folder)? {
            let Some(crec) = self.store.node(c)? else {
                continue;
            };
            let moved_away = crec
                .local
                .as_ref()
                .is_some_and(|l| l.parent != Some(folder));
            if !moved_away
                || crec.remote.is_some()
                || !matches!(self.hold_above(&crec)?, Some((_, true)))
            {
                continue;
            }
            match self.local_child_survives(c)? {
                Some(true) => return Ok(Some(Ok(()))),
                None => return Ok(Some(Err(c))),
                Some(false) => {}
            }
        }
        Ok(None)
    }

    /// The words of a folder kept for an item sync cannot take (R44).
    const HOLDS_LISTED: &'static str = "holds_listed: Hearth deleted this folder; it stays on this device for an item in it that cannot sync";

    /// Whether a local item is one sync cannot take, listed where it is
    /// (R44): a path the disk denies, a file another program holds open
    /// (listed `in_use`: "a synced file that was in use"), a name Hearth
    /// refuses or that clashes
    /// here (R4's second name, an item kept under its own name by R10 or
    /// R42), an item whose removal the computer cannot take (no trash,
    /// another volume), or a folder itself kept for such an item or for
    /// ignored files. A folder that holds one stays on the device alone.
    /// An item listed for a refusal of Hearth's (a lock, the quota, the
    /// scanner) is not one: it is an edit or a creation that 3.5 keeps, and
    /// its folder is made again on Hearth (R44, second point).
    fn held_by_device(&self, n: NodeId) -> StoreResult<bool> {
        let Some(kind) = self.problems.get(&n) else {
            return Ok(false);
        };
        let cannot_take = matches!(
            kind,
            ProblemKind::Denied
                | ProblemKind::InUse
                | ProblemKind::NameRefused
                | ProblemKind::NameClash
                | ProblemKind::NameNotHoldable
                | ProblemKind::OtherVolume
                | ProblemKind::HoldsListed
                | ProblemKind::KeptForIgnored
        );
        Ok(cannot_take && self.store.node(n)?.is_some_and(|r| r.local.is_some()))
    }

    /// Whether the folder holds an item listed by its path (R44).
    fn holds_path_listed(&self, folder: NodeId) -> StoreResult<bool> {
        if self.path_listed_in.borrow().is_none() {
            let mut parents = BTreeSet::new();
            for p in self.store.problems()? {
                if let Subject::Path(path) = &p.subject
                    && let Some(parent) = path.parent()
                {
                    parents.insert(parent);
                }
            }
            *self.path_listed_in.borrow_mut() = Some(parents);
        }
        let Some(path) = view::local_path(self.store, folder)? else {
            return Ok(false);
        };
        Ok(self
            .path_listed_in
            .borrow()
            .as_ref()
            .is_some_and(|set| set.contains(&path)))
    }

    /// Whether a local item inside a folder Hearth deleted stays (it is
    /// new, or edited, or holds something that stays). None: not known yet.
    fn local_child_survives(&self, n: NodeId) -> StoreResult<Option<bool>> {
        if let Some(known) = self.survives.borrow().get(&n) {
            return Ok(*known);
        }
        let answer = self.compute_local_child_survives(n)?;
        self.survives.borrow_mut().insert(n, answer);
        Ok(answer)
    }

    /// `local_child_survives` without the pass's memory of earlier
    /// answers.
    fn compute_local_child_survives(&self, n: NodeId) -> StoreResult<Option<bool>> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(Some(false));
        };
        // An item sync cannot take stays, but keeps nothing on Hearth: the
        // folder around it stays on the device alone (R44), so for the
        // folders above it counts as leaving.
        if self.held_by_device(n)? {
            return Ok(Some(false));
        }
        // Any other listed item is left where it is (I10), so it stays
        // here, and so does the folder that holds it.
        if self.problems.contains_key(&n) && rec.local.is_some() {
            return Ok(Some(true));
        }
        let (Some(l), Some(s)) = (&rec.local, &rec.synced) else {
            return Ok(Some(rec.local.is_some()));
        };
        if rec.remote.is_some() {
            // Moved into this folder locally: it stays (and so does the
            // folder). Otherwise Hearth has it elsewhere: it moves out.
            return Ok(Some(self.local_place(&rec) != view::base_place(&rec)));
        }
        match l.kind {
            Kind::File => Ok(l.hash.map(|h| Some(h) != s.hash)),
            Kind::Folder => {
                let mut unknown = false;
                for c in self.store.local_children(n)? {
                    match self.local_child_survives(c)? {
                        Some(true) => return Ok(Some(true)),
                        Some(false) => {}
                        None => unknown = true,
                    }
                }
                Ok(if unknown { None } else { Some(false) })
            }
        }
    }

    /// F, the local side gone: one request for the whole folder when
    /// nothing below changed on Hearth; otherwise child by child, and the
    /// folder is made again on disk if anything in it survives.
    fn folder_deleted_locally(&self, rec: &NodeRecord, mount: &MountRow) -> StoreResult<Decision> {
        if !mount.perms.allows(Perms::DELETE) {
            return Ok(match self.mkdir_local(rec)? {
                Decision::Op(op) => Decision::Op(op.listing(
                    ProblemKind::ReadOnly,
                    "deleted locally in a read-only folder",
                )),
                other => other,
            });
        }
        if self.under_whole_delete(rec)? {
            return Ok(Decision::Wait(None));
        }
        if self.deletable_whole(rec.node)? {
            let Some(cursor) = mount.cursor.clone() else {
                return Ok(Decision::Wait(None));
            };
            return Ok(Decision::Op(
                PlannedOp::new(OpKind::DeleteRemoteFolder).cond(Condition::UnchangedSince(cursor)),
            ));
        }
        let Some(r) = &rec.remote else {
            return Ok(Decision::Clean);
        };
        let kids = self.store.remote_children(&r.id)?;
        if kids.is_empty() {
            // Hearth's folder is empty but the one-request delete was
            // refused: nothing to do until the feed has been read, which
            // makes this node dirty again (it is not a wait on another
            // item, and must not end listed as one that cannot move).
            return Ok(if self.split_deletes.contains(&rec.node) {
                Decision::NotReady
            } else {
                Decision::Wait(None)
            });
        }
        let first = kids.first().copied();
        match self.remote_children_stay(&r.id)? {
            Stays::No => Ok(Decision::Wait(first)),
            // The device's own write, heard from the feed while its answer
            // is still out: once that operation has settled it, nothing
            // may be left that keeps the folder. Made again at once, the
            // folder the person removed came back to every device, empty
            // (E116, the soak of 2026-12-23).
            Stays::InDoubt(on) => Ok(Decision::Wait(Some(on))),
            Stays::Yes => {
                // The folder stays on Hearth for what it holds, and is made
                // again on the device. Where it stays for something this
                // device does not sync, it is listed (R21 part 3); where a
                // new or edited entry keeps it, that entry simply arrives.
                let back = self.mkdir_local(rec)?;
                Ok(match back {
                    Decision::Op(op) if self.unsynced_below(rec)?.is_some() => {
                        Decision::Op(op.listing(ProblemKind::KeptForIgnored, Self::KEPT_ON_HEARTH))
                    }
                    other => other,
                })
            }
        }
    }

    /// The nodes of Hearth's entries in a folder whose name has this key
    /// under the volume's rules, lowest first.
    fn entries_by_key(&self, folder: &RemoteId, key: &NameKey) -> StoreResult<Vec<NodeId>> {
        #[cfg(test)]
        if self.whole_folders {
            return self.store.remote_children(folder);
        }
        if !self.entries.borrow().contains_key(folder) {
            let mut by_key: BTreeMap<NameKey, Vec<NodeId>> = BTreeMap::new();
            for c in self.store.remote_children(folder)? {
                if let Some(r) = self.store.node(c)?.and_then(|x| x.remote) {
                    by_key
                        .entry(key_of_str(&r.name, &self.cfg.volume))
                        .or_default()
                        .push(c);
                }
            }
            self.entries.borrow_mut().insert(folder.clone(), by_key);
        }
        Ok(self
            .entries
            .borrow()
            .get(folder)
            .and_then(|by_key| by_key.get(key))
            .cloned()
            .unwrap_or_default())
    }

    /// Whether anything Hearth holds in this folder stays when the device
    /// deleted the folder, or may stay: the folder is then not deleted on
    /// Hearth now.
    fn remote_children_survive(&self, folder: &RemoteId) -> StoreResult<bool> {
        Ok(self.remote_children_stay(folder)? != Stays::No)
    }

    /// `remote_child_stays` of the children together: one that stays
    /// decides, then one in doubt.
    fn remote_children_stay(&self, folder: &RemoteId) -> StoreResult<Stays> {
        let mut all = Stays::No;
        for c in self.store.remote_children(folder)? {
            match self.remote_child_stays(c)? {
                Stays::Yes => return Ok(Stays::Yes),
                Stays::InDoubt(on) if all == Stays::No => all = Stays::InDoubt(on),
                Stays::InDoubt(_) | Stays::No => {}
            }
        }
        Ok(all)
    }

    /// Whether an entry inside a folder deleted locally stays (new or
    /// edited on Hearth, or holding such an entry). In doubt while an
    /// operation of this device on it has not ended, or while it may be
    /// this device's own creation.
    fn remote_child_stays(&self, n: NodeId) -> StoreResult<Stays> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(Stays::No);
        };
        // A listed item is left where it is on Hearth too. One that Hearth
        // refused for a lock or a full quota is still listed while its
        // slow retry is out: that retry may be what Hearth now holds.
        // One listed for a circle that was broken off, and removed by the
        // person since, is not left: it goes once its operation has ended
        // (listed as staying, it had the folder made again, empty: E123).
        // Nor one listed `Stuck` that the person removed: it waits for
        // another item, which says nothing of where it stays; what Hearth
        // holds of it decides, below (E138).
        // Nor one whose listing is over or will be (`listing_in_doubt`).
        if let Some(kind) = self.problems.get(&n)
            && rec.remote.is_some()
            && !(matches!(kind, ProblemKind::SwapInterrupted | ProblemKind::Stuck)
                && rec.local.is_none())
        {
            return Ok(if self.listing_in_doubt(&rec, *kind)? {
                Stays::InDoubt(n)
            } else {
                Stays::Yes
            });
        }
        if let Some(creator) = self.own_echoes.creator_of(&rec) {
            return Ok(Stays::InDoubt(creator));
        }
        if self.problems.get(&n) == Some(&ProblemKind::SwapInterrupted) && self.busy(n) {
            return Ok(Stays::InDoubt(n));
        }
        let stays = |yes: bool| {
            if !yes {
                Stays::No
            } else if self.busy(n) {
                Stays::InDoubt(n)
            } else {
                Stays::Yes
            }
        };
        let (Some(r), Some(s)) = (&rec.remote, &rec.synced) else {
            return Ok(stays(rec.remote.is_some()));
        };
        if rec.local.is_some() {
            // Moved into this folder on Hearth: it stays. Otherwise the
            // disk has it elsewhere: it moves out on Hearth, when that
            // move is sent. A move that is not sent leaves it in this
            // folder on Hearth, so the folder stays there and is made
            // again on the device (3.5, F): a move the device undoes
            // (Hearth's place wins for it) brings the item back into it
            // (the twelfth review's F4, seed 315354: the person moved
            // `a/p/q` into `b/r` and removed `a/p`; Hearth moved `b/r`
            // into `a/p/q`. `q` goes back into `p`, which waited for `q`
            // to leave Hearth while `q` waited for `p` to be made again);
            // a move to a name Hearth refuses keeps the item where the
            // person put it, listed (R10), and the folder comes back
            // empty on the device, mirroring Hearth's, which still holds
            // the item (the thirteenth review's N3, scene S1; nothing is
            // lost either way, I1).
            let moved_here = self.remote_place(&rec)? != view::base_place(&rec);
            return Ok(stays(moved_here || !self.local_move_is_sent(&rec)?));
        }
        match r.kind {
            Kind::File => Ok(stays(match r.hash {
                Some(h) => Some(h) != s.hash,
                None => r.etag != s.remote_etag,
            })),
            Kind::Folder => self.remote_children_stay(&r.id),
        }
    }

    /// Whether the listing of an item inside a folder deleted locally says
    /// nothing about where the item stays (E130):
    ///
    /// - it, or a folder it stands in on the device, is missing there and
    ///   not confirmed gone: it is gone, or it is elsewhere;
    /// - it is about to be decided again, or an operation on it has not
    ///   ended: the person may have ended the reason, or a slow retry is out;
    /// - the person moved it out, and the listing is for a moment only (the
    ///   file is open in a program, say): its move is sent afterwards. An
    ///   item Hearth put there, or one never here, does stay, and so does
    ///   one listed `Stuck`: it may itself wait for this folder;
    /// - `waits_for_a_name_that_goes`.
    fn listing_in_doubt(&self, rec: &NodeRecord, kind: ProblemKind) -> StoreResult<bool> {
        let n = rec.node;
        if self.busy(n)
            || self.to_be_decided_again(n)?
            || view::local_ancestor_in(self.store, n, self.unconfirmed)?.is_some()
        {
            return Ok(true);
        }
        Ok(match kind {
            ProblemKind::NameClash => self.waits_for_a_name_that_goes(n)?,
            ProblemKind::InUse
            | ProblemKind::Denied
            | ProblemKind::StillChanging
            | ProblemKind::HashMismatch
            | ProblemKind::NoSpace => {
                rec.local.is_some()
                    && rec.synced.is_some()
                    && self.remote_place(rec)? == view::base_place(rec)
                    && self.local_move_is_sent(rec)?
            }
            _ => false,
        })
    }

    /// Whether an item listed `name_clash` waits for a name whose holder
    /// has left it, is leaving it, or is to be decided again, or is missing
    /// on the device and not confirmed gone: the listing ends when the holder's leaving is sent, and says
    /// nothing about where the item stays. Read as "it stays", the folder it
    /// was moved out of, which the person had removed, was made again, empty,
    /// on every device (E130, the soak of 2026-12-26). The holders are
    /// followed as in `cannot_sync`; after a start, a listing not decided
    /// again yet may be either.
    fn waits_for_a_name_that_goes(&self, n: NodeId) -> StoreResult<bool> {
        let mut cur = n;
        for _ in 0..=self.listed_against.len() {
            if self.clash_not_decided.contains(&cur) {
                return Ok(true);
            }
            let Some(holder) = self.listed_against.get(&cur) else {
                return Ok(false);
            };
            if self.busy(*holder)
                || self.to_be_decided_again(*holder)?
                || view::local_ancestor_in(self.store, *holder, self.unconfirmed)?.is_some()
            {
                return Ok(true);
            }
            match self.problems.get(holder) {
                Some(ProblemKind::NameClash) => cur = *holder,
                Some(_) => return Ok(false),
                None => {
                    let Some(h) = self.store.node(*holder)? else {
                        return Ok(true);
                    };
                    return Ok(h.local.is_none()
                        || !self.at_one_name(cur, &h)?
                        || (self.local_place(&h) != self.remote_place(&h)?
                            && self.local_move_is_sent(&h)?));
                }
            }
        }
        Ok(false)
    }

    /// Whether `holder` stands, on Hearth or on the device, at the name that
    /// `n` has or wants on the other side.
    fn at_one_name(&self, n: NodeId, holder: &NodeRecord) -> StoreResult<bool> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(false);
        };
        let key = |p: Option<Place>| p.map(|p| (p.parent, key_of_str(&p.name, &self.cfg.volume)));
        let here = [key(self.local_place(&rec)), key(self.remote_place(&rec)?)];
        let there = [
            key(self.local_place(holder)),
            key(self.remote_place(holder)?),
        ];
        Ok(there
            .iter()
            .flatten()
            .any(|h| here.iter().flatten().any(|m| m == h)))
    }

    /// Whether a folder deleted locally can go from Hearth in one request:
    /// everything below it is gone locally and unchanged on Hearth since
    /// the base (3.5, last rule of F).
    fn deletable_whole(&self, n: NodeId) -> StoreResult<bool> {
        if let Some(v) = self.deletable.borrow().get(&n) {
            return Ok(*v);
        }
        let v = self.compute_deletable_whole(n)?;
        self.deletable.borrow_mut().insert(n, v);
        Ok(v)
    }

    // The planner's short names throughout: `n` the node, `r` and `s` its

    // remote picture and base, `m` its mount.
    #[allow(clippy::many_single_char_names)]
    fn compute_deletable_whole(&self, n: NodeId) -> StoreResult<bool> {
        // A folder whose own delete is in flight still counts: what is
        // below it waits for that delete instead of going alone.
        if self.split_deletes.contains(&n) {
            return Ok(false);
        }
        let Some(rec) = self.store.node(n)? else {
            return Ok(false);
        };
        let (None, Some(r), Some(s)) = (&rec.local, &rec.remote, &rec.synced) else {
            return Ok(false);
        };
        if r.kind != Kind::Folder || s.kind != Kind::Folder {
            return Ok(false);
        }
        let Some(m) = self.mounts.get(&rec.mount) else {
            return Ok(false);
        };
        if m.root_node == n || m.cursor.is_none() {
            return Ok(false);
        }
        for c in self.store.remote_children(&r.id)? {
            let Some(cr) = self.store.node(c)? else {
                return Ok(false);
            };
            let (None, Some(crr), Some(cs)) = (&cr.local, &cr.remote, &cr.synced) else {
                return Ok(false);
            };
            // What this device does not sync is not deleted with its
            // folder (R21 part 3): an entry whose name it now leaves out
            // stays on Hearth, and the folders above it with it.
            if self.busy(c) || self.remote_filtered(&cr)?.is_some() {
                return Ok(false);
            }
            let ok = match crr.kind {
                Kind::File if self.moved_copy_not_sent(&cr)?.is_some() => false,
                Kind::File => match crr.hash {
                    Some(h) => Some(h) == cs.hash,
                    None => crr.etag == cs.remote_etag,
                },
                Kind::Folder => self.deletable_whole(c)?,
            };
            if !ok {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The node holding this synced file's local copy elsewhere on the
    /// device, while that copy has not reached Hearth (no base of its own):
    /// the person moved the file where Hearth cannot follow by a move (out
    /// of or into external or remote storage, `split_local`), so Hearth is
    /// to get it as an upload there and a delete here, in that order
    /// (contract 9.5; plan 4.3). The delete waits for that node: sent
    /// first, it left the bytes on the device alone, and on a mount with no
    /// trash a crash before the upload lost them from Hearth for good (I1;
    /// E58). Found by the file's identity on the disk (the base's file id,
    /// now another node's), so a renamed copy is found too. Only in another
    /// mount: a move within one mount is followed by a move (the scan's
    /// rule 3 keeps the node), so a node of the same mount holding the
    /// number holds a number the volume reused for a new file. Waited for,
    /// that file, made at the deleted file's own name, waited in turn for
    /// the name the delete frees, and both were listed for good (E73).
    /// Not a copy in the folder of a mount that has left: it is never sent
    /// (R6), and the bytes stay on the device there (I1); the delete waits
    /// for nothing (the lead's ruling on the fourteenth review's F5: the
    /// content left this mount, a removal here).
    ///
    /// Only where one of the two mounts is external or remote storage, the
    /// one case `split_local` makes such a copy. Between two mounts of the
    /// primary store a move is one move by id, and the scan keeps the node;
    /// a copy there is a file the scan could not follow: one whose name a
    /// file moved in had taken in a folder read first (the scan's
    /// fallback, "found there as new"). Its delete has no bytes to guard
    /// (the primary store keeps them in its trash, and the copy keeps them
    /// on the device), and waited for, it closed a circle when the two
    /// files traded places across the mounts: the copy waited for the
    /// other file to leave its name on Hearth, that file for the deleted
    /// one to leave its own, and all three were listed `Stuck`
    /// (`props::regression_two_files_trade_places_across_mounts`).
    fn moved_copy_not_sent(&self, rec: &NodeRecord) -> StoreResult<Option<NodeId>> {
        let Some(s) = &rec.synced else {
            return Ok(None);
        };
        if rec.local.is_some() || s.kind != Kind::File {
            return Ok(None);
        }
        let outside = |m: &MountId| {
            self.mounts
                .get(m)
                .is_some_and(|m| matches!(m.kind, MountKind::External | MountKind::Remote))
        };
        for c in self.store.nodes_by_file_id(s.local_file_id)? {
            if c == rec.node {
                continue;
            }
            if let Some(crec) = self.store.node(c)?
                && crec.synced.is_none()
                && crec.mount != rec.mount
                && (outside(&rec.mount) || outside(&crec.mount))
                && !self.mounts.get(&crec.mount).is_some_and(MountRow::has_left)
                // Nor a copy in a folder of another mount inside the
                // departed mount's folder: never sent either (seed 220727,
                // the file of `q` moved there, after the rule above).
                && !self.left_with_a_departed_folder(&crec)?
                && crec
                    .local
                    .as_ref()
                    .is_some_and(|l| l.kind == Kind::File && l.file_id == s.local_file_id)
            {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    /// Whether a folder above this node (on Hearth) will be deleted in one
    /// request: then this node waits for it instead of going alone.
    ///
    /// Not when Hearth has refused that folder's delete for a lock (423:
    /// a lock on the folder or on anything below it, contract 9.7) and
    /// the folder is listed for it. The lock holds the folder, not every
    /// item in it: what the person deleted with the folder then goes on
    /// its own, each behind its own condition, and an item that is
    /// itself locked is refused and listed by its own delete. Left to
    /// wait for the folder, a file the person had deleted stayed on
    /// Hearth for as long as the lock lasted, waiting for an operation
    /// that would not come, and was listed `stuck` (E92, the simulator's
    /// seed 91527; I8, I10). The folder itself is asked for again by its
    /// listing's own retry, in one request, and goes when the lock ends.
    fn under_whole_delete(&self, rec: &NodeRecord) -> StoreResult<bool> {
        let mut cur = rec.remote.as_ref().and_then(|r| r.parent.clone());
        let mut guard = 0;
        while let Some(p) = cur {
            guard += 1;
            if guard > 10_000 {
                return Ok(false);
            }
            let Some(pn) = self.store.node_by_remote(&p)? else {
                return Ok(false);
            };
            if self.deletable_whole(pn)? {
                return Ok(self.problems.get(&pn) != Some(&ProblemKind::Locked));
            }
            let Some(prec) = self.store.node(pn)? else {
                return Ok(false);
            };
            if prec.local.is_some() {
                return Ok(false);
            }
            cur = prec.remote.and_then(|r| r.parent);
        }
        Ok(false)
    }

    // ----- creations (no base) -----

    fn plan_creation(&self, rec: &NodeRecord, mount: &MountRow) -> StoreResult<Decision> {
        match (&rec.local, &rec.remote) {
            (Some(l), None) => {
                if l.kind == Kind::File && l.hash.is_none() {
                    return Ok(Decision::NotReady);
                }
                match l.kind {
                    Kind::Folder => self.mkdir_remote(rec, mount),
                    Kind::File => self.upload_new(rec, mount),
                }
            }
            (None, Some(r)) => match r.kind {
                Kind::Folder => self.mkdir_local(rec),
                Kind::File => self.download_new(rec),
            },
            (Some(l), Some(r)) => {
                // Linked on both sides without a base: after a resync
                // without trusted history (6.8, I12).
                let lp = self.local_place(rec);
                if lp != self.remote_place(rec)? {
                    return self.move_local(rec);
                }
                if l.kind == Kind::Folder {
                    return Ok(self.adopt_new(rec));
                }
                match l.hash {
                    None => Ok(Decision::NotReady),
                    Some(h) if Some(h) == r.hash => Ok(self.adopt_new(rec)),
                    Some(_) => Ok(self.download(rec, None)),
                }
            }
            (None, None) => self.drop_node(rec),
        }
    }

    /// The node of a mount's root: Hearth decides where it sits; it is
    /// never moved, deleted or created on Hearth by sync (5.2).
    fn plan_mount_root(&self, rec: &NodeRecord, mount: &MountRow) -> StoreResult<Decision> {
        if mount.local_path.is_empty() {
            // The sync root itself: present by the root guard (3.11).
            return Ok(match (&rec.remote, &rec.synced) {
                (Some(_), None) if rec.local.is_some() => self.adopt_new(rec),
                _ => Decision::Clean,
            });
        }
        match (&rec.local, &rec.remote, &rec.synced) {
            (_, None, _) => Ok(Decision::Clean),
            (None, Some(r), None) => match r.kind {
                Kind::Folder => self.mkdir_local(rec),
                Kind::File => self.download_new(rec),
            },
            (None, Some(_), Some(_)) => Ok(Decision::Problem(
                ProblemKind::MountRootMissing,
                "the folder of this mount is missing on disk; nothing is changed".into(),
            )),
            (Some(l), Some(r), base) => {
                let here = self.local_place(rec);
                let theirs = self.remote_place(rec)?;
                if here != theirs {
                    // The person moved or renamed the mount's folder on the
                    // device (it is not where the base has it). The move is
                    // never sent: Hearth places a mount (5.2, 403
                    // `mount_root`), and the engine never sends a move,
                    // delete or retype of a mount's folder. Nor is the
                    // folder moved back: it stays where the person put it,
                    // listed with Hearth's place, and what is in it syncs by
                    // identity through it, as R10 has it for a name this
                    // device cannot hold (the lead's ruling, 2026-12-02).
                    // Moved into another mount's folder it is still its own
                    // mount's. Put back at Hearth's place, it plans as
                    // there, and the listing ends. A folder the person left
                    // where the base has it follows Hearth's move.
                    let moved_here = base.is_some() && here != view::base_place(rec);
                    if !moved_here {
                        return self.move_local(rec);
                    }
                    let shown = mount.local_path.join("/");
                    self.notes.borrow_mut().insert(
                        rec.node,
                        (
                            ProblemKind::Refused,
                            format!(
                                "mount_root, other_name:{shown:?}: Hearth keeps this mount's \
                                 folder at {shown:?}; it stays where it was moved on this \
                                 device"
                            ),
                        ),
                    );
                }
                // A file at a mount's root (a share of one file) with no
                // base is adopted only on two known, equal hashes (R27's
                // second rule): two unknown hashes are no proof both sides
                // hold the same bytes. Not hashed here yet: decided once
                // it is. Hashed here, unknown or different on Hearth: the
                // download compares through the swap, and a different
                // local file is kept as a conflict copy (I2).
                match base {
                    None if l.kind == Kind::Folder => Ok(self.adopt_new(rec)),
                    None if l.hash.is_none() => Ok(Decision::NotReady),
                    None if l.hash == r.hash => Ok(self.adopt_new(rec)),
                    None => Ok(self.download(rec, None)),
                    Some(s) if s.kind == Kind::File => self.plan_file(rec, s, mount),
                    Some(_) => Ok(Decision::Clean),
                }
            }
        }
    }

    // ----- steps with their checks -----

    /// A download of Hearth's content: read on the etag the feed announced
    /// (sync-api.md 7: `If-Match` on every read), to the node's present
    /// local place or, for a new local file, to `place`.
    // A method, as the planner's other step builders are.
    #[allow(clippy::unused_self)]
    fn download(&self, rec: &NodeRecord, place: Option<&Place>) -> Decision {
        let Some(r) = &rec.remote else {
            return Decision::Wait(None);
        };
        let Some(etag) = r.etag.clone() else {
            // A file always has an etag (1.7); never read without one.
            return Decision::Problem(ProblemKind::Refused, "Hearth gave this file no etag".into());
        };
        let mut op = PlannedOp::new(OpKind::Download)
            .cond(Condition::IfMatch(etag))
            .expect(r.hash);
        if let Some(p) = place {
            op = op.to(p);
        }
        Decision::Op(op)
    }

    fn download_new(&self, rec: &NodeRecord) -> StoreResult<Decision> {
        let Some(place) = self.remote_place(rec)? else {
            return Ok(Decision::Wait(None));
        };
        match self.check_local_target(rec, &place)? {
            Target::Free => Ok(self.download(rec, Some(&place))),
            Target::Wait(t) => Ok(Decision::Wait(t)),
            Target::Instead(d) => Ok(d),
        }
    }

    fn mkdir_local(&self, rec: &NodeRecord) -> StoreResult<Decision> {
        let Some(place) = self.remote_place(rec)? else {
            return Ok(Decision::Wait(None));
        };
        match self.check_local_target(rec, &place)? {
            Target::Free => Ok(Decision::Op(PlannedOp::new(OpKind::MkdirLocal).to(&place))),
            Target::Wait(t) => Ok(Decision::Wait(t)),
            Target::Instead(d) => Ok(d),
        }
    }

    fn move_local(&self, rec: &NodeRecord) -> StoreResult<Decision> {
        let Some(place) = self.remote_place(rec)? else {
            return Ok(Decision::Wait(None));
        };
        if self.local_cycle(rec.node, place.parent)? {
            // The folder it should go into is, on disk, inside it: what
            // holds that folder inside it moves out first, the folder on
            // the way down that Hearth places out of it
            // (`child_on_the_way`). It may itself be waiting, through others, for a name
            // this node holds (E82: a child further up the way moving out
            // was not followed, and the circle was not seen).
            let Some(inside) = self.child_on_the_way(rec.node, place.parent)? else {
                return Ok(Decision::Wait(None));
            };
            // Unless this node is the one to step aside, it waits for any
            // operation to end, not for that folder alone: what lets it
            // go may be another folder further up moving away (the
            // folder it should enter may be where it is for good, with
            // the folders around it changing instead).
            // When the waits lead to an item that is listed (it cannot
            // move: held open, say), this one waits for that item and is
            // inside its listing (E10), not a fault of the engine's
            // reasoning (the twelfth review's F5).
            return Ok(
                match self.wait_or_break_cycle(rec, inside, Blocked::Inside)? {
                    Target::Instead(d) => d,
                    Target::Free | Target::Wait(_) => {
                        self.wait_on_the_way_into(rec.node, inside, place.parent)?
                    }
                },
            );
        }
        match self.check_local_target(rec, &place)? {
            Target::Free => Ok(Decision::Op(PlannedOp::new(OpKind::MoveLocal).to(&place))),
            Target::Wait(t) => Ok(Decision::Wait(t)),
            Target::Instead(d) => Ok(d),
        }
    }

    fn upload_new(&self, rec: &NodeRecord, mount: &MountRow) -> StoreResult<Decision> {
        let Some((place, top)) = self.place_onto_hearth(rec)? else {
            return Ok(Decision::Clean);
        };
        if !mount.perms.allows(Perms::CREATE) {
            if let Some(d) = self.pairs_in_read_only(rec, &place)? {
                return Ok(d);
            }
            return Ok(Decision::Problem(
                ProblemKind::ReadOnly,
                if rec.synced.is_some() {
                    "read_only_edit: edited here and deleted on Hearth, in a read-only folder"
                        .into()
                } else {
                    READ_ONLY_CREATE.into()
                },
            ));
        }
        match self.check_remote_target(rec, &place)? {
            Target::Free => {}
            Target::Wait(t) => {
                let wait = Decision::Wait(t);
                return Ok(match top {
                    Some(top) => Self::wait_at(rec, top, wait),
                    None => wait,
                });
            }
            // The item cannot be made on Hearth (its name refused, held,
            // and so on) and is listed. Where its entry is gone (Hearth
            // deleted it, the device changed it: a new item, 3.5 row B),
            // the base of that entry goes first: it is no longer what both
            // sides hold, and kept it stood in the synced tree for good,
            // a file neither side has (the simulator's seed 21612). The
            // item is then planned as the new item it is, and listed so.
            Target::Instead(Decision::Problem(..))
                if rec.remote.is_none() && rec.synced.is_some() =>
            {
                return Ok(Decision::Record(vec![
                    Write::DelSynced(rec.node),
                    Write::MarkDirty(rec.node),
                ]));
            }
            Target::Instead(d) => return Ok(d),
        }
        let hash = rec.local.as_ref().and_then(|l| l.hash);
        Ok(Decision::Op(
            PlannedOp::new(OpKind::UploadNew)
                .cond(Condition::IfNoneMatch)
                .to(&place)
                .expect(hash),
        ))
    }

    /// A creation of the device's in a folder it may not add to, at a name
    /// where Hearth has an entry of its own with no base here (both made
    /// it, or the two met again after a restore or a share's return, R5):
    /// the two are paired before the creation is listed (3.5, creations),
    /// as anywhere else. Equal, they are one item; different, the device's
    /// steps aside as a conflict copy, which is then listed
    /// `read_only_create` where it is, and Hearth's comes down at the name.
    /// Listed at once instead, the device's item held the name, and
    /// Hearth's entry, waiting for it, was never downloaded nor listed
    /// (E66). Only for Hearth's entry of exactly this name (another
    /// spelling is E40's). None: no such pairing; the creation is listed.
    fn pairs_in_read_only(&self, rec: &NodeRecord, place: &Place) -> StoreResult<Option<Decision>> {
        if rec.synced.is_some() || rec.remote.is_some() {
            return Ok(None);
        }
        // Only Hearth's entry of exactly this name: another spelling of it
        // in a read-only folder is E40's, where the device's item is never
        // touched.
        let Some(pr) = place
            .parent
            .map(|p| self.store.node(p))
            .transpose()?
            .flatten()
            .and_then(|r| r.remote)
        else {
            return Ok(None);
        };
        // The device's own spelling, before NFC: the Ångström sign is
        // another spelling of Hearth's composed name (E40).
        let Some(mine) = rec.local.as_ref().and_then(|l| l.name.as_str()) else {
            return Ok(None);
        };
        let mut exact = false;
        for o in self.store.remote_children(&pr.id)? {
            exact |= self.store.node(o)?.is_some_and(|r| {
                r.local.is_none() && r.synced.is_none() && r.remote.is_some_and(|x| x.name == mine)
            });
        }
        if !exact {
            return Ok(None);
        }
        Ok(match self.check_remote_target(rec, place)? {
            Target::Instead(d @ (Decision::Op(_) | Decision::Record(_) | Decision::NotReady)) => {
                Some(d)
            }
            _ => None,
        })
    }

    /// Whether `holder`, a creation of the device's listed
    /// `read_only_create`, holds a listing that no longer says what its
    /// own decision would be: Hearth has since made an entry of exactly
    /// its name, with which it is paired before it is listed
    /// (`pairs_in_read_only`). Its listing was right when it was decided,
    /// and nothing in its own rows changes when the entry arrives, so the
    /// entry, finding it, has it planned again (as E48's folder wakes the
    /// file parked on it).
    ///
    /// This cannot repeat without a new change: it holds only while the
    /// holder is not already to be planned (else the entry, planned before
    /// it in every pass, would ask again for ever), and only when the
    /// holder's decision would now be the pairing's step or record, after
    /// which it is no longer the listed holder of the name. A holder in
    /// flight pairs as "wait" (`pair`), one not hashed never comes this
    /// far (`check_local_target`), and one whose decision would be its
    /// listing again is left as it is.
    fn stale_read_only_holder(&self, holder: &NodeRecord) -> StoreResult<bool> {
        if self.problems.get(&holder.node) != Some(&ProblemKind::ReadOnly)
            || self.is_dirty(holder.node)?
        {
            return Ok(false);
        }
        let Some((place, _)) = self.place_onto_hearth(holder)? else {
            return Ok(false);
        };
        Ok(self.pairs_in_read_only(holder, &place)?.is_some())
    }

    /// Whether `n` is marked dirty: a pass will plan it without anything
    /// more happening. Asked of the store's dirty set from just below
    /// `n`, the one indexed read the store offers for it.
    fn is_dirty(&self, n: NodeId) -> StoreResult<bool> {
        let below = n.0.checked_sub(1).map(NodeId);
        Ok(self.store.dirty(below, 1)?.first() == Some(&n))
    }

    /// Whether what is recorded of `n` is of before a change: it is dirty,
    /// and was not planned since the engine last did other work. Dirty again
    /// after that, it was only woken by another item's listing: two items
    /// that wait for each other were dirty in every pass, and each waited for
    /// the other's decision for ever (`known_share_leaving`, case 122, with
    /// `is_dirty` alone).
    fn to_be_decided_again(&self, n: NodeId) -> StoreResult<bool> {
        Ok(!self.decided_again.contains(&n) && self.is_dirty(n)?)
    }

    fn mkdir_remote(&self, rec: &NodeRecord, mount: &MountRow) -> StoreResult<Decision> {
        let Some((place, top)) = self.place_onto_hearth(rec)? else {
            return Ok(Decision::Clean);
        };
        // Contract (q), 6.6 rule 10: a folder Hearth refused for the
        // person's encryption policy is sent again only at the home mount's
        // `policy` item or after its listing (which take the listing away
        // to let it go), never on a start, a rescan or a rename at the top
        // of home, which the policy refuses alike. Moved below the top, it
        // is no longer what the policy covers, and goes. The listing stays
        // as it is (Hearth's words), unless the folder now bears a name
        // Hearth refuses: that refusal wins, and is what is listed
        // (`check_remote_target`; the lead's ruling on seed 23595, renamed
        // to `.htaccess` after its making was refused for the policy).
        //
        // Nor does it stay when a mount has since come to that place: the
        // folder is then the person's own at a mount's place, which is
        // what keeps it from syncing now and what is listed
        // (`check_remote_target`, the rulings on E49 and E62). Left
        // listed for the policy, it said a reason that was no longer the
        // true one (E94, the simulator's seed 90133; I10).
        if self.problems.get(&rec.node) == Some(&ProblemKind::E2eeRequired)
            && place.parent == Some(self.root)
            && rec
                .local
                .as_ref()
                .is_none_or(|l| remote_refusal(&l.name, self.name_bytes_max).is_none())
            && !self.at_a_pending_mount_place(&place)?
        {
            return Ok(Decision::NotReady);
        }
        if !mount.perms.allows(Perms::CREATE) {
            if let Some(d) = self.pairs_in_read_only(rec, &place)? {
                return Ok(d);
            }
            return Ok(Decision::Problem(
                ProblemKind::ReadOnly,
                READ_ONLY_CREATE.into(),
            ));
        }
        match self.check_remote_target(rec, &place)? {
            Target::Free => Ok(Decision::Op(
                PlannedOp::new(OpKind::MkdirRemote)
                    .cond(Condition::IfNoneMatch)
                    .to(&place),
            )),
            Target::Wait(t) => {
                let wait = Decision::Wait(t);
                Ok(match top {
                    Some(top) => Self::wait_at(rec, top, wait),
                    None => wait,
                })
            }
            Target::Instead(d) => Ok(d),
        }
    }

    fn move_remote(&self, rec: &NodeRecord, mount: &MountRow) -> StoreResult<Decision> {
        let Some(place) = self.local_place(rec) else {
            return Ok(Decision::Clean);
        };
        let Some(r) = &rec.remote else {
            return Ok(Decision::Clean);
        };
        if !mount.perms.allows(Perms::DELETE | Perms::CREATE)
            || self.refused_moves.contains(&rec.node)
        {
            return self.undo_move(rec);
        }
        // A move that would put a folder into itself on Hearth now. If a
        // folder between the two moved on Hearth too, the two moves meet:
        // Hearth's place wins (C, the cycle case). If not, the folder that
        // holds the target inside this one on Hearth is itself waiting to
        // move out, by a move the person made on the device that will be
        // sent: this one waits for that one; with no such folder, Hearth's
        // place wins as well (`remote_cycle`).
        match self.remote_cycle(rec.node, place.parent)? {
            RemoteCycle::None => {}
            RemoteCycle::MovedOnHearth => return self.move_local(rec),
            RemoteCycle::WaitsFor(n) => {
                // It waits for any operation to end, not for that folder
                // alone: whether that folder's move will be sent rests on
                // folders further down on Hearth, whose moves change
                // nothing of its own rows. Woken by it alone, this node
                // kept waiting for a move that had since become one to
                // undo, and was listed `Stuck` (the three-by-three search,
                // seed 915400: `p`'s move was sent until `q`'s, carried
                // out, put `b`, moved on Hearth, on its way). Unless the
                // waits lead to a listed item: then it waits inside that
                // listing, as in `move_local`.
                return Ok(
                    match self.wait_or_break_remote_cycle(rec, n, Blocked::Inside)? {
                        Target::Instead(d) => d,
                        Target::Free | Target::Wait(_) => {
                            self.wait_on_the_way(rec.node, &[Some(n)])?
                        }
                    },
                );
            }
        }
        match self.check_remote_target(rec, &place)? {
            Target::Free => {}
            Target::Wait(t) => return Ok(Decision::Wait(t)),
            Target::Instead(d) => return Ok(d),
        }
        let cond = match r.kind {
            Kind::Folder => Condition::IfSeq(r.seq),
            Kind::File => match file_condition(r) {
                Some(c) => c,
                None => return Ok(Decision::Wait(None)),
            },
        };
        Ok(Decision::Op(
            PlannedOp::new(OpKind::MoveRemote).cond(cond).to(&place),
        ))
    }

    /// A local move the mount's rights refuse is undone on the device: the
    /// item goes back to where Hearth has it (R18). Only if it cannot go
    /// back (its old name is held by an item that stays, or the device
    /// cannot hold the name) does it stay where the person put it, listed
    /// `read_only_move`, or with Hearth's own code and words where the
    /// refusal had them (`Planner::refused_words`), with nothing sent.
    fn undo_move(&self, rec: &NodeRecord) -> StoreResult<Decision> {
        // The lead's ruling of 2026-12-05 on R18 (the sixth review, N6): an
        // undo never moves a person's new item aside. Its old name held by
        // an item the person made there, the moved item stays where they
        // put it, listed, and is planned again when that item changes.
        // A refusal with a code of its own (a folder Hearth keeps) is
        // listed with Hearth's words; one for rights as the folder's.
        let words = self.refused_words.get(&rec.node);
        if let Some(holder) = self.persons_new_item_at_old_place(rec)? {
            self.blockers.borrow_mut().insert(rec.node, holder);
            return Ok(match words {
                Some(w) => Decision::Problem(
                    ProblemKind::Refused,
                    format!("{w} (the item cannot go back: an item of yours holds its old name)"),
                ),
                None => Decision::Problem(
                    ProblemKind::ReadOnly,
                    "read_only_move: Hearth refuses this move, and the item cannot go back: \
                     an item of yours holds its old name"
                        .into(),
                ),
            });
        }
        Ok(match (self.move_local(rec)?, words) {
            (Decision::Problem(_, why), Some(w)) => Decision::Problem(
                ProblemKind::Refused,
                format!("{w} (the item cannot go back: {why})"),
            ),
            (Decision::Problem(_, why), None) => Decision::Problem(
                ProblemKind::ReadOnly,
                format!(
                    "read_only_move: the folder is read-only and the item cannot go back ({why})"
                ),
            ),
            (other, _) => other,
        })
    }

    /// The item of the person's own (on the device only, never synced)
    /// that holds, on the disk, the place Hearth has `rec` at: where an
    /// undo of `rec`'s refused move would put it back (R18).
    fn persons_new_item_at_old_place(&self, rec: &NodeRecord) -> StoreResult<Option<NodeId>> {
        let Some(place) = self.remote_place(rec)? else {
            return Ok(None);
        };
        let parent = place.parent.unwrap_or(self.root);
        let key = key_of_str(&place.name, &self.cfg.volume);
        let Some(o) = self.store.local_child_by_key(parent, &key)? else {
            return Ok(None);
        };
        if o == rec.node {
            return Ok(None);
        }
        Ok(self
            .store
            .node(o)?
            .filter(|r| r.remote.is_none() && r.synced.is_none() && r.local.is_some())
            .map(|_| o))
    }

    /// Checks a place on disk for a node to be put at: the folder is on
    /// disk, the device can hold the name, and the name is free or its
    /// holder will leave.
    // A place on the disk's preconditions (3.5 and the rulings), checked in
    // the plan's order.
    #[allow(clippy::too_many_lines)]
    fn check_local_target(&self, rec: &NodeRecord, place: &Place) -> StoreResult<Target> {
        let Some(parent) = place.parent else {
            return Ok(Target::Free);
        };
        let Some(prec) = self.store.node(parent)? else {
            return Ok(Target::Wait(None));
        };
        match &prec.local {
            Some(pl) if pl.kind == Kind::Folder => {}
            // The folder is not on disk yet: its own step brings it (unless
            // it waits, through others, for this node).
            _ => return self.wait_or_break_cycle(rec, parent, Blocked::NoFolder),
        }
        if let Some(why) = hold_refusal(&place.name, &self.cfg.volume, parent == self.root) {
            return Ok(Target::Instead(Decision::Problem(
                ProblemKind::NameNotHoldable,
                hold_reason(why).into(),
            )));
        }
        let key = key_of_str(&place.name, &self.cfg.volume);
        let Some(o) = self.store.local_child_by_key(parent, &key)? else {
            // An ignored item holds the name (R42: "ignored or not"): it is
            // never moved or held to make room, so this one is the clash,
            // and looks again when the folder's ignored names change.
            if let Some(name) = self.ignored_holder(parent, &key) {
                return Ok(self.clash(
                    rec.node,
                    parent,
                    format!("the name is held on this device by {name:?}, which is not synced"),
                ));
            }
            // Free on disk; but another entry whose name is this name here
            // may be on its way to it. It goes first.
            return Ok(match self.claim(parent, key, rec.node) {
                None => Target::Free,
                Some(first) => Target::Wait(Some(first)),
            });
        };
        if o == rec.node {
            // The node itself: a case-only or normalisation-only rename.
            return Ok(Target::Free);
        }
        let Some(orec) = self.store.node(o)? else {
            return Ok(Target::Wait(Some(o)));
        };
        let o_local_only = orec.remote.is_none() && orec.synced.is_none();
        let me_remote_only = rec.local.is_none() && rec.synced.is_none();
        let o_name = self.local_place(&orec).map(|p| p.name);
        // A mount's folder, to be moved to the place Hearth moved the
        // mount to, where an item of the person's own stands: that item
        // decides (`check_remote_target`: an empty folder is removed for
        // the mount's, anything else is listed `mount_place_taken`), and
        // the mount's folder waits for it, unlisted, under that one
        // listing (the held-folder rule). Taken for a plain clash of
        // names, the two were listed `name_clash` and `refused`.
        if orec.remote.is_none()
            && rec.local.is_some()
            && self.mounts.values().any(|m| m.root_node == rec.node)
        {
            // R42 with R10: kept under its name on this device, the
            // mount's folder is listed there with Hearth's place while it
            // waits; the listing goes when it moves to its place.
            if let Some(m) = self.mounts.values().find(|m| m.root_node == rec.node) {
                let shown = m.local_path.join("/");
                self.notes.borrow_mut().insert(
                    rec.node,
                    (
                        ProblemKind::Refused,
                        format!(
                            "mount_root, other_name:{shown:?}: Hearth keeps this mount's \
                             folder at {shown:?}, where an item of yours stands; it stays \
                             here until that place is free"
                        ),
                    ),
                );
            }
            return Ok(Target::Wait(Some(o)));
        }
        // Before any pairing: a folder shut out of sync is never made one
        // with something on Hearth, whatever is in it.
        if self.unselected.contains(&o) {
            // A folder shut out of sync (a mount that left, R6) holds the
            // name: this one is the name clash and waits.
            return Ok(self.clash(
                rec.node,
                o,
                "the name is held on this device by a folder that is not synced".into(),
            ));
        }
        if o_local_only && me_remote_only {
            // The holder is a file with no hash. A pass runs only when no
            // file waits to be read, so it is one the disk will not let
            // the engine read, listed for it (`denied`, `in_use`, still
            // being written; E22): whether the two are one item cannot be
            // told, and the holder can neither be adopted nor step aside.
            // This entry is the clash, listed, and looks again when the
            // holder is read or goes. Paired instead, it answered "not
            // ready" for a hash that is the holder's to bring and marks
            // only the holder dirty: it was unlisted meanwhile, and never
            // planned again once the holder was read and had stepped
            // aside (seed 20925: Hearth's file was never downloaded).
            if orec
                .local
                .as_ref()
                .is_some_and(|l| l.kind == Kind::File && l.hash.is_none())
            {
                return Ok(self.clash(
                    rec.node,
                    o,
                    format!(
                        "the name is held on this device by {:?}, which cannot be read",
                        o_name.unwrap_or_default()
                    ),
                ));
            }
            // Equal only under this volume's rules, and not one item: two
            // names on Hearth, one here (R42, E41). Hearth's entry stays as
            // it is, listed; the device's goes up under its own name.
            if o_name.as_deref() != Some(place.name.as_str())
                && !same_item_by_volume_rules(&orec, rec)
            {
                return Ok(self.clash(
                    rec.node,
                    o,
                    format!(
                        "name clash on this device with {:?}",
                        o_name.unwrap_or_default()
                    ),
                ));
            }
            // Another spelling of Hearth's name in a folder the device may
            // not add to (E40): no conflict copy, which could never go up,
            // and the person's file is never touched.
            if let Some(m) = self.mounts.get(&rec.mount)
                && other_spelling_in_read_only(&orec, rec, &place.name, m)
            {
                if comes_down_beside(&orec, rec, &place.name, m, &self.cfg.volume) {
                    return Ok(Target::Free);
                }
                return Ok(self.clash(
                    rec.node,
                    o,
                    format!(
                        "name_clash: the device holds this name as {:?}, its own file, \
                         in a read-only folder",
                        orec.local.as_ref().map_or_default(|l| l.name.display())
                    ),
                ));
            }
            // The holder decided before this entry arrived: a creation
            // in a folder the device may not add to, listed
            // `read_only_create`, which nothing of its own plans again.
            // It decides again first, now paired with this entry
            // (`pairs_in_read_only`, E66; seed 21177: it held the name for
            // good, and this entry, waiting for it to step aside, was
            // never downloaded nor listed).
            if self.stale_read_only_holder(&orec)? {
                return Ok(Target::Instead(Decision::Record(vec![Write::MarkDirty(o)])));
            }
            return Ok(Target::Instead(self.pair(&orec, rec, rec.node)?));
        }
        // A folder that stayed on the device only because Hearth deleted it
        // while it held what sync does not take: ignored files (3.14,
        // listed `kept_for_ignored`) or an item that cannot sync (R44,
        // listed `holds_listed`, E72); and a folder of that name arriving
        // on Hearth, made there or moved there (R44, the lead's rulings of
        // 2026-11-30 and 2026-12-03): the kept folder is that folder from
        // now on (3.5, creations: two folders become one). Without this the
        // folder and everything in it would wait for a name that the kept
        // folder never gives up. What the kept folder holds follows the
        // creation rows; ignored items are never touched.
        let moved_here = rec.synced.is_some()
            && rec.local.is_some()
            && view::base_place(rec).as_ref() != Some(place);
        // Not one that is still inside the kept folder: that folder gives its
        // name over (`gives_its_name_over`), and the join would wait for what
        // has a base in it, this one or the folder around it (E137).
        let inside_it = match &rec.local {
            Some(l) => self.local_cycle(o, l.parent)?,
            None => false,
        };
        if (me_remote_only || moved_here)
            && !inside_it
            && orec.remote.is_none()
            && matches!(
                self.problems.get(&o),
                Some(ProblemKind::KeptForIgnored | ProblemKind::HoldsListed)
            )
            && orec.local.as_ref().is_some_and(|l| l.kind == Kind::Folder)
            && rec.remote.as_ref().is_some_and(|r| r.kind == Kind::Folder)
            && o_name.as_deref() == Some(place.name.as_str())
        {
            if self.busy(o) {
                return Ok(Target::Wait(Some(o)));
            }
            // An item with a base still in the kept folder leaves by its own
            // rows first. One that cannot sync never leaves. Edited since
            // its base (its content known and another), Hearth's delete of
            // it lost to the edit (row B): it lets go of its base and is
            // the person's creation in the joined folder, going up once it
            // can be read. Left as synced (or not known), Hearth's delete of
            // it stands and the kept folder is no folder to join: Hearth's
            // folder is the name clash it was before R44's join was widened
            // (E72), listed, never waiting unlisted on that item. A base is
            // never rewritten here: it says what both sides held.
            let mut w = Vec::new();
            let mut joinable = true;
            for c in self.store.synced_children(o)? {
                if !self.held_by_device(c)? {
                    return Ok(Target::Wait(Some(c)));
                }
                let edited = self.store.node(c)?.is_some_and(|r| {
                    matches!(
                        (r.local.as_ref().and_then(|l| l.hash), r.synced.as_ref().and_then(|s| s.hash)),
                        (Some(now), Some(then)) if now != then
                    )
                });
                if !edited {
                    joinable = false;
                    break;
                }
                w.push(Write::DelSynced(c));
                w.push(Write::MarkDirty(c));
            }
            if joinable {
                w.push(Write::DelSynced(o));
                if moved_here {
                    // The folder Hearth moved here still stands at its old
                    // place on the device: that folder passes to a node of its
                    // own with the base, read as deleted on Hearth, so what is
                    // in it moves into the kept folder by the ordinary rows
                    // and it goes once empty. Nothing of it is made on Hearth.
                    w.extend(self.leave_old_place(rec)?);
                }
                w.extend(self.merge(&orec, rec)?);
                return Ok(Target::Instead(Decision::Record(w)));
            }
        }
        // E38 (the lead's ruling, E10's family): Hearth turned a folder the
        // device holds into a file (a delete and a new entry), and the
        // folder stays here because something below it stays (3.5, F: it
        // is made again on Hearth). The folder keeps the name, with what
        // it holds; this file, new on Hearth, steps aside there under a
        // conflict copy's name by a rename of its own entry (R11) and
        // syncs as an ordinary file. The folder waits for that rename
        // (`check_remote_target`). Without it each waited for the other,
        // listed `Stuck`.
        if me_remote_only
            && rec.remote.as_ref().is_some_and(|r| r.kind == Kind::File)
            && orec.remote.is_none()
            && orec.synced.is_some()
            && orec.local.as_ref().is_some_and(|l| l.kind == Kind::Folder)
            && !self.cannot_sync(o, rec.node)
            && o_name.as_deref() == Some(place.name.as_str())
            && self.local_child_survives(o)? == Some(true)
        {
            return Ok(Target::Instead(self.aside_on_hearth(rec, o)));
        }
        // R51, the other half: this entry of Hearth's is not in the base,
        // and the person moved a synced node onto exactly its name here.
        // A file meeting a folder steps aside on Hearth by a rename of its
        // own entry (R11); otherwise the moved node steps aside by its own
        // decision (`check_remote_target`) and this one waits for it. A
        // moved node that is itself listed decides nothing; this one is
        // then the clash below, listed with it.
        if me_remote_only
            && orec.synced.is_some()
            && !self.cannot_sync(o, rec.node)
            && o_name.as_deref() == Some(place.name.as_str())
            && view::base_place(&orec).as_ref() != Some(place)
        {
            let o_folder = orec.local.as_ref().is_some_and(|l| l.kind == Kind::Folder);
            if o_folder && rec.remote.as_ref().is_some_and(|r| r.kind == Kind::File) {
                return Ok(Target::Instead(self.aside_on_hearth(rec, o)));
            }
            return Ok(Target::Wait(Some(o)));
        }
        // The lead's ruling of 2026-12-15 (the simulator's seeds 90343 and
        // 91805; plan 3.5, creations, "file and folder"; R11): the person
        // put a folder in place of a synced file, and Hearth's file stays
        // (it was edited there, row E, so it comes back to the device).
        // A retype is a delete and a creation at the same name, and for a
        // file and a folder at one name the folder keeps it: this file
        // steps aside on Hearth under a conflict copy's name, by a rename
        // of its own entry with its condition, so Hearth's edit is kept
        // whole under that name, and then comes down there. The folder
        // waits for that rename (`check_remote_target`). Before, the
        // folder was renamed on the device to a conflict copy's name and
        // Hearth's file took the name.
        // Only where the mount allows the rename: where it does not, the
        // ruling on seed 21452 stands (the file keeps its name, and the
        // folder steps aside on the device).
        if self.folder_put_in_place_of_hearths_file(&orec, rec)
            && !self.cannot_sync(o, rec.node)
            && o_name.as_deref() == Some(place.name.as_str())
        {
            return Ok(Target::Instead(self.aside_on_hearth(rec, o)));
        }
        if self.cannot_sync(o, rec.node) {
            // Its holder cannot move (it is listed): this one cannot either.
            return Ok(self.clash(
                rec.node,
                o,
                format!(
                    "the name is held on this device by {:?}, which cannot sync",
                    o_name.unwrap_or_default()
                ),
            ));
        }
        if o_name.as_deref() == Some(place.name.as_str())
            && self.mounts.values().any(|m| m.root_node == o)
            && self.local_place(&orec) == self.remote_place(&orec)?
        {
            // A mount's root at its place holds exactly this name, which
            // Hearth gave a home entry too (data from before contract (o)).
            // Sync never moves a mount's root (5.2), so waiting for it is
            // waiting for ever (E50: listed `Stuck`, and never woken when
            // Hearth then moved the mount off the name). This one is the
            // clash, listed, and looks again when the root changes: a new
            // path for the mount marks it.
            return Ok(self.clash(
                rec.node,
                o,
                format!(
                    "the name is held on this device by the shared folder {:?}",
                    o_name.unwrap_or_default()
                ),
            ));
        }
        if o_name.as_deref() == Some(place.name.as_str())
            && self.mounts.values().any(|m| m.root_node == rec.node)
            && self.local_place(&orec) == self.remote_place(&orec)?
        {
            // E50's other half: a mount's root whose place an item of
            // another mount holds, exactly, where Hearth has it too. That
            // item has nowhere to go, and a mount's root never steps aside
            // (5.2): waiting for it is waiting for ever, listed `Stuck` as
            // a fault. The mount is the clash, listed, and looks again when
            // the holder changes or goes. Contract (o) section 4 never
            // places a mount at a name a home entry holds, so this is met
            // only with data from before (o), until Hearth moves the mount
            // off the name at its start, or while the device's picture of
            // the holder is behind Hearth's (review 2026-12-04, finding 3).
            return Ok(self.clash(
                rec.node,
                o,
                format!(
                    "the name is held on this device by {:?}, which Hearth keeps there",
                    o_name.unwrap_or_default()
                ),
            ));
        }
        if o_name.as_deref() == Some(place.name.as_str())
            && rec.local.is_none()
            && rec.synced.is_some()
            && self.local_place(&orec) == self.remote_place(&orec)?
        {
            // An item the person deleted here that comes back under the
            // name it had (`place_with_no_place_here`: Hearth's name is
            // one this volume cannot hold), where another item now holds
            // that name, exactly, and Hearth has that one there too. The
            // holder has nowhere to go, so waiting for it was waiting for
            // ever, listed `Stuck` as a fault (the fourth review, must fix
            // 3). It is a name another item holds (R42): listed
            // `name_clash`, and planned again when the holder changes or
            // goes. Nothing is lost: the entry stays on Hearth.
            return Ok(self.clash(
                rec.node,
                o,
                format!(
                    "the name it had here is held by {:?}, which Hearth keeps there",
                    o_name.unwrap_or_default()
                ),
            ));
        }
        if o_name.as_deref() == Some(place.name.as_str()) {
            // E48's twin (the simulator's seed 20556): the holder may
            // have decided while this node was leaving Hearth's name (a
            // folder the person removed, and made a file at its name),
            // and waits for it to go. Since then something below the
            // folder stayed (Hearth's edit of a file in it), so the
            // folder stays, comes back to the device and wants the name
            // the holder has. Nothing in the holder's own rows changed
            // to wake it, and each waited for the other for good, listed
            // `Stuck` and then `name_clash` each for the other. The
            // holder decides again first: it finds this node staying
            // and steps aside (E38). This fires only while the holder
            // is parked on this node; once woken it is dirty, so it
            // cannot repeat without a new change.
            if self.store.waiters_on(rec.node)?.contains(&o) {
                return Ok(Target::Instead(Decision::Record(vec![Write::MarkDirty(o)])));
            }
            // The holder has exactly this name: it leaves, steps aside or
            // pairs by its own decision; unless the two (or more) wait for
            // each other's places (Hearth swapped them).
            return self.wait_or_break_cycle(rec, o, Blocked::Name);
        }
        // One name on this device, two on Hearth (case or normalisation).
        let o_stays = o_local_only || self.local_place(&orec) == self.remote_place(&orec)?;
        if o_stays {
            return Ok(self.clash(
                rec.node,
                o,
                format!(
                    "name clash on this device with {:?}",
                    o_name.unwrap_or_default()
                ),
            ));
        }
        self.wait_or_break_cycle(rec, o, Blocked::Name)
    }

    /// What a node waits for before it can take its place on disk (Hearth's
    /// place), and why: the folder there holds, on disk, the node itself
    /// (so it must move out first); the folder is not on disk yet; or
    /// another node holds the name there. None when it does not want a new
    /// place on disk.
    fn local_blocker(&self, n: NodeId) -> StoreResult<Option<(NodeId, Blocked)>> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(None);
        };
        let Some(rp) = self.remote_place(&rec)? else {
            return Ok(None);
        };
        if self.local_place(&rec).as_ref() == Some(&rp) {
            return Ok(None);
        }
        let Some(parent) = rp.parent else {
            return Ok(None);
        };
        // The wait `move_local` itself answers for such a node. Another
        // member's pass follows the circle through it only by this step;
        // when that member is the one to step aside, nothing else breaks
        // the circle (finding 41, `faults::finding_41_...`).
        if rec.local.is_some() && self.local_cycle(n, Some(parent))? {
            // What must leave it is its child on the way down to that
            // folder (E82), not the folder itself where it is deeper.
            return Ok(self
                .child_on_the_way(n, Some(parent))?
                .map(|c| (c, Blocked::Inside)));
        }
        let on_disk = self
            .store
            .node(parent)?
            .is_some_and(|p| p.local.is_some_and(|l| l.kind == Kind::Folder));
        if !on_disk {
            return Ok(Some((parent, Blocked::NoFolder)));
        }
        let key = key_of_str(&rp.name, &self.cfg.volume);
        Ok(self
            .store
            .local_child_by_key(parent, &key)?
            .filter(|o| *o != n)
            .map(|o| (o, Blocked::Name)))
    }

    /// The first listed node on the way of waits from `start` (itself
    /// included), or the first that already waits inside a listing,
    /// each step given by `blocker_on_either_side`; or none. The walk ends at `me` or another node seen
    /// before (a circle), at its end, or after 64 steps, as the circle
    /// walks do.
    fn listed_on_the_way(&self, me: NodeId, start: NodeId) -> StoreResult<Option<NodeId>> {
        let mut way = Vec::new();
        let mut cur = start;
        for _ in 0..64 {
            // Back at the waiting node: a circle, not a listing it is
            // behind (a node waiting for itself woke itself at every pass).
            if cur == me {
                break;
            }
            // A listed node, or one already waiting inside a listing (its
            // own wait leads there: the thirteenth review's search, seed
            // 242155, where the way passed a folder that waited behind its
            // listed folder of a name Hearth refuses).
            if self.problems.contains_key(&cur) || self.waits_inside_a_listing(cur)? {
                return Ok(Some(cur));
            }
            if way.contains(&cur) {
                break;
            }
            way.push(cur);
            match self.blocker_on_either_side(cur)? {
                Some((next, _)) => cur = next,
                None => break,
            }
        }
        Ok(None)
    }

    /// The wait of `me`, which waits for something on a way of waits to
    /// clear, from the first of `starts` that has one (for a folder that
    /// should go into one inside it: the folder that should leave it, and
    /// the folder it should enter, whose own way out may be what is held;
    /// the thirteenth review's search, seed 891381): for the listed item at its end
    /// (`listed_on_the_way`), inside that listing (E10); else for any
    /// operation to end. A way that changes elsewhere while the item stays
    /// listed (Hearth or the person moving a folder on it) is found when
    /// the engine would rest, where every waiting node is decided again
    /// (the engine's `decided_otherwise_at_rest`).
    /// `wait_on_the_way` for a folder that should go into `target`, a
    /// folder inside it, past `inside`, the folder on the way that should
    /// leave it. A listed `target` holds it however it is listed: it is
    /// the folder that must leave, and a listed item stays where it is
    /// (the thirteenth review's search, seed 557778: `b` should go into
    /// `b/r`, kept here and listed because Hearth has it in a folder this
    /// device cannot hold; `b` waited for any operation and was listed
    /// `Stuck`).
    fn wait_on_the_way_into(
        &self,
        me: NodeId,
        inside: NodeId,
        target: Option<NodeId>,
    ) -> StoreResult<Decision> {
        // The folders on the way down to the target, the target first.
        let down = self.way_up(me, target)?.unwrap_or_default();
        if let Some(t) = target
            && t != me
            && self.problems.contains_key(&t)
        {
            return Ok(Decision::Wait(Some(t)));
        }
        // From the folder that should leave first, then from each folder
        // on the way down to the target (one of them may already wait
        // inside a listing: seed 113860, where the folder inside waited
        // behind a folder of a name Hearth refuses below it).
        let mut starts = vec![Some(inside)];
        starts.extend(down.into_iter().rev().map(Some));
        self.wait_on_the_way(me, &starts)
    }

    fn wait_on_the_way(&self, me: NodeId, starts: &[Option<NodeId>]) -> StoreResult<Decision> {
        for start in starts.iter().flatten() {
            if let Some(listed) = self.listed_on_the_way(me, *start)? {
                return Ok(Decision::Wait(Some(listed)));
            }
        }
        Ok(Decision::Wait(None))
    }

    /// Whether a node waits, directly or through others, for a listed node
    /// (as the store holds the waits at this pass's start).
    fn waits_inside_a_listing(&self, n: NodeId) -> StoreResult<bool> {
        if self.inside_listings.borrow().is_none() {
            let covered = crate::observe::waiting_inside_listings(self.store)?;
            *self.inside_listings.borrow_mut() = Some(covered);
        }
        Ok(self
            .inside_listings
            .borrow()
            .as_ref()
            .is_some_and(|c| c.contains(&n)))
    }

    /// What a node on a way of waits waits for, on whichever side it moves:
    /// a step that follows the disk on Hearth (`remote_blocker`) when there
    /// is one, else one that follows Hearth on the disk (`local_blocker`).
    /// A way may cross sides: a folder on the disk waits for one the person
    /// moved, whose move waits on Hearth for a folder not made there (the
    /// thirteenth review's search, seed 370122: `b` waited for `Team/s`,
    /// which waited on Hearth for `a/p/q`, which for `a`, listed for a name
    /// Hearth refuses; walked on the disk's side alone, the way ended at
    /// `Team/s`, and `b` was listed `Stuck`).
    fn blocker_on_either_side(&self, n: NodeId) -> StoreResult<Option<(NodeId, Blocked)>> {
        match self.remote_blocker(n)? {
            Some(b) => Ok(Some(b)),
            None => self.local_blocker(n),
        }
    }

    /// Whether a node is on disk somewhere else than Hearth's place for it,
    /// so it can step to a parking name to break a circle of waits.
    fn can_park(&self, n: NodeId) -> StoreResult<bool> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(false);
        };
        Ok(rec.local.is_some()
            && rec.synced.is_some()
            && self.local_place(&rec) != self.remote_place(&rec)?)
    }

    /// Waits for what blocks a node (`o`, for the reason `why`), unless
    /// the nodes wait for each other in a circle (Hearth swapped two
    /// names, rotated several, or moved folders into each other while the
    /// device did the opposite). A circle is broken where a name is held:
    /// the lowest of its nodes that hold a name another one of the circle
    /// wants, and that are on disk somewhere else than Hearth has them,
    /// first moves to a parking name in its own folder, which frees the
    /// name. (A node that is waited for only because it is not on disk
    /// yet, or because it sits inside the folder that should go into it,
    /// frees nothing by stepping aside.) The parking name is one of the
    /// engine's temp names, so it is never uploaded; the next pass moves
    /// the node on to Hearth's place.
    fn wait_or_break_cycle(
        &self,
        rec: &NodeRecord,
        o: NodeId,
        why: Blocked,
    ) -> StoreResult<Target> {
        let me = rec.node;
        let mut cycle = vec![me, o];
        let mut holds_a_name = BTreeSet::new();
        if why == Blocked::Name {
            holds_a_name.insert(o);
        }
        let mut cur = o;
        for _ in 0..64 {
            match self.local_blocker(cur)? {
                Some((next, kind)) if next == me => {
                    if kind == Blocked::Name {
                        holds_a_name.insert(me);
                    }
                    let mut parker: Option<NodeId> = None;
                    for m in &cycle {
                        if holds_a_name.contains(m)
                            && self.can_park(*m)?
                            && parker.is_none_or(|p: NodeId| *m < p)
                        {
                            parker = Some(*m);
                        }
                    }
                    if parker == Some(me) {
                        let Some(l) = &rec.local else {
                            return Ok(Target::Wait(Some(o)));
                        };
                        let park = Place {
                            parent: l.parent,
                            // One of the engine's own names (R15: it
                            // invents none other on the device), tied to
                            // this node, which the scanner follows.
                            name: crate::names::parking_name(me),
                        };
                        return Ok(Target::Instead(Decision::Op(
                            PlannedOp::new(OpKind::MoveLocal).to(&park),
                        )));
                    }
                    return Ok(Target::Wait(Some(o)));
                }
                Some((next, _)) if cycle.contains(&next) => break,
                Some((next, kind)) => {
                    if kind == Blocked::Name {
                        holds_a_name.insert(next);
                    }
                    cycle.push(next);
                    cur = next;
                }
                None => break,
            }
        }
        Ok(Target::Wait(Some(o)))
    }

    /// What a node waits for before its step that follows the disk on
    /// Hearth (a creation, or a move the person made) can go, and why:
    /// the same three waits `check_remote_target` and `move_remote` answer,
    /// worked out for a node other than the one being planned. None when
    /// the node does not want a new place on Hearth, or nothing blocks it.
    ///
    /// A node wants one when it is new on the device, or the person moved
    /// it and Hearth did not (and the move will be sent, not undone). A
    /// guess wider than that would only find circles that are not there;
    /// narrower, it would miss one, and the members would end listed
    /// `Stuck` (a fault, never a loss).
    fn remote_blocker(&self, n: NodeId) -> StoreResult<Option<(NodeId, Blocked)>> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(None);
        };
        let Some(place) = self.local_place(&rec) else {
            return Ok(None);
        };
        let follows_disk = match (&rec.remote, &rec.synced) {
            (None, None) => true,
            (Some(_), Some(_)) => {
                let base = view::base_place(&rec);
                self.remote_place(&rec)? == base
                    && Some(&place) != base.as_ref()
                    && self.local_move_is_sent(&rec)?
            }
            // Deleted on Hearth, and made again there because it holds
            // (or is) something that stays (3.5, F).
            (None, Some(_)) => self.local_child_survives(n)? == Some(true),
            (Some(_), None) => false,
        };
        if !follows_disk {
            return Ok(None);
        }
        if rec.remote.is_some()
            && let RemoteCycle::WaitsFor(p) = self.remote_cycle(n, place.parent)?
        {
            return Ok(Some((p, Blocked::Inside)));
        }
        let Some(parent) = place.parent else {
            return Ok(None);
        };
        let Some(pr) = self.store.node(parent)?.and_then(|p| p.remote) else {
            return Ok(Some((parent, Blocked::NoFolder)));
        };
        if pr.kind != Kind::Folder {
            return Ok(Some((parent, Blocked::NoFolder)));
        }
        for o in self.store.remote_children(&pr.id)? {
            if o == n {
                continue;
            }
            if self
                .store
                .node(o)?
                .and_then(|x| x.remote)
                .is_some_and(|x| x.name == place.name)
            {
                return Ok(Some((o, Blocked::Name)));
            }
        }
        Ok(None)
    }

    /// Whether a node of a circle of waits on Hearth's side is one of R53's
    /// moves: "moved on the device, unchanged on Hearth" (it is on Hearth
    /// where the base has it, so the move is the person's and not one
    /// against Hearth's: a member that also changed place on Hearth is
    /// cell C first), its move will be sent, and its entry gives the
    /// condition a move carries.
    fn is_swap_move(&self, rec: &NodeRecord) -> StoreResult<bool> {
        let (Some(r), Some(_)) = (&rec.remote, &rec.synced) else {
            return Ok(false);
        };
        let has_condition = match r.kind {
            Kind::Folder => true,
            Kind::File => file_condition(r).is_some(),
        };
        Ok(has_condition
            && self.remote_place(rec)? == view::base_place(rec)
            && self.local_place(rec) != view::base_place(rec)
            && self.local_move_is_sent(rec)?)
    }

    /// Whether a node of a circle of waits on Hearth's side is a folder to
    /// make there: new on the device, or deleted on Hearth and made again
    /// because something below it stays (3.5, F), as `remote_blocker`
    /// reads it.
    fn is_swap_make(&self, rec: &NodeRecord) -> StoreResult<bool> {
        if rec.remote.is_some() || rec.local.as_ref().is_none_or(|l| l.kind != Kind::Folder) {
            return Ok(false);
        }
        Ok(rec.synced.is_none() || self.local_child_survives(rec.node)? == Some(true))
    }

    /// Waits for what blocks a node's step on Hearth (`o`, for the reason
    /// `why`), unless the nodes wait for each other there in a circle:
    /// the person swapped or rotated names, or moved folders into new
    /// folders that bear their old names (a new folder waits for an old
    /// one to leave its name on Hearth, and the old one waits, through
    /// folders not yet made there, for the new one). Nothing in the circle
    /// can go first, so it is carried through as one operation
    /// (`plan_swap`, R53).
    fn wait_or_break_remote_cycle(
        &self,
        rec: &NodeRecord,
        o: NodeId,
        why: Blocked,
    ) -> StoreResult<Target> {
        let me = rec.node;
        let mut cycle = vec![me, o];
        let mut holds_a_name = BTreeSet::new();
        if why == Blocked::Name {
            holds_a_name.insert(o);
        }
        let mut cur = o;
        let mut through_removed = false;
        for _ in 0..64 {
            let blocker = match self.remote_blocker(cur)? {
                Some(b) => Some(b),
                None => self
                    .last_out_of_removed(cur, me)?
                    .map(|c| (c, Blocked::Holds)),
            };
            match blocker {
                Some((next, Blocked::Holds)) if next == me => {
                    return Ok(match self.plan_step_out(rec, cur)? {
                        Some(d) => Target::Instead(d),
                        None => Target::Wait(Some(o)),
                    });
                }
                // The step out is another's (`Blocked::Holds`).
                Some((next, _)) if next == me && through_removed => break,
                Some((next, kind)) if next == me => {
                    if kind == Blocked::Name {
                        holds_a_name.insert(me);
                    }
                    if let Some(d) = self.plan_swap(&cycle, &holds_a_name)? {
                        return Ok(Target::Instead(d));
                    }
                    return Ok(Target::Wait(Some(o)));
                }
                Some((next, _)) if cycle.contains(&next) => break,
                Some((next, kind)) => {
                    if kind == Blocked::Name {
                        holds_a_name.insert(next);
                    }
                    through_removed |= kind == Blocked::Holds;
                    cycle.push(next);
                    cur = next;
                }
                None => break,
            }
        }
        Ok(Target::Wait(Some(o)))
    }

    /// What a folder the person removed still waits for on Hearth, when
    /// that is only for items the person moved out of it to leave: `me` if
    /// it is one of them, otherwise the first. None for anything else: the
    /// folder is not one that goes, something in it stays or is in doubt,
    /// or something in it is still to be removed or on its way (that comes
    /// first, by itself).
    fn last_out_of_removed(&self, n: NodeId, me: NodeId) -> StoreResult<Option<NodeId>> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(None);
        };
        let (None, Some(r), Some(_)) = (&rec.local, &rec.remote, &rec.synced) else {
            return Ok(None);
        };
        if r.kind != Kind::Folder
            || self.busy(n)
            || self
                .problems
                .get(&n)
                .is_some_and(|k| !k.retried_by_slow_timer())
            || self.remote_place(&rec)? != view::base_place(&rec)
            || self.remote_children_stay(&r.id)? != Stays::No
        {
            return Ok(None);
        }
        let mut first = None;
        let mut folders = vec![r.id.clone()];
        while let Some(f) = folders.pop() {
            for c in self.store.remote_children(&f)? {
                if self.busy(c) {
                    return Ok(None);
                }
                let Some(crec) = self.store.node(c)? else {
                    return Ok(None);
                };
                if crec.local.is_some() {
                    if first.is_none() || c == me {
                        first = Some(c);
                    }
                    continue;
                }
                match &crec.remote {
                    Some(cr) if cr.kind == Kind::Folder => folders.push(cr.id.clone()),
                    _ => return Ok(None),
                }
            }
        }
        Ok(first)
    }

    /// The step that opens a circle through a folder the person removed
    /// (E124): the person moved `rec` out of the folder `removed` and gave
    /// it, or an item that waits for it, that folder's name. `rec` waits for
    /// the name, and the folder can go from Hearth only when `rec` has left
    /// it. So `rec` leaves it first, by an ordinary move to a free name
    /// beside the folder, which its base then has as after any move. From
    /// there nothing is special: the folder is removed as any other, `rec`
    /// is an item the person moved from the place beside it, and goes to
    /// its own when that is free. None where the move may not be sent; the
    /// node then waits.
    fn plan_step_out(&self, rec: &NodeRecord, removed: NodeId) -> StoreResult<Option<Decision>> {
        let listed_for_good = self
            .problems
            .get(&rec.node)
            .is_some_and(|k| !k.retried_by_slow_timer());
        if self.busy(rec.node) || listed_for_good || !self.is_swap_move(rec)? {
            return Ok(None);
        }
        let (Some(folder), Some(mount)) = (self.store.node(removed)?, self.mounts.get(&rec.mount))
        else {
            return Ok(None);
        };
        if folder.mount != rec.mount
            || mount.root_node == removed
            || !mount.perms.allows(Perms::DELETE | Perms::CREATE)
        {
            return Ok(None);
        }
        let beside = match folder.remote.as_ref().and_then(|r| r.parent.as_ref()) {
            Some(id) => self.store.node_by_remote(id)?,
            None => None,
        };
        let (Some(beside), Some(r)) = (beside, &rec.remote) else {
            return Ok(None);
        };
        let Some(place) = self.free_place_in(rec, beside)? else {
            return Ok(None);
        };
        let condition = match r.kind {
            Kind::Folder => Some(Condition::IfSeq(r.seq)),
            Kind::File => file_condition(r),
        };
        Ok(condition.map(|c| Decision::Op(PlannedOp::new(OpKind::MoveRemote).cond(c).to(&place))))
    }

    /// An item under one of the engine's moving names that Hearth deleted
    /// meanwhile goes on to no place of Hearth's any more: it takes a name
    /// of its own again, where it stands, before anything is decided about
    /// it. From there the ordinary rows remove it, or keep what the person
    /// did in it: under the moving name nothing in it is read, and it would
    /// have stayed there, hidden, for good (E133).
    ///
    /// A file the person did not change is not moved first: it leaves by
    /// the ordinary row, counted with the other removals, so that the answer
    /// "keep" to the mass-removal question covers it.
    ///
    /// The name is the one Hearth last had it by, which its base was given
    /// as the entry went (`Engine::names_of_items_on_their_way`), or where
    /// that is taken a conflict copy's of it. Where nothing says that name
    /// any more (the base was dropped, Hearth restored from a backup), or
    /// this device cannot hold it or leaves it out of sync, it is a plain
    /// one that says what happened.
    fn back_to_a_name_of_its_own(
        &self,
        rec: &NodeRecord,
        mount: &MountRow,
    ) -> StoreResult<Option<Decision>> {
        let is_moving = |n: &str| crate::names::is_moving_name(n);
        let (Some(l), None) = (&rec.local, &rec.remote) else {
            return Ok(None);
        };
        let Some(parent) = l.parent else {
            return Ok(None);
        };
        if !l.name.as_str().is_some_and(is_moving)
            || mount.has_left()
            || mount.root_node == rec.node
            // With the mount's folder removed from the device there is
            // nothing to move, and the item waits with the mount.
            || self.root_absent(mount)?
        {
            return Ok(None);
        }
        if let Some(s) = &rec.synced
            && l.kind == Kind::File
            && (l.hash.is_none() || l.hash == s.hash)
        {
            return Ok(None);
        }
        // The folder's path without the moving names in it, which every
        // ignore list leaves out.
        let folder = view::local_path(self.store, parent)?.unwrap_or_else(|| LocalPath(Vec::new()));
        let folder: Vec<&str> = folder
            .0
            .iter()
            .filter_map(crate::names::LocalName::as_str)
            .filter(|n| !is_moving(n))
            .collect();
        let holdable = |n: &str| {
            let mut path = folder.clone();
            path.push(n);
            hold_refusal(n, &self.cfg.volume, parent == self.root).is_none()
                && !self.ignore.is_ignored(&path, l.kind == Kind::Folder)
        };
        let last = rec.synced.as_ref().map(|s| s.name.clone());
        let last = last
            .filter(|n| !is_moving(n) && holdable(n))
            .unwrap_or_else(|| format!("Moved item {}", rec.node.0));
        let device = crate::names::device_label(&self.cfg.device_name);
        let volume_max = self.cfg.volume.max_name_bytes.unwrap_or(usize::MAX);
        for k in 0..100 {
            let name = if k == 0 {
                Some(last.clone())
            } else {
                crate::names::conflict_name(
                    &last,
                    &device,
                    l.mtime_ns.div_euclid(1_000_000_000),
                    k,
                    self.name_bytes_max.min(volume_max),
                )
            };
            let Some(name) = name else {
                break;
            };
            let key = key_of_str(&name, &self.cfg.volume);
            let place = Place {
                parent: Some(parent),
                name,
            };
            if self.store.local_child_by_key(parent, &key)?.is_none()
                && self.ignored_holder(parent, &key).is_none()
                && !self.at_a_pending_mount_place(&place)?
                && self.claim(parent, key, rec.node).is_none()
            {
                return Ok(Some(Decision::Op(
                    PlannedOp::new(OpKind::MoveLocal).to(&place),
                )));
            }
        }
        Ok(None)
    }

    /// A place for an item in the folder `pn` under a name that is free
    /// both on Hearth and on the device, that Hearth accepts and this device
    /// can hold and does not ignore, and that no mount waits for: the name
    /// the item has on Hearth, or else a conflict copy's of it, with the
    /// item's own time, so that every pass finds the same one.
    fn free_place_in(&self, rec: &NodeRecord, pn: NodeId) -> StoreResult<Option<Place>> {
        let (Some(r), Some(l)) = (&rec.remote, &rec.local) else {
            return Ok(None);
        };
        let Some(folder) = self.folder_remote_path(pn)? else {
            return Ok(None);
        };
        let Some(pr) = self.store.node(pn)?.and_then(|p| p.remote) else {
            return Ok(None);
        };
        let mut taken = BTreeSet::new();
        for c in self.store.remote_children(&pr.id)? {
            if let Some(x) = self.store.node(c)?.and_then(|x| x.remote) {
                taken.insert(key_of_str(&x.name, &self.cfg.volume));
            }
        }
        let device = crate::names::device_label(&self.cfg.device_name);
        let at_root = pn == self.root;
        for k in 0..100 {
            let name = if k == 0 {
                Some(r.name.clone())
            } else {
                crate::names::conflict_name(
                    &r.name,
                    &device,
                    l.mtime_ns.div_euclid(1_000_000_000),
                    k,
                    self.name_bytes_max,
                )
            };
            let Some(name) = name else {
                return Ok(None);
            };
            let mut path: Vec<&str> = folder.iter().map(String::as_str).collect();
            path.push(&name);
            let key = key_of_str(&name, &self.cfg.volume);
            let usable = !taken.contains(&key)
                && self.store.local_child_by_key(pn, &key)?.is_none()
                && remote_refusal(
                    &crate::names::LocalName::from_str_nfc(&name),
                    self.name_bytes_max,
                )
                .is_none()
                && hold_refusal(&name, &self.cfg.volume, at_root).is_none()
                && !self.engine_names.matches(&name, at_root)
                && !self.ignore.is_ignored(&path, r.kind == Kind::Folder);
            let place = Place {
                parent: Some(pn),
                name,
            };
            // A mount's root is no child of the folder it is placed in.
            if usable && !self.at_a_pending_mount_place(&place)? {
                return Ok(Some(place));
            }
        }
        Ok(None)
    }

    /// R53's one operation for a circle of waits on Hearth's side
    /// (`cycle`, in the order "each waits for the next, the last for the
    /// first"; `holds_a_name`, the members another one wants the name of).
    ///
    /// Every member is a move of R53 point 1 (`is_swap_move`) or a folder
    /// the person made on the device (`SwapStep::Make`), none in flight or
    /// listed but for a lock or a quota that the slow timer tries again.
    /// A circle through external or remote storage is not carried through
    /// (point 1): the member planned is listed, and the others wait inside
    /// that listing. A member whose rights forbid its step makes the
    /// circle wait: that member's own plan undoes its move (R18).
    ///
    /// The first member is one that holds a name another wants and is a
    /// move: one refused last time if there is one, otherwise the lowest
    /// node (the same on every run). It steps aside to the transient name
    /// in its own folder on Hearth; then the others go in the reverse of
    /// the waits, each to the place the one before it freed (or into the
    /// folder the one before it made); last the first goes to its place.
    /// The whole order is checked against the names Hearth holds before
    /// it is planned: every step's folder exists on Hearth by then and its
    /// name is free. None when any of this fails (the circle then waits,
    /// and ends listed if nothing else opens it).
    fn plan_swap(
        &self,
        cycle: &[NodeId],
        holds_a_name: &BTreeSet<NodeId>,
    ) -> StoreResult<Option<Decision>> {
        let mut recs = Vec::with_capacity(cycle.len());
        for n in cycle {
            let Some(rec) = self.store.node(*n)? else {
                return Ok(None);
            };
            recs.push(rec);
        }
        let mut steps = Vec::with_capacity(recs.len());
        for rec in &recs {
            let listed_for_good = self
                .problems
                .get(&rec.node)
                .is_some_and(|k| !k.retried_by_slow_timer());
            if self.busy(rec.node) || listed_for_good {
                return Ok(None);
            }
            let step = if self.is_swap_move(rec)? {
                SwapStep::Move
            } else if self.is_swap_make(rec)? {
                SwapStep::Make
            } else {
                return Ok(None);
            };
            let Some(mount) = self.mounts.get(&rec.mount) else {
                return Ok(None);
            };
            if matches!(mount.kind, MountKind::External | MountKind::Remote) {
                return Ok(Some(Decision::Problem(
                    ProblemKind::NameClash,
                    "the names were swapped on the device and Hearth cannot carry that through \
                     on outside storage: each item keeps its name on both sides (R53)"
                        .into(),
                )));
            }
            let rights = match step {
                SwapStep::Move => Perms::DELETE | Perms::CREATE,
                SwapStep::Make => Perms::CREATE,
            };
            if !mount.perms.allows(rights) {
                return Ok(None);
            }
            steps.push(step);
        }
        // The first member.
        let first = (0..recs.len())
            .filter(|&i| steps[i] == SwapStep::Move && holds_a_name.contains(&recs[i].node))
            .min_by_key(|&i| (!self.aside_first.contains(&recs[i].node), recs[i].node));
        let Some(first) = first else {
            return Ok(None);
        };
        // The order of steps: the first, then the reverse of the waits.
        let mut order = vec![first];
        let mut i = first;
        for _ in 1..recs.len() {
            i = (i + recs.len() - 1) % recs.len();
            order.push(i);
        }
        let Some(aside) = self.transient_place(&recs[first])? else {
            return Ok(None);
        };
        let mut members = Vec::with_capacity(order.len());
        for (ord, &i) in order.iter().enumerate() {
            let rec = &recs[i];
            let Some(to) = self.local_place(rec) else {
                return Ok(None);
            };
            let from = view::base_place(rec);
            let condition = match (&rec.remote, steps[i]) {
                (Some(r), SwapStep::Move) => match r.kind {
                    Kind::Folder => Some(Condition::IfSeq(r.seq)),
                    Kind::File => file_condition(r),
                },
                _ => None,
            };
            members.push(SwapMemberRow {
                op: crate::ids::OpId(0),
                ord: u32::try_from(ord).unwrap_or(u32::MAX),
                node: rec.node,
                step: steps[i],
                from_parent: from.as_ref().and_then(|f| f.parent),
                from_name: from.map(|f| f.name),
                to_parent: to.parent,
                to_name: to.name,
                condition,
                at: SwapAt::From,
                verify: false,
            });
        }
        if !self.swap_order_fits(&members, &aside)? {
            return Ok(None);
        }
        let mut op = PlannedOp::new(OpKind::SwapRemote).to(&aside);
        op.swap = members;
        Ok(Some(Decision::Op(op)))
    }

    /// Whether the steps of a `SwapRemote` (`members` in their order, the
    /// first aside to `aside`) each find, on Hearth as the steps before
    /// them leave it, their folder there and their name free (as Hearth
    /// compares names: NFC, exact case). A circle that something outside it
    /// also blocks is not planned: its refusal would only be undone again.
    fn swap_order_fits(&self, members: &[SwapMemberRow], aside: &Place) -> StoreResult<bool> {
        // Names on Hearth by folder node, read once per folder.
        let mut names: BTreeMap<Option<NodeId>, BTreeSet<String>> = BTreeMap::new();
        let mut made: BTreeSet<NodeId> = BTreeSet::new();
        // Whether a folder is on Hearth, or made by a step before.
        let folder = |p: Option<NodeId>,
                      made: &BTreeSet<NodeId>,
                      names: &mut BTreeMap<Option<NodeId>, BTreeSet<String>>|
         -> StoreResult<bool> {
            if names.contains_key(&p) {
                return Ok(true);
            }
            let Some(pn) = p else {
                return Ok(false);
            };
            if made.contains(&pn) {
                names.insert(p, BTreeSet::new());
                return Ok(true);
            }
            let Some(pr) = self.store.node(pn)?.and_then(|r| r.remote) else {
                return Ok(false);
            };
            if pr.kind != Kind::Folder {
                return Ok(false);
            }
            let mut set = BTreeSet::new();
            for c in self.store.remote_children(&pr.id)? {
                if let Some(x) = self.store.node(c)?.and_then(|x| x.remote) {
                    set.insert(x.name);
                }
            }
            names.insert(p, set);
            Ok(true)
        };
        let Some(m0) = members.first() else {
            return Ok(false);
        };
        let Some(from0) = m0.from_name.clone() else {
            return Ok(false);
        };
        // The first steps aside.
        if !folder(m0.from_parent, &made, &mut names)? || !folder(aside.parent, &made, &mut names)?
        {
            return Ok(false);
        }
        let set = names.entry(m0.from_parent).or_default();
        set.remove(&from0);
        let set = names.entry(aside.parent).or_default();
        if !set.insert(aside.name.clone()) {
            return Ok(false);
        }
        // The others, then the first from the transient name.
        for m in members.iter().skip(1).chain(std::iter::once(m0)) {
            if !folder(m.to_parent, &made, &mut names)? {
                return Ok(false);
            }
            match (m.ord, &m.from_name) {
                (0, _) => {
                    names.entry(aside.parent).or_default().remove(&aside.name);
                }
                (_, Some(f)) => {
                    if !folder(m.from_parent, &made, &mut names)? {
                        return Ok(false);
                    }
                    names.entry(m.from_parent).or_default().remove(f);
                }
                (_, None) => {}
            }
            let to = crate::names::to_nfc(&m.to_name);
            if !names.entry(m.to_parent).or_default().insert(to) {
                return Ok(false);
            }
            if m.step == SwapStep::Make {
                made.insert(m.node);
            }
        }
        Ok(true)
    }

    /// The transient place of a circle's first member on Hearth (R53 point
    /// 2): in its own folder there, `names::swap_name` with the time of
    /// this pass, the first number whose name is free in that folder on
    /// Hearth, accepted by Hearth, holdable on this device, not ignored by
    /// the root's rules and not one of the engine's own (another device
    /// would take that for a removal, R21). None when no such name is
    /// found.
    fn transient_place(&self, rec: &NodeRecord) -> StoreResult<Option<Place>> {
        let Some(r) = &rec.remote else {
            return Ok(None);
        };
        let Some(rp) = &r.parent else {
            return Ok(None);
        };
        let Some(pn) = self.store.node_by_remote(rp)? else {
            return Ok(None);
        };
        let Some(folder) = self.folder_remote_path(pn)? else {
            return Ok(None);
        };
        let Some(pr) = self.store.node(pn)?.and_then(|p| p.remote) else {
            return Ok(None);
        };
        let mut taken = BTreeSet::new();
        for c in self.store.remote_children(&pr.id)? {
            if let Some(x) = self.store.node(c)?.and_then(|x| x.remote) {
                taken.insert(x.name);
            }
        }
        let device = crate::names::device_label(&self.cfg.device_name);
        let at_root = pn == self.root;
        for k in 1..1000 {
            let Some(name) = crate::names::swap_name(
                &r.name,
                r.kind == Kind::File,
                &device,
                self.planned_local_s,
                k,
                self.name_bytes_max,
            ) else {
                return Ok(None);
            };
            let mut path: Vec<&str> = folder.iter().map(String::as_str).collect();
            path.push(&name);
            let usable = !taken.contains(&name)
                && remote_refusal(
                    &crate::names::LocalName::from_str_nfc(&name),
                    self.name_bytes_max,
                )
                .is_none()
                && hold_refusal(&name, &self.cfg.volume, at_root).is_none()
                && !self.engine_names.matches(&name, at_root)
                && !self.ignore.is_ignored(&path, r.kind == Kind::Folder);
            if usable {
                return Ok(Some(Place {
                    parent: Some(pn),
                    name,
                }));
            }
        }
        Ok(None)
    }

    /// Whether the folder a place is in is not on Hearth: nothing can be
    /// sent to the place yet, so the item there is not judged for
    /// sending either.
    fn is_in_a_folder_not_on_hearth(&self, place: &Place) -> StoreResult<bool> {
        let Some(parent) = place.parent else {
            return Ok(false);
        };
        Ok(self.store.node(parent)?.is_some_and(|p| p.remote.is_none()))
    }

    /// Checks a place on Hearth for a node to be put at: the folder exists
    /// there, Hearth accepts the name, and the name is free or its holder
    /// will leave; otherwise Hearth keeps the name and the local item
    /// steps aside (3.5, "server keeps the name").
    // A place on Hearth's preconditions (3.5 and the rulings), checked in the
    // plan's order.
    #[allow(clippy::too_many_lines)]
    fn check_remote_target(&self, rec: &NodeRecord, place: &Place) -> StoreResult<Target> {
        let Some(l) = &rec.local else {
            return Ok(Target::Wait(None));
        };
        // The engine's own names never go to Hearth (R14): a node parked
        // under one goes back to where Hearth has it instead.
        if crate::names::is_engine_name(
            &place.name,
            place.parent == Some(self.root),
            &self.cfg.volume,
        ) {
            return Ok(Target::Instead(self.move_local(rec)?));
        }
        // A name Hearth would refuse is listed where the item would be
        // sent: in a folder that is not on Hearth yet nothing is sent,
        // and the node waits for its folder like any other in it. A
        // folder Hearth refuses is then listed once, and nothing below
        // it on its own (contract (p), R6, 3.14: what a listed folder
        // holds is held by that one listing), whichever of the two the
        // planner comes to first.
        if let Some(why) = remote_refusal(&l.name, self.name_bytes_max)
            && !self.is_in_a_folder_not_on_hearth(place)?
        {
            return Ok(Target::Instead(Decision::Problem(
                ProblemKind::NameRefused,
                format!("Hearth does not accept this name ({})", refusal_reason(why)),
            )));
        }
        let Some(parent) = place.parent else {
            return Ok(Target::Wait(None));
        };
        // A new item at the place of a mount the device does not hold yet:
        // it is that mount's to decide (`pair`), never sent into the mount
        // around it at the mount's name. A folder of the person's own with
        // content in it is listed and sends nothing (the ruling on E49).
        // An item Hearth already holds (a folder the person moved or
        // renamed onto the mount's name) is never the mount's root: Hearth
        // refuses the move (409 `exists` naming the mount's root, contract
        // (o) at Hearth 7a2af5b1), and taking it as the root would carry the
        // person's own entry into the mount. It is listed and sends nothing
        // until the person moves it away.
        let name = to_nfc(&place.name);
        let at_mount_place = self
            .pending_mount_places()?
            .into_iter()
            .find(|(dir, n, _)| *dir == parent && *n == name)
            .map(|(_, _, root)| root);
        if let Some(root) = at_mount_place
            && (rec.remote.is_some() || rec.synced.is_some())
            && let Some(m) = self.mounts.values().find(|m| m.root_node == root)
        {
            return Ok(Target::Instead(Decision::Problem(
                ProblemKind::MountPlaceTaken,
                folder_where_a_mount_goes(m),
            )));
        }
        // The place of a mount this device does not sync (an "ask" mount
        // never allowed, or whose yes a lost database forgot) is a place
        // not synced: an item of the person's there is left alone and
        // listed as such (3.13), not sent into the mount around it, and
        // not taken as the mount's root (E54: it waited for a root that
        // never came, and was listed `Stuck`).
        if rec.remote.is_none()
            && rec.synced.is_none()
            && let Some(root) = at_mount_place
            && self
                .mounts
                .values()
                .any(|m| m.root_node == root && !m.selected)
        {
            return Ok(Target::Instead(Decision::Problem(
                ProblemKind::NotSelected,
                "at the place of a mount not synced on this device; not uploaded".into(),
            )));
        }
        if rec.remote.is_none()
            && rec.synced.is_none()
            && let Some(root) = at_mount_place
        {
            return Ok(match self.mount_place_taken(rec, root)? {
                Taken::Listed(why) => {
                    Target::Instead(Decision::Problem(ProblemKind::MountPlaceTaken, why))
                }
                // The mount has its folder elsewhere on the device (Hearth
                // moved the mount here). An empty folder of the person's
                // at the place is taken as the mount's: it is removed, by
                // the operation that fails on a folder that is not empty
                // (what is made in it meanwhile survives, and the folder
                // then counts as one with content), and the mount's own
                // folder, which waits for this one, moves to the place.
                // (A file there is listed above: `mount_place_taken`.)
                Taken::Free if self.mount_folder_stands_elsewhere(root)? => {
                    Target::Instead(Decision::Op(PlannedOp::new(OpKind::RemoveLocalFolder)))
                }
                Taken::Free | Taken::Adopt(_) | Taken::NotYet(_) => Target::Wait(Some(root)),
            });
        }
        let Some(prec) = self.store.node(parent)? else {
            return Ok(Target::Wait(None));
        };
        let Some(pr) = &prec.remote else {
            // The folder is not on Hearth yet: its own step brings it
            // (unless it waits, through others, for this node).
            return self.wait_or_break_remote_cycle(rec, parent, Blocked::NoFolder);
        };
        if pr.kind != Kind::Folder {
            return Ok(Target::Wait(Some(parent)));
        }
        let me_local_only = rec.remote.is_none() && rec.synced.is_none();
        // R42's last point: with no base (a new item here, or the disk
        // and Hearth paired again after a lost database or a restore), a
        // name pairs with the entry of exactly that name first, and with
        // one that is the same name under this volume's rules only when no
        // entry has exactly it. Without the second, a folder `d3` here and
        // Hearth's `D3` on a case-insensitive volume were made two folders
        // on Hearth, the second then a name clash on the device, and what
        // was inside it never came down (E10).
        let my_key = key_of_str(&place.name, &self.cfg.volume);
        // Of Hearth's entries there only those of this name under the
        // volume's rules matter, one of exactly this name among them.
        let kids = self.entries_by_key(&pr.id, &my_key)?;
        let mut exact = false;
        for o in &kids {
            if *o != rec.node
                && let Some(or) = self.store.node(*o)?.and_then(|r| r.remote)
            {
                exact |= or.name == place.name;
            }
        }
        for o in kids {
            if o == rec.node {
                continue;
            }
            let Some(orec) = self.store.node(o)? else {
                continue;
            };
            let Some(or) = &orec.remote else {
                continue;
            };
            let o_remote_only = orec.local.is_none() && orec.synced.is_none();
            if or.name != place.name {
                if !exact
                    && me_local_only
                    && o_remote_only
                    && key_of_str(&or.name, &self.cfg.volume) == my_key
                    && same_item_by_volume_rules(rec, &orec)
                {
                    return Ok(Target::Instead(self.pair(rec, &orec, rec.node)?));
                }
                continue;
            }
            // The holder may be what this device has just made for another
            // item, its answer still out: once that is settled, the holder
            // is that item, which the person may have moved on. Taken for
            // somebody else's, it kept the name and this item stepped
            // aside as a conflict copy (E121).
            if let Some(creator) = self.own_echoes.creator_of(&orec)
                && creator != rec.node
            {
                return Ok(Target::Wait(Some(creator)));
            }
            // The holder is missing on the disk, not yet confirmed gone
            // (or in a folder that is): whether it leaves the name by a
            // move, by a delete, or not at all is not known yet. Its
            // picture says it is still there, and this item, which stands
            // at that very place, would step aside for it.
            if !self.unconfirmed.is_empty()
                && let Some(m) = view::local_ancestor_in(self.store, o, self.unconfirmed)?
            {
                // Held, not only being looked for: that can last, so this
                // item says why it is not sent.
                if self.problems.contains_key(&m) {
                    self.blockers.borrow_mut().insert(rec.node, m);
                    self.notes.borrow_mut().insert(
                        rec.node,
                        (
                            ProblemKind::NameClash,
                            format!(
                                "waits for its name: Hearth has {:?} here, an item that is \
                                 gone from this place and not confirmed deleted",
                                place.name
                            ),
                        ),
                    );
                }
                return Ok(Target::Wait(Some(m)));
            }
            if o_remote_only && me_local_only {
                return Ok(Target::Instead(self.pair(rec, &orec, rec.node)?));
            }
            // A new local folder where Hearth has a folder that is gone from
            // the disk: most likely the same folder, found again (moved and
            // its contents renamed). Folders merge (3.5, creations), which
            // also spares the delete of the old one waiting on its children.
            if me_local_only
                && orec.local.is_none()
                && or.kind == Kind::Folder
                && rec.local.as_ref().is_some_and(|l| l.kind == Kind::Folder)
                && !self.busy(o)
            {
                return Ok(Target::Instead(Decision::Record(self.merge(rec, &orec)?)));
            }
            // R51: the person moved this node onto the exact name of an
            // entry of Hearth's that is not in the base (one Hearth made
            // meanwhile, or one that waits here for its name, 3.8, and is
            // listed for it). Two entries of Hearth's want one name, and
            // are never made one: a file meeting a folder steps aside on
            // Hearth by a rename of its own entry (R11), by its own
            // decision (`check_local_target`), and this folder waits for
            // it; otherwise this node steps aside under a conflict copy's
            // name, by a rename of its own entry (here, then on Hearth by
            // its id). Its listing is no reason to stay: on Hearth it is an
            // entry like any other.
            if o_remote_only && rec.synced.is_some() {
                if self.busy(o) {
                    return Ok(Target::Wait(Some(o)));
                }
                let me_folder = rec.local.as_ref().is_some_and(|l| l.kind == Kind::Folder);
                if me_folder && or.kind == Kind::File {
                    // E48: the file may have decided while this folder was
                    // leaving (everything in it was being taken away), and
                    // waits for it to go. Since then something below the
                    // folder stayed (an edit kept by a removal's look), so
                    // the folder stays and is made on Hearth, and the file
                    // is to step aside instead. Nothing in the file's own
                    // rows changed to wake it, and each would wait for the
                    // other for good: the file decides again first. This
                    // fires only while the file is parked on this folder;
                    // once woken it is dirty, so it cannot repeat without
                    // a new change.
                    if self.store.waiters_on(rec.node)?.contains(&o) {
                        return Ok(Target::Instead(Decision::Record(vec![Write::MarkDirty(o)])));
                    }
                    return Ok(Target::Wait(Some(o)));
                }
                return Ok(Target::Instead(Decision::Op(PlannedOp::new(
                    OpKind::ConflictAsideLocal,
                ))));
            }
            // The lead's ruling of 2026-12-05 on R18 (the sixth review, N6):
            // the holder's move was refused by Hearth and goes back only to
            // the place this item, the person's new one, holds on the
            // device. The holder stays where the person put it, listed
            // `read_only_move` (`undo_move`), and this item is never moved
            // aside for it: listed for the name Hearth keeps, untouched,
            // and planned again when the holder changes. Stepping aside,
            // it was renamed to a conflict copy and uploaded, and the
            // rename then undone into its name.
            if self.refused_moves.contains(&o)
                && self.persons_new_item_at_old_place(&orec)? == Some(rec.node)
            {
                return Ok(self.clash(
                    rec.node,
                    o,
                    "the name is held on Hearth by an item whose move Hearth refuses, \
                     and which cannot go back while this one of yours stands here"
                        .into(),
                ));
            }
            // Its holder cannot move (it is listed): this one cannot either.
            // A holder listed for a lock or a full quota is tried again by
            // the slow timer and may still leave (a circle that Hearth
            // refused for a lock is carried through once it is gone, R53).
            if self
                .problems
                .get(&o)
                .is_some_and(|k| !k.retried_by_slow_timer())
                && self.cannot_sync(o, rec.node)
                && !self.refused_delete_comes_back(&orec)
            {
                return Ok(self.clash(
                    rec.node,
                    o,
                    "the name is held on Hearth by an item that cannot sync".into(),
                ));
            }
            // A folder the person removed, in which only this device's own
            // unfinished write seems to stay: whether it leaves the name is
            // known when that write has ended. Taken to stay, it made this
            // item a conflict copy of nothing (E116). Not where the rights
            // refuse the delete: that folder comes back whatever it holds.
            if orec.local.is_none()
                && self
                    .mounts
                    .get(&orec.mount)
                    .is_some_and(|m| m.perms.allows(Perms::DELETE))
                && orec.synced.is_some()
                && or.kind == Kind::Folder
                && matches!(self.remote_children_stay(&or.id)?, Stays::InDoubt(_))
            {
                return Ok(Target::Wait(Some(o)));
            }
            // Will the holder leave Hearth's name? It does when its local
            // side moved away or is gone (and it is unchanged on Hearth).
            let o_leaves = match (&orec.local, &orec.synced) {
                // It leaves only if Hearth still has it where the base
                // does and the disk moved it away. If Hearth itself put it
                // at this name, Hearth's place wins and it stays.
                (Some(_), Some(_)) => {
                    let base = view::base_place(&orec);
                    self.remote_place(&orec)? == base
                        && self.local_place(&orec) != base
                        && self.local_move_is_sent(&orec)?
                }
                // Gone from the disk: it leaves Hearth's name by a delete,
                // unless Hearth itself moved it to this name (then Hearth's
                // place wins and it comes back to the disk there: E, G),
                // or the delete is not sent: the mount refuses deletes, or
                // it is a folder that something below it on Hearth keeps
                // (3.5, F: made again on the device). Then the name stays
                // Hearth's and this item steps aside (E10).
                (None, Some(os)) => {
                    let unchanged = match or.kind {
                        Kind::File => or.hash == os.hash,
                        Kind::Folder => !self.remote_children_survive(&or.id)?,
                    };
                    let deletable = self
                        .mounts
                        .get(&orec.mount)
                        .is_some_and(|m| m.perms.allows(Perms::DELETE));
                    unchanged && deletable && self.remote_place(&orec)? == view::base_place(&orec)
                }
                _ => false,
            };
            if self.busy(o) {
                return Ok(Target::Wait(Some(o)));
            }
            if o_leaves {
                // It leaves by its own move, which may itself wait,
                // through others, for this node.
                return self.wait_or_break_remote_cycle(rec, o, Blocked::Name);
            }
            // The ruling of 2026-12-15, the folder's half: the holder is
            // a file the person replaced with this folder, and it stays
            // on Hearth. The folder keeps the name and waits for the
            // file's rename on Hearth (`check_local_target`). The file's
            // half compares the holder's name on the device with the
            // place's; here the holder was found by Hearth's own name
            // for this place, so there is no second name to compare. A file that
            // decided before this folder was read is woken to decide
            // again, as in E48.
            if self.folder_put_in_place_of_hearths_file(rec, &orec)
                && !self.cannot_sync(o, rec.node)
            {
                if self.store.waiters_on(rec.node)?.contains(&o) {
                    return Ok(Target::Instead(Decision::Record(vec![Write::MarkDirty(o)])));
                }
                return Ok(Target::Wait(Some(o)));
            }
            return Ok(Target::Instead(Decision::Op(PlannedOp::new(
                OpKind::ConflictAsideLocal,
            ))));
        }
        Ok(Target::Free)
    }

    /// Whether a mount's folder is missing on disk while the mount is
    /// synced (the lead's ruling of 2026-12-02 on a mount's folder deleted
    /// on the device): the scans noted it gone (`absent_roots`, in memory),
    /// or it has a base and no picture on the disk, which a start does not
    /// forget (another item took its place, E70). Its deletion is never
    /// sent, nothing of the mount is planned, and it is not made again,
    /// until the person asks to sync the share again, the database is lost,
    /// or a replaced root is confirmed (each drops the base).
    pub(crate) fn root_absent(&self, mount: &MountRow) -> StoreResult<bool> {
        view::mount_folder_removed(self.store, self.absent_roots, mount)
    }

    /// The root of the mount whose folder holds the place the disk's
    /// picture has for this item, when that mount is another than the
    /// item's own and its folder is removed (`root_absent`): the person
    /// moved the item into a share and then removed the share's folder.
    fn moved_into_a_removed_mount(&self, rec: &NodeRecord) -> StoreResult<Option<NodeId>> {
        let Some(parent) = rec.local.as_ref().and_then(|l| l.parent) else {
            return Ok(None);
        };
        let Some(prec) = self.store.node(parent)? else {
            return Ok(None);
        };
        if prec.mount == rec.mount {
            return Ok(None);
        }
        let Some(there) = self.mounts.get(&prec.mount) else {
            return Ok(None);
        };
        Ok((!there.has_left() && self.root_absent(there)?).then_some(there.root_node))
    }

    /// Whether a mount's folder was never made on this device because its
    /// place is held, listed as a name clash (seed 46119): the root has no
    /// picture on the disk and no base, and is listed `name_clash`.
    fn root_held_off(&self, mount: &MountRow) -> StoreResult<bool> {
        if mount.local_path.is_empty()
            || self.problems.get(&mount.root_node) != Some(&ProblemKind::NameClash)
        {
            return Ok(false);
        }
        Ok(self
            .store
            .node(mount.root_node)?
            .is_some_and(|r| r.local.is_none() && r.synced.is_none()))
    }

    /// Whether an item of the device's that stands exactly at the place
    /// of a mount, whose folder is not on the disk and was never synced
    /// here, holds that place for good: it is the person's own, listed
    /// `mount_place_taken` (a folder with content of theirs, or an item
    /// Hearth already holds elsewhere, moved onto the name). Then the
    /// mount waits for a place and is not synced on this device (the
    /// lead's ruling on seed 28211, B.1). `NotYet` while that cannot be
    /// told (`Taken::NotYet`), with what decides it. None when nothing
    /// stands there, or what stands there is, or becomes, the mount's own
    /// folder.
    fn place_holder(&self, mount: &MountRow) -> StoreResult<Option<PlaceHeld>> {
        // Home has no place to wait for (and is every first sync's mount:
        // nothing is read for it).
        if mount.local_path.is_empty() {
            return Ok(None);
        }
        let root = mount.root_node;
        let Some((dir, name, _)) = self
            .pending_mount_places()?
            .into_iter()
            .find(|(_, _, r)| *r == root)
        else {
            return Ok(None);
        };
        if self.store.node(root)?.is_none_or(|r| r.synced.is_some()) {
            return Ok(None);
        }
        let key = key_of_str(&name, &self.cfg.volume);
        let Some(h) = self.store.local_child_by_key(dir, &key)? else {
            return Ok(None);
        };
        let Some(hrec) = self.store.node(h)? else {
            return Ok(None);
        };
        // The mount's exact name: a case twin is R42's clash (Q2), the
        // held-off root of `root_held_off`. (Once the root is listed
        // `name_clash`, `root_held_off` gives the same answer for the
        // twin as this function would, so a test cannot tell the two
        // apart at the end; the name is compared so that the twin is
        // never listed, even for a pass, as holding a mount's place.)
        let exact = hrec
            .local
            .as_ref()
            .and_then(|l| l.name.as_str())
            .is_some_and(|n| to_nfc(n) == name);
        if !exact || h == root {
            return Ok(None);
        }
        if hrec.remote.is_some() || hrec.synced.is_some() {
            // An item with an entry or a base holds the place for good
            // if it stays there: Hearth has it at this very place, or
            // the person moved it onto the name (it is theirs, listed
            // `mount_place_taken`). One that stands where the base has
            // it while Hearth moved or renamed it away, or deleted it, is
            // on its way off the name (as R42 says of names: an item
            // that is itself waiting to go does not hold one), and the
            // mount syncs here a moment later: the mount's items wait
            // for it. Read as "for good", an edit Hearth had moved into a
            // share arriving at a renamed folder's old name went up as a
            // second file in home (review-core7, finding 2).
            let here = self.local_place(&hrec);
            let hearths = match &hrec.remote {
                Some(_) => self.remote_place(&hrec)?,
                None => None,
            };
            let leaving =
                hrec.synced.is_some() && view::base_place(&hrec) == here && hearths != here;
            // (For an item that stays, the mount's root is listed
            // `name_clash` against it and `root_held_off` gives the same
            // answer from then on, so no test tells "for good" from a
            // wait here; said here it spares the mount's items a pass of
            // waiting for an item that will not go. The same holds for
            // the half "it stands where the base has it": without it an
            // item the person moved onto the name is waited for one pass
            // and then held off as well; the reviewer's mutant M7.)
            let stays = !leaving;
            return Ok(Some(if stays {
                PlaceHeld::ForGood
            } else {
                PlaceHeld::NotYet(Some(h))
            }));
        }
        Ok(match self.mount_place_taken(&hrec, root)? {
            Taken::Listed(_) => Some(PlaceHeld::ForGood),
            Taken::NotYet(on) => Some(PlaceHeld::NotYet(on)),
            Taken::Free | Taken::Adopt(_) => None,
        })
    }

    /// Whether the mount of this root has its folder on the device (at
    /// another place than the mount's, when asked of a root that
    /// `pending_mount_places` names).
    fn mount_folder_stands_elsewhere(&self, root: NodeId) -> StoreResult<bool> {
        Ok(self.store.node(root)?.is_some_and(|r| r.local.is_some()))
    }

    /// Whether a place on Hearth is the place of a mount whose folder the
    /// device does not hold there yet (`pending_mount_places`).
    fn at_a_pending_mount_place(&self, place: &Place) -> StoreResult<bool> {
        let name = to_nfc(&place.name);
        Ok(self
            .pending_mount_places()?
            .into_iter()
            .any(|(dir, n, _)| Some(dir) == place.parent && n == name))
    }

    /// The places on disk of the mounts whose root is not at its place on
    /// the device (`mount_places`): it has no local picture yet, or
    /// Hearth moved the mount and its folder still stands at the old
    /// place (the simulator's seeds 21031 and 21045: a place counted only
    /// for a mount with no folder at all, so the person's folder at a
    /// moved mount's place was sent as a new folder of home, refused
    /// twice, and listed `refused`).
    fn pending_mount_places(&self) -> StoreResult<Vec<(NodeId, String, NodeId)>> {
        if let Some(p) = self.mount_places.borrow().as_ref() {
            return Ok(p.clone());
        }
        let mut places = Vec::new();
        // A mount that left (R6) is no place to send anything into: the
        // scanner takes a folder at its place as its root, listed.
        for m in self.mounts.values().filter(|m| !m.has_left()) {
            let Some((last, above)) = m.local_path.split_last() else {
                continue;
            };
            let stands = self
                .store
                .node(m.root_node)?
                .and_then(|r| r.local)
                .map(|l| (l.parent, l.name));
            if let Some(dir) = view::local_node_at(self.store, self.root, above, &self.cfg.volume)?
            {
                if stands.as_ref().is_some_and(|(parent, name)| {
                    *parent == Some(dir) && name.as_str().is_some_and(|n| to_nfc(n) == to_nfc(last))
                }) {
                    continue;
                }
                // The mount's exact name (NFC): on Hearth `team` beside a
                // mount `Team` is another name (contract (o)), so a case
                // twin here is R42's clash, not the mount's place (Q2).
                places.push((dir, to_nfc(last), m.root_node));
            }
        }
        *self.mount_places.borrow_mut() = Some(places.clone());
        Ok(places)
    }

    /// The lead's ruling on E49: a folder on disk becomes a mount's root
    /// only when the device's store knew it as that mount's folder (the
    /// mounts answer takes it then, `Engine::known_folder_of`), or when it
    /// holds nothing the person made: no item with a local picture (the
    /// scanner makes none for an ignored name or one of the engine's own).
    /// A folder of the person's own with content in it is never the root:
    /// its files would go into a share, where others see them. One
    /// exception, the lead's ruling Q1 (2026-11-29), for a store that lost
    /// what it knew (I12), and only for a mount Hearth listed at the first
    /// answer after the loss (`MetaKey::LostDatabaseMounts`): a folder
    /// whose every item is the mount's at the same exact (NFC) path, each
    /// file with the same known hash on both sides, each folder a folder
    /// there, is the mount's folder: taken, nothing in it would be
    /// uploaded. Any item that differs, or that the mount lacks, a mount
    /// new since the loss, or a store that lost nothing, and it is listed
    /// and left as it is. This says, for the folder `local` at the place
    /// of the mount whose root is `root`, whether it is free, taken by
    /// adoption (`Taken::Adopt`, linked whole in one batch, so no edit can
    /// come between the comparison and the link: review 2026-11-29
    /// delta, F7), why not, or that it cannot be told yet (a file not
    /// hashed, the mount's listing not whole).
    fn mount_place_taken(&self, local: &NodeRecord, root: NodeId) -> StoreResult<Taken> {
        let Some(m) = self
            .mounts
            .values()
            .find(|m| m.root_node == root && !m.local_path.is_empty() && !m.has_left())
        else {
            return Ok(Taken::Free);
        };
        let listed = Taken::Listed(folder_where_a_mount_goes(m));
        // The mount's folder was deleted on the device: whatever the person
        // puts at its place is theirs, a file or a folder, full or empty,
        // and nothing of it goes into the share (the lead's ruling of
        // 2026-12-02, E70).
        if local.node != root && self.root_absent(m)? {
            return Ok(listed);
        }
        // A file of the person's at the place is theirs and never the
        // mount's folder: listed, and the mount waits for it to go. Read
        // as free, the file waited for the mount's folder and the folder
        // for the file's name, and both were listed `Stuck` (the
        // simulator's race place-mount-file; no race is needed).
        if local.node != root && local.local.as_ref().is_some_and(|l| l.kind == Kind::File) {
            return Ok(Taken::Listed(format!(
                "a file of yours stands where {:?} would go, and is not sent there",
                m.local_path.join("/")
            )));
        }
        let folder = local.local.as_ref().is_some_and(|l| l.kind == Kind::Folder);
        if !folder || local.node == root || self.store.local_children(local.node)?.is_empty() {
            return Ok(Taken::Free);
        }
        let known_before_the_loss = self
            .store
            .meta(MetaKey::LostDatabaseMounts)?
            .is_some_and(|ids| ids.lines().any(|id| id == m.id.0));
        if !known_before_the_loss {
            return Ok(listed);
        }
        if m.listing.is_some() {
            return Ok(Taken::NotYet(None));
        }
        let mut pairs = Vec::new();
        Ok(
            match self.same_as_on_hearth(local.node, &m.root_remote, &mut pairs)? {
                Ok(()) => Taken::Adopt(pairs),
                Err(Some(unhashed)) => Taken::NotYet(Some(unhashed)),
                Err(None) => listed,
            },
        )
    }

    /// Whether every item in the local folder `dir` is Hearth's at the same
    /// path below the entry `on_hearth` (Q1): at the same exact name (NFC,
    /// as Hearth compares names: contract (o); never the volume's key), a
    /// file with the same known hash, a folder that is a folder there and
    /// holds the same, each Hearth item not yet linked to anything on the
    /// disk. `Err` when not: with the first local file found not hashed
    /// yet, if that is all that keeps it from being told, else nothing (an
    /// item differs or Hearth lacks it). A hash Hearth does not know is no
    /// proof (R27): that file differs. A node busy with an operation
    /// cannot be told yet either. `pairs` gathers each local node with
    /// its Hearth node.
    fn same_as_on_hearth(
        &self,
        dir: NodeId,
        on_hearth: &RemoteId,
        pairs: &mut Vec<(NodeId, NodeId)>,
    ) -> StoreResult<Result<(), Option<NodeId>>> {
        let mut theirs: BTreeMap<String, NodeRecord> = BTreeMap::new();
        for n in self.store.remote_children(on_hearth)? {
            if let Some(r) = self.store.node(n)?
                && let Some(rr) = &r.remote
            {
                theirs.insert(to_nfc(&rr.name), r.clone());
            }
        }
        let mut unhashed = None;
        for c in self.store.local_children(dir)? {
            let Some(rec) = self.store.node(c)? else {
                continue;
            };
            let Some(l) = &rec.local else {
                continue;
            };
            let Some(other) = l.name.as_str().and_then(|n| theirs.get(&to_nfc(n))) else {
                return Ok(Err(None));
            };
            let Some(r) = other.remote.as_ref() else {
                return Ok(Err(None));
            };
            if other.local.is_some()
                || other.synced.is_some()
                || rec.remote.is_some()
                || rec.synced.is_some()
            {
                return Ok(Err(None));
            }
            if self.busy(c) || self.busy(other.node) {
                return Ok(Err(Some(c)));
            }
            match (l.kind, r.kind) {
                (Kind::File, Kind::File) => match (l.hash, r.hash) {
                    (None, _) => unhashed = unhashed.or(Some(c)),
                    (Some(a), Some(b)) if a == b => {}
                    _ => return Ok(Err(None)),
                },
                (Kind::Folder, Kind::Folder) => match self.same_as_on_hearth(c, &r.id, pairs)? {
                    Ok(()) => {}
                    Err(Some(u)) => unhashed = unhashed.or(Some(u)),
                    Err(None) => return Ok(Err(None)),
                },
                _ => return Ok(Err(None)),
            }
            pairs.push((c, other.node));
        }
        Ok(match unhashed {
            None => Ok(()),
            Some(u) => Err(Some(u)),
        })
    }

    /// A local-only item and a Hearth-only item at one place (3.5,
    /// creations): equal files and two folders become one node; otherwise
    /// the file steps aside as a conflict copy on its own side. `me` is the
    /// node being planned: a step that acts on the other node is left to
    /// that node's own decision, and this one waits for it.
    fn pair(&self, local: &NodeRecord, remote: &NodeRecord, me: NodeId) -> StoreResult<Decision> {
        let aside = |on: &NodeRecord, op: PlannedOp| {
            if on.node == me {
                Decision::Op(op)
            } else {
                Decision::Wait(Some(on.node))
            }
        };
        let (Some(l), Some(r)) = (&local.local, &remote.remote) else {
            return Ok(Decision::Wait(None));
        };
        if self.busy(local.node) {
            return Ok(Decision::Wait(Some(local.node)));
        }
        if self.busy(remote.node) {
            return Ok(Decision::Wait(Some(remote.node)));
        }
        match self.mount_place_taken(local, remote.node)? {
            Taken::Listed(why) => {
                // The person's folder is listed, once (the held-folder
                // ruling: the folder's one listing covers what waits on
                // it). The mount's root waits for that folder, unlisted,
                // and looks again when it changes or goes.
                if me == remote.node {
                    return Ok(Decision::Wait(Some(local.node)));
                }
                return Ok(Decision::Problem(ProblemKind::MountPlaceTaken, why));
            }
            // Decided again when the file inside is hashed, or (the
            // listing not whole) when anything is done.
            Taken::NotYet(on) => return Ok(Decision::Wait(on)),
            Taken::Adopt(pairs) => {
                return Ok(Decision::Record(
                    self.adopt_mount_folder(local, remote, &pairs)?,
                ));
            }
            Taken::Free => {}
        }
        match (l.kind, r.kind) {
            (Kind::Folder, Kind::Folder) => Ok(Decision::Record(self.merge(local, remote)?)),
            (Kind::File, Kind::File) => match (l.hash, r.hash) {
                (None, _) => Ok(Decision::NotReady),
                (Some(h), Some(rh)) if h == rh => Ok(Decision::Record(self.merge(local, remote)?)),
                // Hearth does not know its file's hash: the two become one
                // node without a base, whose next step downloads Hearth's
                // file to the temporary place and compares before anything
                // is decided: equal, the local file was right; different,
                // it is kept beside Hearth's as a conflict copy (6.8, R22
                // part 2). Stepping the local file aside unseen would make
                // a copy of every file after a resync.
                (Some(_), None) => Ok(Decision::Record(self.merge(local, remote)?)),
                (Some(_), Some(_)) => Ok(aside(local, PlannedOp::new(OpKind::ConflictAsideLocal))),
            },
            (Kind::File, Kind::Folder) => {
                Ok(aside(local, PlannedOp::new(OpKind::ConflictAsideLocal)))
            }
            (Kind::Folder, Kind::File) if remote.node == me => {
                Ok(self.aside_on_hearth(remote, local.node))
            }
            (Kind::Folder, Kind::File) => Ok(Decision::Wait(Some(remote.node))),
        }
    }

    /// Whether `folder` is a new folder of the person's and `file` a
    /// synced file gone from the device that Hearth still holds, in a
    /// mount that lets the device rename it: the two sides of a file the
    /// person replaced with a folder (the ruling of 2026-12-15). Whether
    /// they want one name is the caller's to know.
    fn folder_put_in_place_of_hearths_file(&self, folder: &NodeRecord, file: &NodeRecord) -> bool {
        let new_folder = folder.remote.is_none()
            && folder.synced.is_none()
            && folder
                .local
                .as_ref()
                .is_some_and(|l| l.kind == Kind::Folder);
        let replaced_file = file.local.is_none()
            && file.synced.as_ref().is_some_and(|s| s.kind == Kind::File)
            && file.remote.as_ref().is_some_and(|r| r.kind == Kind::File);
        new_folder
            && replaced_file
            && self
                .mounts
                .get(&file.mount)
                .is_some_and(|m| m.perms.allows(Perms::DELETE | Perms::CREATE))
    }

    /// Hearth's file steps aside for a folder of its name on the device:
    /// its own entry is renamed to a conflict copy's name on Hearth (R11),
    /// with its condition. Listed instead where the mount allows no such
    /// rename, and looked at again when the folder (`holder`) changes or
    /// goes: listed without that, the file stayed `name_clash` after the
    /// person moved the folder off the name (the simulator's seed 20841).
    fn aside_on_hearth(&self, remote: &NodeRecord, holder: NodeId) -> Decision {
        let Some(r) = &remote.remote else {
            return Decision::Wait(None);
        };
        let Some(m) = self.mounts.get(&remote.mount) else {
            return Decision::Wait(None);
        };
        if !m.perms.allows(Perms::DELETE | Perms::CREATE) {
            self.blockers.borrow_mut().insert(remote.node, holder);
            return Decision::Problem(
                ProblemKind::NameClash,
                "a file on Hearth has this folder's name, in a read-only folder".into(),
            );
        }
        match file_condition(r) {
            Some(c) => Decision::Op(PlannedOp::new(OpKind::ConflictAsideRemote).cond(c)),
            None => Decision::Wait(None),
        }
    }

    /// Q1's adoption, whole: the folder `local` and every item below it
    /// (`pairs`, each local node with its Hearth node, as compared) become
    /// the Hearth nodes they equal, each with its base (the content both
    /// sides hold, by the hash compared), in one batch. Nothing is left
    /// for a later pass to pair, so an edit made after the comparison is
    /// an edit of a synced file, never a create on both sides whose
    /// conflict copy would go up into the share (review 2026-11-29 delta,
    /// F7). Children before their folder: a local picture is moved onto
    /// its Hearth node under the folder's Hearth node, then the local node
    /// is forgotten.
    fn adopt_mount_folder(
        &self,
        local: &NodeRecord,
        remote: &NodeRecord,
        pairs: &[(NodeId, NodeId)],
    ) -> StoreResult<Vec<Write>> {
        let to: BTreeMap<NodeId, NodeId> = pairs.iter().copied().collect();
        let mut w = Vec::new();
        self.adopt_one(local.node, remote.node, None, &to, &mut w)?;
        Ok(w)
    }

    /// `adopt_mount_folder` for one pair, and first for what the local
    /// node holds: `parent` is the Hearth node its local picture goes
    /// under (none: where it is, for the folder at the mount's place).
    fn adopt_one(
        &self,
        l: NodeId,
        r: NodeId,
        parent: Option<NodeId>,
        to: &BTreeMap<NodeId, NodeId>,
        w: &mut Vec<Write>,
    ) -> StoreResult<()> {
        for c in self.store.local_children(l)? {
            if let Some(&cr) = to.get(&c) {
                self.adopt_one(c, cr, Some(r), to, w)?;
            }
        }
        let (Some(lrec), Some(rrec)) = (self.store.node(l)?, self.store.node(r)?) else {
            return Ok(());
        };
        let (Some(lp), Some(rp)) = (lrec.local, rrec.remote) else {
            return Ok(());
        };
        let mut moved = lp.clone();
        moved.node = r;
        if parent.is_some() {
            moved.parent = parent;
        }
        let name = lp.name.as_str().map_or_else(|| rp.name.clone(), to_nfc);
        w.push(Write::DelLocal(l));
        w.push(Write::PutLocal(moved.clone()));
        w.push(Write::DelNode(l));
        w.push(Write::PutSynced(SyncedRow::of_disk(
            r,
            moved.parent,
            name,
            &lp,
            rp.etag.clone(),
        )));
        w.push(Write::MarkDirty(r));
        Ok(())
    }

    /// The writes that make a local-only node and a Hearth-only node one:
    /// the local picture (and the local children of a folder) move to the
    /// Hearth node, and the local node is forgotten.
    ///
    /// The bases that name the local node as their folder move with it:
    /// a folder whose own base was dropped (Hearth moved it into another
    /// mount, where it is a new entry) still holds its children's bases,
    /// and the node forgotten with them under it broke the store's
    /// promise; the step failed on it for good (the twelfth review, F3:
    /// a folder moved alike on both sides into a share, out of a folder
    /// Hearth removed).
    fn merge(&self, local: &NodeRecord, remote: &NodeRecord) -> StoreResult<Vec<Write>> {
        let Some(l) = &local.local else {
            return Ok(Vec::new());
        };
        let mut w = Vec::new();
        let kids = self.store.local_children(local.node)?;
        for c in &kids {
            if let Some(cl) = self.store.node(*c)?.and_then(|r| r.local) {
                let mut cl = cl;
                cl.parent = Some(remote.node);
                w.push(Write::PutLocal(cl));
                w.push(Write::MarkDirty(*c));
            }
        }
        // Not marked to be planned again for the base alone: a child whose
        // base moves is marked already, by the loop above (its local
        // picture moves too) or by the scan that saw it leave the folder
        // or go (the thirteenth review, F4: no scene told the mark from
        // its absence).
        for c in self.store.synced_children(local.node)? {
            if let Some(mut cs) = self.store.node(c)?.and_then(|r| r.synced) {
                cs.parent = Some(remote.node);
                w.push(Write::PutSynced(cs));
            }
        }
        w.push(Write::DelLocal(local.node));
        let mut moved = l.clone();
        moved.node = remote.node;
        w.push(Write::PutLocal(moved));
        w.push(Write::DelNode(local.node));
        w.push(Write::MarkDirty(remote.node));
        Ok(w)
    }

    /// The writes that leave a synced folder's old place on the device to
    /// nodes of their own, while the folder's node keeps only its entry, at
    /// the place Hearth moved it to (R44 widened, the lead's ruling of
    /// 2026-11-30: a kept folder becomes a folder Hearth moved onto its
    /// name, and Hearth's contents come into it by the ordinary rows).
    ///
    /// The old folder passes to a new node with its local picture and its
    /// base, which has no entry, so it reads as deleted on Hearth and goes
    /// once empty. Each file in it that the device left as it was synced
    /// (its content its base's) passes the same way, its node keeping only
    /// its entry: that entry then meets what the kept folder holds as a
    /// creation does (equal content adopted, different content a conflict
    /// copy, nothing there a download), and the old copy goes as an item
    /// Hearth deleted. Every other item keeps its node and its entry and
    /// follows by a move on the disk (review 2026-12-01 delta, H3, each
    /// case tested in `tests/delta_review5.rs`):
    ///
    /// - a file the device changed: its change goes up as the entry's next
    ///   version, as with no move (passed on, it met Hearth's unchanged
    ///   copy as a creation and went up beside it as a conflict copy);
    /// - a folder: it moves whole, with what is in it, ignored items
    ///   among them, as any folder Hearth moves does (passed on, its
    ///   ignored items stayed behind at the old place, listed, and each
    ///   file in it moved on its own);
    /// - an item the person moved into the folder (its base elsewhere):
    ///   it is not the folder's, and the person's move stands (passed on,
    ///   its base was rewritten into the old folder and the move undone).
    fn leave_old_place(&self, rec: &NodeRecord) -> StoreResult<Vec<Write>> {
        let (Some(l), Some(_)) = (&rec.local, &rec.synced) else {
            return Ok(Vec::new());
        };
        let mut w = Vec::new();
        // Everything in it now holds the new node (`split_with_base`); an
        // item left as synced passes once more, to meet the kept folder.
        let old = self.split_with_base(rec, l.parent, &mut w)?;
        for c in self.store.local_children(rec.node)? {
            let Some(crec) = self.store.node(c)? else {
                continue;
            };
            let (Some(cl), Some(cs)) = (&crec.local, &crec.synced) else {
                continue;
            };
            let unchanged_file = cl.kind == Kind::File && cl.hash.is_some() && cl.hash == cs.hash;
            if unchanged_file && cs.parent == Some(rec.node) && crec.remote.is_some() {
                self.split_with_base(&crec, Some(old), &mut w)?;
            }
        }
        Ok(w)
    }

    /// Moves a node's local picture and its base to a new node under
    /// `parent` (the base with no entry of Hearth's, so read as deleted
    /// there), with what the picture holds; the node keeps its entry
    /// alone. What is below follows: its local pictures, and its bases
    /// that were in the node, now in the new one. Returns the new node.
    fn split_with_base(
        &self,
        rec: &NodeRecord,
        parent: Option<NodeId>,
        w: &mut Vec<Write>,
    ) -> StoreResult<NodeId> {
        let new = NodeId(self.next_node.get());
        self.next_node.set(new.0 + 1);
        let mount = match parent {
            Some(p) => self
                .store
                .node(p)?
                .map(|r| r.mount)
                .unwrap_or(rec.mount.clone()),
            None => rec.mount.clone(),
        };
        w.push(Write::PutNode(new, mount));
        if let Some(l) = &rec.local {
            // What is in it first, then the old row, then the new one (a
            // row with children cannot go, nor can two hold one name).
            for c in self.store.local_children(rec.node)? {
                let Some(crec) = self.store.node(c)? else {
                    continue;
                };
                if let Some(mut cl) = crec.local {
                    cl.parent = Some(new);
                    w.push(Write::PutLocal(cl));
                }
                if let Some(mut cs) = crec.synced
                    && cs.parent == Some(rec.node)
                {
                    cs.parent = Some(new);
                    w.push(Write::PutSynced(cs));
                }
                w.push(Write::MarkDirty(c));
            }
            let mut moved = l.clone();
            moved.node = new;
            moved.parent = parent.or(l.parent);
            w.push(Write::DelLocal(rec.node));
            w.push(Write::PutLocal(moved));
        }
        if let Some(s) = &rec.synced {
            let mut base = s.clone();
            base.node = new;
            if parent.is_some() && rec.local.as_ref().and_then(|l| l.parent) != parent {
                base.parent = parent;
            }
            // The new node holds no entry, so nothing of Hearth's marks
            // the copy as kept in Hearth's trash: what leaves the disk of
            // it goes by I1's rule for an item Hearth keeps nothing of.
            // (A node with an entry has neither mark today: they are set
            // where its entry goes and cleared where its id comes back,
            // remote_sync.rs; R-R44d is equivalent for that reason. The
            // writes say the rule for the new node.)
            base.trashed = None;
            base.removed_alone = false;
            w.push(Write::PutSynced(base));
            w.push(Write::DelSynced(rec.node));
        }
        w.push(Write::MarkDirty(new));
        w.push(Write::MarkDirty(rec.node));
        Ok(new)
    }

    /// The node of an item only on the device passed to the mount of the
    /// folder it is in on the disk, when that is another mount this device
    /// knows (and the item is not a copy the engine made beside its entry
    /// in a held folder, which stays in the entry's mount); `None` when it
    /// is counted where it belongs.
    fn pass_to_its_folders_mount(&self, rec: &NodeRecord) -> StoreResult<Option<Decision>> {
        if let Some(p) = rec.local.as_ref().and_then(|l| l.parent)
            && let Some(prec) = self.store.node(p)?
            && prec.mount != rec.mount
            && self.mounts.contains_key(&prec.mount)
            && !self.is_a_held_copy_beside_an_entry(rec)?
        {
            return Ok(Some(Decision::Record(vec![
                Write::PutNode(rec.node, prec.mount),
                Write::MarkDirty(rec.node),
            ])));
        }
        Ok(None)
    }

    /// The writes that give a node's local picture a node of its own (a
    /// retype, a move into another mount).
    fn split_local(&self, rec: &NodeRecord) -> StoreResult<Decision> {
        let Some(l) = &rec.local else {
            return Ok(Decision::Clean);
        };
        let new = NodeId(self.next_node.get());
        self.next_node.set(new.0 + 1);
        let mount = match l.parent {
            Some(p) => self
                .store
                .node(p)?
                .map(|r| r.mount)
                .unwrap_or(rec.mount.clone()),
            None => rec.mount.clone(),
        };
        let mut w = vec![Write::PutNode(new, mount)];
        for c in self.store.local_children(rec.node)? {
            if let Some(mut cl) = self.store.node(c)?.and_then(|r| r.local) {
                cl.parent = Some(new);
                w.push(Write::PutLocal(cl));
                w.push(Write::MarkDirty(c));
            }
        }
        w.push(Write::DelLocal(rec.node));
        let mut moved = l.clone();
        moved.node = new;
        w.push(Write::PutLocal(moved));
        w.push(Write::MarkDirty(new));
        w.push(Write::MarkDirty(rec.node));
        Ok(Decision::Record(w))
    }

    /// Records what both sides agree on: the place, and the content when the
    /// two hashes are equal.
    fn adopt(&self, rec: &NodeRecord, s: &SyncedRow) -> Decision {
        let (Some(l), Some(r)) = (&rec.local, &rec.remote) else {
            return Decision::Wait(None);
        };
        let Some(place) = self.local_place(rec) else {
            return Decision::Wait(None);
        };
        let mut s2 = s.clone();
        s2.parent = place.parent;
        s2.name = place.name;
        if l.kind == Kind::Folder || (l.hash.is_some() && l.hash == r.hash) {
            s2.hash = l.hash;
            s2.size = l.size;
            s2.remote_etag.clone_from(&r.etag);
            s2.local_file_id = l.file_id;
            s2.local_mtime_ns = l.mtime_ns;
            s2.exec = l.exec;
        }
        Decision::Record(vec![Write::PutSynced(s2), Write::MarkDirty(rec.node)])
    }

    /// The first base of a node linked on both sides with equal content.
    fn adopt_new(&self, rec: &NodeRecord) -> Decision {
        let (Some(l), Some(r)) = (&rec.local, &rec.remote) else {
            return Decision::Wait(None);
        };
        let Some(place) = self.local_place(rec) else {
            return Decision::Wait(None);
        };
        Decision::Record(vec![
            Write::PutSynced(SyncedRow::of_disk(
                rec.node,
                place.parent,
                place.name,
                l,
                r.etag.clone(),
            )),
            Write::MarkDirty(rec.node),
        ])
    }

    /// Forgets a node gone from both sides, once nothing hangs below it.
    /// A mount's root is never forgotten while its mount is known.
    fn drop_node(&self, rec: &NodeRecord) -> StoreResult<Decision> {
        if self.mounts.values().any(|m| m.root_node == rec.node) {
            return Ok(Decision::Clean);
        }
        // Children go first; wait for one of them (its removal wakes this).
        if let Some(c) = self.store.local_children(rec.node)?.first() {
            return Ok(Decision::Wait(Some(*c)));
        }
        let synced_kids = self.store.synced_children(rec.node)?;
        if let Some(c) = synced_kids.first() {
            // Children whose base still names this folder while neither side
            // has them here any more (moved away on both sides, one move
            // listed because it cannot be done: a name clash, a name this
            // device cannot hold) would keep it for ever. Their base is
            // forgotten: a node without a base and present on both sides is
            // compared by content (equal adopted, different kept as a
            // conflict copy), and one present on one side is only copied to
            // the other; neither is ever deleted because of it. Then this
            // folder can go.
            let mut forget = Vec::new();
            for k in &synced_kids {
                if self.busy(*k) {
                    return Ok(Decision::Wait(Some(*k)));
                }
                let Some(kr) = self.store.node(*k)? else {
                    continue;
                };
                let local_here = kr
                    .local
                    .as_ref()
                    .is_some_and(|l| l.parent == Some(rec.node));
                let remote_here = match kr.remote.as_ref().and_then(|r| r.parent.clone()) {
                    Some(p) => self.store.node_by_remote(&p)? == Some(rec.node),
                    None => false,
                };
                if local_here || remote_here {
                    return Ok(Decision::Wait(Some(*c)));
                }
                // One that a side moved out of this folder before the other
                // removed it (R8) takes the bases of what is below it along.
                // Kept, they said of each folder in it that it had been
                // synced and the person had removed it: the moved folder
                // stayed, and what was in it was removed (E128).
                let gone = match (&kr.local, &kr.remote) {
                    (None, Some(_)) => Some(Side::Local),
                    (Some(_), None) => Some(Side::Remote),
                    _ => None,
                };
                if let Some(gone) = gone {
                    match self.bases_below(&kr, gone)? {
                        Ok(w) => forget.extend(w),
                        Err(busy) => return Ok(Decision::Wait(Some(busy))),
                    }
                } else {
                    forget.push(Write::DelSynced(*k));
                    forget.push(Write::MarkDirty(*k));
                }
            }
            forget.push(Write::MarkDirty(rec.node));
            return Ok(Decision::Record(forget));
        }
        if let Some(r) = &rec.remote
            && let Some(c) = self.store.remote_children(&r.id)?.first()
        {
            return Ok(Decision::Wait(Some(*c)));
        }
        Ok(Decision::Record(vec![Write::DelNode(rec.node)]))
    }

    /// The folder that must leave `node` for `node` to go into `inside`
    /// (a folder that is, on disk, inside it; `local_cycle`): of the
    /// folders on the way down from `node` to `inside` (its child on that
    /// way first, `inside` last), the first whose place on Hearth is out
    /// of `node` (its move takes it, and what is below it, out of the
    /// way); where none is, its child on that way. None where `inside` is
    /// not inside it.
    ///
    /// E82: the person moves `a` into `b` and `b` into `c`, Hearth moves
    /// `c` into `a`, makes a new `c` and moves `b` into it: `b`, the child
    /// on the way down from the old `c` to `a`, leaves. The tenth review's
    /// search (every small circle of folder moves, F4): Hearth moves `a`,
    /// not `b`, into the new `c`; `b` stays in the old `c`, and waited on,
    /// it never moved, the circle was not seen, and four nodes were listed
    /// `Stuck`. What leaves is `a`, deeper down the way.
    fn child_on_the_way(
        &self,
        node: NodeId,
        inside: Option<NodeId>,
    ) -> StoreResult<Option<NodeId>> {
        let Some(way) = self.way_up(node, inside)? else {
            return Ok(None);
        };
        // A folder at its place on Hearth has its folder on the disk there
        // too, `node` or one inside it, so "out of `node`" alone tells the
        // ones that leave (the eleventh review's m13: a test that its place
        // differs as well was this one again).
        for &c in way.iter().rev() {
            let Some(rec) = self.store.node(c)? else {
                continue;
            };
            if let Some(there) = self.remote_place(&rec)?
                && !self.local_cycle(node, there.parent)?
            {
                return Ok(Some(c));
            }
        }
        Ok(way.last().copied())
    }

    /// The folders on the disk on the way up from `inside` to `node`'s
    /// child, `inside` first; none where `inside` is not inside `node`.
    fn way_up(&self, node: NodeId, inside: Option<NodeId>) -> StoreResult<Option<Vec<NodeId>>> {
        let mut way = Vec::new();
        let mut cur = inside;
        for _ in 0..100_000 {
            let Some(c) = cur else {
                break;
            };
            way.push(c);
            let up = self
                .store
                .node(c)?
                .and_then(|r| r.local)
                .and_then(|l| l.parent);
            if up == Some(node) {
                return Ok(Some(way));
            }
            cur = up;
        }
        Ok(None)
    }

    /// Whether putting `node` into `parent` on disk would put a folder
    /// into itself.
    fn local_cycle(&self, node: NodeId, parent: Option<NodeId>) -> StoreResult<bool> {
        let mut cur = parent;
        let mut guard = 0;
        while let Some(p) = cur {
            if p == node {
                return Ok(true);
            }
            guard += 1;
            if guard > 100_000 {
                return Ok(true);
            }
            cur = self
                .store
                .node(p)?
                .and_then(|r| r.local)
                .and_then(|l| l.parent);
        }
        Ok(false)
    }

    /// Whether the move the person made of this node on the device will be
    /// sent to Hearth, so that it leaves its name there. Not when the
    /// device undoes it instead: the rights refuse it (R18), or it would
    /// put a folder into itself on Hearth against a move made there (3.5,
    /// C: Hearth's place wins); nor when Hearth refuses the name it was
    /// given (it stays, listed, R10). An item that waits for its name on
    /// Hearth behind such a holder would wait for ever; it steps aside
    /// instead.
    fn local_move_is_sent(&self, rec: &NodeRecord) -> StoreResult<bool> {
        if let Some(known) = self.sent.borrow().get(&rec.node) {
            return Ok(*known);
        }
        let answer = self.compute_local_move_is_sent(rec)?;
        self.sent.borrow_mut().insert(rec.node, answer);
        Ok(answer)
    }

    /// `local_move_is_sent`, worked out.
    fn compute_local_move_is_sent(&self, rec: &NodeRecord) -> StoreResult<bool> {
        if self.refused_moves.contains(&rec.node) {
            return Ok(false);
        }
        if self
            .mounts
            .get(&rec.mount)
            .is_some_and(|m| !m.perms.allows(Perms::DELETE | Perms::CREATE))
        {
            return Ok(false);
        }
        let Some(place) = self.local_place(rec) else {
            return Ok(false);
        };
        // A name Hearth refuses: the item stays where the person put it,
        // listed, and keeps its place on Hearth (the twelfth review's F5,
        // scene J: a folder waiting on Hearth's side for it was listed
        // `Stuck`).
        if rec
            .local
            .as_ref()
            .is_some_and(|l| remote_refusal(&l.name, self.name_bytes_max).is_some())
        {
            return Ok(false);
        }
        Ok(!matches!(
            self.remote_cycle(rec.node, place.parent)?,
            RemoteCycle::MovedOnHearth
        ))
    }

    /// Whether putting `node` into `parent` on Hearth would put a folder
    /// into itself, and if so what the folders on the way up from
    /// `parent` to `node` (in Hearth's picture) say about it: one that
    /// Hearth moved since the base makes it a move against a move; else
    /// the nearest one that the device moved elsewhere, by a move that
    /// will be sent, is the one to wait for; with none such, Hearth's
    /// place wins as for a move against a move.
    fn remote_cycle(&self, node: NodeId, parent: Option<NodeId>) -> StoreResult<RemoteCycle> {
        let mut chain = Vec::new();
        let mut cur = parent;
        let mut found = false;
        while let Some(p) = cur {
            if p == node {
                found = true;
                break;
            }
            if chain.len() > 100_000 {
                // A remote picture this deep is broken; treat it as the
                // cycle case, which moves nothing on Hearth.
                return Ok(RemoteCycle::MovedOnHearth);
            }
            let rec = self.store.node(p)?;
            let rparent = match rec
                .as_ref()
                .and_then(|r| r.remote.as_ref())
                .and_then(|r| r.parent.clone())
            {
                Some(rid) => self.store.node_by_remote(&rid)?,
                None => None,
            };
            chain.push((p, rec, rparent));
            cur = rparent;
        }
        if !found {
            return Ok(RemoteCycle::None);
        }
        // A folder on the way that an operation of this device has moved on
        // Hearth and not recorded yet (a circle's member, under its
        // transient name or already at its place): that move is nobody
        // else's, and where the folder ends is known when the operation
        // does. Taken for a move made on Hearth, it undid the person's own
        // move of `node` (E126).
        for (p, rec, _) in &chain {
            if self.busy(*p)
                && let Some(rec) = rec
                && rec.synced.is_some()
                && self.remote_place(rec)? != view::base_place(rec)
            {
                return Ok(RemoteCycle::WaitsFor(*p));
            }
        }
        if chain.iter().any(|(_, rec, rp)| {
            rec.as_ref()
                .and_then(|r| r.synced.as_ref())
                .is_some_and(|s| s.parent != *rp)
        }) {
            return Ok(RemoteCycle::MovedOnHearth);
        }
        // The folder to wait for is one whose move on the device will be
        // sent, so that it leaves on Hearth: Hearth has it where the base
        // has it (renamed there too, the two moves meet and Hearth's place
        // wins), and the move is not undone (`local_move_is_sent`). Any
        // other never leaves there: waiting for it was waiting for ever (the
        // eleventh review's F1: the person moves `b/r` into `a/p` and `b`
        // into it, Hearth moves `a` into `b/r`; `r` goes back into `b` on
        // the device, `b` waited for `r` on Hearth and `r` for `b` on the
        // disk, three folders listed `Stuck`). With none such, the cycle
        // stands against Hearth's tree and Hearth's place wins (3.5, C).
        // This asks the same of folders strictly below `node` on Hearth,
        // each asking only of folders below itself, so it ends.
        for (p, rec, rp) in &chain {
            if let Some(rec) = rec
                && rec.local.as_ref().is_some_and(|l| l.parent != *rp)
                && self.remote_place(rec)? == view::base_place(rec)
                && self.local_move_is_sent(rec)?
            {
                return Ok(RemoteCycle::WaitsFor(*p));
            }
        }
        Ok(RemoteCycle::MovedOnHearth)
    }
}

/// What stands between a local move and Hearth when the move would put a
/// folder into itself there (`Planner::remote_cycle`).
enum RemoteCycle {
    /// No cycle: the move can be sent.
    None,
    /// A folder on the way moved on Hearth since the base (or no move on
    /// the device that will be sent explains the cycle): Hearth's place
    /// wins (3.5, C).
    MovedOnHearth,
    /// This folder, moved by the person on the device by a move that will
    /// be sent, still holds the target inside the moving one on Hearth:
    /// its move goes first.
    WaitsFor(NodeId),
}

/// Edit and move flags to the table's change kind.
fn combine(edited: bool, moved: bool) -> FileChange {
    match (edited, moved) {
        (false, false) => FileChange::None,
        (true, false) => FileChange::Edit,
        (false, true) => FileChange::Move,
        (true, true) => FileChange::Both,
    }
}

/// The condition for writing over or removing a file Hearth reported: its
/// etag, or its hash when (against the contract) no etag was given.
#[must_use]
pub fn file_condition(r: &crate::tree::RemoteRow) -> Option<Condition> {
    match (&r.etag, r.hash) {
        (Some(e), _) => Some(Condition::IfMatch(e.clone())),
        (None, Some(h)) => Some(Condition::IfHash(h)),
        (None, None) => None,
    }
}

fn hold_reason(r: HoldRefusal) -> &'static str {
    match r {
        HoldRefusal::Character => "this device cannot hold a character of the name",
        HoldRefusal::TrailingDotOrSpace => {
            "this device cannot hold a name ending in a dot or space"
        }
        HoldRefusal::ReservedDevice => "this device keeps the name for itself",
        HoldRefusal::TooLong => "the name is too long for this device",
        HoldRefusal::EngineName => "the name is the sync engine's own",
    }
}

fn refusal_reason(r: RemoteRefusal) -> &'static str {
    match r {
        RemoteRefusal::NotUtf8 => "not_utf8",
        RemoteRefusal::Empty => "empty",
        RemoteRefusal::Dot => "dot",
        RemoteRefusal::TooLong => "too_long",
        RemoteRefusal::Separator => "separator",
        RemoteRefusal::Control => "control",
        RemoteRefusal::Blank => "blank",
        RemoteRefusal::Reserved => "reserved",
    }
}
