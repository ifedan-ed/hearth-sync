//! The choice of the operation to step next (docs/sync.md 3.10; I13).
//!
//! What is chosen: the runnable operations of the journal, in id order,
//! less those the engine holds back for reasons kept in memory (below);
//! the scheduler picks one by its position among them (`Scheduler::pick`
//! with their number). That choice is part of every simulated run, so it
//! is the same however the journal is read.
//!
//! How it is read (docs/performance.md, 2026-11-29): the journal holds up
//! to the operations budget (1,000 by default), and reading all of it at
//! every step was most of a step's cost. So:
//!
//! - When no hold of the engine's own applies (the usual case), the
//!   runnable operations are exactly the ready list: the store counts
//!   them from its index of retry times and returns only the one at the
//!   position picked (`Store::count_runnable_ops`, `Store::runnable_ops`).
//! - Otherwise every runnable operation is read, in id order, and the
//!   holds filter them, as before.
//!
//! The holds, each kept in memory and each a reason not to step an
//! operation now:
//!
//! - a folder listing pending (contract 6.3): no removal not yet begun;
//! - temp files of an earlier life not yet taken in (R17, R24 (e)): no
//!   download or removal from the disk not yet begun;
//! - an item missing, not yet confirmed gone, on the way of the node or of
//!   the folder it goes into (the scanner's "missing"), except in R24's
//!   window and an abort (R26);
//! - a node whose last transfer failed its hash check, until its transfer
//!   backoff ends (`hash_mismatch`);
//! - a mount whose storage Hearth said is down (R31), except an abort.
//!
//! The test below compares this choice with the one read from the whole
//! journal on random journals and holds.

use std::collections::BTreeSet;

use super::exec::is_removal;
use super::{Engine, EngineResult};
use crate::env::Scheduler;
use crate::ids::NodeId;
use crate::store::Store;
use crate::tree::{OpKind, OpRow, OpState};
use crate::view;

/// How many runnable operations one read of the journal returns when the
/// holds must look at all of them.
const RUNNABLE_PAGE: usize = 256;

impl<S: Store> Engine<S> {
    /// The operation to step next, or none when none is runnable now (the
    /// module's text says how it is chosen and read).
    pub(super) fn choose_op(
        &self,
        scheduler: &mut dyn Scheduler,
        now: i64,
    ) -> EngineResult<Option<OpRow>> {
        let listing = !self.store.folder_lists()?.is_empty();
        let holds = listing
            || self.orphan_temps_pending
            || !self.missing.is_empty()
            || !self.mismatches.is_empty()
            || !self.mount_holds.is_empty();
        if !holds {
            let n = self.store.count_runnable_ops(now)?;
            if n == 0 {
                return Ok(None);
            }
            let i = pick(scheduler, n);
            return Ok(self.store.runnable_ops(now, i, 1)?.into_iter().next());
        }
        let mut ready = self.ready_ops(now)?;
        if ready.is_empty() {
            return Ok(None);
        }
        let i = pick(scheduler, ready.len());
        Ok(Some(ready.swap_remove(i)))
    }

    /// The transfer to step next while the walk that confirms a delete is
    /// under way (`Engine::run`), or none. Only these run then: each acts on
    /// one file, at its place, and moves no folder. The walk goes from
    /// folder to folder, each read once: a folder carried meanwhile from
    /// where it had not been to where it had been would be read nowhere,
    /// and what the person had moved into it would be taken for deleted
    /// (the third reading's G2). A move, a removal or a step aside waits
    /// for the walk's end.
    pub(super) fn choose_transfer(
        &self,
        scheduler: &mut dyn Scheduler,
        now: i64,
    ) -> EngineResult<Option<OpRow>> {
        let mut ready = self.ready_ops(now)?;
        ready.retain(|o| {
            matches!(
                o.kind,
                OpKind::Upload | OpKind::UploadNew | OpKind::Download
            )
        });
        if ready.is_empty() {
            return Ok(None);
        }
        let i = pick(scheduler, ready.len());
        Ok(Some(ready.swap_remove(i)))
    }

