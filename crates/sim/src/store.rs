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
//! - `fault db-cut n` sets that flag itself, just after the n-th unsynced
//!   commit: the one cut point inside the window between a commit and the
//!   `sync` that makes it durable (`cut_after_commit`).
//! - This is the core's in-memory store, not `crates/store`: a batch of
//!   `apply` (and every batch before it) is durable at once, a batch of
//!   `apply_unsynced` until the next `sync` or `apply`, as the real store's
//!   settings promise (WAL; `synchronous=FULL` for `apply` and `sync`,
//!   `NORMAL` for `apply_unsynced`). The real store is not what runs here
//!   (docs/sim.md, "Not simulated").
//! - The durability boundary is judged where it is kept, from outside the
//!   engine (`BoundaryWatch`), by two judges side by side at every call of
//!   the engine to the disk or to Hearth: the world's own (`boundary.rs`,
//!   from this wrapper's record of every batch not yet durable,
//!   `Pending`) and the core's witness (which reads only the store's
//!   rows). The simulator describes each call itself, from its own disk
//!   and its own Hearth. A call either finds made across the boundary is
//!   an I11 breach of that judge, whether or not a cut falls there; where
//!   the two differ, the disagreement is reported. The cuts and the judges
//!   after them check the rule's claim that what a cut takes is only ever
//!   work done again.
//! - `Pending` holds exactly the batches the inner store has not made
//!   durable: recorded at `apply_unsynced`, cleared at `apply` and `sync`,
//!   cut to the survivors at `power_cut`.
//! - A process killed loses nothing of the database (the system keeps its
//!   buffers); only `power_cut` takes batches away, and only unsynced ones.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use hearth_sync_core::MemStore;
use hearth_sync_core::ids::{FileId, Hash, MountId, NodeId, OpId, RemoteId};
use hearth_sync_core::memstore::{DiskCall, DurabilityWitness, HearthCall};
use hearth_sync_core::names::{LocalName, NameKey};
use hearth_sync_core::store::{Batch, MetaKey, Store, StoreError, StoreResult};
use hearth_sync_core::tree::{
    ConflictRow, FolderListRow, MassCountRow, MountRow, NodeRecord, OpKind, OpRow, OpState,
    ProblemRow, RecoveredRow, Side, SwapMemberRow, TransferRow,
};

use crate::boundary::Pending;
use crate::rng::SimRng;

/// The durability boundary seen from the disk and the link, by two
/// judges side by side (review 2026-12-01 P3 and P4): the world's own
/// (`boundary.rs`, from the simulator's record of the batches waiting and
/// its own description of each call) and the core's test-kit witness
/// (`MemStore::witness`, the engine author's encoding of the rule). Each
/// call is judged by both; what either finds is a breach of its judge,
/// and a call the two judge differently is a disagreement, reported as
/// such. One per device, shared by its disk, its link and the run;
/// attached again when the database is replaced.
#[derive(Clone, Debug, Default)]
pub struct BoundaryWatch(Rc<RefCell<WatchState>>);

/// What a `BoundaryWatch` holds.
#[derive(Debug, Default)]
struct WatchState {
    witness: Option<DurabilityWitness>,
    pending: Option<Pending>,
    found: Crossed,
}

/// The calls found made across the boundary since the last `take`.
#[derive(Debug, Default)]
pub struct Crossed {
    /// By the world's judge (`boundary.rs`).
    pub world: Vec<String>,
    /// By the core's witness.
    pub witness: Vec<String>,
    /// Calls the two judged differently.
    pub disagreements: Vec<String>,
}

impl BoundaryWatch {
    /// Watches the store `s` from now on.
    pub fn attach(&self, s: &mut SimStore) {
        let mut st = self.0.borrow_mut();
        st.witness = Some(s.inner.witness());
        st.pending = Some(s.pending.clone());
    }

    /// One call of the engine to the disk, described as the boundary's
    /// rule asks (`DiskCall`: the paths it names, the temporary file it may
    /// be a download's step on, whether it changes the disk, whether it
    /// moves or removes a folder); `key` is the volume's comparison of
    /// names. `what` names the call for the finding, made only when the
    /// call crossed the boundary.
    pub fn check_disk(
        &self,
        call: &DiskCall<'_>,
        key: &dyn Fn(&LocalName) -> Option<NameKey>,
        what: impl FnOnce() -> String,
    ) {
        let allowed = self
            .0
            .borrow()
            .witness
            .as_ref()
            .is_none_or(|w| w.allows_disk(call, key));
        let depends = self
            .0
            .borrow()
            .pending
            .as_ref()
            .and_then(|p| p.disk_depends(call.paths, call.changes, key));
        self.judged(allowed, depends.as_deref(), what);
    }

