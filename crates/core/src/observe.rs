//! What the engine lets checkers and status screens see
//! (docs/observation.md). A snapshot, read from the store in one pass; it
//! says what the engine holds, never how it decides.

use std::collections::{BTreeMap, BTreeSet};

use crate::engine::PauseReason;
use crate::ids::{
    Cursor, Etag, FileId, Hash, Kind, MountId, NodeId, OpId, Perms, RecoveredId, RemoteId,
};
use crate::names::{LocalName, LocalPath, NameKey};
use crate::store::{Store, StoreResult};
use crate::tree::{Condition, MountRow, OpKind, ProblemKind, Subject};
use crate::view;

/// Where the engine is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Before the first full start (hello, root guard, recovery).
    Starting,
    /// Syncing or idle.
    Running,
    /// Stopped by a guard.
    Paused(PauseReason),
}

/// One mount as observed.
// A mount's own flags (contract 4) and the engine's facts about it.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountView {
    /// Hearth's id.
    pub id: MountId,
    /// The storage key.
    pub storage: String,
    /// The restore epoch.
    pub epoch: String,
    /// The node of its root entry.
    pub root_node: NodeId,
    /// Where it sits under the sync root.
    pub local_path: Vec<String>,
    /// The cursor durably applied.
    pub cursor: Option<Cursor>,
    /// Caught up, not listing, nothing departed waiting (6.6 rule 7).
    pub settled: bool,
    /// The person chose to sync it.
    pub selected: bool,
    /// Rights bits.
    pub perms: Perms,
    /// The name to show for whoever its writes count against (never
    /// compared: R35).
    pub owner_name: String,
    /// Deletes go to Hearth's trash.
    pub trash: bool,
    /// Replaced content becomes a version.
    pub versions: bool,
    /// Hearth said this mount's storage is down (503 `unavailable` naming
    /// it): its transfers are held back together and nothing of it
    /// changes on disk until it answers again. The mount has not left
    /// (R31).
    pub held_back: bool,
}

/// Hearth's picture of a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteView {
    /// Entry id.
    pub id: RemoteId,
    /// Parent entry id.
    pub parent: Option<RemoteId>,
    /// NFC name.
    pub name: String,
    /// File or folder.
    pub kind: Kind,
    /// Bytes.
    pub size: u64,
    /// Etag.
    pub etag: Option<Etag>,
    /// Hash.
    pub hash: Option<Hash>,
    /// Execute bit.
    pub exec: bool,
    /// Sequence number.
    pub seq: u64,
    /// Modification time, microseconds.
    pub mtime_us: i64,
}

/// The disk's picture of a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalView {
    /// Parent node.
    pub parent: Option<NodeId>,
    /// Name bytes on disk.
    pub name: LocalName,
    /// Comparison key on this volume.
    pub name_key: NameKey,
    /// File or folder.
    pub kind: Kind,
    /// File id.
    pub file_id: FileId,
    /// Bytes.
    pub size: u64,
    /// Modification time, ns.
    pub mtime_ns: i64,
    /// Status change time, ns.
    pub ctime_ns: i64,
    /// Execute bit.
    pub exec: bool,
    /// Hash, once hashed at rest.
    pub hash: Option<Hash>,
}

/// What a synced file's content stands checked by against Hearth's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    /// Hearth's picture of the entry has a hash: the base's hash is
    /// compared with it (I5).
    Hash,
    /// Hearth has no hash for the entry (`hash: null`, contract 7, R19):
    /// the device verified the download by size and etag only, and its
    /// base records the hash the device computed, which Hearth's hash is
    /// compared with when it comes. The plan's words: "verified by size
    /// and etag only, and says so" (docs/sync.md 4.5 item 2). Also while
    /// Hearth's hash, come later for the same etag, is not the base's:
    /// until the second download is verified (R19, `checked_by`).
    SizeAndEtagOnly,
}

