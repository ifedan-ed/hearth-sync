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
//! Invariants:
//!
//! - Every read goes to the wrapped store unchanged; the wrapper keeps no
//!   state of its own but the count of commits.
//! - Once the device's `dead` flag is set no batch is applied, so what
//!   the store holds is exactly what was committed before the death.
//! - This is the core's in-memory store, not `crates/store`: its commits
//!   are durable at once and never behind the disk, as the real store's
//!   settings promise (WAL, `synchronous=FULL`); the real store is not
//!   what runs here (docs/sim.md, "Not simulated").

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
    fn apply(&mut self, batch: Batch) -> StoreResult<()> {
        if self.dead.get() {
            return Err(StoreError::Injected);
        }
        self.inner.apply(batch)?;
        self.commits += 1;
        Ok(())
    }
    fn fail_writes_after(&mut self, n: Option<usize>) {
        self.inner.fail_writes_after(n);
    }
}
