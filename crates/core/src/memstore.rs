//! `MemStore`: the state database in memory, for the simulator and the
//! core's own tests, and the reference the SQLite store is compared with.
//!
//! Why it exists beside SQLite: the simulator runs millions of short runs,
//! and a store in memory makes each a few microseconds per step. It keeps
//! the same promises as the real store (all-or-nothing batches, the same
//! constraints, sorted answers), checked by the same conformance suite.
//!
//! How a batch is all or nothing: every write is done through a primitive
//! setter that returns what it replaced; the replaced values are kept in an
//! undo list, and if any write of the batch fails the list is replayed
//! backwards. Ordered maps everywhere, so no answer depends on hashing.
//!
//! How a power cut is played: a batch applied with `apply_unsynced` keeps
//! its undo list until `sync` (or a durable `apply`) makes it durable.
//! `lose_unsynced` replays the lists of the batches it loses backwards,
//! newest first, which leaves exactly the state after the batches kept:
//! the SQLite store's write-ahead log loses only a suffix of the commits
//! made since its last flush, never part of one and never one without the
//! ones after it.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{ConflictId, FileId, Hash, Kind, MountId, NodeId, OpId, RecoveredId, RemoteId};
use crate::names::{LocalName, NameKey};
use crate::store::{Batch, MetaKey, Store, StoreError, StoreResult, Write, WriteAbout};
use crate::tree::{
    ConflictRow, FolderListRow, LocalRow, MassCountRow, MassItem, MountRow, NodeRecord, OpKind,
    OpRow, OpState, ProblemRow, RecoveredRow, RemoteRow, Side, Subject, SwapMemberRow, SyncedRow,
    TransferRow,
};

/// The state database in memory. Everything committed survives a dropped
/// engine (a simulated crash): the store is what the next engine opens.
#[derive(Clone, Debug, Default)]
pub struct MemStore {
    meta: BTreeMap<MetaKey, String>,
    mounts: BTreeMap<MountId, MountRow>,
    nodes: BTreeMap<NodeId, NodeRecord>,
    by_remote: BTreeMap<RemoteId, NodeId>,
    by_file: BTreeMap<FileId, BTreeSet<NodeId>>,
    local_kids: BTreeMap<NodeId, BTreeMap<NameKey, NodeId>>,
    remote_kids: BTreeMap<RemoteId, BTreeSet<NodeId>>,
    synced_kids: BTreeMap<NodeId, BTreeSet<NodeId>>,
    synced_trashed: BTreeSet<NodeId>,
    mount_nodes: BTreeMap<MountId, BTreeSet<NodeId>>,
    ops: BTreeMap<OpId, OpRow>,
    transfers: BTreeMap<OpId, TransferRow>,
    problems: BTreeMap<Subject, ProblemRow>,
    recovered: BTreeMap<RecoveredId, RecoveredRow>,
    conflicts: BTreeMap<ConflictId, ConflictRow>,
    dirty: BTreeSet<NodeId>,
    waits: BTreeMap<NodeId, NodeId>,
    waiters: BTreeMap<NodeId, BTreeSet<NodeId>>,
    unselected: BTreeSet<NodeId>,
    folder_lists: BTreeMap<(MountId, RemoteId), FolderListRow>,
    mass_counts: BTreeMap<(MountId, Side), MassCountRow>,
    /// Each counted item, and whether the person's approval of its count
    /// carries it (`Write::ApproveMassItem`).
    mass_counted: BTreeMap<(MountId, Side, NodeId), MassItem>,
    removal_approvals: BTreeMap<NodeId, Hash>,
    swap_members: BTreeMap<(OpId, u32), SwapMemberRow>,
    fail_after: Option<usize>,
    /// Whether the reads of the mass-change guard's marks fail
    /// (`fail_counted_item_reads`); off unless a test asks.
    fail_item_reads: bool,
    /// How many writes the store has applied, all batches together
    /// (`writes_applied`): a settled engine writes nothing (I7).
    writes: u64,
    /// The undo lists of the batches applied since the last `sync`, oldest
    /// first: what a power cut may still take away.
    unsynced: Vec<Vec<Undo>>,
    /// Told what is durable, for a test kit that checks the engine's
    /// durability boundary (`DurabilityWitness`); none unless asked for.
    witness: Option<DurabilityWitness>,
}

mod witness;

pub use witness::{DiskCall, DurabilityWitness, HearthCall};
use witness::{TempFile, Touched, WitnessState};

/// What one primitive change replaced, to undo it.
#[derive(Clone, Debug)]
enum Undo {
    Meta(MetaKey, Option<String>),
    Mount(MountId, Option<MountRow>),
    NodeCreated(NodeId),
    NodeRemoved(NodeId, MountId),
    NodeMount(NodeId, MountId),
    Remote(NodeId, Option<RemoteRow>),
    Local(NodeId, Option<LocalRow>),
    Synced(NodeId, Option<SyncedRow>),
    Op(OpId, Option<OpRow>),
    Transfer(OpId, Option<TransferRow>),
    Problem(Subject, Option<ProblemRow>),
    Recovered(RecoveredId, Option<RecoveredRow>),
    Conflict(ConflictId, Option<ConflictRow>),
    Dirty(NodeId, bool),
    Wait(NodeId, Option<NodeId>),
    Unselected(NodeId, bool),
    FolderList((MountId, RemoteId), Option<FolderListRow>),
    MassCount((MountId, Side), Option<MassCountRow>),
    MassCounted((MountId, Side, NodeId), Option<MassItem>),
    RemovalApproval(NodeId, Option<Hash>),
    SwapMember((OpId, u32), Option<SwapMemberRow>),
}