    /// Every operation runnable now that no hold of the engine's keeps
    /// back, in the journal's order: what `choose_op` picks from while a
    /// hold is in force, and what a step that advances several transfers
    /// takes its members from (`exec::group`).
    pub(super) fn ready_ops(&self, now: i64) -> EngineResult<Vec<OpRow>> {
        let listing = !self.store.folder_lists()?.is_empty();
        let mut runnable = Vec::new();
        loop {
            let page = self
                .store
                .runnable_ops(now, runnable.len(), RUNNABLE_PAGE)?;
            let full = page.len() == RUNNABLE_PAGE;
            runnable.extend(page);
            if !full {
                break;
            }
        }
        self.not_held(runnable, listing, now)
    }

    /// Whether an operation waits for one of the items `missing` to be found
    /// or confirmed gone (`not_held` says why).
    fn waits_for_a_missing(&self, op: &OpRow, missing: &BTreeSet<NodeId>) -> EngineResult<bool> {
        if matches!(
            op.state,
            OpState::Swapping | OpState::Swapped | OpState::Restoring | OpState::Aborting
        ) {
            return Ok(false);
        }
        if view::local_ancestor_in(&self.store, op.node, missing)?.is_some() {
            return Ok(true);
        }
        Ok(match op.target_parent {
            Some(p) => view::local_ancestor_in(&self.store, p, missing)?.is_some(),
            None => false,
        })
    }

