//! The one owner of what the engine remembers beside the store about an
//! item, a mount's past on Hearth, and the disk under the root.
//!
//! The engine keeps some forty sets and maps in memory (`Engine`'s
//! fields). Each stands for something: a node, an operation, a mount, a
//! reading of the disk. When that something ends, what stood for it must
//! end too, or it speaks later for another thing (a refusal noted for an
//! entry of a past Hearth no longer has; a lock's end kept for a node that
//! is gone). Those were cleared field by field where each case was found.
//!
//! Here they end in one place, for the three things that can end:
//!
//! - an item (`Void::Item`): its node left the store;
//! - a past of Hearth (`Void::HearthPast`): a restore, a resync without
//!   history, a mount that left, a new instance (R22: nothing held of
//!   that mount from Hearth is used again);
//! - the disk under the root (`Void::DiskPast`): another folder was
//!   confirmed as the root (R5).
//!
//! What this module keeps true:
//!
//! - `Engine::forget` names every field of the engine, in a pattern with
//!   no rest: a field added to the engine does not compile until it is
//!   given its place here (one of the groups, or `_` with the others that
//!   stand for none of the three).
//! - After `forget`, no field of a group holds a key of what ended.

use std::collections::{BTreeMap, BTreeSet};

use super::Engine;
use crate::ids::{MountId, NodeId, OpId};
use crate::store::Store;

/// What ended (`Engine::forget`).
pub(super) enum Void<'a> {
    /// This item is gone: its node left the store.
    Item(NodeId),
    /// What Hearth told of these nodes is void: the nodes of a mount whose
    /// past is not the device's any more, the operations of the journal
    /// that act on them, and the mount (`None`: every mount, a new
    /// instance).
    HearthPast {
        /// The nodes of the mount, or every node.
        nodes: &'a BTreeSet<NodeId>,
        /// The operations that act on any of them.
        ops: &'a BTreeSet<OpId>,
        /// The mount, or every mount.
        mount: Option<&'a MountId>,
    },
    /// The disk under the root is another: what the scans noted of the old
    /// one stands for nothing.
    DiskPast,
}

/// A set or a map by key, as `Engine::forget` empties it.
trait Keyed<K> {
    /// Drops one key.
    fn drop_key(&mut self, key: &K);
    /// Drops every key.
    fn drop_all(&mut self);
}

impl<K: Ord, V> Keyed<K> for BTreeMap<K, V> {
    fn drop_key(&mut self, key: &K) {
        self.remove(key);
    }
    fn drop_all(&mut self) {
        self.clear();
    }
}

impl<K: Ord> Keyed<K> for BTreeSet<K> {
    fn drop_key(&mut self, key: &K) {
        self.remove(key);
    }
    fn drop_all(&mut self) {
        self.clear();
    }
}