fn constraint<T>(msg: String) -> StoreResult<T> {
    Err(StoreError::Constraint(msg))
}

impl MemStore {
    /// An empty store (a first start, or a deleted database).
    #[must_use]
    pub fn new() -> MemStore {
        MemStore::default()
    }

    /// A power cut: of the batches applied since the last `sync`, the first
    /// `keep` survive and the rest are lost, newest first (the module's
    /// comment says why only a suffix). Returns how many were lost. What
    /// remains counts as durable, as the database the next start opens.
    pub fn lose_unsynced(&mut self, keep: usize) -> usize {
        let lost = self.unsynced.split_off(keep.min(self.unsynced.len()));
        let n = lost.len();
        for undo in lost.into_iter().rev() {
            self.rollback(undo);
        }
        self.unsynced.clear();
        self.witness_cut();
        n
    }

    /// The witness of this store's durability, made on first ask (a test
    /// kit's disk and Hearth hold it, `FakeFs::durability`).
    pub fn witness(&mut self) -> DurabilityWitness {
        if self.witness.is_none() {
            // Asked of a store that is durable as it is (a new one, or a
            // store opened again): its downloads on their files are known.
            let mut st = WitnessState::default();
            for o in self.ops.values() {
                if let Some(t) = self.temp_of(o) {
                    st.temps.insert(o.id, t);
                }
            }
            // And its pictures of Hearth's entries, with their folders.
            for rec in self.nodes.values() {
                if let Some(r) = &rec.remote {
                    st.pictured_parents.insert(r.id.clone(), r.parent.clone());
                }
            }
            self.witness = Some(DurabilityWitness(std::sync::Arc::new(
                std::sync::Mutex::new(st),
            )));
        }
        self.witness.clone().unwrap_or_default()
    }

    /// The temporary file a download's row names (`Transferring`,
    /// `Verified`), with the entry it reads.
    fn temp_of(&self, o: &OpRow) -> Option<TempFile> {
        (o.kind == OpKind::Download && matches!(o.state, OpState::Transferring | OpState::Verified))
            .then(|| {
                let read = self.nodes.get(&o.node).and_then(|n| n.remote.as_ref());
                (
                    crate::fs::layout::temp_for(o.id),
                    read.map(|r| r.id.clone()),
                )
            })
    }

    /// What a batch writes, as the outside names it (the witness's
    /// module): every row counts, the planner's bookkeeping (dirty marks,
    /// waits, listings) as much as pictures, as the engine's rule counts
    /// them (review 2026-11-29 delta, F2); a listing about a path, not a
    /// node, is wide. Read before it applies and again after (`after`), so that
    /// both the places it leaves and those it gives count. An operation it
    /// names that is not in the journal before it applies (nor written by
    /// it) is unknown, and makes it wide; after, a removed one is not.
    fn touched(&self, batch: &Batch, after: bool) -> Touched {
        let mut t = Touched::default();
        let mut nodes = BTreeSet::new();
        for w in batch {
            match w.about() {
                WriteAbout::Node(n) => {
                    nodes.insert(n);
                }
                WriteAbout::Nodes(a, b) => {
                    nodes.extend([a, b]);
                }
                WriteAbout::Op(id) => {
                    let written = batch.iter().find_map(|x| match x {
                        Write::PutOp(o) if o.id == id => Some(o.clone()),
                        _ => None,
                    });
                    match written.or_else(|| self.ops.get(&id).cloned()) {
                        Some(o) => {
                            nodes.insert(o.node);
                            if o.kind == OpKind::Download {
                                t.paths.insert(crate::fs::layout::temp_for(id).0);
                            }
                        }
                        None => t.wide |= !after,
                    }
                }
                WriteAbout::Counter => {}
                WriteAbout::Everything => t.wide = true,
            }
            if let Write::PutOp(o) = w
                && o.kind == OpKind::Download
            {
                t.paths.insert(crate::fs::layout::temp_for(o.id).0);
            }
        }
        let remote_id = |n: Option<NodeId>| {
            n.and_then(|n| self.nodes.get(&n))
                .and_then(|r| r.remote.as_ref())
                .map(|r| r.id.clone())
        };
        for n in nodes {
            let Some(rec) = self.nodes.get(&n) else {
                continue;
            };
            if let Ok(Some(p)) = crate::view::local_path(self, n) {
                t.paths.insert(p.0);
            }
            if let Some(r) = &rec.remote {
                t.ids.insert(r.id.clone());
                if let Some(p) = &r.parent {
                    t.places.insert((p.clone(), r.name.clone()));
                }
            }
            if let Some(l) = &rec.local
                && let (Some(p), Some(name)) = (remote_id(l.parent), l.name.as_str())
            {
                t.places.insert((p, crate::names::to_nfc(name)));
            }
            if let Some(s) = &rec.synced {
                if let Some(p) = remote_id(s.parent) {
                    t.places.insert((p, s.name.clone()));
                }
                // The base's place on the disk, which the engine's rule
                // counts as the node's (`durable::places_of`): a node the
                // person removed, or one mid-move, holds a name there by
                // its base alone (review 2026-11-30 delta, G2).
                if let Some(parent) = s.parent
                    && let Ok(Some(folder)) = crate::view::local_path(self, parent)
                {
                    let mut p = folder.0;
                    p.push(LocalName(s.name.as_bytes().to_vec()));
                    t.base_places.insert(p);
                }
            }
        }
        t
    }