    /// One request of the engine to Hearth: `call` as the witness takes
    /// it (the entries it names with the folders above them, the places it
    /// writes at, the entry a download reads, whether it changes Hearth,
    /// whether it moves or removes a folder) and `mine` as the world's
    /// judge takes it; as `check_disk`.
    pub fn check_hearth(
        &self,
        call: &HearthCall<'_>,
        mine: &RequestSeen<'_>,
        what: impl FnOnce() -> String,
    ) {
        let allowed = self
            .0
            .borrow()
            .witness
            .as_ref()
            .is_none_or(|w| w.allows_hearth(call));
        let depends = self.0.borrow().pending.as_ref().and_then(|p| {
            p.hearth_depends(
                mine.ids,
                call.places,
                mine.sessions,
                call.changes,
                mine.ack,
                mine.unknown,
                mine.above,
            )
        });
        self.judged(allowed, depends.as_deref(), what);
    }

    /// Records the two verdicts on one call: a breach for each judge that
    /// found one, and a disagreement when they differ.
    fn judged(
        &self,
        witness_allows: bool,
        world_finds: Option<&str>,
        what: impl FnOnce() -> String,
    ) {
        if witness_allows && world_finds.is_none() {
            return;
        }
        let what = what();
        let mut st = self.0.borrow_mut();
        if !witness_allows {
            st.found.witness.push(format!(
                "{what} while a batch it may depend on was not yet durable (the durability boundary, by the core's witness)"
            ));
        }
        if let Some(row) = world_finds {
            st.found.world.push(format!(
                "{what} while a row its recovery depends on was not yet durable ({row}; the durability boundary, by the world's judge)"
            ));
        }
        if witness_allows != world_finds.is_none() {
            let (yes, no) = if witness_allows {
                ("the world's judge", "the core's witness")
            } else {
                ("the core's witness", "the world's judge")
            };
            st.found.disagreements.push(format!(
                "durability boundary: {yes} finds {what} across it, {no} does not"
            ));
        }
    }

    /// What was found since the last call.
    #[must_use]
    pub fn take(&self) -> Crossed {
        std::mem::take(&mut self.0.borrow_mut().found)
    }
}

/// A request as the world's judge of the boundary takes it (`boundary.rs`).
pub struct RequestSeen<'a> {
    /// The entries it names directly.
    pub ids: &'a [RemoteId],
    /// The upload sessions it names.
    pub sessions: &'a [String],
    /// It acknowledges the feed.
    pub ack: bool,
    /// It names a session the simulator never saw start.
    pub unknown: bool,
    /// An entry with every folder above it on Hearth now.
    pub above: &'a dyn Fn(&RemoteId) -> Vec<RemoteId>,
}

/// The in-memory store with a kill switch.
#[derive(Clone, Debug)]
pub struct SimStore {
    inner: MemStore,
    dead: Rc<Cell<bool>>,
    /// Batches committed (for logs).
    pub commits: u64,
    /// `fault db-cut n`: the unsynced commits still to come before the
    /// power is cut, just after the last of them (`cut_after_commit`).
    cut_in: Option<u32>,
    /// The cut of `cut_in` happened and the run has not yet played it.
    cut_fired: bool,
    /// The simulator's own record of the batches not yet durable, for the
    /// world's judge of the boundary (`boundary.rs`).
    pending: Pending,
}

impl SimStore {
    /// A store over a `MemStore`, refusing writes once `dead` is set.
    pub fn new(inner: MemStore, dead: Rc<Cell<bool>>) -> SimStore {
        SimStore {
            inner,
            dead,
            commits: 0,
            cut_in: None,
            cut_fired: false,
            pending: Pending::default(),
        }
    }

    /// Arms `fault db-cut n`: the power is cut just after the `n`-th batch
    /// committed with `apply_unsynced` from now (counting from 1; 0 counts
    /// as 1), before the engine's next `sync` or call to the outside: the
    /// window in which a batch is committed and not yet durable, which a
    /// cut at a disk call never meets once the engine keeps its boundary.
    /// The process is dead from that moment (the device's `dead` flag), so
    /// nothing more of the step happens; `None` disarms it.
    pub fn cut_after_commit(&mut self, n: Option<u32>) {
        self.cut_in = n.map(|n| n.max(1));
    }