/// What a synced file's base stands checked by against Hearth's picture
/// of the entry (R19). By hash when Hearth has one and, for the base's own
/// etag, it is the base's hash. Hearth's hash for that same etag that is
/// not the base's says the bytes the device verified by size and etag
/// were wrong: the copy is downloaded again, and until that download is
/// verified it stands checked by size and etag only (it was never checked
/// by hash; read as `Hash`, the observation claimed a check that failed).
/// A newer etag on Hearth is a change to come, judged as before by
/// whether Hearth has a hash for it.
fn checked_by(s: &crate::tree::SyncedRow, r: &crate::tree::RemoteRow) -> Checked {
    match r.hash {
        None => Checked::SizeAndEtagOnly,
        Some(h) if r.etag == s.remote_etag && s.hash != Some(h) => Checked::SizeAndEtagOnly,
        Some(_) => Checked::Hash,
    }
}

/// The base of a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncedView {
    /// Parent node then.
    pub parent: Option<NodeId>,
    /// NFC name then.
    pub name: String,
    /// File or folder.
    pub kind: Kind,
    /// Bytes.
    pub size: u64,
    /// Hash then.
    pub hash: Option<Hash>,
    /// Hearth's etag then.
    pub remote_etag: Option<Etag>,
    /// Local file id then.
    pub local_file_id: FileId,
    /// For a file on Hearth's picture, what its content stands checked
    /// by (R19); `None` for a folder, or a file Hearth's picture no longer
    /// has.
    pub checked: Option<Checked>,
    /// The id of the entry that left Hearth for its trash, if it did.
    pub trashed: Option<crate::ids::RemoteId>,
}

/// One node as observed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeView {
    /// The engine's id.
    pub node: NodeId,
    /// The mount it belongs to.
    pub mount: MountId,
    /// Hearth's picture.
    pub remote: Option<RemoteView>,
    /// The disk's picture.
    pub local: Option<LocalView>,
    /// The base.
    pub synced: Option<SyncedView>,
    /// Its path by the local picture.
    pub local_path: Option<LocalPath>,
    /// Its path by Hearth's picture (mount path and names).
    pub remote_path: Option<Vec<String>>,
    /// Its listed problem, if any.
    pub problem: Option<ProblemKind>,
    /// Out of sync by choice or rule: below a folder the person chose not
    /// to sync, below an end-to-end encrypted folder, or (on Hearth only)
    /// matched by the ignore rules. Such a node is not expected to
    /// converge (I8 speaks of synced paths).
    pub excluded: bool,
}

/// The condition an operation's remote write carries.
pub type ConditionView = Condition;

/// One operation in flight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpView {
    /// Its id.
    pub id: OpId,
    /// What it does.
    pub kind: OpKind,
    /// The node.
    pub node: NodeId,
    /// The durable point reached, for logs.
    pub state: String,
    /// Tries so far.
    pub attempt: u32,
    /// Not before (ns, a wall moment on the `Clock` as of the engine's
    /// latest reading; the engine keeps it on its timeline).
    pub next_try: Option<i64>,
    /// Its remote write's condition.
    pub condition: Option<ConditionView>,
}

/// One listed problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemView {
    /// The node, if it has one.
    pub node: Option<NodeId>,
    /// A path for people.
    pub path: String,
    /// The kind.
    pub kind: ProblemKind,
    /// Words for people.
    pub reason: String,
    /// Times seen.
    pub count: u32,
}

/// One file kept in `.hearthsync/recovered/` (R17, R24 (e), R52).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveredView {
    /// Its id.
    pub id: RecoveredId,
    /// Where it was found.
    pub original_path: LocalPath,
    /// Where it is.
    pub path: LocalPath,
    /// Its content, when it could be read.
    pub hash: Option<Hash>,
    /// Bytes.
    pub size: u64,
    /// When (ns).
    pub at: i64,
}

/// Which side of a mount a mass removal is on.
pub use crate::tree::Side;

/// The files of one mount and side that a mass removal would take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MassChangeItem {
    /// The mount.
    pub mount: MountId,
    /// The side.
    pub side: Side,
    /// Files the plan would remove there.
    pub count: u64,
    /// The first few paths, for the person.
    pub examples: Vec<String>,
}