    /// Tells the witness what a batch just applied wrote, and whether the
    /// store is durable with it.
    fn tell_witness(&self, batch: &Batch, before: Touched, durable: bool) {
        let Some(w) = &self.witness else {
            return;
        };
        let after = self.touched(batch, true);
        let mut st =
            w.0.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        for wr in batch {
            match wr {
                Write::PutOp(o) => {
                    let temp = self.temp_of(o);
                    st.pending_temps.push((o.id, temp));
                }
                Write::DelOp(id) => st.pending_temps.push((*id, None)),
                Write::PutRemote(r) => {
                    st.pictured_parents.insert(r.id.clone(), r.parent.clone());
                }
                // The place a download's file goes aside to, written before
                // the rename: the temp exception ends (the engine's rule).
                Write::PutTransfer(t) if t.aside.is_some() => st.pending_temps.push((t.op, None)),
                _ => {}
            }
        }
        if durable {
            st.durable();
        } else {
            st.unsynced += 1;
            st.pending.extend(before);
            st.pending.extend(after);
        }
    }

    /// The witness after a power cut: what was not durable is gone.
    fn witness_cut(&self) {
        if let Some(w) = &self.witness {
            w.0.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .cut();
        }
    }

    /// Makes every read of the mass-change guard's marks (`mass_counted`,
    /// `mass_counted_nodes`, `mass_counted_at`, `mass_approved_nodes`)
    /// answer `StoreError::Injected` while `on`, the rest of the store
    /// answering as before: the tests of the guard's error path (a read
    /// that fails stops the pass, and is never taken for "no mark").
    pub fn fail_counted_item_reads(&mut self, on: bool) {
        self.fail_item_reads = on;
    }

    /// How many writes this store has applied since it was made, in the
    /// batches that were applied whole (a refused batch counts nothing):
    /// the test kit's check that an engine at rest writes nothing (I7,
    /// `tests::props`).
    #[must_use]
    pub fn writes_applied(&self) -> u64 {
        self.writes
    }

    /// The injected failure of a read of the guard's marks, if a test
    /// asked for one (`fail_counted_item_reads`).
    fn item_read(&self) -> StoreResult<()> {
        if self.fail_item_reads {
            return Err(StoreError::Injected);
        }
        Ok(())
    }

    /// How many batches a power cut could take away now.
    #[must_use]
    pub fn unsynced_batches(&self) -> usize {
        self.unsynced.len()
    }

    /// Applies a batch all or nothing, and returns its undo list.
    fn apply_whole(&mut self, batch: Batch) -> StoreResult<Vec<Undo>> {
        let count = u64::try_from(batch.len()).unwrap_or(u64::MAX);
        let mut undo = Vec::with_capacity(batch.len() * 2);
        for w in batch {
            if let Some(n) = self.fail_after.as_mut() {
                if *n == 0 {
                    self.rollback(undo);
                    return Err(StoreError::Injected);
                }
                *n -= 1;
            }
            if let Err(e) = self.apply_one(w, &mut undo) {
                self.rollback(undo);
                return Err(e);
            }
        }
        self.writes = self.writes.saturating_add(count);
        Ok(undo)
    }

    fn record(&mut self, n: NodeId) -> StoreResult<&mut NodeRecord> {
        match self.nodes.get_mut(&n) {
            Some(r) => Ok(r),
            None => constraint(format!("{n} does not exist")),
        }
    }

    fn set_remote(&mut self, n: NodeId, new: Option<RemoteRow>) -> StoreResult<Option<RemoteRow>> {
        if let Some(r) = &new {
            if r.node != n {
                return constraint(format!("remote row of {} put on {n}", r.node));
            }
            if let Some(other) = self.by_remote.get(&r.id)
                && *other != n
            {
                return constraint(format!("remote id {} already on {other}", r.id));
            }
        }
        // What the indexes need of the new row, taken before the row moves in.
        let index = new.as_ref().map(|r| (r.id.clone(), r.parent.clone()));
        let old = std::mem::replace(&mut self.record(n)?.remote, new);
        if let Some(o) = &old {
            self.by_remote.remove(&o.id);
            if let Some(p) = &o.parent
                && let Some(set) = self.remote_kids.get_mut(p)
            {
                set.remove(&n);
                if set.is_empty() {
                    self.remote_kids.remove(p);
                }
            }
        }
        if let Some((id, parent)) = index {
            self.by_remote.insert(id, n);
            if let Some(p) = parent {
                self.remote_kids.entry(p).or_default().insert(n);
            }
        }
        Ok(old)
    }

    fn set_local(&mut self, n: NodeId, new: Option<LocalRow>) -> StoreResult<Option<LocalRow>> {
        if let Some(l) = &new {
            if l.node != n {
                return constraint(format!("local row of {} put on {n}", l.node));
            }
            if let Some(p) = l.parent
                && let Some(other) = self.local_kids.get(&p).and_then(|m| m.get(&l.key))
                && *other != n
            {
                return constraint(format!(
                    "name key {:?} in {p} already held by {other}",
                    l.key
                ));
            }
        }
        // What the indexes need of the new row, taken before the row moves in.
        let index = new.as_ref().map(|l| (l.file_id, l.parent, l.key.clone()));
        let old = std::mem::replace(&mut self.record(n)?.local, new);
        if let Some(o) = &old {
            if let Some(set) = self.by_file.get_mut(&o.file_id) {
                set.remove(&n);
                if set.is_empty() {
                    self.by_file.remove(&o.file_id);
                }
            }
            if let Some(p) = o.parent
                && let Some(m) = self.local_kids.get_mut(&p)
            {
                m.remove(&o.key);
                if m.is_empty() {
                    self.local_kids.remove(&p);
                }
            }
        }
        if let Some((file_id, parent, key)) = index {
            self.by_file.entry(file_id).or_default().insert(n);
            if let Some(p) = parent {
                self.local_kids.entry(p).or_default().insert(key, n);
            }
        }
        Ok(old)
    }