impl<S: Store> Engine<S> {
    /// Ends everything the engine remembers of what ended (`Void`).
    // One pattern over every field of the engine, by design.
    #[allow(clippy::too_many_lines)]
    pub(super) fn forget(&mut self, what: &Void<'_>) {
        let Engine {
            // The store, the settings, the stage of the run, the counters,
            // the timers, switches: of no item, mount or reading.
            store: _,
            durability: _,
            cfg: _,
            device: _,
            ignore: _,
            stage: _,
            pause: _,
            hello: _,
            ids: _,
            root: _,
            mounts_stale: _,
            remote_retry_at: _,
            remote_attempt: _,
            full_scan_wanted: _,
            only_scans_confirm: _,
            confirming_scan: _,
            next_confirm_scan_ns: _,
            full_scan_took_ns: _,
            operations_turn: _,
            operations_after_ns: _,
            next_unplaced_look_ns: _,
            full_scans_begun: _,
            full_scan_running: _,
            full_scans_done: _,
            // The stored form of `refused`, brought up to date by `commit`.
            refused_stored: _,
            // Places on Hearth, read and emptied by the next step.
            late_shown: _,
            rest_checked: _,
            // Where the next pass begins: any node may be the first.
            plan_from: _,
            plan_was_cut: _,
            nodes_planned: _,
            // Read again from the store after any batch that writes a mount.
            mount_roots: _,
            orphan_temps_pending: _,
            orphan_retry_ns: _,
            orphan_attempt: _,
            // The count of one run and its question: ended by a restore
            // through `void_mass_question`, which knows the pause.
            mass_shown: _,
            // Nodes removed in this run stay counted when they are gone.
            run_removals: _,
            // The run's one answer: ends at rest, or with a mount's past
            // through `void_mass_question`.
            mass_run_let_go: _,
            mass_answered: _,
            next_rescan_ns: _,
            next_problem_retry_ns: _,
            next_slow_retry_ns,
            turns: _,
            next_space_check_ns: _,
            old_copy_retry_ns: _,
            old_copy_look_ns: _,
            old_copies_unflushed: _,
            timeline: _,
            retry_ops_now: _,
            // The outage's end: a switch.
            retry_lost_now: _,
            // Empty between steps (`exec::group`): it stands for nothing
            // that can end while it holds anything.
            group: _,
            // Mounts to read: a mount whose past is void is read anyway.
            wake: _,
            // By mount or owner, about Hearth now.
            acked,
            mount_holds,
            quota_full,
            unexplained,
            // By node, what the scans and the steps noted of the disk.
            scan_queue,
            missing,
            missing_rest,
            parked,
            hash_queue,
            unread,
            refused_reads,
            in_use,
            not_own_in_a_row,
            hash_tries,
            changed_again,
            held_up_outside,
            creations_moved,
            absent_roots,
            ignored,
            ignored_names,
            old_copy_tries,
            // By place on the disk.
            old_places,
            stray_moving,
            // By node, what Hearth answered about it.
            lock_ends,
            mismatches,
            refused,
            refused_in_a_row,
            refused_moves,
            refused_against_held_rights,
            swap_refused,
            split_deletes,
            mass_agreed,
            circle_refused_first,
            // By node, what the last plan of it found.
            blocked_on,
            plan_listed,
            clash_not_decided,
            rest_woken,
            end_woken,
            decided_again,
            // By operation.
            aborts_answered,
            runtime,
            swap_refusal,
            after_abort,
            awaiting_echo,
            settled_ops,
            unanswered,
            lost_ops,
        } = self;
        // Settled afresh, whatever ended.
        *missing_rest = None;
        // The records of the nodes listed against an item go with it: the
        // planner answers alike for a holder that is gone and for none,
        // and each such node is decided again at the next rest.
        if let Void::Item(n) = what {
            blocked_on.retain(|_, holder| *holder != *n);
        }
        let of_the_disk: [&mut dyn Keyed<NodeId>; 16] = [
            scan_queue,
            missing,
            parked,
            hash_queue,
            unread,
            refused_reads,
            in_use,
            not_own_in_a_row,
            hash_tries,
            changed_again,
            held_up_outside,
            creations_moved,
            absent_roots,
            ignored,
            ignored_names,
            old_copy_tries,
        ];
        let of_hearth: [&mut dyn Keyed<NodeId>; 9] = [
            lock_ends,
            mismatches,
            refused,
            refused_in_a_row,
            refused_moves,
            refused_against_held_rights,
            swap_refused,
            split_deletes,
            mass_agreed,
        ];
        let of_the_plan: [&mut dyn Keyed<NodeId>; 6] = [
            blocked_on,
            plan_listed,
            clash_not_decided,
            rest_woken,
            end_woken,
            decided_again,
        ];
        let of_operations: [&mut dyn Keyed<OpId>; 7] = [
            aborts_answered,
            swap_refusal,
            after_abort,
            awaiting_echo,
            settled_ops,
            unanswered,
            lost_ops,
        ];
        match what {
            Void::Item(n) => {
                for set in of_the_disk.into_iter().chain(of_hearth).chain(of_the_plan) {
                    set.drop_key(n);
                }
                circle_refused_first.retain(|(m, _)| m != n);
            }
            Void::HearthPast { nodes, ops, mount } => {
                for set in of_hearth {
                    for n in *nodes {
                        set.drop_key(n);
                    }
                }
                for set in of_operations {
                    for op in *ops {
                        set.drop_key(op);
                    }
                }
                circle_refused_first.retain(|(m, _)| !nodes.contains(m));
                // Read again from the listings that are left.
                *next_slow_retry_ns = next_slow_retry_ns.map(|_| i64::MIN);
                if let Some(m) = mount {
                    // A 404 naming an entry of the mount needs no
                    // explanation any more, and the cursor last told of it
                    // is of its past.
                    unexplained.retain(|u| !u.names_mount(m));
                    acked.remove(*m);
                } else {
                    // Another instance: nothing told by the old one stands.
                    unexplained.clear();
                    acked.clear();
                    mount_holds.clear();
                    quota_full.clear();
                }
            }
            Void::DiskPast => {
                for set in of_the_disk {
                    set.drop_all();
                }
                old_places.clear();
                stray_moving.clear();
                // What a transfer read of the old disk.
                runtime.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Void;
    use crate::engine::{Engine, RefusedChange};
    use crate::ids::{MountId, NodeId, OpId};
    use crate::memstore::MemStore;
    use crate::names::VolumeRules;
    use crate::testkit::World;
    use crate::tree::{OpKind, ProblemKind};
    use std::collections::BTreeSet;

    /// An engine whose every set by node holds nodes 7 and 8, and whose
    /// every set by operation holds operations 3 and 4.
    fn filled() -> Engine<MemStore> {
        let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::LINUX))
            .expect("valid settings");
        let change = RefusedChange {
            kind: OpKind::MoveRemote,
            target_parent: None,
            target_name: None,
            words: None,
        };
        for n in [NodeId(7), NodeId(8)] {
            e.scan_queue.insert(n, false);
            e.hash_queue.insert(n);
            e.unread.insert(n, false);
            e.parked.insert(n);
            e.refused_reads.insert(n);
            e.in_use.insert(n, 1);
            e.not_own_in_a_row.insert(n, 1);
            e.hash_tries.insert(n, 1);
            e.changed_again.insert(n, 1);
            e.held_up_outside.insert(n);
            e.creations_moved.insert(n);
            e.absent_roots.insert(n);
            e.ignored.insert(n, 1);
            e.ignored_names.insert(n, std::collections::BTreeMap::new());
            e.lock_ends.insert(n, 1);
            e.refused_in_a_row
                .insert(n, super::super::exec::InARow::default());
            e.refused_moves.insert(n, change.clone());
            e.refused_against_held_rights.insert(n, change.clone());
            e.swap_refused.insert(n);
            e.split_deletes.insert(n);
            e.mass_agreed.insert(n, OpKind::DeleteLocal);
            e.circle_refused_first.push((n, change.clone()));
            e.plan_listed.insert(n);
            e.clash_not_decided.insert(n);
            e.rest_woken.insert(n);
            e.end_woken.insert(n);
            e.decided_again.insert(n);
        }
        e.blocked_on.insert(NodeId(7), NodeId(8));
        e.blocked_on.insert(NodeId(8), NodeId(7));
        for op in [OpId(3), OpId(4)] {
            e.lost_ops.insert(op);
            e.aborts_answered.insert(op);
            e.awaiting_echo.insert(op, 1);
            e.settled_ops.insert(op);
            e.after_abort
                .insert(op, (crate::tree::ProblemKind::Refused, "why".into()));
        }
        e.quota_full.insert("ada".into());
        e
    }

    /// Whether any set by node still holds `n`.
    fn remembers(e: &Engine<MemStore>, n: NodeId) -> Vec<&'static str> {
        let mut held = Vec::new();
        let mut note = |is: bool, name: &'static str| {
            if is {
                held.push(name);
            }
        };
        note(e.scan_queue.contains_key(&n), "scan_queue");
        note(e.hash_queue.contains(&n), "hash_queue");
        note(e.unread.contains_key(&n), "unread");
        note(e.parked.contains(&n), "parked");
        note(e.refused_reads.contains(&n), "refused_reads");
        note(e.in_use.contains_key(&n), "in_use");
        note(e.not_own_in_a_row.contains_key(&n), "not_own_in_a_row");
        note(e.hash_tries.contains_key(&n), "hash_tries");
        note(e.changed_again.contains_key(&n), "changed_again");
        note(e.held_up_outside.contains(&n), "held_up_outside");
        note(e.creations_moved.contains(&n), "creations_moved");
        note(e.absent_roots.contains(&n), "absent_roots");
        note(e.ignored.contains_key(&n), "ignored");
        note(e.ignored_names.contains_key(&n), "ignored_names");
        note(e.lock_ends.contains_key(&n), "lock_ends");
        note(e.refused_in_a_row.contains_key(&n), "refused_in_a_row");
        note(e.refused_moves.contains_key(&n), "refused_moves");
        note(
            e.refused_against_held_rights.contains_key(&n),
            "refused_against_held_rights",
        );
        note(e.swap_refused.contains(&n), "swap_refused");
        note(e.split_deletes.contains(&n), "split_deletes");
        note(e.mass_agreed.contains_key(&n), "mass_agreed");
        note(
            e.circle_refused_first.iter().any(|(m, _)| *m == n),
            "circle_refused_first",
        );
        note(e.plan_listed.contains(&n), "plan_listed");
        note(e.clash_not_decided.contains(&n), "clash_not_decided");
        note(e.rest_woken.contains(&n), "rest_woken");
        note(e.end_woken.contains(&n), "end_woken");
        note(e.decided_again.contains(&n), "decided_again");
        note(
            e.blocked_on.contains_key(&n) || e.blocked_on.values().any(|h| *h == n),
            "blocked_on",
        );
        held
    }

    /// An item that is gone is in no set, as a key or as a holder; another
    /// item stays in every one.
    #[test]
    fn an_item_that_is_gone_is_remembered_nowhere() {
        let mut e = filled();
        e.forget(&Void::Item(NodeId(7)));
        assert_eq!(remembers(&e, NodeId(7)), Vec::<&str>::new());
        // Node 8 was listed against node 7, which is gone.
        let mut kept = remembers(&e, NodeId(8));
        kept.sort_unstable();
        assert_eq!(kept.len(), 27, "{kept:?}");
        assert!(!kept.contains(&"blocked_on"));
    }

    /// Those of a turn that were not refused again keep their old listing;
    /// the next turn is the others' all the same. One listed later than now
    /// (the clock was set back) goes first.
    #[test]
    fn a_turn_remembers_whom_it_tried() {
        let mut e = filled();
        let period = e.retry_period(ProblemKind::Locked);
        let now = 10 * period;
        let mut due: Vec<(i64, NodeId)> = (0..30).map(|i| (0, NodeId(100 + i))).collect();
        let ids = |r: std::ops::Range<u64>| r.map(|i| NodeId(100 + i)).collect::<Vec<_>>();
        let (first, more) = e.whose_turn(ProblemKind::Locked, due.clone(), now);
        assert_eq!(first, ids(0..20));
        assert_eq!(more, Some(now + period));
        due.push((now * 9, NodeId(200)));
        let (second, _) = e.whose_turn(ProblemKind::Locked, due, now + period);
        assert_eq!(second[0], NodeId(200));
        assert_eq!(second[1..11], ids(20..30));
        assert_eq!(second[11..], ids(0..9));
    }

    /// A mount whose past is void: what Hearth answered about its nodes
    /// and operations is gone; what the scans noted of the disk stays, and
    /// so does everything about a node of another mount.
    #[test]
    fn a_mounts_void_past_takes_what_hearth_answered_and_nothing_else() {
        let mut e = filled();
        let nodes: BTreeSet<NodeId> = [NodeId(7)].into();
        let ops: BTreeSet<OpId> = [OpId(3)].into();
        let mount = MountId("team:1".into());
        e.next_slow_retry_ns = Some(5);
        e.forget(&Void::HearthPast {
            nodes: &nodes,
            ops: &ops,
            mount: Some(&mount),
        });
        assert_eq!(
            e.next_slow_retry_ns,
            Some(i64::MIN),
            "the next retry is read from the listings left"
        );
        let mut kept = remembers(&e, NodeId(7));
        kept.sort_unstable();
        assert_eq!(
            kept,
            vec![
                "absent_roots",
                "blocked_on",
                "changed_again",
                "clash_not_decided",
                "creations_moved",
                "decided_again",
                "end_woken",
                "hash_queue",
                "hash_tries",
                "held_up_outside",
                "ignored",
                "ignored_names",
                "in_use",
                "not_own_in_a_row",
                "parked",
                "plan_listed",
                "refused_reads",
                "rest_woken",
                "scan_queue",
                "unread",
            ]
        );
        assert_eq!(remembers(&e, NodeId(8)).len(), 28);
        assert!(!e.aborts_answered.contains(&OpId(3)));
        assert!(!e.awaiting_echo.contains_key(&OpId(3)));
        assert!(!e.settled_ops.contains(&OpId(3)));
        assert!(!e.after_abort.contains_key(&OpId(3)));
        assert!(!e.lost_ops.contains(&OpId(3)));
        assert!(e.aborts_answered.contains(&OpId(4)));
        assert!(e.lost_ops.contains(&OpId(4)));
        assert!(e.quota_full.contains("ada"), "another mount's owner");
        // Every mount (a new instance): the owners' quotas too.
        e.forget(&Void::HearthPast {
            nodes: &nodes,
            ops: &ops,
            mount: None,
        });
        assert!(e.quota_full.is_empty());
    }

    /// Another disk under the root: nothing the scans noted of the old one
    /// stays; what Hearth answered does.
    #[test]
    fn another_disk_takes_what_the_scans_noted() {
        let mut e = filled();
        e.forget(&Void::DiskPast);
        let mut kept = remembers(&e, NodeId(7));
        kept.sort_unstable();
        assert_eq!(
            kept,
            vec![
                "blocked_on",
                "circle_refused_first",
                "clash_not_decided",
                "decided_again",
                "end_woken",
                "lock_ends",
                "mass_agreed",
                "plan_listed",
                "refused_against_held_rights",
                "refused_in_a_row",
                "refused_moves",
                "rest_woken",
                "split_deletes",
                "swap_refused",
            ]
        );
    }

    /// Phase 2's bulk runs: the operations that failed for want of an
    /// answer while the line was cut go at once when Hearth answers again
    /// (each had backed off on its own, up to minutes after a few cuts);
    /// one Hearth answered "later" keeps its time, and so does a request
    /// that alone keeps failing while Hearth answers the rest.
    #[test]
    fn hearth_answering_again_tries_at_once_what_waited_for_an_answer() {
        use crate::engine::{Event, StepOutcome};
        use crate::env::Clock;
        use crate::names::LocalPath;
        use crate::store::Store;
        use crate::testkit::remote::Fault;
        use crate::testkit::{Settled, run_to_idle};
        let mut w = World::new(9330, VolumeRules::LINUX);
        let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::LINUX))
            .expect("valid settings");
        assert!(matches!(
            run_to_idle(&mut e, &mut w, 10_000),
            Ok(Settled::Idle { .. })
        ));
        for i in 0..6 {
            w.fs.write(&[&format!("f{i}.txt")], format!("file {i}").as_bytes());
        }
        e.notify(Event::FolderChanged(LocalPath::root()));
        // The uploads are planned (the plan waits for Hearth's feed, so a
        // line cut before it plans nothing)...
        let mut steps = 0;
        while e.store().ops().expect("ok").is_empty() {
            let _ = e.step(&mut w.env()).expect("ok");
            steps += 1;
            assert!(steps < 10_000);
        }
        // ...then the line is cut for a few requests: the uploads' and a
        // couple of the engine's own reads. The uploads then wait for a
        // read of the feed that settles them (8.5), and each try of that
        // raises their backoff, while the reads' own backoff stays short.
        for _ in 0..8 {
            w.remote.faults.push_back(Fault::LostBefore);
        }
        while !w.remote.faults.is_empty() {
            let out = e.step(&mut w.env()).expect("ok");
            if let StepOutcome::Idle { wake_at } = out {
                let _ = e.wait_remote(&mut w.env(), 0);
                if let Some(t) = wake_at
                    && t > w.clock.now_ns()
                {
                    w.clock.set(t);
                }
            }
            steps += 1;
            assert!(steps < 10_000);
        }
        assert!(
            !e.lost_ops.is_empty(),
            "uploads failed for want of an answer"
        );
        let latest = e
            .store()
            .ops()
            .expect("ok")
            .iter()
            .filter_map(|o| o.next_try_ns)
            .max()
            .expect("operations wait");
        // Hearth answers again: the engine's next read goes through, and
        // every upload goes with it, before the operations' own times.
        let mut steps = 0;
        while w.remote.files().len() < 6 {
            let out = e.step(&mut w.env()).expect("ok");
            if let StepOutcome::Idle { wake_at } = out {
                let _ = e.wait_remote(&mut w.env(), 0);
                if let Some(t) = wake_at
                    && t > w.clock.now_ns()
                {
                    w.clock.set(t);
                }
            }
            steps += 1;
            assert!(steps < 10_000);
        }
        assert!(
            w.clock.now_ns() < latest,
            "all up before the latest operation's own time: {} >= {latest}",
            w.clock.now_ns()
        );
        assert!(matches!(
            run_to_idle(&mut e, &mut w, 10_000),
            Ok(Settled::Idle { .. })
        ));
    }
}
