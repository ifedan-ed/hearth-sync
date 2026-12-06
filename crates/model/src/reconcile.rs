//! The reference three-way merge: from the synced tree (base), one
//! device's tree (local) and Hearth's tree (remote), the trees that must
//! result once that device and Hearth have settled.
//!
//! Written from docs/sync.md 3.5 (the decision table), 3.5.1 (conflict
//! copies), 3.8 (names) and docs/sync-api.md 13, as directly as the
//! author could, with no thought for speed. It does not plan operations;
//! it states the end. The engine's planner reaching another end is a bug
//! in one of the two, settled against the plan (sync.md 7.2).
//!
//! The stages, in order, each one a paragraph of the plan:
//!
//! 1. classify each side's change of every node (3.5, the list of kinds);
//! 2. decide each node by the table (files, folders, creations);
//! 3. permissions of the remote side (3.5, "Permissions");
//! 4. names Hearth refuses stay local (3.8, last rule);
//! 5. moves that would make a cycle: Hearth's wins (3.5, C);
//! 6. a folder survives when anything placed in it survives (3.5, F, G);
//! 7. two nodes wanting one name on Hearth (3.5, "Creations");
//! 8. what this device cannot hold or cannot tell apart (3.8).
//!
//! Invariants of this module:
//!
//! - [`reconcile`] is a pure function of its arguments. It reads no
//!   clock and no randomness, and walks only ordered maps, so the same
//!   trees give the same outcome on every run (I13).
//! - It never panics: trees it cannot read give a [`ModelError`]. Every
//!   loop ends: it either has a stated bound, past which it gives an
//!   error, or only ever adds to a finite set.
//! - Given well-formed trees and a remote tree named in NFC, both trees
//!   of the outcome are well formed (every parent a folder of the same
//!   tree, no loops), no two nodes of Hearth's tree have one name in one
//!   folder, and every name of Hearth's tree is in NFC.
//! - A node the outcome lists is never changed on the side that keeps
//!   it, and every conflict copy in [`Settled::copies`] is in the trees.
//! - The decision tables are data, one arm per cell with the plan's
//!   words beside it; a rule that is not in a table names its paragraph
//!   or ruling where it is applied.

use std::collections::{BTreeMap, BTreeSet};

use crate::name::{
    DeviceRefusal, HEARTH_NAME_BYTES_MAX, HearthRefusal, Stamp, Volume, conflict_name,
    device_refuses, hearth_refuses_local, is_engine_name, nfc, one_name_key, volume_key,
};
use crate::tree::{IdTree, Kind, Node, NodeId, ROOT};

/// Rights bits of a mount (sync-api 4, `perms`; 5.2 says what each
/// operation needs).
pub mod perms {
    /// Read: the feed, listings, contents.
    pub const READ: u8 = 1;
    /// Replace a file's content.
    pub const UPDATE: u8 = 2;
    /// Create a file or folder, be the target of a move.
    pub const CREATE: u8 = 4;
    /// Delete, be the source of a move.
    pub const DELETE: u8 = 8;
    /// Everything (the home mount).
    pub const ALL: u8 = 31;
}

/// A mount as the merge needs it: the folder at its top and the rights
/// the person has in all of it (rights are per mount in version 1,
/// sync-api 5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountRule {
    /// The node at the mount's top ([`ROOT`] for the home mount).
    pub root: NodeId,
    /// The rights bits, see [`perms`].
    pub perms: u8,
}

/// Who the device is and what its disk can do: everything about the
/// device the outcome depends on.
#[derive(Debug, Clone)]
pub struct DeviceContext {
    /// The device's name given at sign-in, for conflict copy names
    /// (3.5.1).
    pub device: String,
    /// The device's offset from UTC in seconds: conflict copies carry
    /// local time (3.5.1).
    pub utc_offset_secs: i64,
    /// The volume the sync root is on (3.8).
    pub volume: Volume,
    /// The mounts below the root, with their rights. A node in no listed
    /// mount has every right (the home mount).
    pub mounts: Vec<MountRule>,
    /// Hearth's entries the change feed showed removed by a marker of
    /// their own (sync-api 6.3, 6.10: a delete leaves "one gone for the
    /// folder; nothing for what was in it"), as opposed to taken along
    /// with a folder above them. R8 keeps a node only where it was
    /// deleted "only because its folder was" (3.5); an entry Hearth
    /// removed by itself first is row D or its mirror, whatever happened
    /// to its folder after (the lead's ruling on seed 26800). Ids are
    /// never given out twice (R22 part 1), so the set may hold the whole
    /// run's; an entry that comes back leaves it.
    pub removed_alone: BTreeSet<NodeId>,
}

/// How one side changed one node against the base (3.5, the list).
/// A type change never appears: a node keeps its kind for life, so a
/// retype is a `Delete` of one id and a `Create` of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Change {
    /// Not in the base and not on this side.
    Absent,
    /// Same as base.
    None,
    /// Content differs from base (files only).
    Edit,
    /// Parent or name differs from base.
    Move,
    /// Edit and move.
    Both,
    /// In base, absent now.
    Delete,
    /// Absent in base, present now.
    Create,
}

impl Change {
    fn code(self) -> &'static str {
        match self {
            Change::Absent => "absent",
            Change::None => "none",
            Change::Edit => "edit",
            Change::Move => "move",
            Change::Both => "both",
            Change::Delete => "delete",
            Change::Create => "create",
        }
    }

    fn moves(self) -> bool {
        matches!(self, Change::Move | Change::Both)
    }
}

/// Classifies one side's change of one node. `nfc_names` is true for the
/// device side: there "the same name in another form is the same file"
/// (3.8), so a name is compared in NFC; on Hearth names are compared
/// exactly (sync-api 13). A case-only change is a move on both sides
/// (3.8: "A case-only rename ... is a rename").
#[must_use]
pub fn classify(base: Option<&Node>, now: Option<&Node>, nfc_names: bool) -> Change {
    match (base, now) {
        (None, None) => Change::Absent,
        (None, Some(_)) => Change::Create,
        (Some(_), None) => Change::Delete,
        (Some(b), Some(n)) => {
            let renamed = if nfc_names {
                nfc(&b.name) != nfc(&n.name)
            } else {
                b.name != n.name
            };
            let moved = b.parent != n.parent || renamed;
            let edited = !b.kind.same_content(&n.kind);
            match (edited, moved) {
                (false, false) => Change::None,
                (true, false) => Change::Edit,
                (false, true) => Change::Move,
                (true, true) => Change::Both,
            }
        }
    }
}

/// Where a decided node takes its place or content from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Base,
    Local,
    Remote,
}

/// One cell of the table, decided: does the node survive, where does it
/// go, what does it hold, and is it the A case (two edits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    survives: bool,
    place: Pick,
    content: Pick,
    /// A: both sides edited a file. Equal hashes: nothing moves; else the
    /// remote content takes the name and the local one becomes a copy.
    both_edited: bool,
}

const fn cell(survives: bool, place: Pick, content: Pick) -> Cell {
    Cell {
        survives,
        place,
        content,
        both_edited: false,
    }
}

const fn cell_a(place: Pick) -> Cell {
    Cell {
        survives: true,
        place,
        content: Pick::Remote,
        both_edited: true,
    }
}

/// The files table of 3.5, one arm per cell, rows local, columns remote.
/// The cell's text from the plan is beside each arm. "Place" is where the
/// file ends; "content" whose bytes it holds.
// One arm per cell, as the plan prints the table: two cells with one
// outcome stay two arms, each with its own words beside it.
#[allow(clippy::match_same_arms)]
fn file_cell(local: Change, remote: Change) -> Option<Cell> {
    use Change::{Absent, Both, Create, Delete, Edit, Move, None};
    use Pick::{Base as B, Local as L, Remote as R};
    Some(match (local, remote) {
        // row none
        (None, None) => cell(true, B, B),    // nothing
        (None, Edit) => cell(true, B, R),    // download
        (None, Move) => cell(true, R, B),    // move locally
        (None, Both) => cell(true, R, R),    // move, then download
        (None, Delete) => cell(false, B, B), // remove locally (H)
        // row edit
        (Edit, None) => cell(true, B, L),   // upload
        (Edit, Edit) => cell_a(B),          // A
        (Edit, Move) => cell(true, R, L),   // upload to the id; move locally
        (Edit, Both) => cell_a(R),          // A, at the remote's new place
        (Edit, Delete) => cell(true, L, L), // B: the edit wins, at its local path
        // row move
        (Move, None) => cell(true, L, B),    // move on Hearth
        (Move, Edit) => cell(true, L, R),    // move on Hearth; download
        (Move, Move) => cell(true, R, B),    // C: Hearth's place wins
        (Move, Both) => cell(true, R, R),    // C, then download
        (Move, Delete) => cell(false, L, B), // D: the delete is applied
        // row both
        (Both, None) => cell(true, L, L),   // move and upload
        (Both, Edit) => cell_a(L),          // A, at the local's new place
        (Both, Move) => cell(true, R, L),   // C, then upload
        (Both, Both) => cell_a(R),          // C for the place, A for content
        (Both, Delete) => cell(true, L, L), // B
        // row delete
        (Delete, None) => cell(false, B, B), // delete on Hearth
        (Delete, Edit) => cell(true, R, R),  // E: the edit wins
        (Delete, Move) => cell(false, R, B), // delete on Hearth (D mirrored)
        (Delete, Both) => cell(true, R, R),  // E
        (Delete, Delete) => cell(false, B, B), // nothing (drop node)
        // creations, no base: each side's own new node goes where that
        // side put it. The same id new on both sides happens only when
        // the base lost a node both sides hold (a crash before the base
        // was written, or no base at all, I12): it is the creation row
        // "file and file" for one name: equal hashes adopt, else A with
        // the remote keeping the name.
        (Create, Absent) => cell(true, L, L),
        (Absent, Create) => cell(true, R, R),
        (Create, Create) => cell_a(R),
        _ => return Option::None,
    })
}

/// The folders table of 3.5. Folders have no content; an edit cannot
/// occur. A deleted folder's "survives: false" is provisional: by F it
/// survives after all when anything placed in it survives (stage 6), and
/// by G that happens at the mover's place, which is the `place` here.
// One arm per cell, as in `file_cell`.
#[allow(clippy::match_same_arms)]
fn folder_cell(local: Change, remote: Change) -> Option<Cell> {
    use Change::{Absent, Create, Delete, Move, None};
    use Pick::{Base as B, Local as L, Remote as R};
    Some(match (local, remote) {
        (None, None) => cell(true, B, B),      // nothing
        (None, Move) => cell(true, R, B),      // move locally
        (None, Delete) => cell(false, B, B),   // remove locally (F)
        (Move, None) => cell(true, L, B),      // move on Hearth
        (Move, Move) => cell(true, R, B),      // C
        (Move, Delete) => cell(false, L, B),   // G: F at the folder's new place
        (Delete, None) => cell(false, B, B),   // delete on Hearth (F)
        (Delete, Move) => cell(false, R, B),   // G
        (Delete, Delete) => cell(false, B, B), // nothing
        (Create, Absent) => cell(true, L, B),
        (Absent, Create) => cell(true, R, B),
        // The same folder id on both sides without base: one folder,
        // Hearth's place (the creation row "folder and folder").
        (Create, Create) => cell(true, R, B),
        _ => return Option::None,
    })
}