    fn set_synced(&mut self, n: NodeId, new: Option<SyncedRow>) -> StoreResult<Option<SyncedRow>> {
        if let Some(s) = &new
            && s.node != n
        {
            return constraint(format!("base row of {} put on {n}", s.node));
        }
        // What the indexes need of the new row, taken before the row moves in.
        let parent = new.as_ref().and_then(|s| s.parent);
        let trashed = new.as_ref().is_some_and(|s| s.trashed.is_some());
        let old = std::mem::replace(&mut self.record(n)?.synced, new);
        if let Some(p) = old.as_ref().and_then(|o| o.parent)
            && let Some(set) = self.synced_kids.get_mut(&p)
        {
            set.remove(&n);
            if set.is_empty() {
                self.synced_kids.remove(&p);
            }
        }
        if let Some(p) = parent {
            self.synced_kids.entry(p).or_default().insert(n);
        }
        if trashed {
            self.synced_trashed.insert(n);
        } else {
            self.synced_trashed.remove(&n);
        }
        Ok(old)
    }

    fn create_node(&mut self, n: NodeId, mount: MountId) {
        self.mount_nodes.entry(mount.clone()).or_default().insert(n);
        self.nodes.insert(
            n,
            NodeRecord {
                node: n,
                mount,
                remote: None,
                local: None,
                synced: None,
            },
        );
    }

    fn remove_node_record(&mut self, n: NodeId) {
        if let Some(rec) = self.nodes.remove(&n)
            && let Some(set) = self.mount_nodes.get_mut(&rec.mount)
        {
            set.remove(&n);
            if set.is_empty() {
                self.mount_nodes.remove(&rec.mount);
            }
        }
    }

    fn set_node_mount(&mut self, n: NodeId, mount: MountId) -> StoreResult<MountId> {
        let old = std::mem::replace(&mut self.record(n)?.mount, mount.clone());
        if let Some(set) = self.mount_nodes.get_mut(&old) {
            set.remove(&n);
            if set.is_empty() {
                self.mount_nodes.remove(&old);
            }
        }
        self.mount_nodes.entry(mount).or_default().insert(n);
        Ok(old)
    }

    /// Sets or ends a node's wait; returns the target it had.
    fn set_wait(&mut self, n: NodeId, target: Option<NodeId>) -> Option<NodeId> {
        let old = match target {
            Some(t) => self.waits.insert(n, t),
            None => self.waits.remove(&n),
        };
        if let Some(o) = old
            && let Some(set) = self.waiters.get_mut(&o)
        {
            set.remove(&n);
            if set.is_empty() {
                self.waiters.remove(&o);
            }
        }
        if let Some(t) = target {
            self.waiters.entry(t).or_default().insert(n);
        }
        old
    }

    fn set_flag(set: &mut BTreeSet<NodeId>, n: NodeId, on: bool) -> bool {
        let was = set.contains(&n);
        if on {
            set.insert(n);
        } else {
            set.remove(&n);
        }
        was
    }