/// A paused mass change (docs/sync.md 3.11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MassChangeView {
    /// Pass this to `Engine::approve_mass_change` to let the removals this
    /// question showed go on, or to `Engine::keep_mass_change` to keep the
    /// files; anything the plan removes beyond them is counted afresh. It
    /// names the removals, so another plan of the same size has another
    /// token.
    pub token: u64,
    /// Files already removed, or on their way, since the engine last
    /// rested or was last answered: counted with those below.
    pub removed_before: u64,
    /// The files it would remove now, by mount and side; with
    /// `removed_before` they are over `Config::mass_change_count`.
    pub items: Vec<MassChangeItem>,
}

/// Everything observable at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    /// Where the engine is.
    pub phase: Phase,
    /// The mounts.
    pub mounts: Vec<MountView>,
    /// Every node, by id.
    pub nodes: Vec<NodeView>,
    /// Operations in flight, by id.
    pub ops: Vec<OpView>,
    /// Listed problems.
    pub problems: Vec<ProblemView>,
    /// What the engine keeps in `.hearthsync/recovered/`.
    pub recovered: Vec<RecoveredView>,
    /// A paused mass change.
    pub mass_change: Option<MassChangeView>,
    /// Mount roots found missing on disk (their mounts are left alone).
    pub absent_roots: Vec<NodeId>,
    /// How many items on disk the ignore rules keep out of sync, as the
    /// last scans found them (R16: shown as a count, never as problems).
    pub ignored: u64,
    /// The nodes inside a listing by their wait: each waits for a listed
    /// node, directly or through other waiting nodes, and that listing
    /// covers it (E10: not listed again, never `Stuck`). Sorted.
    pub inside_listings: Vec<NodeId>,
}

impl Observation {
    /// The node with this id.
    #[must_use]
    pub fn node(&self, n: NodeId) -> Option<&NodeView> {
        self.nodes
            .binary_search_by_key(&n, |v| v.node)
            .ok()
            .map(|i| &self.nodes[i])
    }
}