/// Why an item is listed on the device instead of synced (I10).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Listing {
    /// A local name Hearth refuses: it stays local (3.8, last rule;
    /// sync-api 13: "The client lists the item with the reason and leaves
    /// it alone").
    HearthRefused(HearthRefusal),
    /// A remote name this device cannot hold: it stays on Hearth (3.8).
    DeviceRefused(DeviceRefusal),
    /// A remote name this device would hold as the same name as another
    /// item already here ("name clash on this device", 3.8).
    NameClash,
    /// The device's second spelling of a name another of its items has
    /// in NFC (3.17, R4): it "stays on the device, untouched, never
    /// uploaded".
    SecondSpelling,
    /// An entry on Hearth with one of the engine's own names: outside
    /// sync like an ignored name, but listed (sync-api 13, "The engine's
    /// own names"; 3.17, R14 and R21 part 1: "on Hearth the engine never
    /// makes one, so one there is somebody's file that will not arrive,
    /// and I10 wants that said").
    EngineName,
    /// A local edit of a read-only file, kept as a conflict copy that is
    /// "not uploaded: read-only" (3.5, Permissions).
    ReadOnlyEdit,
    /// A local create in a folder the person may not create in: "stays
    /// local, listed".
    ReadOnlyCreate,
    /// A local move out of or within a read-only folder: "undone locally,
    /// listed".
    ReadOnlyMove,
    /// A mount's folder its person renamed or moved on the device (the
    /// lead, 2026-12-02, after R10): Hearth cannot move a mount's root
    /// (contract 5.2, 403 `mount_root`), so the move is never sent; the
    /// folder stays where the person put it, the device end of a pair
    /// whose Hearth end is the root, and what is in it syncs through the
    /// pair by identity. Listed `mount_root` on Hearth's root, with a
    /// pointer on the device's folder.
    MountRoot,
    /// A synced item the device moved into a folder that stays on the
    /// device for its name (Hearth refuses the name, or the folder is
    /// new there and may not go up): the move cannot be sent, so Hearth's
    /// entry is kept as it is, as for a rename to a refused name (3.8,
    /// sync-api 13: "lists the item with the reason and leaves it
    /// alone"); the review's finding 19, contract-questions M21. Listed
    /// on Hearth's item as a pointer to the device's path; the reason is
    /// the folder's.
    MovedIntoKept,
    /// A folder that stays on the device only because an item sync
    /// cannot take remains in it, while Hearth deleted the folder or
    /// moved it out of this device's reach (3.17, R44): not uploaded, not
    /// made again on Hearth; "an empty folder is removed".
    HoldsListed,
    /// A folder kept because of what sync leaves alone in it (one
    /// listing for both sides, 3.17 R21 part 3): on the device, a folder
    /// sync would remove while ignored files remain in it (sync.md 3.14:
    /// "it stays, holding just them, and is listed once"); on Hearth, a
    /// folder the device deleted that still holds something this device
    /// does not sync, which stays there and is made again on the device.
    KeptForIgnored,
}

impl Listing {
    /// The reason's name in the scenario text and in observations.
    #[must_use]
    pub fn code(&self) -> String {
        match self {
            Listing::HearthRefused(r) => format!("name_refused:{}", r.code()),
            Listing::DeviceRefused(r) => format!("device_refused:{}", r.code()),
            Listing::NameClash | Listing::SecondSpelling => "name_clash".into(),
            Listing::EngineName => "engine_name".into(),
            Listing::ReadOnlyEdit => "read_only_edit".into(),
            Listing::ReadOnlyCreate => "read_only_create".into(),
            Listing::ReadOnlyMove => "read_only_move".into(),
            Listing::KeptForIgnored => "kept_for_ignored".into(),
            Listing::HoldsListed => "holds_listed".into(),
            Listing::MovedIntoKept => "moved_into_kept".into(),
            Listing::MountRoot => "mount_root".into(),
        }
    }
}

/// Why a conflict copy was made (3.5.1, "They arise only in the cells
/// that say so").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CopyReason {
    /// A: two different contents for one file.
    BothEdited,
    /// The creation rows: two different files, or a file and a folder,
    /// wanting one name.
    NameTaken,
    /// A refused write to a read-only file.
    ReadOnly,
}

/// A conflict copy the outcome contains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyMade {
    /// The copy's node (new for A and read-only copies; the renamed node
    /// itself for the creation rows).
    pub id: NodeId,
    /// Its content.
    pub hash: String,
    /// The name the copy's version wanted, before it stepped aside.
    pub original_name: String,
    /// The node whose losing version this is (for A and read-only copies
    /// the node that kept the name; for the creation rows the node
    /// itself).
    pub from: NodeId,
    /// Why.
    pub reason: CopyReason,
}

/// The settled outcome for one device and Hearth.
#[derive(Debug, Clone, Default)]
pub struct Settled {
    /// Hearth's tree afterwards. Names in NFC.
    pub server: IdTree,
    /// The device's tree afterwards, names in NFC (an observed device
    /// tree is compared in NFC, I8).
    pub device: IdTree,
    /// What is listed on the device and why, by node. A listed node is in
    /// only one of the two trees, or in both at different places (a local
    /// rename Hearth refused).
    pub listed: BTreeMap<NodeId, Listing>,
    /// Every conflict copy, in the trees above.
    pub copies: Vec<CopyMade>,
    /// Nodes whose local move was undone because Hearth's place won (C),
    /// for the activity list.
    pub moved_back: BTreeSet<NodeId>,
    /// Sets of nodes of which the device holds exactly one, the others
    /// listed as a name clash: "the first to arrive is synced" (3.8), and
    /// which arrives first is not fixed. `device` holds the lowest id;
    /// any other member is equally right.
    pub device_alternatives: Vec<BTreeSet<NodeId>>,
    /// The synced tree afterwards: what both sides hold at one place with
    /// one content, and for a listed item that was synced before and is
    /// still on the device, its synced state as it was, so that the next
    /// merge decides it the same way again (a refused item is never
    /// retried, sync-api 13).
    pub base: IdTree,
    /// Device nodes that got a new id (old to new): an item under an
    /// ignored name on one side is told apart from the node the other
    /// side knows (3.17, R21 part 2). A caller that keeps the device's
    /// tree by id applies this before it applies the outcome.
    pub renumbered: BTreeMap<NodeId, NodeId>,
    /// The same for the synced tree the caller handed in.
    pub renumbered_base: BTreeMap<NodeId, NodeId>,
    /// The cells of the decision table this case reached
    /// (`file:edit/delete` and so on), for the coverage gate of 3.5 and
    /// 7.2.
    pub cells: BTreeSet<String>,
}

/// The synced tree after a merge (see [`Settled::base`]).
fn settled_base(out: &Settled, old_base: &IdTree) -> IdTree {
    let mut base = IdTree::new();
    for (id, s) in &out.server.nodes {
        // An item whose new Hearth name this device cannot hold, or
        // cannot take because another item here holds it (R10), or a
        // second spelling Hearth has under another name (R4, the lead's
        // ruling on seed 3861; seed 66895): synced under the name it keeps
        // here, with the content both sides agree on, so that next time
        // neither the kept name nor an agreed content reads as a change.
        if matches!(
            out.listed.get(id),
            Some(Listing::DeviceRefused(_) | Listing::NameClash | Listing::SecondSpelling)
        ) && let Some(d) = out.device.get(*id)
        {
            // Under the name it keeps here, unless that place on Hearth
            // is another entry's: the synced tree is by Hearth's paths, and
            // a row there would stand for that entry (seed 39393: on a
            // read-only mount the person swapped two files' names, and
            // Hearth renamed one to a spelling the other now holds here;
            // its row at `n3` met the row of the entry Hearth has at `n3`,
            // and was lost). Then it is synced at Hearth's place, which the
            // pair names as well.
            // (Another entry has a row there only where the device holds
            // it: one that waits on Hearth alone, a name clash, has none; seed 40309 of the span on 9d836de: the file's row
            // went to Hearth's place inside a folder the device cannot
            // hold, where the synced tree has no folder, and was lost.)
            let place_is_anothers = out.server.nodes.iter().any(|(other, n)| {
                other != id
                    && n.parent == d.parent
                    && n.name == nfc(&d.name)
                    && out.device.has(*other)
            });
            if d.kind.same_content(&s.kind) {
                let (parent, name) = if place_is_anothers {
                    (s.parent, s.name.clone())
                } else {
                    (d.parent, nfc(&d.name))
                };
                base.nodes.insert(
                    *id,
                    Node {
                        parent,
                        name,
                        kind: s.kind.clone(),
                    },
                );
            } else if let Some(old) = old_base.get(*id) {
                base.nodes.insert(*id, old.clone());
            }
            continue;
        }
        if out.listed.contains_key(id) {
            continue;
        }
        if let Some(d) = out.device.get(*id)
            && d.parent == s.parent
            && nfc(&d.name) == s.name
            && d.kind.same_content(&s.kind)
        {
            base.nodes.insert(*id, s.clone());
        }
    }
    // A listed item the device still holds keeps its synced state as it
    // was. One the outcome leaves on Hearth alone has none: the device's
    // copy went by this very merge (the item now lies inside a folder
    // that waits on Hearth), and kept in the synced tree it would read as
    // deleted by the person next time, and be deleted on Hearth (seed
    // 8712).
    for id in out.listed.keys() {
        if !base.has(*id)
            && out.device.has(*id)
            && let Some(old) = old_base.get(*id)
        {
            // A row names one place. Where the round gives the old place
            // to another entry (the item stepped aside on Hearth for a
            // newcomer, by this device's own write: seed 11410), the row
            // follows the entry to its place on Hearth, its content as it
            // was synced.
            let taken = base
                .nodes
                .values()
                .any(|n| n.parent == old.parent && n.name == old.name);
            let mut row = old.clone();
            if taken && let Some(s) = out.server.get(*id) {
                row.parent = s.parent;
                row.name.clone_from(&s.name);
            }
            base.nodes.insert(*id, row);
        }
    }
    base
}

/// An input the merge cannot read. These are faults of whoever built the
/// trees (the model's own runner, or an observation), never outcomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    /// One id is a file in one tree and a folder in another.
    KindChanged(NodeId),
    /// A node's parent is not a folder of the same tree, or the parents
    /// loop.
    BadParent(NodeId),
    /// The name clash stage did not finish within its bound: a fault of
    /// the model itself, reported instead of looping.
    NoProgress,
}

/// Every cell of the two tables, by the names in [`Settled::cells`]. The
/// coverage gate (sync.md 3.5 last paragraph) compares the cells a run
/// reached with this list.
#[must_use]
pub fn all_cells() -> Vec<String> {
    use Change::{Absent, Both, Create, Delete, Edit, Move, None};
    let mut out = Vec::new();
    let present = [None, Edit, Move, Both, Delete];
    for l in present {
        for r in present {
            out.push(format!("file:{}/{}", l.code(), r.code()));
        }
    }
    for (l, r) in [(Create, Absent), (Absent, Create), (Create, Create)] {
        out.push(format!("file:{}/{}", l.code(), r.code()));
    }
    let folder = [None, Move, Delete];
    for l in folder {
        for r in folder {
            out.push(format!("folder:{}/{}", l.code(), r.code()));
        }
    }
    for (l, r) in [(Create, Absent), (Absent, Create), (Create, Create)] {
        out.push(format!("folder:{}/{}", l.code(), r.code()));
    }
    out
}

/// A decided node while the stages run: where it goes on each side and
/// what it holds.
// Four facts that do not exclude each other while the stages run (a
// node may be a folder, alive and kept on one side only); an enum would
// need a variant per combination.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
struct Decided {
    alive: bool,
    is_folder: bool,
    /// Where it sits on Hearth.
    server: Node,
    /// Where it sits on the device (differs only for refused names).
    device: Node,
    /// Which side the place came from, for "Hearth's place wins".
    place_from: Pick,
    /// The local change, for the permission rules.
    local: Change,
    /// On the device only (a refused create or a read-only copy).
    device_only: bool,
    /// On Hearth only (the device cannot hold or tell it apart).
    server_only: bool,
}