    /// Applies one write, pushing what it replaced onto `undo`.
    // One arm per kind of write, read top to bottom against the SQLite store's
    // own.
    #[allow(clippy::too_many_lines)]
    fn apply_one(&mut self, w: Write, undo: &mut Vec<Undo>) -> StoreResult<()> {
        match w {
            Write::PutMeta(k, v) => undo.push(Undo::Meta(k, self.meta.insert(k, v))),
            Write::DelMeta(k) => undo.push(Undo::Meta(k, self.meta.remove(&k))),
            Write::PutMount(m) => {
                let id = m.id.clone();
                undo.push(Undo::Mount(id.clone(), self.mounts.insert(id, m)));
            }
            Write::DelMount(id) => {
                let old = self.mounts.remove(&id);
                undo.push(Undo::Mount(id, old));
            }
            Write::PutNode(n, mount) => {
                if self.nodes.contains_key(&n) {
                    let old = self.set_node_mount(n, mount)?;
                    undo.push(Undo::NodeMount(n, old));
                } else {
                    self.create_node(n, mount);
                    undo.push(Undo::NodeCreated(n));
                }
            }
            Write::DelNode(n) => {
                if self.ops.values().any(|o| o.node == n)
                    || self.swap_members.values().any(|m| m.node == n)
                {
                    return constraint(format!("{n} removed while an operation acts on it"));
                }
                if self.local_kids.contains_key(&n) || self.synced_kids.contains_key(&n) {
                    return constraint(format!("{n} removed while it has children"));
                }
                let mount = self.record(n)?.mount.clone();
                undo.push(Undo::Remote(n, self.set_remote(n, None)?));
                undo.push(Undo::Local(n, self.set_local(n, None)?));
                undo.push(Undo::Synced(n, self.set_synced(n, None)?));
                undo.push(Undo::Dirty(n, Self::set_flag(&mut self.dirty, n, false)));
                undo.push(Undo::Wait(n, self.set_wait(n, None)));
                undo.push(Undo::Unselected(
                    n,
                    Self::set_flag(&mut self.unselected, n, false),
                ));
                let subject = Subject::Node(n);
                let p = self.problems.remove(&subject);
                undo.push(Undo::Problem(subject, p));
                undo.push(Undo::RemovalApproval(n, self.removal_approvals.remove(&n)));
                // An approval carries an item for a change of its node:
                // with the node gone there is none to carry out. The
                // count's own items stay (its denominator counts the
                // files that left since the counting began).
                let carried: Vec<_> = self
                    .mass_counted
                    .iter()
                    .filter(|((_, _, x), i)| *x == n && i.approved)
                    .map(|(k, _)| k.clone())
                    .collect();
                for k in carried {
                    let was = self.mass_counted.remove(&k);
                    undo.push(Undo::MassCounted(k, was));
                }
                self.remove_node_record(n);
                undo.push(Undo::NodeRemoved(n, mount));
            }
            Write::PutRemote(r) => {
                let n = r.node;
                undo.push(Undo::Remote(n, self.set_remote(n, Some(r))?));
            }
            Write::DelRemote(n) => undo.push(Undo::Remote(n, self.set_remote(n, None)?)),
            Write::PutLocal(l) => {
                let n = l.node;
                undo.push(Undo::Local(n, self.set_local(n, Some(l))?));
            }
            Write::DelLocal(n) => {
                if self.local_kids.contains_key(&n) {
                    return constraint(format!("local row of {n} removed while it has children"));
                }
                undo.push(Undo::Local(n, self.set_local(n, None)?));
            }
            Write::PutSynced(s) => {
                let n = s.node;
                undo.push(Undo::Synced(n, self.set_synced(n, Some(s))?));
            }
            Write::DelSynced(n) => undo.push(Undo::Synced(n, self.set_synced(n, None)?)),
            Write::MarkOutsideVersions(n) => {
                if let Some(mut s) = self.record(n)?.synced.clone() {
                    s.outside_versions = true;
                    undo.push(Undo::Synced(n, self.set_synced(n, Some(s))?));
                }
            }
            Write::PutOp(o) => {
                if !self.nodes.contains_key(&o.node) {
                    return constraint(format!("{} on missing {}", o.id, o.node));
                }
                let id = o.id;
                undo.push(Undo::Op(id, self.ops.insert(id, o)));
            }
            Write::DelOp(id) => {
                let members: Vec<(OpId, u32)> = self
                    .swap_members
                    .range((id, 0)..=(id, u32::MAX))
                    .map(|(k, _)| *k)
                    .collect();
                for k in members {
                    undo.push(Undo::SwapMember(k, self.swap_members.remove(&k)));
                }
                undo.push(Undo::Transfer(id, self.transfers.remove(&id)));
                undo.push(Undo::Op(id, self.ops.remove(&id)));
            }
            Write::PutTransfer(t) => {
                if !self.ops.contains_key(&t.op) {
                    return constraint(format!("transfer of missing {}", t.op));
                }
                let id = t.op;
                undo.push(Undo::Transfer(id, self.transfers.insert(id, t)));
            }
            Write::PutProblem(p) => {
                let s = p.subject.clone();
                undo.push(Undo::Problem(s.clone(), self.problems.insert(s, p)));
            }
            Write::DelProblem(s) => {
                let old = self.problems.remove(&s);
                undo.push(Undo::Problem(s, old));
            }
            Write::PutRecovered(r) => {
                let id = r.id;
                undo.push(Undo::Recovered(id, self.recovered.insert(id, r)));
            }
            Write::DelRecovered(id) => {
                undo.push(Undo::Recovered(id, self.recovered.remove(&id)));
            }
            Write::PutConflict(c) => {
                let id = c.id;
                undo.push(Undo::Conflict(id, self.conflicts.insert(id, c)));
            }
            Write::MarkDirty(n) => {
                if !self.nodes.contains_key(&n) {
                    return constraint(format!("dirty mark on missing {n}"));
                }
                undo.push(Undo::Wait(n, self.set_wait(n, None)));
                undo.push(Undo::Dirty(n, Self::set_flag(&mut self.dirty, n, true)));
            }
            Write::Wait(n, t) => {
                if !self.nodes.contains_key(&n) {
                    return constraint(format!("wait of missing {n}"));
                }
                undo.push(Undo::Dirty(n, Self::set_flag(&mut self.dirty, n, false)));
                undo.push(Undo::Wait(n, self.set_wait(n, Some(t))));
            }
            Write::ClearDirty(n) => {
                undo.push(Undo::Dirty(n, Self::set_flag(&mut self.dirty, n, false)));
                undo.push(Undo::Wait(n, self.set_wait(n, None)));
            }
            Write::Unselect(n) => undo.push(Undo::Unselected(
                n,
                Self::set_flag(&mut self.unselected, n, true),
            )),
            Write::Reselect(n) => undo.push(Undo::Unselected(
                n,
                Self::set_flag(&mut self.unselected, n, false),
            )),
            Write::PutFolderList(f) => {
                let k = (f.mount.clone(), f.folder.clone());
                undo.push(Undo::FolderList(k.clone(), self.folder_lists.insert(k, f)));
            }
            Write::DelFolderList(m, f) => {
                let k = (m, f);
                let old = self.folder_lists.remove(&k);
                undo.push(Undo::FolderList(k, old));
            }
            Write::PutMassCount(c) => {
                let k = (c.mount.clone(), c.side);
                undo.push(Undo::MassCount(k.clone(), self.mass_counts.insert(k, c)));
            }
            Write::DelMassCount(m, side) => {
                let items: Vec<_> = self
                    .mass_counted
                    .keys()
                    .filter(|(im, is, _)| *im == m && *is == side)
                    .cloned()
                    .collect();
                for k in items {
                    let was = self.mass_counted.remove(&k);
                    undo.push(Undo::MassCounted(k, was));
                }
                let k = (m, side);
                let old = self.mass_counts.remove(&k);
                undo.push(Undo::MassCount(k, old));
            }
            Write::PutMassCounted(m, side, n, kind, place) => {
                let k = (m, side, n);
                let old = self.mass_counted.get(&k).cloned();
                if old.as_ref().is_none_or(|i| i.approved) {
                    let item = MassItem {
                        kind: Some(kind),
                        approved: false,
                        shown: None,
                        place: Some(place),
                    };
                    self.mass_counted.insert(k.clone(), item);
                    undo.push(Undo::MassCounted(k, old));
                }
            }
            Write::ApproveMassItem(m, side, n, kind, shown) => {
                let k = (m, side, n);
                let place = self.mass_counted.get(&k).and_then(|i| i.place.clone());
                let old = self.mass_counted.insert(
                    k.clone(),
                    MassItem {
                        kind: Some(kind),
                        approved: true,
                        shown: Some(shown),
                        place,
                    },
                );
                undo.push(Undo::MassCounted(k, old));
            }
            Write::DelMassCounted(m, side, n) => {
                let k = (m, side, n);
                if let Some(was) = self.mass_counted.remove(&k) {
                    undo.push(Undo::MassCounted(k, Some(was)));
                }
            }
            Write::DelApprovedMassCounted(n) => {
                let items: Vec<_> = self
                    .mass_counted
                    .iter()
                    .filter(|((_, _, x), i)| *x == n && i.approved)
                    .map(|(k, _)| k.clone())
                    .collect();
                for k in items {
                    let was = self.mass_counted.remove(&k);
                    undo.push(Undo::MassCounted(k, was));
                }
            }
            Write::PutRemovalApproval(n, h) => {
                if !self.nodes.contains_key(&n) {
                    return constraint(format!("removal approval of missing {n}"));
                }
                undo.push(Undo::RemovalApproval(
                    n,
                    self.removal_approvals.insert(n, h),
                ));
            }
            Write::PutSwapMember(m) => {
                if !self.ops.contains_key(&m.op) {
                    return constraint(format!("swap member of missing {}", m.op));
                }
                if !self.nodes.contains_key(&m.node) {
                    return constraint(format!("swap member {} missing", m.node));
                }
                let k = (m.op, m.ord);
                undo.push(Undo::SwapMember(k, self.swap_members.insert(k, m)));
            }
            Write::DelRemovalApproval(n) => {
                undo.push(Undo::RemovalApproval(n, self.removal_approvals.remove(&n)));
            }
        }
        Ok(())
    }

