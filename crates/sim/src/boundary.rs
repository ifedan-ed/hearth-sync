//! The world's judge of the durability boundary (I11), written from the
//! lead's rule alone and kept apart from the engine's own encoding of it.
//!
//! The rule (the lead's ruling of 2026-11-29 on grouping, review
//! 2026-12-01 P3 and P4): one flush may cover a group of calls to the
//! outside only when each call's own intent row, and anything its
//! recovery depends on, is durable before that call. A call to the
//! outside is a call of the engine to the disk or a request to Hearth.
//!
//! Why a second judge: the core's test kit has a witness of the same rule
//! (`DurabilityWitness`), written by the engine's author and changed to
//! count rows "as the engine's rule does". When the engine and that
//! witness share a misreading, a judge built on the witness agrees with
//! both. This one reads neither the witness nor the engine's own account
//! of what a write is about (`Write::about`): it works from the
//! simulator's own record of what each store batch wrote (`Pending`, kept
//! by `SimStore` as the batches are committed) and of each call, described
//! by the simulated disk and the simulated Hearth (`DiskCall`, `HearthCall`
//! as they describe it). `BoundaryWatch` (store.rs) asks both and reports
//! where they differ.
//!
//! What "its recovery depends on" is taken to mean, from the rule and the
//! plan's I11 (a power cut loses only a suffix of what was not made
//! durable, and the next start must resume without breaking I1 to I5):
//!
//! - A call that changes nothing outside (a read, a listing, a stat, the
//!   feed, a flush of what was written) leaves nothing to recover: it
//!   depends on no row.
//! - A call that changes the outside depends on every row a waiting batch
//!   wrote about an item at a place the call names, at a folder above one,
//!   or below one: the item's node rows (its three pictures, its node, its
//!   selection, the person's Remove of it, its conflict record), and the
//!   rows of every operation on it, read whole: the operation's node, the
//!   folder it moves or makes into with the name it gives, every member of
//!   a swap with both its places, and its transfer with the temporary file
//!   and the upload session it names. A place is the item's path on the
//!   disk and its entry or its folder and name on Hearth, before the batch
//!   and after it: a cut that loses the batch gives back the place before.
//! - A row that only counts progress is not depended on: a transfer row
//!   whose temporary file and session a durable row already names, an
//!   operation row that changes only its attempt count or its retry time.
//!   Whatever a cut leaves of them, the next step resumes or reads again,
//!   and checks the hash before anything is visible (I4, I5).
//! - The planner's own bookkeeping is not depended on: a dirty mark, a
//!   wait, a pending listing of a folder, a mass-change count and its
//!   approval, a problem listed. A start reads everything again and finds
//!   them anew (an approval lost is asked for again).
//! - An id counter written with a batch is not depended on: it is in the
//!   batch whose rows use its ids.
//! - A mount's row is depended on by a call at its place (its path on the
//!   disk, its root on Hearth), and by an acknowledgement of the feed (the
//!   cursor it moves Hearth past). Any other value of the root (its marker,
//!   its volume, the ignore rules, the instance) is depended on by every
//!   call that changes the outside.
//! - A request that names nothing the simulator can place (an upload
//!   session it never saw start) may depend on anything.
//!
//! Invariants:
//!
//! - `Pending` holds exactly the batches committed with `apply_unsynced`
//!   since the last `sync` or `apply`, oldest first; a power cut that
//!   keeps `k` of them keeps the first `k` records.
//! - Every row of the store's writes is named in `Touch::of` with no
//!   catch-all, so a new kind of write must say here what it touches
//!   before the simulator builds.
//! - The judge keeps no state of its own between calls but `Pending`.

use std::cell::RefCell;
use std::rc::Rc;

use hearth_sync_core::ids::{NodeId, OpId, RemoteId};
use hearth_sync_core::names::{LocalName, LocalPath, NameKey};
use hearth_sync_core::store::{Batch, MetaKey, Store, Write};
use hearth_sync_core::tree::OpRow;
use unicode_normalization::UnicodeNormalization;