/// The settled outcome of `base`, `local` and `remote` for the device in
/// `ctx`. `next_id` is the first id free in all three trees; conflict
/// copies made by A are numbered from it.
///
/// # Errors
///
/// Trees the merge cannot read (one id of two kinds, a parent that is
/// not a folder of its tree, parents that loop): a fault of whoever
/// built them, never an outcome. See [`ModelError`].
// The stages follow each other as the plan's paragraphs do and share
// the decided nodes; read top to bottom against 3.5, they are checked
// more easily in one place than through eight signatures.
#[allow(clippy::too_many_lines)]
pub fn reconcile(
    base: &IdTree,
    local: &IdTree,
    remote: &IdTree,
    ctx: &DeviceContext,
    next_id: NodeId,
) -> Result<Settled, ModelError> {
    check_input(base, local, remote)?;
    let mut next_id = next_id;
    // 3.17, R21 part 2: "Ignored names are left out of both pictures
    // before anything is compared ... The synced tree is not filtered."
    // Everything else follows from the table: an item renamed to an
    // ignored name on one side is, for sync, deleted there; renamed out
    // of one, created.
    //
    // The engine's own names are left out with them, on both sides: the
    // two patterns are in every root's list and "hold whatever the list
    // says" (3.14; R21 part 1). The one difference is the listing: on
    // Hearth such an entry is listed `engine_name`, on a device never.
    //
    // The item under the ignored name is then no longer the node the
    // other side and the synced tree know: it is told apart by a new
    // id, so that the table's survivor (an edit that wins, rows B and E)
    // can live beside it as the "new file" the ruling speaks of. Hearth's
    // entries keep their ids; the device's and the synced tree's change,
    // and the outcome says which ([`Settled::renumbered`]).
    let ignored_remote = outside_sync(remote, ctx.volume);
    let (mut all_local, mut all_base) = (local.clone(), base.clone());
    let mut fresh = |ids: Vec<NodeId>| -> BTreeMap<NodeId, NodeId> {
        ids.into_iter()
            .map(|id| {
                next_id += 1;
                (id, next_id - 1)
            })
            .collect()
    };
    // Ignored on Hearth: the device's and the synced tree's node of that
    // identity become a node of their own.
    let on_hearth_only = fresh(
        ignored_remote
            .iter()
            .copied()
            .filter(|id| all_local.nodes.contains_key(id) || all_base.nodes.contains_key(id))
            .collect(),
    );
    all_local.renumber(&on_hearth_only);
    all_base.renumber(&on_hearth_only);
    // Ignored on the device: its node becomes a node of its own where
    // the synced tree or Hearth still knows that identity.
    let on_device_only = fresh(
        outside_sync(&all_local, ctx.volume)
            .into_iter()
            .filter(|id| {
                all_base.nodes.contains_key(id)
                    || (remote.nodes.contains_key(id) && !ignored_remote.contains(id))
            })
            .collect(),
    );
    all_local.renumber(&on_device_only);
    let ignored_local = outside_sync(&all_local, ctx.volume);
    let without = |t: &IdTree, ignored: &BTreeSet<NodeId>| IdTree {
        nodes: t
            .nodes
            .iter()
            .filter(|(id, _)| !ignored.contains(id))
            .map(|(id, n)| (*id, n.clone()))
            .collect(),
    };
    let all_remote = remote;
    let (base, local, remote) = (
        &all_base,
        &without(&all_local, &ignored_local),
        &without(remote, &ignored_remote),
    );
    let all_local = &all_local;
    let mut out = Settled {
        renumbered: on_hearth_only
            .iter()
            .chain(&on_device_only)
            .map(|(old, new)| (*old, *new))
            .collect(),
        renumbered_base: on_hearth_only,
        ..Settled::default()
    };
    // R14, R21 part 1: an entry of Hearth's with an engine name is
    // listed; what is inside it is covered by that listing, and one
    // inside an ignored folder is as unseen as the folder.
    for id in engine_named_tops(all_remote, ctx.volume) {
        out.listed.insert(id, Listing::EngineName);
    }

    // Stages 1 and 2: classify and decide every node.
    let ids: BTreeSet<NodeId> = base
        .nodes
        .keys()
        .chain(local.nodes.keys())
        .chain(remote.nodes.keys())
        .copied()
        .collect();
    let mut decided: BTreeMap<NodeId, Decided> = BTreeMap::new();
    let mut a_conflicts: Vec<NodeId> = Vec::new();
    for id in &ids {
        let (b, l, r) = (base.get(*id), local.get(*id), remote.get(*id));
        let lc = classify(b, l, true);
        let rc = classify(b, r, false);
        let any = b.or(r).or(l).map_or(Kind::Folder, |n| n.kind.clone());
        let is_folder = any.is_folder();
        let table = if is_folder { "folder" } else { "file" };
        let found = if is_folder {
            folder_cell(lc, rc)
        } else {
            file_cell(lc, rc)
        };
        let Some(mut c) = found else {
            // Unreachable for well-formed input (stage 0 checked it);
            // kept as an error rather than a panic.
            return Err(ModelError::BadParent(*id));
        };
        // R8 (3.17; 3.5 "A node moved out of a folder that the other side
        // deleted"): deleted on one side only because its folder was, and
        // taken out of that folder on the other side, it survives at its
        // new place. On Hearth's side "only because its folder was" is
        // read from the feed: an entry removed by a marker of its own was
        // deleted by itself (`removed_alone`; the lead's ruling on seed
        // 26800: a move beside a delete of the same unchanged file is row
        // D). On the device's side the merge sees what the engine
        // observed: a file and its folder found gone together (the lead's
        // ruling on seed 14383).
        if !c.survives && b.is_some() {
            let moved_out = |deleter: &IdTree, mover: &IdTree, present: Option<&Node>| {
                present.is_some() && deleted_with_folder_and_moved_out(*id, base, deleter, mover)
            };
            if rc == Change::Delete
                && !ctx.removed_alone.contains(id)
                && moved_out(remote, local, l)
            {
                c = cell(true, Pick::Local, Pick::Base);
                out.cells
                    .insert("rule:R8 moved out of a deleted folder".into());
            } else if lc == Change::Delete && moved_out(local, remote, r) {
                c = cell(true, Pick::Remote, Pick::Base);
                out.cells
                    .insert("rule:R8 moved out of a deleted folder".into());
            }
        }
        out.cells
            .insert(format!("{table}:{}/{}", lc.code(), rc.code()));
        let pick = |p: Pick| -> Option<&Node> {
            match p {
                Pick::Base => b.or(r).or(l),
                Pick::Local => l.or(b).or(r),
                Pick::Remote => r.or(b).or(l),
            }
        };
        let place = pick(c.place).cloned().unwrap_or_else(|| Node {
            parent: ROOT,
            name: String::new(),
            kind: Kind::Folder,
        });
        let content = pick(c.content).map_or(Kind::Folder, |n| n.kind.clone());
        let mut both_edited = c.both_edited;
        if both_edited
            && let (Some(ln), Some(rn)) = (l, r)
            && ln.kind.same_content(&rn.kind)
        {
            // A with equal hashes: "nothing moves".
            both_edited = false;
        }
        let node = Node {
            parent: place.parent,
            name: nfc(&place.name),
            kind: content,
        };
        decided.insert(
            *id,
            Decided {
                alive: c.survives,
                is_folder,
                server: node.clone(),
                device: node,
                place_from: c.place,
                local: lc,
                device_only: false,
                server_only: false,
            },
        );
        if both_edited {
            a_conflicts.push(*id);
        }
    }

    // Stage 3: the remote side's rights (3.5, "Permissions").
    let mut read_only_copies: Vec<NodeId> = Vec::new();
    for (id, d) in &mut decided {
        let source_perms = mount_perms(base, remote, *id, ctx);
        match (d.local, remote.get(*id)) {
            // A local edit of a read-only file: "remote version restored
            // at the name; the edit kept as a conflict copy beside it".
            (Change::Edit | Change::Both, Some(r))
                if source_perms & perms::UPDATE == 0 && d.alive =>
            {
                a_conflicts.retain(|x| x != id);
                d.server.kind = r.kind.clone();
                d.device.kind = r.kind.clone();
                read_only_copies.push(*id);
            }
            // A local edit of a file Hearth deleted (cell B): "uploaded
            // again as a new file at its local path", which needs the
            // right to create there and no other. Without it the file
            // "stays local, listed" (3.5 Permissions; 3.17, R9). The
            // right to update does not matter: the file it would update
            // is gone.
            (Change::Edit | Change::Both, None)
                if d.alive
                    && base.has(*id)
                    && folder_perms(local, d.server.parent, ctx) & perms::CREATE == 0 =>
            {
                d.device_only = true;
                out.listed.insert(*id, Listing::ReadOnlyEdit);
            }
            // "local delete in a read-only folder -> the file is
            // downloaded again".
            (Change::Delete, Some(r)) if source_perms & perms::DELETE == 0 => {
                d.alive = true;
                d.server = Node {
                    parent: r.parent,
                    name: r.name.clone(),
                    kind: r.kind.clone(),
                };
                d.device = d.server.clone();
                d.place_from = Pick::Remote;
            }
            _ => {}
        }
        // A local move out of, within or into a folder without the
        // rights is undone on the device (3.5 Permissions; 3.17 R18): the
        // item goes back to where Hearth has it. Only if its old name is
        // taken there does it stay where the person put it, listed, with
        // nothing sent. An item that already stays on the device alone (a
        // refused edit of a file Hearth deleted, R9) has no place on
        // Hearth to go back to: it stays where the person put it, listed
        // for what it is (seed 15703: a moved and edited file of a
        // read-only share that Hearth's person made a folder).
        // The source's rights hold the item only while Hearth still has
        // it: one Hearth deleted or made another kind leaves nothing at
        // the old place to keep, and the person's move is a new item
        // where it lands (seed 20841: a folder of a read-only share that
        // Hearth made a file, moved by the person into home).
        // A mount's root moved by its person stays where they put it,
        // and Hearth keeps it where it is: the pair of `Listing::MountRoot`
        // (the lead, 2026-12-02). Before the rights: a mount's root is
        // never undone into its place nor judged by the folders around it,
        // into another mount's folder too (rule 6).
        if d.local.moves()
            && d.place_from == Pick::Local
            && remote.has(*id)
            && ctx.mounts.iter().any(|m| m.root == *id)
        {
            if let Some(back) = remote.get(*id) {
                d.server.parent = back.parent;
                d.server.name.clone_from(&back.name);
                d.place_from = Pick::Remote;
                out.listed.insert(*id, Listing::MountRoot);
            }
        } else if d.local.moves() && d.place_from == Pick::Local && !d.device_only {
            // (By the place too: the folder a share left behind and
            // takes back has an id of its own on the device until the
            // merge makes it the mount's; seed 1048: a home folder moved
            // into it was sent into a read-only share.)
            let target_perms = folder_perms(local, d.server.parent, ctx)
                & rights_at(local.path(d.server.parent), remote, ctx);
            let source_holds = source_perms & perms::DELETE == 0 && remote.has(*id);
            if source_holds || target_perms & perms::CREATE == 0 {
                let back = remote.get(*id).or(base.get(*id));
                if let Some(back) = back {
                    let key = one_name_key(ctx.volume, &back.name);
                    let taken = local.nodes.iter().any(|(o, n)| {
                        *o != *id
                            && n.parent == back.parent
                            && one_name_key(ctx.volume, &n.name) == key
                    });
                    d.server.parent = back.parent;
                    d.server.name.clone_from(&back.name);
                    d.place_from = Pick::Remote;
                    if taken {
                        out.listed.insert(*id, Listing::ReadOnlyMove);
                        // Listed, it stays exactly as the person left it
                        // (I10): a refused edit of it is not restored nor
                        // copied while it waits (seed 6809: two names
                        // swapped on a read-only mount, one then edited).
                        if let Some(l) = local.get(*id) {
                            d.device.kind = l.kind.clone();
                        }
                        read_only_copies.retain(|x| x != id);
                    } else {
                        d.device.parent = back.parent;
                        d.device.name.clone_from(&back.name);
                        out.moved_back.insert(*id);
                    }
                }
            }
        }
    }
    // "local create in a read-only folder -> stays local, listed". Judged
    // where the create lands, its folder at the folder's place in the
    // outcome: a folder the person moved into a read-only mount goes back
    // (R18, above), and what the person made in it goes back with it,
    // into a place where they may create (seed 25047: judged by the disk's
    // place, the file stayed local in one merge, and the next merge, with
    // the folder back, uploaded it; the merge is a fixed point, the lead's
    // ruling on seed 9779).
    let mut placed = IdTree::new();
    for (id, d) in &decided {
        placed.nodes.insert(*id, d.server.clone());
    }
    for (id, d) in &mut decided {
        if d.local == Change::Create
            && d.place_from == Pick::Local
            && (folder_perms(&placed, d.server.parent, ctx)
                & place_perms(&placed, d.server.parent, ctx)
                & perms::CREATE
                == 0)
        {
            d.device_only = true;
            out.listed.insert(*id, Listing::ReadOnlyCreate);
        }
    }

    // Stage 4: a local name Hearth refuses stays local, listed (3.8). A
    // new item stays only on the device; a renamed one keeps Hearth's
    // place and content on Hearth and the local ones on the device.
    for (id, d) in &mut decided {
        if d.place_from != Pick::Local || !d.alive {
            continue;
        }
        let Some(l) = local.get(*id) else { continue };
        if let Some(why) = hearth_refuses_local(&l.name) {
            out.listed.insert(*id, Listing::HearthRefused(why));
            // It stays local (3.8): no side of a conflict, no copy.
            a_conflicts.retain(|x| x != id);
            match remote.get(*id) {
                Some(r) => {
                    d.server = r.clone();
                    d.device = Node {
                        parent: l.parent,
                        name: nfc(&l.name),
                        kind: l.kind.clone(),
                    };
                }
                None => d.device_only = true,
            }
        }
    }
    // Whatever is inside a device-only folder is device-only too: there
    // is nowhere on Hearth to put it. Except a synced item the person
    // moved in there: the move cannot be sent, so Hearth keeps its entry
    // as it is, "as it treats a rename to a refused name" (the review's
    // finding 19, contract-questions M21), and what is inside that item
    // goes on syncing by identity, as inside a folder renamed to a
    // refused name.
    let mut kept_apart: BTreeSet<NodeId> = BTreeSet::new();
    spread_device_only(&mut decided, base, remote, &mut kept_apart, &mut out);
    // A kept-apart item stays as it is on both sides: no side of a
    // conflict, no copy (as a rename to a refused name, above).
    a_conflicts.retain(|x| !kept_apart.contains(x));

    // Stages 5 and 6, repeated until nothing changes: undo local moves in
    // cycles (Hearth's wins), then bring back every folder that holds a
    // survivor (F, G, and "a node moved into a folder that the other side
    // deleted ... the folder does" survive). A survivor that stays on the
    // device (a name Hearth refuses, a create or an edit the rights
    // refuse) brings its folder back on the device alone: R44, "The
    // folder is not uploaded and not made again on Hearth" (the review's
    // finding 8); a survivor that goes to Hearth brings it back on both
    // sides, also when a device-only one did first.
    let mut kept_for_device: BTreeSet<NodeId> = BTreeSet::new();
    loop {
        let mut changed = false;
        while let Some(cycle) = find_cycle(&decided) {
            let mut undone = false;
            for id in &cycle {
                if let Some(d) = decided.get_mut(id)
                    && d.place_from == Pick::Local
                    && let Some(back) = remote.get(*id).or(base.get(*id))
                {
                    d.server.parent = back.parent;
                    d.server.name.clone_from(&back.name);
                    d.device.parent = back.parent;
                    d.device.name.clone_from(&back.name);
                    d.place_from = Pick::Remote;
                    out.moved_back.insert(*id);
                    undone = true;
                }
            }
            if !undone {
                // A cycle with no local move in it would be a cycle in
                // Hearth's own tree, which check_input excludes.
                break;
            }
            changed = true;
        }
        let alive: Vec<(NodeId, bool)> = decided
            .iter()
            .filter(|(_, d)| d.alive)
            .map(|(id, d)| (*id, d.device_only))
            .collect();
        for (id, device_only) in alive {
            let parents = decided
                .get(&id)
                .map_or_default(|d| [d.server.parent, d.device.parent]);
            for parent in parents {
                let Some(p) = decided.get_mut(&parent) else {
                    continue;
                };
                if device_only {
                    if !p.alive {
                        // Back on the device alone, where the disk has it.
                        p.alive = true;
                        p.device_only = true;
                        if let Some(l) = local.get(parent) {
                            p.device = Node {
                                parent: l.parent,
                                name: nfc(&l.name),
                                kind: Kind::Folder,
                            };
                            p.server = p.device.clone();
                        }
                        kept_for_device.insert(parent);
                        changed = true;
                    }
                } else if !p.alive {
                    p.alive = true;
                    changed = true;
                } else if kept_for_device.remove(&parent) {
                    // A survivor that goes to Hearth needs it there too.
                    p.device_only = false;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    for id in &kept_for_device {
        out.listed.entry(*id).or_insert(Listing::HoldsListed);
    }
    for (id, d) in &decided {
        let l = local.get(*id);
        if d.place_from == Pick::Remote
            && d.alive
            && l.is_some_and(|l| l.parent != d.server.parent || nfc(&l.name) != d.server.name)
            && classify(base.get(*id), l, true).moves()
        {
            out.moved_back.insert(*id);
        }
    }

    // 3.14: "a folder cannot be removed locally by sync while ignored
    // files remain in it: it stays, holding just them, and is listed
    // once." Such a folder is decided here, before the name stages, so
    // that it holds its name on the device like any item that stays: an
    // item of Hearth's that then wants the name is the clash and waits
    // (stage 8), instead of landing on top of the folder.
    //
    // Unless Hearth has a folder of its own at that very place and name
    // by now: then the two are one folder (3.5, "folder and folder: one
    // folder"), Hearth's, and what the device's held outside sync is in
    // that one from now on (seed 9168).
    //
    // `merged` records every node made one with another, gone to kept:
    // these folders, the kept folders R44 joins, stage 7's folders made
    // one and its files of equal content adopted as one. Stage 8 reads it
    // to know which outcome node a disk item is (`on_disk_as`).
    let mut merged: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    for id in &ignored_local {
        let mut at = all_local.get(*id).map_or(ROOT, |n| n.parent);
        while at != ROOT {
            let Some(folder) = all_local.get(at) else {
                break;
            };
            let removed =
                !ignored_local.contains(&at) && decided.get(&at).is_some_and(|d| !d.alive);
            // R43: "A folder on Hearth, of the same mount, that wants the
            // name (not a mount's root: a share that arrives at that name
            // waits, as in R6): the two are one folder".
            let twin = decided
                .iter()
                .find(|(other, d)| {
                    **other != at
                        && d.alive
                        && d.is_folder
                        && !d.device_only
                        && d.server.parent == folder.parent
                        && d.server.name == nfc(&folder.name)
                        && !ctx.mounts.iter().any(|m| m.root == **other)
                })
                .map(|(other, _)| *other);
            match (removed, twin) {
                (true, Some(twin)) => {
                    merged.insert(at, twin);
                }
                (true, None) => {
                    if let Some(d) = decided.get_mut(&at) {
                        d.alive = true;
                        d.device_only = true;
                        d.device = Node {
                            parent: folder.parent,
                            name: nfc(&folder.name),
                            kind: Kind::Folder,
                        };
                        d.server = d.device.clone();
                    }
                    out.listed.insert(at, Listing::KeptForIgnored);
                }
                (false, _) => {}
            }
            at = folder.parent;
        }
    }

    // 3.17, R21 part 3: "What a device does not hold as synced, it does
    // not delete on Hearth ... whatever this device does not sync ...
    // stays on Hearth, and so do the folders above it. Those folders are
    // then made again on the device, without what it does not sync, and
    // listed once, `kept_for_ignored`." Here for what Hearth holds under
    // ignored names and engine names; for what stage 8 leaves on Hearth,
    // after it.
    for id in &ignored_remote {
        let mut at = all_remote.get(*id).map_or(ROOT, |n| n.parent);
        while at != ROOT {
            let Some(folder) = all_remote.get(at) else {
                break;
            };
            if !ignored_remote.contains(&at)
                && let Some(d) = decided.get_mut(&at)
                && !d.alive
            {
                d.alive = true;
                d.server = folder.clone();
                d.device = folder.clone();
                d.place_from = Pick::Remote;
                out.listed.insert(at, Listing::KeptForIgnored);
            }
            at = folder.parent;
        }
    }

    // The conflict copies of A and of refused read-only edits: a new
    // node holding the local content, beside the node, on both sides
    // (A: "the conflict copy is uploaded as a new file") or on the
    // device only (read-only: "not uploaded").
    let mut copies: BTreeMap<NodeId, Decided> = BTreeMap::new();
    for (id, reason) in a_conflicts
        .iter()
        .map(|id| (*id, CopyReason::BothEdited))
        .chain(
            read_only_copies
                .iter()
                .map(|id| (*id, CopyReason::ReadOnly)),
        )
    {
        let (Some(d), Some(l)) = (decided.get(&id), local.get(id)) else {
            continue;
        };
        if !d.alive {
            continue;
        }
        // The copy is named after the device's name for the file, the one
        // its person knows, beside it (the lead's ruling on the
        // simulator's seed 22847): where the device cannot hold Hearth's
        // name for it, the file keeps its own name and place (stage 8,
        // R10), and the copy takes that name; elsewhere the two are one.
        let (parent, original) = if device_refuses(ctx.volume, &d.server.name).is_some() {
            (l.parent, l.name.clone())
        } else {
            (d.server.parent, d.server.name.clone())
        };
        let may_create = folder_perms(remote, parent, ctx) & perms::CREATE != 0;
        let copy_id = next_id;
        next_id += 1;
        let node = Node {
            parent,
            name: String::new(),
            kind: l.kind.clone(),
        };
        copies.insert(
            copy_id,
            Decided {
                alive: true,
                is_folder: false,
                server: node.clone(),
                device: node,
                place_from: Pick::Local,
                local: Change::Create,
                // A conflict copy is a new file: it goes to Hearth when
                // the person may create there (sync-api 5.2: a create
                // needs that right on the target mount), else it stays
                // here: the copy of a refused edit "not uploaded:
                // read-only", the copy of row A as any "local create in
                // a read-only folder -> stays local, listed" (3.5
                // Permissions; a share with the right to update and
                // none to create: before, row A's copy was sent there).
                device_only: !may_create,
                server_only: false,
            },
        );
        out.copies.push(CopyMade {
            id: copy_id,
            hash: l.kind.hash().cloned().unwrap_or_default(),
            original_name: original,
            from: id,
            reason,
        });
        if !may_create {
            let why = match reason {
                CopyReason::ReadOnly => Listing::ReadOnlyEdit,
                CopyReason::BothEdited | CopyReason::NameTaken => Listing::ReadOnlyCreate,
            };
            out.listed.insert(copy_id, why);
        }
    }
    // Name them in id order, each against the names already taken.
    for copy in &out.copies {
        let Some(c) = copies.get(&copy.id).cloned() else {
            continue;
        };
        let stamp = Stamp::local(c.server.kind.mtime(), ctx.utc_offset_secs);
        let mut all = decided.clone();
        all.extend(copies.clone());
        let name = free_conflict_name(&all, c.server.parent, &copy.original_name, ctx, stamp);
        if let Some(c) = copies.get_mut(&copy.id) {
            c.server.name.clone_from(&name);
            c.device.name = name;
        }
    }
    decided.extend(copies);

    join_kept_folders(&mut decided, ctx, &mut out, &mut merged);

    // Before the names are settled: a new file of the disk and a new
    // file of Hearth's that are one name on this volume and one content
    // are one file (stage 8's rule, the lead's ruling on seed 20536), also
    // where a third file holds the disk's very spelling on Hearth (seed
    // 20536 again, with Lap's edit sent first as `f3.txt`): the disk's
    // file is Hearth's equal one, and the other is the clash.
    adopt_equal_new_files(&mut decided, (base, local, remote), ctx, &mut merged);

    // Stage 7: two nodes wanting one name on Hearth (3.5, "Creations").
    resolve_server_clashes(
        &mut decided,
        base,
        local,
        remote,
        ctx,
        &mut out,
        &mut merged,
        &mut kept_apart,
    )?;

    // Stage 8: what this device cannot hold (3.8).
    // What the disk holds outside sync holds its name there all the
    // same: (folder, name as the volume keys it), the folder being the
    // one it is in once folders have become one.
    let held_outside: BTreeSet<(NodeId, String)> = ignored_local
        .iter()
        .filter_map(|id| all_local.get(*id))
        .map(|n| {
            (
                merged_into(&merged, n.parent),
                one_name_key(ctx.volume, &n.name),
            )
        })
        .collect();
    resolve_device_names(
        &mut decided,
        (base, local, remote),
        &mut merged,
        &held_outside,
        ctx,
        &mut out,
    );
    keep_what_waits_on_hearth(&mut decided, remote, &merged);

    // R21 part 3, for what stage 8 leaves on Hearth (a name this device
    // cannot hold, the second of a name clash): a folder
    // the device deleted that stays because of such an item is listed.
    let left_on_hearth: Vec<NodeId> = decided
        .iter()
        .filter(|(_, d)| d.alive && d.server_only)
        .map(|(id, _)| *id)
        .collect();
    for id in left_on_hearth {
        let mut at = decided.get(&id).map_or(ROOT, |d| d.server.parent);
        for _ in 0..=decided.len() {
            let Some(folder) = decided.get(&at) else {
                break;
            };
            if folder.alive
                && !folder.server_only
                && folder.local == Change::Delete
                && !out.listed.contains_key(&at)
            {
                out.listed.insert(at, Listing::KeptForIgnored);
            }
            at = folder.server.parent;
        }
    }

    keep_folders_of_what_stays(&mut decided, local, &mut out);
    join_kept_folders(&mut decided, ctx, &mut out, &mut merged);

    for (id, d) in &decided {
        if !d.alive {
            continue;
        }
        if !d.device_only {
            out.server.nodes.insert(*id, d.server.clone());
        }
        if !d.server_only {
            // A device's tree is kept by the names on its disk, never
            // collapsed by NFC (3.17, R4): an item the device holds under
            // another spelling of the same name keeps its spelling.
            let mut node = d.device.clone();
            if let Some(l) = all_local.get(*id)
                && l.parent == node.parent
                && nfc(&l.name) == node.name
            {
                node.name.clone_from(&l.name);
            }
            out.device.nodes.insert(*id, node);
        }
    }
    out.base = settled_base(&out, base);
    // Each side keeps what it holds under ignored names, as it is (R16:
    // never uploaded, downloaded, deleted, moved or overwritten).
    // (In the folder its folder has become, where two became one.)
    for id in &ignored_local {
        if let Some(n) = all_local.get(*id) {
            let mut n = n.clone();
            n.parent = merged_into(&merged, n.parent);
            out.device.nodes.insert(*id, n);
        }
    }
    for id in &ignored_remote {
        if let Some(n) = all_remote.get(*id) {
            out.server.nodes.insert(*id, n.clone());
        }
    }
    Ok(out)
}

/// 3.17, R44: "A folder so kept holds its name as R43 says", and R43:
/// "A folder on Hearth, of the same mount, that wants the name (not a
/// mount's root ...): the two are one folder (3.5, 'folder and folder')".
/// A folder the device keeps alone for an item kept back in it
/// (`holds_listed`) meets a folder of Hearth's at its place and name: the
/// kept folder becomes Hearth's (its id, so its row and Hearth's entry
/// are one), what it holds is in that one from now on, and the listing
/// ends (seeds 10544, 11162, 12047: a new folder of another device's at
/// the name kept the two apart, and the kept one stayed listed beside a
/// folder Hearth has). A file of Hearth's at that name is not joined: it
/// waits, as R43 says (stage 8). Run where the kept folders are known:
/// after stages 5 and 6, and after [`keep_folders_of_what_stays`].
fn join_kept_folders(
    decided: &mut BTreeMap<NodeId, Decided>,
    ctx: &DeviceContext,
    out: &mut Settled,
    merged: &mut BTreeMap<NodeId, NodeId>,
) {
    // Each pass joins one kept folder, and a joined one is no longer
    // alive, so there are no more passes than nodes.
    for _ in 0..=decided.len() {
        let pair = decided.iter().find_map(|(kept, k)| {
            let held = k.alive
                && k.is_folder
                && k.device_only
                && out.listed.get(kept) == Some(&Listing::HoldsListed);
            if !held {
                return None;
            }
            decided
                .iter()
                .find(|(twin, t)| {
                    *twin != kept
                        && t.alive
                        && t.is_folder
                        && !t.device_only
                        && !t.server_only
                        && t.server.parent == k.device.parent
                        && t.server.name == k.device.name
                        && !ctx.mounts.iter().any(|m| m.root == **twin)
                })
                .map(|(twin, _)| (*kept, *twin))
        });
        let Some((kept, twin)) = pair else { return };
        for d in decided.values_mut() {
            if d.server.parent == kept {
                d.server.parent = twin;
            }
            if d.device.parent == kept {
                d.device.parent = twin;
            }
        }
        if let Some(k) = decided.get_mut(&kept) {
            k.alive = false;
        }
        out.listed.remove(&kept);
        merged.insert(kept, twin);
    }
}

/// The review's finding 7 and 3.17, R44: whatever the outcome keeps on
/// the device keeps the folders above it on the device too ("left
/// untouched on the side that has them"). A folder Hearth deleted, or
/// moved where this device cannot follow (into a folder it cannot hold),
/// stays on the device where the disk has it, "holding just that, and
/// is listed `holds_listed`"; it is not made again on Hearth. An item
/// whose new folder is not on the device at all stays where the disk has
/// it (R42, point 4: "otherwise it stays where it is").
fn keep_folders_of_what_stays(
    decided: &mut BTreeMap<NodeId, Decided>,
    local: &IdTree,
    out: &mut Settled,
) {
    // Each pass keeps one more folder or puts one item back; a tree has
    // fewer of either than it has nodes.
    for _ in 0..=decided.len() {
        let stray = decided.iter().find_map(|(id, d)| {
            let parent = d.device.parent;
            let on_device = |p: &Decided| p.alive && !p.server_only;
            let lost = d.alive
                && !d.server_only
                && parent != ROOT
                && !decided.get(&parent).is_some_and(on_device);
            lost.then_some((*id, parent))
        });
        let Some((id, parent)) = stray else { return };
        match local.get(parent) {
            Some(folder) if folder.kind.is_folder() => {
                if let Some(p) = decided.get_mut(&parent) {
                    if !p.alive {
                        p.alive = true;
                        p.device_only = true;
                    }
                    p.server_only = false;
                    p.device = Node {
                        parent: folder.parent,
                        name: nfc(&folder.name),
                        kind: Kind::Folder,
                    };
                    if p.device_only {
                        p.server = p.device.clone();
                    }
                }
                out.listed.entry(parent).or_insert(Listing::HoldsListed);
            }
            _ => match local.get(id) {
                Some(here) if here.parent != parent => {
                    if let Some(d) = decided.get_mut(&id) {
                        d.device.parent = here.parent;
                    }
                }
                // Nowhere on the device to keep it: it waits on Hearth.
                _ => {
                    if let Some(d) = decided.get_mut(&id) {
                        d.server_only = true;
                    }
                }
            },
        }
    }
}

/// Whether a name is outside sync in its folder: one the default rules
/// ignore (sync.md 3.14) or one of the engine's own, as `volume`
/// compares names (3.17, R14). `at_root`: the folder is the sync root.
fn outside_sync_name(n: &Node, volume: Volume) -> bool {
    is_engine_name(&n.name, n.parent == ROOT, volume)
        || crate::name::is_ignored(&n.name, n.parent == ROOT, n.kind.is_folder())
}

/// The nodes of `tree` that are outside sync, with all below them (3.17,
/// R16 and R21 part 2): never uploaded, downloaded, deleted, moved or
/// overwritten, and left out of the picture before anything is compared.
/// The same rule for a device's tree and for Hearth's.
fn outside_sync(tree: &IdTree, volume: Volume) -> BTreeSet<NodeId> {
    let mut out = BTreeSet::new();
    for (id, n) in &tree.nodes {
        if outside_sync_name(n, volume) {
            out.extend(tree.subtree(*id));
        }
    }
    out
}

/// The nodes of Hearth's tree that bear an engine name and are not
/// inside something already outside sync: the entries a device lists
/// `engine_name` (3.17, R14, R21 part 1).
fn engine_named_tops(remote: &IdTree, volume: Volume) -> Vec<NodeId> {
    let inside_outside = |id: NodeId| {
        let mut at = remote.get(id).map_or(ROOT, |n| n.parent);
        // Bounded by the tree's size: a malformed tree was refused by
        // `check_input`.
        for _ in 0..=remote.nodes.len() {
            match remote.get(at) {
                Some(folder) if outside_sync_name(folder, volume) => return true,
                Some(folder) => at = folder.parent,
                None => return false,
            }
        }
        false
    };
    remote
        .nodes
        .iter()
        .filter(|(id, n)| {
            is_engine_name(&n.name, n.parent == ROOT, volume) && !inside_outside(**id)
        })
        .map(|(id, _)| *id)
        .collect()
}

/// The folder that `folder` is once folders that became one are taken
/// for the one that stays (`merged`: gone to kept).
fn merged_into(merged: &BTreeMap<NodeId, NodeId>, folder: NodeId) -> NodeId {
    let mut at = folder;
    // Each step follows one merge; there are no more than `merged` holds.
    for _ in 0..=merged.len() {
        match merged.get(&at) {
            Some(kept) => at = *kept,
            None => break,
        }
    }
    at
}

/// The disk's items that node `id` of the outcome is on the device: the
/// disk's own node of that id, and every disk node that stage 7 made one
/// with it (`merged`, followed to the end). A disk folder that became
/// Hearth's folder of its name, or a disk file adopted as Hearth's file of
/// equal content, is the outcome's node there; its name on the disk is
/// the name that node holds on the device.
fn on_disk_as<'a>(
    id: NodeId,
    local: &'a IdTree,
    merged: &BTreeMap<NodeId, NodeId>,
) -> Vec<&'a Node> {
    let mut out: Vec<&Node> = local.get(id).into_iter().collect();
    for gone in merged.keys() {
        if *gone != id
            && merged_into(merged, *gone) == id
            && let Some(n) = local.get(*gone)
        {
            out.push(n);
        }
    }
    out
}

/// Stage 8's adoption ([`adopted_spelling`]) made before stage 7, in each
/// folder: every new file of the disk is paired with a new file of
/// Hearth's of the same content whose name is one with its own on this
/// volume, the exact spelling first, and the two become Hearth's one
/// file.
fn adopt_equal_new_files(
    decided: &mut BTreeMap<NodeId, Decided>,
    (base, local, remote): (&IdTree, &IdTree, &IdTree),
    ctx: &DeviceContext,
    merged: &mut BTreeMap<NodeId, NodeId>,
) {
    let disk_new: Vec<NodeId> = decided
        .iter()
        .filter(|(id, d)| d.alive && local.has(**id) && !remote.has(**id) && !base.has(**id))
        .map(|(id, _)| *id)
        .collect();
    for holder in disk_new {
        let Some(h) = decided.get(&holder) else {
            continue;
        };
        let key = one_name_key(ctx.volume, &h.server.name);
        let mut pairs: Vec<(bool, NodeId)> = decided
            .iter()
            .filter(|(c, d)| {
                **c != holder
                    && d.alive
                    && d.server.parent == h.server.parent
                    && one_name_key(ctx.volume, &d.server.name) == key
                    && !merged.values().any(|kept| kept == *c)
            })
            .filter(|(c, _)| adopted_spelling(decided, holder, **c, base, local, remote).is_some())
            .map(|(c, d)| (d.server.name != h.server.name, *c))
            .collect();
        pairs.sort_unstable();
        if let Some((_, kept)) = pairs.first().copied() {
            if let Some(d) = decided.get_mut(&holder) {
                d.alive = false;
            }
            merged.insert(holder, kept);
        }
    }
}

/// Whether `holder`, the disk's file under a name, and `claimant`,
/// Hearth's file that wants that name as this volume compares names, are
/// both new to this device's synced tree (the disk's not on Hearth, and
/// Hearth's not on the disk) and hold equal content: then they are one
/// file, Hearth's (`claimant`, returned), as stage 8 says.
fn adopted_spelling(
    decided: &BTreeMap<NodeId, Decided>,
    holder: NodeId,
    claimant: NodeId,
    base: &IdTree,
    local: &IdTree,
    remote: &IdTree,
) -> Option<NodeId> {
    let (h, c) = (decided.get(&holder)?, decided.get(&claimant)?);
    let disk_new = local.has(holder) && !remote.has(holder) && !base.has(holder);
    let hearth_new = remote.has(claimant) && !local.has(claimant) && !base.has(claimant);
    let files = !h.is_folder && !c.is_folder && !h.device_only && !c.server_only;
    (disk_new && hearth_new && files && h.device.kind.same_content(&c.server.kind))
        .then_some(claimant)
}

/// R8's test: on the deleting side the node's folder in the base is gone
/// too (the node was deleted only with its folder), and on the other side
/// the node is no longer inside the highest base folder above it that the
/// deleting side removed.
fn deleted_with_folder_and_moved_out(
    id: NodeId,
    base: &IdTree,
    deleter: &IdTree,
    mover: &IdTree,
) -> bool {
    let Some(b) = base.get(id) else { return false };
    if b.parent == ROOT || deleter.has(b.parent) {
        return false;
    }
    let limit = base.nodes.len() + mover.nodes.len() + 1;
    // The highest deleted folder, along the base's chain.
    let mut highest = b.parent;
    let mut at = b.parent;
    for _ in 0..limit {
        if at == ROOT || deleter.has(at) {
            break;
        }
        highest = at;
        match base.get(at) {
            Some(p) => at = p.parent,
            None => break,
        }
    }
    // Still inside it on the mover's side?
    let mut at = mover.get(id).map_or(ROOT, |n| n.parent);
    for _ in 0..limit {
        if at == highest {
            return false;
        }
        match mover.get(at) {
            Some(p) => at = p.parent,
            None => return true,
        }
    }
    false
}

/// Stage 0: the trees are well formed: one kind per id, parents are
/// folders of the same tree.
fn check_input(base: &IdTree, local: &IdTree, remote: &IdTree) -> Result<(), ModelError> {
    let trees = [base, local, remote];
    for t in trees {
        for (id, n) in &t.nodes {
            if n.parent != ROOT && !t.get(n.parent).is_some_and(|p| p.kind.is_folder()) {
                return Err(ModelError::BadParent(*id));
            }
            if t.path(*id).is_none() {
                return Err(ModelError::BadParent(*id));
            }
            for other in trees {
                if let Some(o) = other.get(*id)
                    && o.kind.is_folder() != n.kind.is_folder()
                {
                    return Err(ModelError::KindChanged(*id));
                }
            }
        }
    }
    Ok(())
}

/// The rights of the mount a node is in on Hearth's side (its base or
/// remote place): the nearest mount root above it.
fn mount_perms(base: &IdTree, remote: &IdTree, id: NodeId, ctx: &DeviceContext) -> u8 {
    let tree = if remote.has(id) { remote } else { base };
    match tree.get(id) {
        Some(n) => folder_perms(tree, n.parent, ctx),
        None => perms::ALL,
    }
}

/// The rights inside `folder` of `tree`: the nearest mount root at or
/// above it, or every right (the home mount).
fn folder_perms(tree: &IdTree, folder: NodeId, ctx: &DeviceContext) -> u8 {
    let mut at = folder;
    for _ in 0..=tree.nodes.len() {
        if let Some(m) = ctx.mounts.iter().find(|m| m.root == at) {
            return m.perms;
        }
        if at == ROOT {
            break;
        }
        match tree.get(at) {
            Some(n) => at = n.parent,
            None => break,
        }
    }
    perms::ALL
}

/// The rights at the place `folder` has in `tree`, by its path: those of
/// the nearest mount whose root is at that path or above it. A folder
/// the device has under an id of its own at a mount's place, or below
/// it, is one folder with Hearth's by the row "folder and folder" (a
/// share that came back takes the folder it left behind, R6), and what
/// the person made in it is a create in that mount (seed 35107's
/// companion shape: read by ids alone, the new file was uploaded into a
/// read-only share, which Hearth refuses, sync-api 5.2).
fn place_perms(tree: &IdTree, folder: NodeId, ctx: &DeviceContext) -> u8 {
    rights_at(tree.path(folder), tree, ctx)
}

/// The rights at `path` (a folder's, by names from the top) by the
/// mounts' roots as `roots` has them: the nearest mount at that path or
/// above it; every right where there is none, or no path.
fn rights_at(path: Option<Vec<String>>, roots: &IdTree, ctx: &DeviceContext) -> u8 {
    let Some(path) = path else {
        return perms::ALL;
    };
    ctx.mounts
        .iter()
        .filter_map(|m| roots.path(m.root).map(|root| (root, m.perms)))
        .filter(|(root, _)| {
            root.len() <= path.len() && root.iter().zip(&path).all(|(a, b)| nfc(a) == nfc(b))
        })
        .max_by_key(|(root, _)| root.len())
        .map_or(perms::ALL, |(_, rights)| rights)
}

/// Sets a flag on everything below a flagged node, following the given
/// side's parents, until nothing changes.
fn propagate_flag(
    decided: &mut BTreeMap<NodeId, Decided>,
    has: impl Fn(&Decided) -> bool,
    set: impl Fn(&mut Decided),
    side: impl Fn(&Decided) -> &Node,
) {
    loop {
        let flagged: BTreeSet<NodeId> = decided
            .iter()
            .filter(|(_, d)| has(d))
            .map(|(id, _)| *id)
            .collect();
        let mut changed = false;
        for d in decided.values_mut() {
            if !has(d) && flagged.contains(&side(d).parent) {
                set(d);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// Makes device-only everything whose device parent is device-only
/// (there is nowhere on Hearth to put it), until nothing changes, but
/// for a synced item moved into such a folder by the device: that one
/// keeps Hearth's place and content on Hearth (`kept_apart`, listed
/// [`Listing::MovedIntoKept`]) and stays where the person put it on the
/// device, and what is in it is no longer under a device-only folder.
fn spread_device_only(
    decided: &mut BTreeMap<NodeId, Decided>,
    base: &IdTree,
    remote: &IdTree,
    kept_apart: &mut BTreeSet<NodeId>,
    out: &mut Settled,
) {
    loop {
        let flagged: BTreeSet<NodeId> = decided
            .iter()
            .filter(|(_, d)| d.device_only)
            .map(|(id, _)| *id)
            .collect();
        let mut changed = false;
        for (id, d) in decided.iter_mut() {
            if d.device_only || kept_apart.contains(id) || !flagged.contains(&d.device.parent) {
                continue;
            }
            let moved_in = d.place_from == Pick::Local
                && base.get(*id).is_some_and(|b| b.parent != d.device.parent);
            match (moved_in, remote.get(*id)) {
                (true, Some(r)) => {
                    d.server = r.clone();
                    kept_apart.insert(*id);
                    out.listed.insert(*id, Listing::MovedIntoKept);
                }
                _ => d.device_only = true,
            }
            changed = true;
        }
        if !changed {
            break;
        }
    }
}

/// A device's delete never reaches into what waits on Hearth (I10: a
/// Hearth item listed as waiting, and what is in it, is not written by
/// this device; R21 part 3: a folder's delete leaves on Hearth what this
/// device does not sync). An item gone from the outcome that Hearth has
/// inside an item that waits there (`server_only`, stage 8) stays on
/// Hearth as it is, waiting with it (seed 37817: Desk deleted `d1` while
/// Lap moved it into `F5.TXT`, which waits on Desk for the name its own
/// `f5.txt` holds; the delete was sent into the waiting folder).
fn keep_what_waits_on_hearth(
    decided: &mut BTreeMap<NodeId, Decided>,
    remote: &IdTree,
    merged: &BTreeMap<NodeId, NodeId>,
) {
    let waiting: BTreeSet<NodeId> = decided
        .iter()
        .filter(|(_, d)| d.alive && d.server_only)
        .map(|(id, _)| *id)
        .collect();
    if waiting.is_empty() {
        return;
    }
    let inside_waiting = |id: NodeId| {
        let mut at = remote.get(id).map_or(ROOT, |n| n.parent);
        for _ in 0..=remote.nodes.len() {
            if at == ROOT {
                return false;
            }
            if waiting.contains(&at) {
                return true;
            }
            at = remote.get(at).map_or(ROOT, |n| n.parent);
        }
        false
    };
    for (id, d) in decided.iter_mut() {
        // (A node made one with another, R51's folder and folder, is not
        // gone: it lives on as that one.)
        if d.alive || merged.contains_key(id) || !inside_waiting(*id) {
            continue;
        }
        if let Some(r) = remote.get(*id) {
            d.alive = true;
            d.server = r.clone();
            d.server_only = true;
        }
    }
}

/// A set of live nodes whose server parents loop, if there is one.
fn find_cycle(decided: &BTreeMap<NodeId, Decided>) -> Option<Vec<NodeId>> {
    for start in decided.keys() {
        let mut seen: Vec<NodeId> = Vec::new();
        let mut at = *start;
        while at != ROOT {
            if let Some(pos) = seen.iter().position(|x| *x == at) {
                return Some(seen[pos..].to_vec());
            }
            seen.push(at);
            match decided.get(&at) {
                Some(d) => at = d.server.parent,
                None => break,
            }
        }
    }
    None
}

/// The first conflict copy name for `original` in `parent` that no live
/// node holds there, on Hearth exactly or on the device by key ("If the
/// name is taken, ` 2`, ` 3` and so on go before the closing bracket").
fn free_conflict_name(
    decided: &BTreeMap<NodeId, Decided>,
    parent: NodeId,
    original: &str,
    ctx: &DeviceContext,
    stamp: Stamp,
) -> String {
    let taken: BTreeSet<String> = decided
        .values()
        .filter(|d| d.alive)
        .flat_map(|d| [&d.server, &d.device])
        .filter(|n| n.parent == parent && !n.name.is_empty())
        .map(|n| one_name_key(ctx.volume, &n.name))
        .collect();
    let mut n = 1;
    loop {
        let candidate = conflict_name(original, &ctx.device, stamp, n, HEARTH_NAME_BYTES_MAX);
        if !taken.contains(&one_name_key(ctx.volume, &candidate)) {
            return candidate;
        }
        n += 1;
    }
}

/// Stage 7: in each folder of Hearth's tree, two live nodes with one name
/// (same bytes, sync-api 13) are resolved, first by R4 and then by the
/// creation rows of 3.5:
///
/// - two items of the device's own folder whose names on disk differ and
///   are one in NFC (3.17, R4): "One of them syncs under the NFC name: the
///   one already synced if either is; else the one whose name on disk is
///   already NFC; else the one whose name sorts first as bytes. The other
///   stays on the device, untouched, never uploaded, listed as
///   `name_clash`." Items, folders as well as files (the review's finding
///   9), and before the rows below, which speak of the two sides;
/// - folder and folder: one folder, contents merged (and then merged by
///   the same rules, which the loop does), but never two entries Hearth
///   holds (R51: "Two entries that both exist on Hearth are never made
///   one"): then the device's steps aside under a conflict copy's name;
/// - file and folder: the folder keeps the name, the file becomes a
///   conflict copy;
/// - file and file, equal hash: adopted as one node, unless both are
///   entries Hearth holds (R51: the device's steps aside, "the one place
///   a conflict copy's name is given where two contents are equal");
/// - file and file, different: "remote keeps the name", the other
///   becomes a conflict copy.
///
/// "Remote" is the node Hearth already holds at that name; a node placed
/// there by this device is the one that steps aside, by a rename of its
/// own entry where Hearth has it (R11, R51).
// One branch per rule, in the order above. It reads the three trees and
// the context and writes the four things the stage decides (the nodes,
// the outcome, the folders made one, the items kept apart); bundling them
// into a struct for this one call would hide which it changes.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn resolve_server_clashes(
    decided: &mut BTreeMap<NodeId, Decided>,
    base: &IdTree,
    local: &IdTree,
    remote: &IdTree,
    ctx: &DeviceContext,
    out: &mut Settled,
    merged: &mut BTreeMap<NodeId, NodeId>,
    kept_apart: &mut BTreeSet<NodeId>,
) -> Result<(), ModelError> {
    // Each pass removes a node, renames one to a free name or sets one
    // apart on the device, so the loop ends; the bound is a guard against
    // a model bug, not a rule.
    for _ in 0..=(decided.len() * 4 + 8) {
        let mut groups: BTreeMap<(NodeId, String), Vec<NodeId>> = BTreeMap::new();
        // (With a file the device keeps for want of the right to create
        // it, where Hearth holds the name: the lead's plan ruling of
        // 2026-12-04, "a file listed read_only_create whose name Hearth
        // later holds: equal content is one item; different, Hearth's
        // file comes down at the name and the device's becomes a conflict
        // copy, listed read_only_create, nothing sent. Another spelling:
        // the device's item is never touched (E40). The order of arrival
        // (same round or later) changes nothing." It joins the group of
        // its name, by the same bytes, and the rows of files decide.)
        let kept_create = |id: &NodeId, d: &Decided| {
            d.device_only
                && !d.is_folder
                && matches!(out.listed.get(id), Some(Listing::ReadOnlyCreate))
        };
        for (id, d) in decided.iter() {
            if d.alive && (!d.device_only || kept_create(id, d)) {
                groups
                    .entry((d.server.parent, d.server.name.clone()))
                    .or_default()
                    .push(*id);
            }
        }
        // (A group of such a file alone with nothing of Hearth's is no
        // clash.)
        let Some(((parent, wanted), group)) = groups.into_iter().find(|(_, g)| {
            g.iter().filter(|id| !decided[*id].device_only).count() > 0 && g.len() > 1
        }) else {
            return Ok(());
        };
        let on_hearth = |id: &NodeId| {
            remote
                .get(*id)
                .is_some_and(|r| r.parent == parent && r.name == wanted)
        };
        // R4: the device's own spellings of this name in this folder.
        let spellings: Vec<NodeId> = group
            .iter()
            .copied()
            .filter(|id| {
                local
                    .get(*id)
                    .is_some_and(|l| l.parent == parent && nfc(&l.name) == wanted)
            })
            .collect();
        let names: BTreeSet<&str> = spellings
            .iter()
            .filter_map(|id| local.get(*id).map(|l| l.name.as_str()))
            .collect();
        if names.len() > 1 {
            let mut ranked = spellings;
            // "the one already synced if either is" (and most of all the
            // one Hearth holds under this very name); "else the one whose
            // name on disk is already NFC; else the one whose name sorts
            // first as bytes".
            ranked.sort_by_key(|f| {
                let on_disk = local.get(*f).map_or_default(|n| n.name.clone());
                (
                    !on_hearth(f),
                    !base.has(*f),
                    nfc(&on_disk) != on_disk,
                    on_disk.into_bytes(),
                )
            });
            // The lead's ruling on seed 9779: R4's listing lasts while two
            // spellings compete for the name. Where Hearth holds another
            // item at it and the first spelling loses the name to that
            // item (a file against Hearth's folder, or against Hearth's
            // file of another content: it becomes a conflict copy), the
            // first leaves the name now, and the next pass ranks the
            // spellings left against Hearth's item again: the outcome is
            // the same whether the window is merged at once or round by
            // round.
            let hearths = group
                .iter()
                .copied()
                .find(|id| on_hearth(id) && !ranked.contains(id));
            if let (Some(h), Some(top)) = (hearths, ranked.first().copied()) {
                let (t, held) = (&decided[&top], &decided[&h]);
                let loses = !t.is_folder
                    && (held.is_folder || !t.server.kind.same_content(&held.server.kind));
                if loses {
                    rename_to_copy(decided, top, &wanted, ctx, out);
                    continue;
                }
            }
            for f in ranked.iter().skip(1) {
                // A new item stays on the device only, with what is in it.
                // One that Hearth has under another name (the person
                // renamed a synced item into the second spelling, seed
                // 2208) stays where it is on both sides: the rename cannot
                // go up, and nothing of it is deleted there. Only the name
                // waits: its content syncs through the pair both ways, as
                // the rows decided it (the lead's ruling on seed 3861;
                // seeds 66895 and 67303 of the spans on fe7d7da: the web's
                // edit of Hearth's end never came down, and with an edit
                // on each side the round made the same conflict for ever).
                if let (Some(d), Some(l)) = (decided.get_mut(f), local.get(*f)) {
                    match remote.get(*f) {
                        Some(r) => {
                            d.server = Node {
                                parent: r.parent,
                                name: r.name.clone(),
                                kind: d.server.kind.clone(),
                            };
                            d.device = Node {
                                parent: l.parent,
                                name: nfc(&l.name),
                                kind: d.device.kind.clone(),
                            };
                        }
                        None => d.device_only = true,
                    }
                }
                out.listed.insert(*f, Listing::SecondSpelling);
            }
            spread_device_only(decided, base, remote, kept_apart, out);
            continue;
        }
        let folders: Vec<NodeId> = group
            .iter()
            .copied()
            .filter(|id| decided[id].is_folder)
            .collect();
        let files: Vec<NodeId> = group
            .iter()
            .copied()
            .filter(|id| !decided[id].is_folder)
            .collect();
        if folders.len() > 1 {
            // folder and folder: one folder; Hearth's keeps its id. But
            // another entry of Hearth's moved here by the device steps
            // aside (R51).
            let keeper = folders
                .iter()
                .copied()
                .find(on_hearth)
                .unwrap_or(folders[0]);
            for other in folders.iter().copied().filter(|f| *f != keeper) {
                if remote.has(other) && remote.has(keeper) {
                    rename_to_copy(decided, other, &wanted, ctx, out);
                    continue;
                }
                for d in decided.values_mut() {
                    if d.server.parent == other {
                        d.server.parent = keeper;
                    }
                    if d.device.parent == other {
                        d.device.parent = keeper;
                    }
                }
                if let Some(d) = decided.get_mut(&other) {
                    d.alive = false;
                }
                merged.insert(other, keeper);
            }
            continue;
        }
        if folders.len() == 1 {
            // file and folder: the folder keeps the name.
            // Unless Hearth holds the file there and the mount's rights
            // refuse moving it aside (sync-api 5.2: a move needs the
            // right to delete at its source and to create at its
            // target). The lead's ruling of 2026-12-04 on seed 21452:
            // "the read-only delete row applies: the file is downloaded
            // again and keeps its name. The person's new folder then
            // meets the name-clash rule: the version committed on Hearth
            // keeps the name and the local one steps aside." It needs
            // only the right to create; without that the folder is a
            // create kept local already and never comes here.
            let mut placed = IdTree::new();
            for (id, d) in decided.iter() {
                placed.nodes.insert(*id, d.server.clone());
            }
            let rights = folder_perms(&placed, parent, ctx) & place_perms(&placed, parent, ctx);
            let may_move = rights & perms::DELETE != 0 && rights & perms::CREATE != 0;
            if !may_move && files.iter().any(on_hearth) && !remote.has(folders[0]) {
                rename_to_copy(decided, folders[0], &wanted, ctx, out);
                continue;
            }
            for f in files {
                rename_to_copy(decided, f, &wanted, ctx, out);
            }
            continue;
        }
        // file and file: the one Hearth holds at this name keeps it; with
        // none, any one (two new files of two devices cannot both be
        // here: one is Hearth's by now).
        let keeper = files.iter().copied().find(on_hearth).unwrap_or(files[0]);
        let keeper_kind = decided[&keeper].server.kind.clone();
        for f in files.into_iter().filter(|f| *f != keeper) {
            let two_entries = remote.has(f) && remote.has(keeper);
            if decided[&f].server.kind.same_content(&keeper_kind) && !two_entries {
                // equal hash: adopt as one node, no transfer.
                if let Some(d) = decided.get_mut(&f) {
                    d.alive = false;
                }
                // (A kept create that is Hearth's file after all is
                // listed no longer.)
                out.listed.remove(&f);
                merged.insert(f, keeper);
            } else {
                rename_to_copy(decided, f, &wanted, ctx, out);
            }
        }
    }
    Err(ModelError::NoProgress)
}

/// Renames node `id` (which wanted `wanted`) to a conflict copy name on
/// both sides and records the copy.
fn rename_to_copy(
    decided: &mut BTreeMap<NodeId, Decided>,
    id: NodeId,
    wanted: &str,
    ctx: &DeviceContext,
    out: &mut Settled,
) {
    let Some(d) = decided.get(&id) else { return };
    let stamp = Stamp::local(d.server.kind.mtime(), ctx.utc_offset_secs);
    let parent = d.server.parent;
    let name = free_conflict_name(decided, parent, wanted, ctx, stamp);
    // An item the device keeps under a place of its own (a name Hearth
    // refuses, stage 4) steps aside on Hearth only: on the device it is
    // left as it is, listed (seed 11410: renamed on the disk too, the
    // item lost its listing and its row, and its synced content was
    // overwritten).
    let kept_apart = d.device.parent != d.server.parent || d.device.name != d.server.name;
    if let Some(d) = decided.get_mut(&id) {
        d.server.name.clone_from(&name);
        if !kept_apart {
            d.device.name = name;
        }
        out.copies.push(CopyMade {
            id,
            hash: d.server.kind.hash().cloned().unwrap_or_default(),
            original_name: wanted.to_string(),
            from: id,
            reason: CopyReason::NameTaken,
        });
    }
}

/// Stage 8's spread: what lies in a folder that is Hearth's alone is
/// Hearth's alone, but for an item the device holds that Hearth moved
/// into a folder the device cannot hold
/// ([`keep_what_moved_into_an_unheld_folder`]).
fn spread_what_is_hearths_alone(
    decided: &mut BTreeMap<NodeId, Decided>,
    local: &IdTree,
    ctx: &DeviceContext,
    out: &mut Settled,
) {
    // What was Hearth's alone before this stage's refusals spread (by an
    // earlier stage's rule), for the ruling below.
    let alone_before: BTreeSet<NodeId> = decided
        .iter()
        .filter(|(_, d)| d.server_only)
        .map(|(id, _)| *id)
        .collect();
    propagate_flag(
        decided,
        // (What stays on the device alone is never Hearth's alone: the
        // review's finding 7.)
        |d| d.server_only || d.device_only,
        |d| d.server_only = true,
        |d| &d.server,
    );
    keep_what_moved_into_an_unheld_folder(decided, local, &alone_before, ctx, out);
}

/// The lead's plan ruling of 2026-12-04 (the simulator's seed 20983):
/// Hearth moves an item the device holds into a folder that is not on
/// the device because its name cannot be held there. "the file stays at
/// its synced place, listed `other_name` with Hearth's place; content and
/// delete sync by identity; the move is followed when the folder can be
/// held"; on Hearth's path it carries the reason of the folder above.
/// (Before: the item went off the device with the folder's listing over
/// it.) A folder as a file (the lead, 2026-12-05: "R42's fourth point
/// speaks of the renamed "item", file or folder ... and R10 says a
/// folder's contents go on syncing under the old name. So a FOLDER
/// Hearth moves into a folder the device cannot hold stays at its synced
/// place with what is in it, listed `other_name`, its contents syncing by
/// identity").
fn keep_what_moved_into_an_unheld_folder(
    decided: &mut BTreeMap<NodeId, Decided>,
    local: &IdTree,
    alone_before: &BTreeSet<NodeId>,
    ctx: &DeviceContext,
    out: &mut Settled,
) {
    // An item of the disk that only the spread made Hearth's alone.
    let spread = |id: &NodeId, d: &Decided| {
        d.alive
            && d.server_only
            && !alone_before.contains(id)
            && local.has(*id)
            && device_refuses(ctx.volume, &d.device.name).is_none()
    };
    // Each pass keeps an item or frees one below a kept item, so the
    // loop ends.
    loop {
        // Directly below a folder the device does not have for its name:
        // it stays where the disk has it, with that folder's reason.
        let kept: Vec<(NodeId, DeviceRefusal)> = decided
            .iter()
            .filter(|(id, d)| spread(id, d))
            .filter_map(|(id, d)| {
                let above = decided.get(&d.server.parent)?;
                match out.listed.get(&d.server.parent) {
                    Some(Listing::DeviceRefused(r)) if above.server_only => Some((*id, *r)),
                    _ => None,
                }
            })
            .collect();
        // What is in a folder so kept goes on syncing in it (R10: "a
        // folder's contents" under the name the folder has here).
        let below: Vec<NodeId> = decided
            .iter()
            .filter(|(id, d)| {
                spread(id, d)
                    && !out.listed.contains_key(id)
                    && decided
                        .get(&d.server.parent)
                        .is_some_and(|p| p.alive && !p.server_only && !p.device_only)
            })
            .map(|(id, _)| *id)
            .collect();
        if kept.is_empty() && below.is_empty() {
            return;
        }
        for (id, reason) in kept {
            if let (Some(d), Some(here)) = (decided.get_mut(&id), local.get(id)) {
                d.server_only = false;
                d.device.parent = here.parent;
                d.device.name = nfc(&here.name);
                out.listed.insert(id, Listing::DeviceRefused(reason));
            }
        }
        for id in below {
            if let Some(d) = decided.get_mut(&id) {
                d.server_only = false;
            }
        }
    }
}

/// R10 and R42 for item `id`, which the device holds and which cannot
/// take on the device the name Hearth gave it: "the item keeps its old
/// name on the device"; "If Hearth also moved it to another folder: it
/// moves there under the name it has on the device when that name is
/// free there under the volume's rules; otherwise it stays where it is,
/// listed the same. This holds for R10's own case too."
fn keep_own_name(
    decided: &mut BTreeMap<NodeId, Decided>,
    id: NodeId,
    local: &IdTree,
    held_outside: &BTreeSet<(NodeId, String)>,
    ctx: &DeviceContext,
) {
    let Some(here) = local.get(id) else { return };
    let name = nfc(&here.name);
    let key = one_name_key(ctx.volume, &name);
    let target = decided.get(&id).map_or(here.parent, |d| d.server.parent);
    let target_on_device = target == ROOT
        || decided
            .get(&target)
            .is_some_and(|t| t.alive && !t.server_only && t.is_folder);
    let free = !held_outside.contains(&(target, key.clone()))
        && !decided.iter().any(|(other, o)| {
            *other != id
                && o.alive
                && !o.server_only
                && o.device.parent == target
                && one_name_key(ctx.volume, &o.device.name) == key
        });
    let parent = if target != here.parent && target_on_device && free {
        target
    } else {
        here.parent
    };
    if let Some(d) = decided.get_mut(&id) {
        d.device.parent = parent;
        d.device.name = name;
    }
}

/// Stage 8: the device's side of names (3.8). Hearth's entries that the
/// device cannot hold, or that it would hold under the same name as
/// another item (one of sync's, or one the disk holds outside sync:
/// `held_outside`), stay on Hearth and are listed. (The engine's own names
/// never reach this stage: they are left out of both pictures with the
/// ignored names, 3.17 R21.)
///
/// When Hearth gives an item the device already holds such a name, only
/// the name stays behind (3.17, R10): the item keeps its old name on the
/// device, listed, and everything else about it (a file's content, a
/// folder's contents) goes on syncing by identity.
///
/// Which item is "on the device under this very name" is read through
/// `merged` (stage 7's folders made one and files adopted as one, gone to
/// kept): the disk's folder or file that became Hearth's node of that
/// name is that node on the disk (seed 15506: after a restore, the disk's
/// `D8` made one with Hearth's `D8` held its name against Hearth's `d8`
/// on a volume that holds the two as one, and lost it).
fn resolve_device_names(
    decided: &mut BTreeMap<NodeId, Decided>,
    (base, local, remote): (&IdTree, &IdTree, &IdTree),
    merged: &mut BTreeMap<NodeId, NodeId>,
    held_outside: &BTreeSet<(NodeId, String)>,
    ctx: &DeviceContext,
    out: &mut Settled,
) {
    for (id, d) in &mut *decided {
        if !d.alive || d.device_only {
            continue;
        }
        let Some(why) = device_refuses(ctx.volume, &d.device.name).map(Listing::DeviceRefused)
        else {
            continue;
        };
        if local.get(*id).is_none() {
            d.server_only = true;
        }
        out.listed.insert(*id, why);
    }
    // R10 and R42, point 4: an item the device holds keeps the name it
    // has here; where Hearth also moved it to another folder, it follows
    // there under that name when the name is free there.
    let refused: Vec<NodeId> = decided
        .iter()
        .filter(|(id, d)| {
            d.alive
                && !d.server_only
                && matches!(out.listed.get(id), Some(Listing::DeviceRefused(_)))
        })
        .map(|(id, _)| *id)
        .collect();
    for id in refused {
        keep_own_name(decided, id, local, held_outside, ctx);
    }
    spread_what_is_hearths_alone(decided, local, ctx, out);
    // Name clashes by the volume's key (3.8: "the first to arrive is
    // synced, the second is listed as 'name clash on this device' and
    // left on Hearth"). An item that is on the device under this very
    // name stays as it is (the disk holds it, whatever the key
    // estimates, 3.17 R7). Every other item that wants the name is the
    // clash and waits, listed: one that is not on the device stays on
    // Hearth; one that is here under another name, and which Hearth
    // renamed into the clash, keeps the name it has here while its
    // content goes on syncing (R10: "only the name stays behind"; a name
    // another item holds is a name this device cannot give it). Where no
    // item holds the name yet, one takes it, and when none of them is on
    // the device any one may arrive first.
    loop {
        let mut groups: BTreeMap<(NodeId, String), Vec<NodeId>> = BTreeMap::new();
        for (id, d) in decided.iter() {
            if d.alive && !d.server_only {
                groups
                    .entry((d.device.parent, one_name_key(ctx.volume, &d.device.name)))
                    .or_default()
                    .push(*id);
            }
        }
        let mut changed = false;
        for (name, group) in groups {
            // An item outside sync that is on the disk under this name
            // holds it like any other (the disk cannot hold two): every
            // item that wants the name waits (seed 9809: a folder Hearth
            // renamed to `thumbs.db` beside the device's own, ignored,
            // `Thumbs.db` on a volume that holds the two as one).
            let outside = held_outside.contains(&name);
            if group.len() < 2 && !outside {
                continue;
            }
            let holds_it = |id: &NodeId| {
                let Some(d) = decided.get(id) else {
                    return false;
                };
                // (A rename to another spelling holds the name only where
                // the volume holds the two spellings as one, never by the
                // engine's key alone: an item renamed on Hearth to a
                // spelling the key calls its own but the volume holds as
                // another name is a claimant, not a holder; seeds 5385 and 40397 of the spans
                // on 9d836de: NTFS keeps `STRA\u{1e9e}E` apart from `stra\u{df}e`, which
                // it holds as one with `Stra\u{df}e`, and the merge asked the disk
                // for both.)
                on_disk_as(*id, local, merged).into_iter().any(|here| {
                    merged_into(merged, here.parent) == d.device.parent
                        && one_name_key(ctx.volume, &here.name)
                            == one_name_key(ctx.volume, &d.device.name)
                        && (nfc(&here.name) == nfc(&d.device.name)
                            || volume_key(ctx.volume, &here.name)
                                == volume_key(ctx.volume, &d.device.name))
                })
            };
            let (holders, claimants): (Vec<NodeId>, Vec<NodeId>) =
                group.iter().copied().partition(|id| holds_it(id));
            // A new file of the disk and a new file of Hearth's, unknown to
            // each other, under one name as this volume compares names,
            // with equal content: one file (3.8: "the same name in another
            // form is the same file, never a new one"; 3.5's creation row,
            // "file and file, equal hash: adopt as one node, no
            // transfer"). Hearth's entry and its spelling stay (3.8: "The
            // remote name is the truth of how a name is spelled"); the
            // disk's file is that entry from now on (seed 20536: after a
            // lost database, the disk's `f3.txt` went up as a second file
            // beside Hearth's `F3.TXT` of the same content). Different
            // contents stay the clash below (the lead's ruling on the
            // simulator's seed 43).
            if let ([holder], [claimant]) = (holders.as_slice(), claimants.as_slice())
                && let Some(kept) =
                    adopted_spelling(decided, *holder, *claimant, base, local, remote)
            {
                if let Some(d) = decided.get_mut(holder) {
                    d.alive = false;
                }
                merged.insert(*holder, kept);
                changed = true;
                continue;
            }
            let waiting: Vec<NodeId> = if holders.is_empty() && !outside {
                if claimants.iter().all(|id| !local.has(*id)) {
                    out.device_alternatives
                        .push(group.iter().copied().collect());
                }
                claimants.into_iter().skip(1).collect()
            } else {
                claimants
            };
            for id in waiting {
                if local.has(id) {
                    keep_own_name(decided, id, local, held_outside, ctx);
                } else if let Some(d) = decided.get_mut(&id) {
                    d.server_only = true;
                }
                out.listed.insert(id, Listing::NameClash);
                changed = true;
            }
        }
        if !changed {
            break;
        }
        // (By the same rule as the first spread, which keeps what Hearth
        // moved into a folder the device cannot hold: a bare spread here
        // took such a folder off the device whenever a name clash
        // anywhere changed the round; seeds 1696, 2530 and 3410 of the
        // proof on 48b8f13.)
        spread_what_is_hearths_alone(decided, local, ctx, out);
    }
}