    /// Puts back what `undo` recorded, newest first. Each step returns the
    /// store to a state it was in a moment before, so the setters'
    /// constraints hold; their results are not needed.
    fn rollback(&mut self, undo: Vec<Undo>) {
        for u in undo.into_iter().rev() {
            match u {
                Undo::Meta(k, v) => {
                    match v {
                        Some(v) => self.meta.insert(k, v),
                        None => self.meta.remove(&k),
                    };
                }
                Undo::Mount(id, v) => {
                    match v {
                        Some(v) => self.mounts.insert(id, v),
                        None => self.mounts.remove(&id),
                    };
                }
                Undo::NodeCreated(n) => self.remove_node_record(n),
                Undo::NodeRemoved(n, m) => self.create_node(n, m),
                Undo::NodeMount(n, m) => {
                    let _ = self.set_node_mount(n, m);
                }
                Undo::Remote(n, v) => {
                    let _ = self.set_remote(n, v);
                }
                Undo::Local(n, v) => {
                    let _ = self.set_local(n, v);
                }
                Undo::Synced(n, v) => {
                    let _ = self.set_synced(n, v);
                }
                Undo::Op(id, v) => {
                    match v {
                        Some(v) => self.ops.insert(id, v),
                        None => self.ops.remove(&id),
                    };
                }
                Undo::Transfer(id, v) => {
                    match v {
                        Some(v) => self.transfers.insert(id, v),
                        None => self.transfers.remove(&id),
                    };
                }
                Undo::Problem(s, v) => {
                    match v {
                        Some(v) => self.problems.insert(s, v),
                        None => self.problems.remove(&s),
                    };
                }
                Undo::Recovered(id, v) => {
                    match v {
                        Some(v) => self.recovered.insert(id, v),
                        None => self.recovered.remove(&id),
                    };
                }
                Undo::Conflict(id, v) => {
                    match v {
                        Some(v) => self.conflicts.insert(id, v),
                        None => self.conflicts.remove(&id),
                    };
                }
                Undo::Dirty(n, was) => {
                    Self::set_flag(&mut self.dirty, n, was);
                }
                Undo::Wait(n, t) => {
                    self.set_wait(n, t);
                }
                Undo::Unselected(n, was) => {
                    Self::set_flag(&mut self.unselected, n, was);
                }
                Undo::FolderList(k, v) => {
                    match v {
                        Some(v) => self.folder_lists.insert(k, v),
                        None => self.folder_lists.remove(&k),
                    };
                }
                Undo::MassCount(k, v) => {
                    match v {
                        Some(v) => self.mass_counts.insert(k, v),
                        None => self.mass_counts.remove(&k),
                    };
                }
                Undo::MassCounted(k, was) => {
                    match was {
                        Some(item) => self.mass_counted.insert(k, item),
                        None => self.mass_counted.remove(&k),
                    };
                }
                Undo::SwapMember(k, v) => {
                    match v {
                        Some(m) => self.swap_members.insert(k, m),
                        None => self.swap_members.remove(&k),
                    };
                }
                Undo::RemovalApproval(n, v) => {
                    match v {
                        Some(h) => self.removal_approvals.insert(n, h),
                        None => self.removal_approvals.remove(&n),
                    };
                }
            }
        }
    }
}

impl Store for MemStore {
    fn meta(&self, key: MetaKey) -> StoreResult<Option<String>> {
        Ok(self.meta.get(&key).cloned())
    }

    fn mounts(&self) -> StoreResult<Vec<MountRow>> {
        Ok(self.mounts.values().cloned().collect())
    }

    fn node(&self, node: NodeId) -> StoreResult<Option<NodeRecord>> {
        Ok(self.nodes.get(&node).cloned())
    }