    /// Whether an armed `db-cut` has happened since the last ask: the run
    /// then plays the death as a power cut (`Death::PowerCut`).
    pub fn take_cut(&mut self) -> bool {
        std::mem::take(&mut self.cut_fired)
    }

    /// A power cut on the database: of the batches applied since the last
    /// `sync`, a random number survive (oldest first) and the rest are lost,
    /// as the real store's log loses them (the module's comment). Nothing is
    /// drawn when no batch waits, so a run whose engine keeps the boundary
    /// draws exactly as before. Returns a line for the run's log and the
    /// number of batches lost (the run counts the cuts that lost any).
    pub fn power_cut(&mut self, rng: &mut SimRng) -> (String, usize) {
        let waiting = self.inner.unsynced_batches();
        if waiting == 0 {
            return ("database: every batch durable".to_owned(), 0);
        }
        // `usize` to `u64` and back: a count of batches in memory fits both.
        let keep = usize::try_from(rng.range(0, waiting as u64)).unwrap_or(waiting);
        let lost = self.inner.lose_unsynced(keep);
        self.pending.cut(keep);
        (
            format!("database: of {waiting} batches not yet durable {keep} kept, {lost} lost"),
            lost,
        )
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
    fn transfer_bytes_left(
        &self,
        kind: OpKind,
        state: OpState,
        except: Option<OpId>,
    ) -> StoreResult<u64> {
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
    fn mass_counted(
        &self,
        mount: &MountId,
        side: Side,
        node: NodeId,
    ) -> StoreResult<Option<hearth_sync_core::tree::MassItem>> {
        self.inner.mass_counted(mount, side, node)
    }
    fn mass_counted_at(
        &self,
        mount: &MountId,
        side: Side,
        place: &str,
    ) -> StoreResult<Option<NodeId>> {
        self.inner.mass_counted_at(mount, side, place)
    }
    fn mass_counted_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>> {
        self.inner.mass_counted_nodes(mount, side)
    }
    fn mass_approved_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>> {
        self.inner.mass_approved_nodes(mount, side)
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
        self.pending.flushed();
        self.commits += 1;
        Ok(())
    }
    fn apply_unsynced(&mut self, batch: Batch) -> StoreResult<()> {
        if self.dead.get() {
            return Err(StoreError::Injected);
        }
        let before = Pending::touches(&self.inner, &batch);
        self.inner.apply_unsynced(batch.clone())?;
        let after = Pending::touches(&self.inner, &batch);
        self.commits += 1;
        self.pending.record(self.commits, before, after);
        if let Some(n) = self.cut_in.as_mut() {
            *n -= 1;
            if *n == 0 {
                self.cut_in = None;
                self.cut_fired = true;
                self.dead.set(true);
            }
        }
        Ok(())
    }
    fn sync(&mut self) -> StoreResult<()> {
        // A dead process flushes nothing: what it left unsynced stays so
        // until the death is played (`power_cut`, or a kill that keeps it).
        if self.dead.get() {
            return Err(StoreError::Injected);
        }
        self.inner.sync()?;
        self.pending.flushed();
        Ok(())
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
        assert_eq!(s.power_cut(&mut rng).1, 0);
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

    /// `db-cut n` kills the process just after the n-th unsynced commit,
    /// once: the cut finds that batch not yet durable, and the store
    /// reports the cut to the run exactly once.
    #[test]
    fn a_db_cut_falls_just_after_the_nth_unsynced_commit() {
        let dead = Rc::new(Cell::new(false));
        let mut s = SimStore::new(MemStore::new(), dead.clone());
        s.cut_after_commit(Some(2));
        s.apply_unsynced(batch(1)).expect("ok");
        s.sync().expect("ok");
        assert!(!dead.get());
        s.apply_unsynced(batch(2)).expect("ok");
        assert!(dead.get(), "dead just after the second");
        assert!(s.take_cut());
        assert!(!s.take_cut(), "told once");
        assert_eq!(s.inner.unsynced_batches(), 1, "the second is not durable");
        let (_, lost) = s.power_cut(&mut SimRng::new(3));
        assert!(lost <= 1);
        assert_eq!(nodes(&s).len(), 2 - lost);
    }
}