    /// Whether none of these operations can run now: each waits for its
    /// retry, or for an item held as missing, listed, which may stay so for
    /// as long as the person leaves it (E134).
    pub(super) fn none_can_run(&self, ops: &[OpRow], now: i64) -> EngineResult<bool> {
        let held: BTreeSet<NodeId> = if self.missing_is_held() {
            self.missing.keys().copied().collect()
        } else {
            BTreeSet::new()
        };
        for op in ops.iter().filter(|o| o.runnable_at(now)) {
            if held.is_empty() || !self.waits_for_a_missing(op, &held)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The runnable operations (in id order) less those a hold of the
    /// engine's keeps back now (the module's list), in the same order.
    fn not_held(&self, ops: Vec<OpRow>, listing: bool, now: i64) -> EngineResult<Vec<OpRow>> {
        let mut ready: Vec<OpRow> = ops
            .into_iter()
            .filter(|o| !(listing && o.state == OpState::Planned && is_removal(o.kind)))
            // A download or a removal from the disk not yet begun puts a
            // file under its temporary name: never while files of an
            // earlier life may sit under the temp names
            // (`adopt_orphan_temps`).
            .filter(|o| {
                !(self.orphan_temps_pending
                    && o.state == OpState::Planned
                    && matches!(o.kind, OpKind::Download | OpKind::DeleteLocal))
            })
            .collect();
        if !self.missing.is_empty() {
            // An operation whose node, or the folder it goes into, is on
            // the way below an item missing, not yet confirmed, waits until
            // the scanner finds the item or confirms it gone: its answer
            // would otherwise be recorded on pictures that are about to
            // change (a creation's answer joined to its echo would carry
            // the missing local picture to a node the scanner no longer
            // follows). Not the replaced file's window (R24), which nothing
            // may hold, nor an abort (R26), which touches no picture.
            let missing: BTreeSet<NodeId> = self.missing.keys().copied().collect();
            let mut free = Vec::with_capacity(ready.len());
            for op in ready {
                if !self.waits_for_a_missing(&op, &missing)? {
                    free.push(op);
                }
            }
            ready = free;
        }
        if !self.mismatches.is_empty() {
            // A node whose last transfer failed its hash check begins the
            // next one after the transfer backoff (`hash_mismatch`).
            ready.retain(|o| {
                o.state != OpState::Planned
                    || self
                        .mismatches
                        .get(&o.node)
                        .is_none_or(|m| m.retry_at_ns <= now)
            });
        }
        if !self.mount_holds.is_empty() {
            let mut free = Vec::with_capacity(ready.len());
            for op in ready {
                let held = op.state != OpState::Aborting
                    && self
                        .store
                        .node(op.node)?
                        .is_some_and(|rec| self.held_back(&rec.mount, now));
                if !held {
                    free.push(op);
                }
            }
            ready = free;
        }
        Ok(ready)
    }
}

/// The scheduler's position among `n` ready items (n > 0): asked only
/// when there is a choice, and an answer out of range taken modulo `n`
/// (`Scheduler::pick`).
fn pick(scheduler: &mut dyn Scheduler, n: usize) -> usize {
    if n > 1 { scheduler.pick(n) % n } else { 0 }
}

#[cfg(test)]
mod tests {
    //! The choice read through the store's index against the choice read
    //! from the whole journal, the way the executor made it before
    //! (docs/performance.md, 2026-11-29), on random journals and holds.

    use std::collections::BTreeSet;

    use super::super::exec::{Mismatch, Transferred, is_removal};
    use super::super::{Engine, EngineResult, MountHold, scan};
    use crate::config::Config;
    use crate::env::Scheduler;
    use crate::ids::{Etag, FileId, Hash, Kind, MountId, NodeId, OpId};
    use crate::memstore::MemStore;
    use crate::names::{LocalName, NameKey, VolumeRules};
    use crate::store::conformance::Rng;
    use crate::store::{Store, Write};
    use crate::testkit::SeededRandom;
    use crate::tree::{FolderListRow, LocalRow, OpKind, OpRow, OpState};
    use crate::view;

    /// The executor's choice before the store answered it: every operation
    /// of the journal read, the runnable ones kept, the holds applied, the
    /// scheduler's pick among what is left. Kept here, as it was, to be
    /// compared with; nothing else uses it.
    fn choice_from_the_whole_journal(
        e: &Engine<MemStore>,
        scheduler: &mut dyn Scheduler,
        now: i64,
    ) -> EngineResult<Option<OpRow>> {
        let listing = !e.store.folder_lists()?.is_empty();
        let mut ready: Vec<OpRow> = e
            .store
            .ops()?
            .into_iter()
            .filter(|o| o.next_try_ns.is_none_or(|t| t <= now))
            .filter(|o| !(listing && o.state == OpState::Planned && is_removal(o.kind)))
            .filter(|o| {
                !(e.orphan_temps_pending
                    && o.state == OpState::Planned
                    && matches!(o.kind, OpKind::Download | OpKind::DeleteLocal))
            })
            .collect();
        if !e.missing.is_empty() {
            let missing: BTreeSet<NodeId> = e.missing.keys().copied().collect();
            let mut free = Vec::with_capacity(ready.len());
            for op in ready {
                let holdable = !matches!(
                    op.state,
                    OpState::Swapping | OpState::Swapped | OpState::Restoring | OpState::Aborting
                );
                let mut on_the_way = view::local_ancestor_in(&e.store, op.node, &missing)?;
                if on_the_way.is_none()
                    && let Some(p) = op.target_parent
                {
                    on_the_way = view::local_ancestor_in(&e.store, p, &missing)?;
                }
                if !(holdable && on_the_way.is_some()) {
                    free.push(op);
                }
            }
            ready = free;
        }
        if !e.mismatches.is_empty() {
            ready.retain(|o| {
                o.state != OpState::Planned
                    || e.mismatches
                        .get(&o.node)
                        .is_none_or(|m| m.retry_at_ns <= now)
            });
        }
        if !e.mount_holds.is_empty() {
            let mut free = Vec::with_capacity(ready.len());
            for op in ready {
                let held = op.state != OpState::Aborting
                    && e.store
                        .node(op.node)?
                        .is_some_and(|rec| e.held_back(&rec.mount, now));
                if !held {
                    free.push(op);
                }
            }
            ready = free;
        }
        if ready.is_empty() {
            return Ok(None);
        }
        let i = if ready.len() > 1 {
            scheduler.pick(ready.len()) % ready.len()
        } else {
            0
        };
        Ok(Some(ready[i].clone()))
    }

    /// A folder (`n` up to 6) or file (above) under the node `parent`, in
    /// one of two mounts.
    fn node_writes(n: u64, parent: Option<u64>, mount: &str) -> Vec<Write> {
        let kind = if n <= 6 { Kind::Folder } else { Kind::File };
        let name = format!("n{n}");
        vec![
            Write::PutNode(NodeId(n), MountId(mount.into())),
            Write::PutLocal(LocalRow {
                node: NodeId(n),
                parent: parent.map(NodeId),
                name: LocalName(name.clone().into_bytes()),
                key: NameKey(name),
                kind,
                file_id: FileId {
                    volume: 1,
                    id: u128::from(n),
                },
                size: 0,
                mtime_ns: 1,
                ctime_ns: 1,
                exec: false,
                hash: None,
                birth_ns: None,
            }),
        ]
    }

    /// A random journal over a small tree, and random holds.
    fn random_engine(rng: &mut Rng) -> Engine<MemStore> {
        let mut store = MemStore::new();
        // Folders 1 to 6 under 1 (a chain of depth up to 3), files 7 to 20
        // in them; two mounts so a held mount holds some of them.
        let mut b = node_writes(1, None, "home");
        for n in 2..=20 {
            let parent = if n <= 6 {
                1 + rng.below(n - 1)
            } else {
                1 + rng.below(6)
            };
            let mount = if rng.below(3) == 0 { "share" } else { "home" };
            b.extend(node_writes(n, Some(parent), mount));
        }
        let ops = rng.below(40);
        for id in 1..=ops {
            let kind = OpKind::ALL[rng.index(OpKind::ALL.len())];
            let state = OpState::ALL[rng.index(OpState::ALL.len())];
            b.push(Write::PutOp(OpRow {
                id: OpId(id),
                kind,
                node: NodeId(1 + rng.below(20)),
                state,
                attempt: 0,
                next_try_ns: [None, Some(50), Some(100), Some(150)][rng.index(4)],
                condition: None,
                target_parent: (rng.below(2) == 0).then(|| NodeId(1 + rng.below(6))),
                target_name: None,
                expect_hash: None,
                created_ns: 0,
                sent_mtime_us: None,
            }));
        }
        // Each hold is there one time in eight, so about half the cases
        // have none and are read through the store's index.
        if rng.below(8) == 0 {
            b.push(Write::PutFolderList(FolderListRow {
                mount: MountId("home".into()),
                folder: crate::ids::RemoteId("f".into()),
                page: None,
            }));
        }
        store.apply(b).expect("a valid journal");
        let cfg = Config::recommended("Laptop", crate::testkit::kit_volume(VolumeRules::LINUX));
        let mut e = Engine::new(store, cfg).expect("valid settings");
        e.orphan_temps_pending = rng.below(8) == 0;
        for _ in 0..u64::from(rng.below(8) == 0) * (1 + rng.below(2)) {
            e.missing.insert(
                NodeId(1 + rng.below(20)),
                scan::Missing {
                    since_ns: 0,
                    scans_begun: 0,
                    entered_read: false,
                    unread_tried: false,
                    scanned_ns: None,
                    asked_again: false,
                    held: false,
                    must_scan: false,
                    in_its_place: None,
                },
            );
        }
        for _ in 0..u64::from(rng.below(8) == 0) * (1 + rng.below(2)) {
            e.mismatches.insert(
                NodeId(1 + rng.below(20)),
                Mismatch {
                    what: Transferred::Download(Etag("e".into()), Hash::of(b"x")),
                    count: 1,
                    retry_at_ns: [50, 100, 150][rng.index(3)],
                },
            );
        }
        if rng.below(8) == 0 {
            e.mount_holds.insert(
                MountId("share".into()),
                MountHold {
                    until_ns: [50, 100, 150][rng.index(3)],
                    attempt: 1,
                    by_feed: false,
                },
            );
        }
        e
    }

    #[test]
    fn the_indexed_choice_is_the_whole_journals_choice() {
        let mut held = 0;
        for seed in 0..4000 {
            let mut rng = Rng(seed);
            let e = random_engine(&mut rng);
            let now = [0, 50, 100, 120, 200][rng.index(5)];
            // The same scheduler, at the same point of its sequence, for
            // both: a simulated run gives each the same draws.
            let draws = rng.next_u64();
            let mut a = SeededRandom(draws);
            let mut b = SeededRandom(draws);
            let new = e.choose_op(&mut a, now).expect("reads");
            let old = choice_from_the_whole_journal(&e, &mut b, now).expect("reads");
            assert_eq!(new, old, "seed {seed}");
            // And the scheduler was asked the same, so the run goes on the
            // same after the choice.
            assert_eq!(a.pick(1_000_003), b.pick(1_000_003), "seed {seed}");
            held += usize::from(
                !e.store.folder_lists().expect("reads").is_empty()
                    || e.orphan_temps_pending
                    || !e.missing.is_empty()
                    || !e.mismatches.is_empty()
                    || !e.mount_holds.is_empty(),
            );
        }
        // Both ways of reading were compared, many times each.
        assert!(held > 1000 && held < 3000, "{held} of 4000 with a hold");
    }
}