/// The places one recorded write touches, for the calls that may depend
/// on it.
#[derive(Clone, Debug, Default)]
pub struct Touch {
    /// What it is, for a finding.
    pub what: String,
    /// Paths on the disk.
    pub local: Vec<LocalPath>,
    /// Entries on Hearth.
    pub entries: Vec<RemoteId>,
    /// Places on Hearth: a folder's entry and a name.
    pub places: Vec<(RemoteId, String)>,
    /// Upload sessions it names.
    pub sessions: Vec<String>,
    /// A mount's row: an acknowledgement of the feed depends on it.
    pub mount: bool,
    /// A value of the whole root: every changing call depends on it.
    pub wide: bool,
    /// A transfer row of this operation whose temporary file and session
    /// the row the store held already named: progress, depended on only
    /// while the row that named them waits too (`Pending::record`).
    pub progress_of: Option<OpId>,
    /// A transfer row of this operation that names a temporary file or a
    /// session the store's row did not: what its progress rows rest on.
    pub names_transfer_of: Option<OpId>,
}

impl Touch {
    fn named(what: impl Into<String>) -> Touch {
        Touch {
            what: what.into(),
            ..Touch::default()
        }
    }

    fn is_empty(&self) -> bool {
        self.local.is_empty()
            && self.entries.is_empty()
            && self.places.is_empty()
            && self.sessions.is_empty()
            && !self.mount
            && !self.wide
    }

    /// Adds where node `n` is in `store`: its path on the disk (by its
    /// local picture, and by its base), its entry and its place on Hearth.
    fn add_node(&mut self, store: &dyn Store, n: NodeId) {
        if let Some(p) = local_path(store, n) {
            self.local.push(p);
        }
        if let Some(p) = base_path(store, n) {
            self.local.push(p);
        }
        let Ok(Some(rec)) = store.node(n) else {
            return;
        };
        if let Some(r) = &rec.remote {
            self.entries.push(r.id.clone());
            if let Some(parent) = &r.parent {
                self.places.push((parent.clone(), r.name.clone()));
            }
        }
        if let Some(s) = &rec.synced
            && let Some(parent) = s.parent.and_then(|p| remote_id(store, p))
        {
            self.places.push((parent, s.name.clone()));
        }
    }

    /// Adds a place an operation goes to: the name in the folder node
    /// `parent`, on the disk and on Hearth. The folder's own rows are not
    /// the operation's: a call below the folder depends on them only when
    /// a batch wrote them (then they are touched by their own write).
    fn add_place(&mut self, store: &dyn Store, parent: Option<NodeId>, name: Option<&str>) {
        let (Some(parent), Some(name)) = (parent, name) else {
            return;
        };
        if let Some(mut p) = local_path(store, parent) {
            p.0.push(LocalName(name.as_bytes().to_vec()));
            self.local.push(p);
        }
        if let Some(r) = remote_id(store, parent) {
            self.places.push((r, name.to_owned()));
        }
    }

    /// Adds every place operation `op` names, read whole: its node, where
    /// it goes, its swap's members with both their places, its transfer's
    /// temporary file and session.
    fn add_op(&mut self, store: &dyn Store, op: &OpRow) {
        self.add_node(store, op.node);
        self.add_place(store, op.target_parent, op.target_name.as_deref());
        for m in store.swap_members(op.id).unwrap_or_default() {
            self.add_node(store, m.node);
            self.add_place(store, m.from_parent, m.from_name.as_deref());
            self.add_place(store, m.to_parent, Some(&m.to_name));
        }
        if let Ok(Some(t)) = store.transfer(op.id) {
            self.local.extend(t.temp);
            self.sessions.extend(t.upload_id);
        }
    }

    /// Adds the places of operation `id` as `store` holds it.
    fn add_op_id(&mut self, store: &dyn Store, id: OpId) {
        if let Ok(Some(op)) = store.op(id) {
            self.add_op(store, &op);
        }
    }