/// Reads the snapshot.
///
/// # Errors
///
/// The store's, from its reads (`Io`, `Corrupt`).
// The whole snapshot, built field by field in one place.
#[allow(clippy::too_many_lines)]
pub fn observe(
    store: &dyn Store,
    phase: Phase,
    absent_roots: &BTreeSet<NodeId>,
    ignore: &crate::ignore::IgnoreRules,
    ignored: u64,
    held_back: &BTreeSet<MountId>,
    with_nodes: bool,
) -> StoreResult<Observation> {
    let unselected: BTreeSet<NodeId> = store.unselected()?.into_iter().collect();
    let mount_rows = store.mounts()?;
    let mounts_by_id: BTreeMap<MountId, MountRow> = mount_rows
        .iter()
        .map(|m| (m.id.clone(), m.clone()))
        .collect();
    let departed = !store.remote_departed()?.is_empty();
    let mounts = mount_rows
        .iter()
        .map(|m| MountView {
            id: m.id.clone(),
            storage: m.storage.clone(),
            epoch: m.epoch.clone(),
            root_node: m.root_node,
            local_path: m.local_path.clone(),
            cursor: m.cursor.clone(),
            settled: m.cursor.is_some() && m.listing.is_none() && m.caught_up && !departed,
            selected: m.selected,
            perms: m.perms,
            owner_name: m.owner_name.clone(),
            trash: m.trash,
            versions: m.versions,
            held_back: held_back.contains(&m.id),
        })
        .collect();
    let problems_rows = store.problems()?;
    let mut node_problem = BTreeMap::new();
    let mut problems = Vec::new();
    for p in &problems_rows {
        let (node, path) = match &p.subject {
            Subject::Node(n) => {
                node_problem.insert(*n, p.kind);
                (
                    Some(*n),
                    view::local_path(store, *n)?
                        .map(|lp| lp.display())
                        .or(view::remote_path(store, &mounts_by_id, *n)?.map(|v| v.join("/")))
                        .unwrap_or_default(),
                )
            }
            Subject::Path(lp) => (None, lp.display()),
        };
        problems.push(ProblemView {
            node,
            path,
            kind: p.kind,
            reason: p.reason.clone(),
            count: p.count,
        });
    }
    let mut nodes = Vec::new();
    // Every node's pictures, only when asked: a read of each node and of
    // its paths, which at 200,000 files is seconds, not what a status
    // may cost (`Engine::summary`).
    let all = if with_nodes {
        store.all_nodes()?
    } else {
        Vec::new()
    };
    for n in all {
        let Some(rec) = store.node(n)? else { continue };
        nodes.push(NodeView {
            node: n,
            mount: rec.mount.clone(),
            remote: rec.remote.as_ref().map(|r| RemoteView {
                id: r.id.clone(),
                parent: r.parent.clone(),
                name: r.name.clone(),
                kind: r.kind,
                size: r.size,
                etag: r.etag.clone(),
                hash: r.hash,
                exec: r.exec,
                seq: r.seq,
                mtime_us: r.mtime_us,
            }),
            local: rec.local.as_ref().map(|l| LocalView {
                parent: l.parent,
                name: l.name.clone(),
                name_key: l.key.clone(),
                kind: l.kind,
                file_id: l.file_id,
                size: l.size,
                mtime_ns: l.mtime_ns,
                ctime_ns: l.ctime_ns,
                exec: l.exec,
                hash: l.hash,
            }),
            synced: rec.synced.as_ref().map(|s| SyncedView {
                parent: s.parent,
                name: s.name.clone(),
                kind: s.kind,
                size: s.size,
                hash: s.hash,
                remote_etag: s.remote_etag.clone(),
                local_file_id: s.local_file_id,
                checked: match &rec.remote {
                    Some(r) if s.kind == Kind::File && r.kind == Kind::File => {
                        Some(checked_by(s, r))
                    }
                    _ => None,
                },
                trashed: s.trashed.clone(),
            }),
            local_path: if rec.local.is_some() {
                view::local_path(store, n)?
            } else {
                None
            },
            remote_path: if rec.remote.is_some() {
                view::remote_path(store, &mounts_by_id, n)?
            } else {
                None
            },
            problem: node_problem.get(&n).copied(),
            excluded: view::exclusion(store, &unselected, &rec)? != view::Exclusion::None
                || mounts_by_id.get(&rec.mount).is_none_or(|m| !m.selected)
                || (rec.local.is_none()
                    && rec.synced.is_none()
                    && view::remote_ignored(store, &mounts_by_id, ignore, &rec)?),
        });
    }
    let ops = store
        .ops()?
        .into_iter()
        .map(|o| OpView {
            id: o.id,
            kind: o.kind,
            node: o.node,
            state: format!("{:?}", o.state),
            attempt: o.attempt,
            next_try: o.next_try_ns,
            condition: o.condition,
        })
        .collect();
    let recovered = store
        .recovered()?
        .into_iter()
        .map(|r| RecoveredView {
            id: r.id,
            original_path: r.original,
            path: r.place,
            hash: r.hash,
            size: r.size,
            at: r.at_ns,
        })
        .collect();
    let mass_change = match &phase {
        Phase::Paused(PauseReason::MassChange(v)) => Some(v.clone()),
        _ => None,
    };
    Ok(Observation {
        phase,
        mounts,
        nodes,
        ops,
        problems,
        recovered,
        mass_change,
        absent_roots: absent_roots.iter().copied().collect(),
        ignored,
        inside_listings: waiting_inside_listings(store)?.into_iter().collect(),
    })
}

/// The waiting nodes covered by a listing: those that wait for a listed
/// node, and, through them, those that wait for those (E10). The engine's
/// `list_stuck` lists none of them; the observation shows them
/// (`Observation::inside_listings`).
pub(crate) fn waiting_inside_listings(store: &dyn Store) -> StoreResult<BTreeSet<NodeId>> {
    let mut todo: Vec<NodeId> = store
        .problems()?
        .into_iter()
        .filter_map(|p| p.subject.node())
        .collect();
    let mut covered = BTreeSet::new();
    while let Some(n) = todo.pop() {
        for w in store.waiters_on(n)? {
            if covered.insert(w) {
                todo.push(w);
            }
        }
    }
    Ok(covered)
}