    fn node_by_remote(&self, id: &RemoteId) -> StoreResult<Option<NodeId>> {
        Ok(self.by_remote.get(id).copied())
    }

    fn nodes_by_file_id(&self, fid: FileId) -> StoreResult<Vec<NodeId>> {
        Ok(self
            .by_file
            .get(&fid)
            .map_or_default(|s| s.iter().copied().collect()))
    }

    fn local_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>> {
        let mut v: Vec<NodeId> = self
            .local_kids
            .get(&parent)
            .map_or_default(|m| m.values().copied().collect());
        v.sort();
        Ok(v)
    }

    fn local_child_by_key(&self, parent: NodeId, key: &NameKey) -> StoreResult<Option<NodeId>> {
        Ok(self
            .local_kids
            .get(&parent)
            .and_then(|m| m.get(key))
            .copied())
    }

    fn remote_children(&self, parent: &RemoteId) -> StoreResult<Vec<NodeId>> {
        Ok(self
            .remote_kids
            .get(parent)
            .map_or_default(|s| s.iter().copied().collect()))
    }

    fn synced_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>> {
        Ok(self
            .synced_kids
            .get(&parent)
            .map_or_default(|s| s.iter().copied().collect()))
    }

    fn mount_nodes(&self, mount: &MountId) -> StoreResult<Vec<NodeId>> {
        Ok(self
            .mount_nodes
            .get(mount)
            .map_or_default(|s| s.iter().copied().collect()))
    }

    fn count_nodes(&self, mount: &MountId) -> StoreResult<u64> {
        Ok(self.mount_nodes.get(mount).map_or(0, |s| s.len() as u64))
    }

    fn all_nodes(&self) -> StoreResult<Vec<NodeId>> {
        Ok(self.nodes.keys().copied().collect())
    }

    fn ops(&self) -> StoreResult<Vec<OpRow>> {
        Ok(self.ops.values().cloned().collect())
    }

    fn op(&self, id: OpId) -> StoreResult<Option<OpRow>> {
        Ok(self.ops.get(&id).cloned())
    }

    fn op_count(&self) -> StoreResult<usize> {
        Ok(self.ops.len())
    }

    // The journal holds at most the operations budget (1,000 by default),
    // so a walk of it in memory is a few microseconds; the SQLite store
    // answers the same from its indexes.
    fn count_runnable_ops(&self, now_ns: i64) -> StoreResult<usize> {
        Ok(self.ops.values().filter(|o| o.runnable_at(now_ns)).count())
    }

    fn runnable_ops(&self, now_ns: i64, skip: usize, limit: usize) -> StoreResult<Vec<OpRow>> {
        Ok(self
            .ops
            .values()
            .filter(|o| o.runnable_at(now_ns))
            .skip(skip)
            .take(limit)
            .cloned()
            .collect())
    }

    fn ops_in_states(&self, states: &[OpState]) -> StoreResult<Vec<OpRow>> {
        Ok(self
            .ops
            .values()
            .filter(|o| states.contains(&o.state))
            .cloned()
            .collect())
    }

    fn transfer_bytes_left(
        &self,
        kind: OpKind,
        state: OpState,
        except: Option<OpId>,
    ) -> StoreResult<u64> {
        let mut left: u64 = 0;
        for o in self.ops.values() {
            if Some(o.id) == except || o.kind != kind || o.state != state {
                continue;
            }
            if let Some(t) = self.transfers.get(&o.id) {
                left = left.saturating_add(t.total.saturating_sub(t.done));
            }
        }
        Ok(left)
    }

    fn transfer(&self, op: OpId) -> StoreResult<Option<TransferRow>> {
        Ok(self.transfers.get(&op).cloned())
    }

    fn problems(&self) -> StoreResult<Vec<ProblemRow>> {
        Ok(self.problems.values().cloned().collect())
    }

    fn problem(&self, subject: &Subject) -> StoreResult<Option<ProblemRow>> {
        Ok(self.problems.get(subject).cloned())
    }

    fn recovered(&self) -> StoreResult<Vec<RecoveredRow>> {
        Ok(self.recovered.values().cloned().collect())
    }

    fn conflicts(&self) -> StoreResult<Vec<ConflictRow>> {
        Ok(self.conflicts.values().cloned().collect())
    }

    fn dirty(&self, after: Option<NodeId>, limit: usize) -> StoreResult<Vec<NodeId>> {
        let start = match after {
            Some(a) => std::ops::Bound::Excluded(a),
            None => std::ops::Bound::Unbounded,
        };
        Ok(self
            .dirty
            .range((start, std::ops::Bound::Unbounded))
            .take(limit)
            .copied()
            .collect())
    }

    fn waiters_on(&self, target: NodeId) -> StoreResult<Vec<NodeId>> {
        Ok(self
            .waiters
            .get(&target)
            .map_or_default(|s| s.iter().copied().collect()))
    }

    fn waiting(&self, limit: usize) -> StoreResult<Vec<NodeId>> {
        Ok(self.waits.keys().take(limit).copied().collect())
    }

    fn remote_departed(&self) -> StoreResult<Vec<NodeId>> {
        Ok(self
            .nodes
            .values()
            .filter(|r| r.remote.as_ref().is_some_and(|r| r.departed.is_some()))
            .map(|r| r.node)
            .collect())
    }

    fn synced_trashed(&self) -> StoreResult<Vec<NodeId>> {
        Ok(self.synced_trashed.iter().copied().collect())
    }

    fn unselected(&self) -> StoreResult<Vec<NodeId>> {
        Ok(self.unselected.iter().copied().collect())
    }