    /// What one write touches in `store` (read once before the batch and
    /// once after it), or `None` for a row no call depends on (the
    /// module's list). Every kind of write is named here, with no
    /// catch-all.
    #[allow(clippy::too_many_lines)] // one arm per kind of write, each with its reason
    fn of(store: &dyn Store, w: &Write) -> Option<Touch> {
        let mut t = Touch::named(format!("{w:?}").chars().take(160).collect::<String>());
        match w {
            // The planner's own bookkeeping, and the problems it lists.
            Write::MarkDirty(_)
            | Write::Wait(..)
            | Write::ClearDirty(_)
            | Write::PutFolderList(_)
            | Write::DelFolderList(..)
            | Write::PutMassCount(_)
            | Write::DelMassCount(..)
            | Write::PutMassCounted(..)
            | Write::DelMassCounted(..)
            // The mass-change approval of the items counted (E59): lost,
            // the engine asks the person again, which loses nothing.
            | Write::ApproveMassItem(..)
            | Write::DelApprovedMassCounted(_)
            | Write::PutProblem(_)
            | Write::DelProblem(_)
            // Id counters, in the batch whose rows use their ids.
            | Write::PutMeta(
                MetaKey::NextNode
                | MetaKey::NextOp
                | MetaKey::NextRecovered
                | MetaKey::NextConflict
                | MetaKey::FeedRound
                | MetaKey::NextGeneration,
                _,
            ) => return None,
            // A value of the whole root.
            Write::PutMeta(..) | Write::DelMeta(_) => t.wide = true,
            Write::PutMount(m) => {
                t.mount = true;
                t.local.push(LocalPath(
                    m.local_path
                        .iter()
                        .map(|c| LocalName(c.as_bytes().to_vec()))
                        .collect(),
                ));
                t.entries.push(m.root_remote.clone());
                if let Some(old) = store.mounts().unwrap_or_default().iter().find(|o| o.id == m.id) {
                    t.local.push(LocalPath(
                        old.local_path
                            .iter()
                            .map(|c| LocalName(c.as_bytes().to_vec()))
                            .collect(),
                    ));
                }
            }
            Write::DelMount(id) => {
                t.mount = true;
                if let Some(old) = store.mounts().unwrap_or_default().iter().find(|o| &o.id == id) {
                    t.local.push(LocalPath(
                        old.local_path
                            .iter()
                            .map(|c| LocalName(c.as_bytes().to_vec()))
                            .collect(),
                    ));
                    t.entries.push(old.root_remote.clone());
                }
            }
            // A node's rows: its pictures, its node, its selection, the
            // person's Remove of it.
            Write::PutNode(n, _)
            | Write::DelNode(n)
            | Write::DelRemote(n)
            | Write::DelLocal(n)
            | Write::DelSynced(n)
            // E85's mark on the base (schema 20): lost, a later replace of
            // the item would rely on a version Hearth never kept.
            | Write::MarkOutsideVersions(n)
            | Write::Unselect(n)
            | Write::Reselect(n)
            | Write::PutRemovalApproval(n, _)
            | Write::DelRemovalApproval(n) => t.add_node(store, *n),
            Write::PutRemote(r) => {
                t.add_node(store, r.node);
                t.entries.push(r.id.clone());
                if let Some(p) = &r.parent {
                    t.places.push((p.clone(), r.name.clone()));
                }
            }
            Write::PutLocal(l) => {
                t.add_node(store, l.node);
                if let Some(mut p) = l.parent.and_then(|p| local_path(store, p)) {
                    p.0.push(l.name.clone());
                    t.local.push(p);
                }
            }
            Write::PutSynced(s) => {
                t.add_node(store, s.node);
                t.add_place(store, s.parent, Some(&s.name));
            }
            Write::PutConflict(c) => {
                t.add_node(store, c.node);
                t.add_node(store, c.copy);
            }
            Write::PutRecovered(r) => {
                t.local.push(r.original.clone());
                t.local.push(r.place.clone());
            }
            Write::DelRecovered(id) => {
                for r in store.recovered().unwrap_or_default() {
                    if r.id == *id {
                        t.local.push(r.original.clone());
                        t.local.push(r.place.clone());
                    }
                }
            }
            // An operation's rows, read whole.
            Write::PutOp(op) => {
                if progress_only_op(store, op) {
                    return None;
                }
                t.add_op(store, op);
            }
            Write::DelOp(id) => t.add_op_id(store, *id),
            Write::PutSwapMember(m) => {
                t.add_op_id(store, m.op);
                t.add_node(store, m.node);
                t.add_place(store, m.from_parent, m.from_name.as_deref());
                t.add_place(store, m.to_parent, Some(&m.to_name));
            }
            Write::PutTransfer(tr) => {
                let known = store.transfer(tr.op).ok().flatten();
                if known
                    .as_ref()
                    .is_some_and(|k| k.temp == tr.temp && k.upload_id == tr.upload_id)
                {
                    // Progress of a transfer a row already names; whether
                    // that row is durable is `Pending::record`'s question.
                    t.progress_of = Some(tr.op);
                } else {
                    t.names_transfer_of = Some(tr.op);
                }
                t.add_op_id(store, tr.op);
                t.local.extend(tr.temp.clone());
                t.sessions.extend(tr.upload_id.clone());
            }
        }
        Some(t)
    }
}

