//! The engine's state database in a simulated run: the core's `MemStore`,
//! with the device's process-death flag in front of every write.
//!
//! Why a wrapper: a simulated process dies at a numbered call to the disk
//! or the network, in the middle of a step. Everything the dead process
//! would still have done in that step must not happen; the disk and the
//! link refuse their calls, and this refuses the database's writes, so the
//! committed state is exactly what was committed before the death (I11).
//! A power cut inside a commit is the core's own `fail_writes_after`.
//!
//! A power cut also takes what the database had not yet made durable. The
//! engine commits with `apply_unsynced` and makes its batches durable with
//! `sync` before it calls the disk or Hearth (docs/core-design.md, "The
//! durability boundary"); the real store's write-ahead log then loses, at a
//! cut, only a suffix of the commits made since the last flush. `power_cut`
//! plays exactly that, through the core's `MemStore::lose_unsynced`: a
//! random number of those batches survive, oldest first, and the rest are
//! gone. So an engine that reached the outside before its batches were
//! durable is caught by what the next start finds, not by trust.
//!
//! Invariants:
//!
//! - Every read goes to the wrapped store unchanged; the wrapper keeps no
//!   state of its own but the count of commits.
//! - Once the device's `dead` flag is set no batch is applied, so what
//!   the store holds is exactly what was committed before the death.
//! - This is the core's in-memory store, not `crates/store`: a batch of
//!   `apply` (and every batch before it) is durable at once, a batch of
//!   `apply_unsynced` until the next `sync` or `apply`, as the real store's
//!   settings promise (WAL; `synchronous=FULL` for `apply` and `sync`,
//!   `NORMAL` for `apply_unsynced`). The real store is not what runs here
//!   (docs/sim.md, "Not simulated").
//! - A process killed loses nothing of the database (the system keeps its
//!   buffers); only `power_cut` takes batches away, and only unsynced ones.

use std::cell::Cell;
use std::rc::Rc;

use hearth_sync_core::MemStore;
use hearth_sync_core::ids::{FileId, Hash, MountId, NodeId, OpId, RemoteId};
use hearth_sync_core::names::NameKey;
use hearth_sync_core::store::{Batch, MetaKey, Store, StoreError, StoreResult};
use hearth_sync_core::tree::{
    ConflictRow, FolderListRow, MassCountRow, MountRow, NodeRecord, OpKind, OpRow, OpState,
    ProblemRow, RecoveredRow, Side, SwapMemberRow, TransferRow,
};

use crate::rng::SimRng;

/// The in-memory store with a kill switch.
#[derive(Clone, Debug)]
pub struct SimStore {
    inner: MemStore,
    dead: Rc<Cell<bool>>,
    /// Batches committed (for logs).
    pub commits: u64,
}

impl SimStore {
    /// A store over a `MemStore`, refusing writes once `dead` is set.
    pub fn new(inner: MemStore, dead: Rc<Cell<bool>>) -> SimStore {
        SimStore {
            inner,
            dead,
            commits: 0,
        }
    }

    /// A power cut on the database: of the batches applied since the last
    /// `sync`, a random number survive (oldest first) and the rest are lost,
    /// as the real store's log loses them (the module's comment). Nothing is
    /// drawn when no batch waits, so a run whose engine keeps the boundary
    /// draws exactly as before. Returns a line for the run's log.
    pub fn power_cut(&mut self, rng: &mut SimRng) -> String {
        let waiting = self.inner.unsynced_batches();
        if waiting == 0 {
            return "database: every batch durable".to_owned();
        }
        // `usize` to `u64` and back: a count of batches in memory fits both.
        let keep = usize::try_from(rng.range(0, waiting as u64)).unwrap_or(waiting);
        let lost = self.inner.lose_unsynced(keep);
        format!("database: of {waiting} batches not yet durable {keep} kept, {lost} lost")
    }
}