    fn folder_lists(&self) -> StoreResult<Vec<FolderListRow>> {
        Ok(self.folder_lists.values().cloned().collect())
    }

    fn mass_counts(&self) -> StoreResult<Vec<MassCountRow>> {
        Ok(self.mass_counts.values().cloned().collect())
    }

    fn mass_counted(
        &self,
        mount: &MountId,
        side: Side,
        node: NodeId,
    ) -> StoreResult<Option<MassItem>> {
        self.item_read()?;
        Ok(self.mass_counted.get(&(mount.clone(), side, node)).cloned())
    }

    fn mass_counted_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>> {
        self.item_read()?;
        Ok(self
            .mass_counted
            .iter()
            .filter(|((m, s, _), i)| m == mount && *s == side && !i.approved)
            .map(|((_, _, n), _)| *n)
            .collect())
    }

    fn mass_counted_at(
        &self,
        mount: &MountId,
        side: Side,
        place: &str,
    ) -> StoreResult<Option<NodeId>> {
        self.item_read()?;
        Ok(self
            .mass_counted
            .iter()
            .find(|((m, s, _), i)| {
                m == mount && *s == side && !i.approved && i.place.as_deref() == Some(place)
            })
            .map(|((_, _, n), _)| *n))
    }

    fn mass_approved_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>> {
        self.item_read()?;
        Ok(self
            .mass_counted
            .iter()
            .filter(|((m, s, _), i)| m == mount && *s == side && i.approved)
            .map(|((_, _, n), _)| *n)
            .collect())
    }

    fn ops_of_node(&self, node: NodeId) -> StoreResult<Vec<OpRow>> {
        Ok(self
            .ops
            .values()
            .filter(|o| o.node == node)
            .cloned()
            .collect())
    }

    fn swaps_holding(&self, node: NodeId) -> StoreResult<Vec<OpId>> {
        let mut v: Vec<OpId> = self
            .swap_members
            .iter()
            .filter(|(_, m)| m.node == node)
            .map(|((op, _), _)| *op)
            .collect();
        v.dedup();
        Ok(v)
    }

    fn earliest_retry_after(&self, now_ns: i64) -> StoreResult<Option<i64>> {
        Ok(self
            .ops
            .values()
            .filter_map(|o| o.next_try_ns)
            .filter(|t| *t > now_ns)
            .min())
    }

    fn swap_members(&self, op: OpId) -> StoreResult<Vec<SwapMemberRow>> {
        Ok(self
            .swap_members
            .range((op, 0)..=(op, u32::MAX))
            .map(|(_, m)| m.clone())
            .collect())
    }

    fn removal_approval(&self, node: NodeId) -> StoreResult<Option<Hash>> {
        Ok(self.removal_approvals.get(&node).copied())
    }

    fn apply(&mut self, batch: Batch) -> StoreResult<()> {
        let told = self
            .witness
            .is_some()
            .then(|| (batch.clone(), self.touched(&batch, false)));
        self.apply_whole(batch)?;
        // Durable, and with it every batch before it.
        self.unsynced.clear();
        if let Some((b, before)) = told {
            self.tell_witness(&b, before, true);
        }
        Ok(())
    }

    fn apply_unsynced(&mut self, batch: Batch) -> StoreResult<()> {
        let told = self
            .witness
            .is_some()
            .then(|| (batch.clone(), self.touched(&batch, false)));
        let undo = self.apply_whole(batch)?;
        self.unsynced.push(undo);
        if let Some((b, before)) = told {
            self.tell_witness(&b, before, false);
        }
        Ok(())
    }

    fn sync(&mut self) -> StoreResult<()> {
        self.unsynced.clear();
        if let Some(w) = &self.witness {
            w.0.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .durable();
        }
        Ok(())
    }

    fn fail_writes_after(&mut self, n: Option<usize>) {
        self.fail_after = n;
    }
}

/// Whether a node's local picture is a folder (a small helper the checks
/// and the engine share).
#[must_use]
pub fn is_local_folder(rec: &NodeRecord) -> bool {
    rec.local.as_ref().is_some_and(|l| l.kind == Kind::Folder)
}

#[cfg(test)]
mod tests {
    use super::MemStore;
    use crate::ids::{MountId, NodeId};
    use crate::store::conformance::dump;
    use crate::store::{MetaKey, Store, Write};

    /// One small batch: a node and a counter that names it.
    fn batch(i: u64) -> Vec<Write> {
        vec![
            Write::PutNode(NodeId(i), MountId("home".into())),
            Write::MarkDirty(NodeId(i)),
            Write::PutMeta(MetaKey::NextNode, i.to_string()),
        ]
    }

    /// A power cut keeps exactly the durable batches and the first `keep`
    /// of the rest, at every `keep`; what remains is durable.
    #[test]
    fn a_power_cut_loses_a_suffix_of_the_unsynced_batches() {
        for keep in 0..5 {
            let mut s = MemStore::new();
            s.apply(batch(1)).expect("ok");
            s.apply_unsynced(batch(2)).expect("ok");
            s.sync().expect("ok");
            for i in 3..7 {
                s.apply_unsynced(batch(i)).expect("ok");
            }
            assert_eq!(s.unsynced_batches(), 4);
            let lost = s.lose_unsynced(keep);
            assert_eq!(lost, 4 - keep.min(4), "keep {keep}");
            let mut reference = MemStore::new();
            for i in 1..3 + keep.min(4) as u64 {
                reference.apply(batch(i)).expect("ok");
            }
            assert_eq!(dump(&s), dump(&reference), "keep {keep}");
            assert_eq!(s.unsynced_batches(), 0);
            assert_eq!(s.lose_unsynced(0), 0, "nothing left to lose");
        }
    }
}