/// An operation row that changes only its attempt count or its retry
/// time against the row the store holds: progress, not intent.
fn progress_only_op(store: &dyn Store, op: &OpRow) -> bool {
    store.op(op.id).ok().flatten().is_some_and(|old| {
        old.kind == op.kind
            && old.node == op.node
            && old.state == op.state
            && old.condition == op.condition
            && old.target_parent == op.target_parent
            && old.target_name == op.target_name
            && old.expect_hash == op.expect_hash
    })
}

/// The path of a node by its local picture's parents (the sync root has
/// no parent and no name in the path); none when a folder above has no
/// local picture.
fn local_path(store: &dyn Store, node: NodeId) -> Option<LocalPath> {
    let mut parts = Vec::new();
    let mut cur = Some(node);
    // A cycle would be the store's corruption, which I11's other checks
    // report; never loop on it.
    for _ in 0..10_000 {
        let Some(n) = cur else {
            parts.reverse();
            return Some(LocalPath(parts));
        };
        let l = store.node(n).ok()??.local?;
        if l.parent.is_some() {
            parts.push(l.name);
        }
        cur = l.parent;
    }
    None
}

/// The path of a node by its base's parents, as `local_path`.
fn base_path(store: &dyn Store, node: NodeId) -> Option<LocalPath> {
    let mut parts = Vec::new();
    let mut cur = Some(node);
    for _ in 0..10_000 {
        let Some(n) = cur else {
            parts.reverse();
            return Some(LocalPath(parts));
        };
        let s = store.node(n).ok()??.synced?;
        if s.parent.is_some() {
            parts.push(LocalName(s.name.into_bytes()));
        }
        cur = s.parent;
    }
    None
}

/// The entry of a node on Hearth, by its remote picture.
fn remote_id(store: &dyn Store, node: NodeId) -> Option<RemoteId> {
    store.node(node).ok()??.remote.map(|r| r.id)
}

/// One batch committed and not yet durable, as the simulator recorded it.
#[derive(Clone, Debug)]
struct Recorded {
    /// The store's count of commits at it, for findings.
    commit: u64,
    /// What its writes touch.
    touches: Vec<Touch>,
}

/// The batches committed since the last flush, shared by the device's
/// store (which records them) and its watch (which judges calls by them).
#[derive(Clone, Debug, Default)]
pub struct Pending(Rc<RefCell<Vec<Recorded>>>);

impl Pending {
    /// What batch `b`'s writes touch in `store`: read once before the
    /// batch is applied and once after (`record` takes both), so a place a
    /// cut would give back is counted with the place the batch gives.
    #[must_use]
    pub fn touches(store: &dyn Store, b: &Batch) -> Vec<Touch> {
        b.iter().filter_map(|w| Touch::of(store, w)).collect()
    }