impl Store for SimStore {
    fn meta(&self, key: MetaKey) -> StoreResult<Option<String>> {
        self.inner.meta(key)
    }
    fn mounts(&self) -> StoreResult<Vec<MountRow>> {
        self.inner.mounts()
    }
    fn node(&self, node: NodeId) -> StoreResult<Option<NodeRecord>> {
        self.inner.node(node)
    }
    fn synced_trashed(&self) -> StoreResult<Vec<NodeId>> {
        self.inner.synced_trashed()
    }
    fn node_by_remote(&self, id: &RemoteId) -> StoreResult<Option<NodeId>> {
        self.inner.node_by_remote(id)
    }
    fn nodes_by_file_id(&self, fid: FileId) -> StoreResult<Vec<NodeId>> {
        self.inner.nodes_by_file_id(fid)
    }
    fn local_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>> {
        self.inner.local_children(parent)
    }
    fn local_child_by_key(&self, parent: NodeId, key: &NameKey) -> StoreResult<Option<NodeId>> {
        self.inner.local_child_by_key(parent, key)
    }
    fn remote_children(&self, parent: &RemoteId) -> StoreResult<Vec<NodeId>> {
        self.inner.remote_children(parent)
    }
    fn synced_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>> {
        self.inner.synced_children(parent)
    }
    fn mount_nodes(&self, mount: &MountId) -> StoreResult<Vec<NodeId>> {
        self.inner.mount_nodes(mount)
    }
    fn count_nodes(&self, mount: &MountId) -> StoreResult<u64> {
        self.inner.count_nodes(mount)
    }
    fn all_nodes(&self) -> StoreResult<Vec<NodeId>> {
        self.inner.all_nodes()
    }
    fn ops(&self) -> StoreResult<Vec<OpRow>> {
        self.inner.ops()
    }
    fn op(&self, id: OpId) -> StoreResult<Option<OpRow>> {
        self.inner.op(id)
    }
    fn op_count(&self) -> StoreResult<usize> {
        self.inner.op_count()
    }
    fn count_runnable_ops(&self, now_ns: i64) -> StoreResult<usize> {
        self.inner.count_runnable_ops(now_ns)
    }
    fn runnable_ops(&self, now_ns: i64, skip: usize, limit: usize) -> StoreResult<Vec<OpRow>> {
        self.inner.runnable_ops(now_ns, skip, limit)
    }
    fn ops_in_states(&self, states: &[OpState]) -> StoreResult<Vec<OpRow>> {
        self.inner.ops_in_states(states)
    }
    fn transfer_bytes_left(&self, kind: OpKind, state: OpState, except: OpId) -> StoreResult<u64> {
        self.inner.transfer_bytes_left(kind, state, except)
    }
    fn transfer(&self, op: OpId) -> StoreResult<Option<TransferRow>> {
        self.inner.transfer(op)
    }
    fn swap_members(&self, op: OpId) -> StoreResult<Vec<SwapMemberRow>> {
        self.inner.swap_members(op)
    }
    fn problems(&self) -> StoreResult<Vec<ProblemRow>> {
        self.inner.problems()
    }
    fn problem(
        &self,
        subject: &hearth_sync_core::tree::Subject,
    ) -> StoreResult<Option<ProblemRow>> {
        self.inner.problem(subject)
    }
    fn recovered(&self) -> StoreResult<Vec<RecoveredRow>> {
        self.inner.recovered()
    }
    fn conflicts(&self) -> StoreResult<Vec<ConflictRow>> {
        self.inner.conflicts()
    }
    fn dirty(&self, after: Option<NodeId>, limit: usize) -> StoreResult<Vec<NodeId>> {
        self.inner.dirty(after, limit)
    }
    fn waiters_on(&self, target: NodeId) -> StoreResult<Vec<NodeId>> {
        self.inner.waiters_on(target)
    }
    fn waiting(&self, limit: usize) -> StoreResult<Vec<NodeId>> {
        self.inner.waiting(limit)
    }
    fn remote_departed(&self) -> StoreResult<Vec<NodeId>> {
        self.inner.remote_departed()
    }
    fn unselected(&self) -> StoreResult<Vec<NodeId>> {
        self.inner.unselected()
    }
    fn folder_lists(&self) -> StoreResult<Vec<FolderListRow>> {
        self.inner.folder_lists()
    }
    fn mass_counts(&self) -> StoreResult<Vec<MassCountRow>> {
        self.inner.mass_counts()
    }
    fn mass_counted(&self, mount: &MountId, side: Side, node: NodeId) -> StoreResult<bool> {
        self.inner.mass_counted(mount, side, node)
    }
    fn mass_counted_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>> {
        self.inner.mass_counted_nodes(mount, side)
    }
    fn removal_approval(&self, node: NodeId) -> StoreResult<Option<Hash>> {
        self.inner.removal_approval(node)
    }
    fn ops_of_node(&self, node: NodeId) -> StoreResult<Vec<OpRow>> {
        self.inner.ops_of_node(node)
    }
    fn swaps_holding(&self, node: NodeId) -> StoreResult<Vec<OpId>> {
        self.inner.swaps_holding(node)
    }
    fn earliest_retry_after(&self, now_ns: i64) -> StoreResult<Option<i64>> {
        self.inner.earliest_retry_after(now_ns)
    }
    fn apply(&mut self, batch: Batch) -> StoreResult<()> {
        if self.dead.get() {
            return Err(StoreError::Injected);
        }
        self.inner.apply(batch)?;
        self.commits += 1;
        Ok(())
    }
    fn apply_unsynced(&mut self, batch: Batch) -> StoreResult<()> {
        if self.dead.get() {
            return Err(StoreError::Injected);
        }
        self.inner.apply_unsynced(batch)?;
        self.commits += 1;
        Ok(())
    }
    fn sync(&mut self) -> StoreResult<()> {
        // A dead process flushes nothing: what it left unsynced stays so
        // until the death is played (`power_cut`, or a kill that keeps it).
        if self.dead.get() {
            return Err(StoreError::Injected);
        }
        self.inner.sync()
    }
    fn fail_writes_after(&mut self, n: Option<usize>) {
        self.inner.fail_writes_after(n);
    }
}