    /// Records one batch committed unsynced, from its touches before and
    /// after (`touches`). A transfer's progress row counts only while a
    /// batch waiting (this one included) named its temporary file or
    /// session: then the row that names them is not durable yet.
    pub fn record(&self, commit: u64, before: Vec<Touch>, after: Vec<Touch>) {
        let all: Vec<Touch> = before.into_iter().chain(after).collect();
        let named_here: Vec<OpId> = all.iter().filter_map(|t| t.names_transfer_of).collect();
        let named_waiting = |op: OpId| {
            named_here.contains(&op)
                || self
                    .0
                    .borrow()
                    .iter()
                    .any(|r| r.touches.iter().any(|t| t.names_transfer_of == Some(op)))
        };
        let touches: Vec<Touch> = all
            .into_iter()
            .filter(|t| t.progress_of.is_none_or(named_waiting))
            .filter(|t| !t.is_empty())
            .collect();
        self.0.borrow_mut().push(Recorded { commit, touches });
    }

    /// Every batch is durable (`sync`, or `apply`, which makes this batch
    /// and every one before it durable).
    pub fn flushed(&self) {
        self.0.borrow_mut().clear();
    }

    /// A power cut kept the first `keep` batches; the rest are gone.
    pub fn cut(&self, keep: usize) {
        self.0.borrow_mut().truncate(keep);
    }

    /// How many batches wait.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.borrow().len()
    }

    /// Whether no batch waits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// The first waiting write a disk call depends on: the call changes
    /// the disk, and a waiting write touched one of its paths, a folder
    /// above one, or something below one (`key` is the volume's comparison
    /// of names), or wrote a value of the whole root.
    pub fn disk_depends(
        &self,
        paths: &[&LocalPath],
        changes: bool,
        key: &dyn Fn(&LocalName) -> Option<NameKey>,
    ) -> Option<String> {
        if !changes {
            return None;
        }
        let related = |a: &LocalPath, b: &LocalPath| {
            let n = a.0.len().min(b.0.len());
            a.0[..n]
                .iter()
                .zip(&b.0[..n])
                .all(|(x, y)| key(x) == key(y))
        };
        self.first(|t| t.wide || t.local.iter().any(|q| paths.iter().any(|p| related(p, q))))
    }

    /// The first waiting write a request depends on. `ids` are the
    /// entries the request names directly, `places` the places it writes
    /// at, `above(id)` an entry with every folder above it on Hearth now;
    /// `ack` for an acknowledgement of the feed, `unknown` for a request
    /// the simulator cannot place (it may depend on anything).
    #[allow(clippy::too_many_arguments)] // the request's description, as the module's comment lists it
    pub fn hearth_depends(
        &self,
        ids: &[RemoteId],
        places: &[(RemoteId, String)],
        sessions: &[String],
        changes: bool,
        ack: bool,
        unknown: bool,
        above: &dyn Fn(&RemoteId) -> Vec<RemoteId>,
    ) -> Option<String> {
        if !changes {
            return None;
        }
        let nfc = |s: &str| s.nfc().collect::<String>();
        // The call's entries with the folders above them, and the folders
        // of its places with theirs.
        let mut chain: Vec<RemoteId> = Vec::new();
        for id in ids.iter().chain(places.iter().map(|(p, _)| p)) {
            chain.extend(above(id));
        }
        self.first(|t| {
            if t.wide || unknown || (ack && t.mount) {
                return true;
            }
            if t.sessions.iter().any(|s| sessions.contains(s)) {
                return true;
            }
            // A waiting entry is the call's, or a folder above it.
            if t.entries.iter().any(|e| chain.contains(e)) {
                return true;
            }
            // A waiting place is the call's.
            if t.places
                .iter()
                .any(|(pp, pn)| places.iter().any(|(cp, cn)| cp == pp && nfc(cn) == nfc(pn)))
            {
                return true;
            }
            // The call names a folder above a waiting entry or place.
            t.entries
                .iter()
                .chain(t.places.iter().map(|(p, _)| p))
                .any(|e| above(e).iter().any(|x| ids.contains(x)))
        })
    }

    /// The first waiting touch that meets `hit`, described.
    fn first(&self, hit: impl Fn(&Touch) -> bool) -> Option<String> {
        self.0.borrow().iter().find_map(|r| {
            r.touches
                .iter()
                .find(|t| hit(t))
                .map(|t| format!("commit {}: {}", r.commit, t.what))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Pending;
    use hearth_sync_core::MemStore;
    use hearth_sync_core::ids::{MountId, NodeId};
    use hearth_sync_core::names::{LocalName, LocalPath, NameKey};
    use hearth_sync_core::store::{MetaKey, Store, Write};

    #[allow(clippy::unnecessary_wraps)] // the shape `disk_depends` takes for the volume's names
    fn key(n: &LocalName) -> Option<NameKey> {
        Some(NameKey(String::from_utf8_lossy(&n.0).into_owned()))
    }

    fn p(s: &str) -> LocalPath {
        LocalPath::from_strs(&s.split('/').collect::<Vec<_>>())
    }

    /// Records one batch against a store and applies it unsynced.
    fn commit(store: &mut MemStore, pending: &Pending, b: &[Write]) {
        let b = b.to_vec();
        let before = Pending::touches(store, &b);
        store.apply_unsynced(b.clone()).expect("applies");
        let after = Pending::touches(store, &b);
        pending.record(1, before, after);
    }

    /// A counter and the planner's bookkeeping touch nothing; a value of
    /// the root touches every changing call, and no read.
    #[test]
    fn counters_and_bookkeeping_are_no_dependency_and_a_root_value_is_every_one() {
        let mut s = MemStore::new();
        s.apply(vec![Write::PutNode(NodeId(1), MountId("home".into()))])
            .expect("applies");
        let pending = Pending::default();
        commit(
            &mut s,
            &pending,
            &[
                Write::PutMeta(MetaKey::NextNode, "2".into()),
                Write::MarkDirty(NodeId(1)),
            ],
        );
        assert_eq!(pending.len(), 1);
        assert!(pending.disk_depends(&[&p("a")], true, &key).is_none());
        commit(
            &mut s,
            &pending,
            &[Write::PutMeta(MetaKey::IgnoreRules, "x".into())],
        );
        assert!(pending.disk_depends(&[&p("a")], true, &key).is_some());
        assert!(
            pending.disk_depends(&[&p("a")], false, &key).is_none(),
            "a read"
        );
        pending.flushed();
        assert!(pending.disk_depends(&[&p("a")], true, &key).is_none());
    }

    /// A path related to a waiting place, above it or below it, depends;
    /// one beside it does not; a cut that keeps nothing leaves nothing.
    #[test]
    fn a_call_depends_on_waiting_places_above_and_below_and_not_beside() {
        let mut s = MemStore::new();
        let pending = Pending::default();
        commit(
            &mut s,
            &pending,
            &[Write::PutMeta(MetaKey::RootMarker, "m".into())],
        );
        pending.cut(0);
        assert!(pending.is_empty());
        let t = super::Touch {
            what: "a row of d/f".into(),
            local: vec![p("d/f")],
            ..super::Touch::default()
        };
        pending.0.borrow_mut().push(super::Recorded {
            commit: 2,
            touches: vec![t],
        });
        assert!(
            pending.disk_depends(&[&p("d/f")], true, &key).is_some(),
            "the place"
        );
        assert!(
            pending.disk_depends(&[&p("d")], true, &key).is_some(),
            "a folder above"
        );
        assert!(
            pending.disk_depends(&[&p("d/f/g")], true, &key).is_some(),
            "below"
        );
        assert!(
            pending.disk_depends(&[&p("d/g")], true, &key).is_none(),
            "beside"
        );
        assert!(pending.disk_depends(&[&p("e")], true, &key).is_none());
    }
}