#[cfg(test)]
mod tests {
    use super::SimStore;
    use crate::rng::SimRng;
    use hearth_sync_core::MemStore;
    use hearth_sync_core::ids::{MountId, NodeId};
    use hearth_sync_core::store::{MetaKey, Store, Write};
    use std::cell::Cell;
    use std::rc::Rc;

    /// One small batch: a node, and the counter that names it.
    fn batch(i: u64) -> Vec<Write> {
        vec![
            Write::PutNode(NodeId(i), MountId("home".into())),
            Write::PutMeta(MetaKey::NextNode, i.to_string()),
        ]
    }

    /// The nodes the store holds, in order.
    fn nodes(s: &SimStore) -> Vec<u64> {
        s.all_nodes()
            .expect("ok")
            .into_iter()
            .map(|n| n.0)
            .collect()
    }

    /// A power cut keeps what `apply` and `sync` made durable and loses a
    /// suffix of the rest, never a batch without the ones after it; over
    /// many draws every suffix length happens. With nothing unsynced it
    /// draws nothing, so the run's randomness is as before.
    #[test]
    fn a_power_cut_loses_a_suffix_of_what_was_not_synced() {
        let mut seen = std::collections::BTreeSet::new();
        let mut rng = SimRng::new(7);
        for _ in 0..64 {
            let mut s = SimStore::new(MemStore::new(), Rc::new(Cell::new(false)));
            s.apply(batch(1)).expect("ok");
            s.apply_unsynced(batch(2)).expect("ok");
            s.sync().expect("ok");
            for i in 3..6 {
                s.apply_unsynced(batch(i)).expect("ok");
            }
            s.power_cut(&mut rng);
            let left = nodes(&s);
            assert!(left.len() >= 2, "durable ones survive: {left:?}");
            assert_eq!(
                left,
                (1..=left.len() as u64).collect::<Vec<_>>(),
                "a prefix"
            );
            seen.insert(left.len());
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [2, 3, 4, 5]);
        let mut s = SimStore::new(MemStore::new(), Rc::new(Cell::new(false)));
        s.apply(batch(1)).expect("ok");
        let before = rng.clone().draw();
        assert_eq!(s.power_cut(&mut rng), "database: every batch durable");
        assert_eq!(rng.draw(), before, "nothing drawn");
    }

    /// A dead process commits and flushes nothing: what it left unsynced
    /// stays exactly so until the death is played.
    #[test]
    fn a_dead_process_neither_commits_nor_syncs() {
        let dead = Rc::new(Cell::new(false));
        let mut s = SimStore::new(MemStore::new(), dead.clone());
        s.apply_unsynced(batch(1)).expect("ok");
        dead.set(true);
        assert!(s.apply_unsynced(batch(2)).is_err());
        assert!(s.apply(batch(2)).is_err());
        assert!(s.sync().is_err());
        assert_eq!(s.inner.unsynced_batches(), 1);
        assert_eq!(nodes(&s), [1]);
    }
}
