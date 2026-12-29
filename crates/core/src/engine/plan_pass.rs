//! A planning pass over the dirty nodes and the guards around it (the root
//! marker before deletions, the mass-change pause): docs/sync.md 3.5,
//! 3.11.
//!
//! What this module keeps true:
//!
//! - Before a pass journals a removal, the files the whole plan would
//!   remove are counted, with those the passes before it journalled since
//!   the engine last rested or was answered (`Engine::run_removals`);
//!   more than `Config::mass_change_count` that the person has not let go
//!   on pause the engine with nothing of the pass written
//!   (`mass_removal`; Nextcloud's rule, docs/decisions.md). Nothing of
//!   the count is stored, and a pass cut at the operations budget plans
//!   the rest of the dirty nodes for it.
//! - An answer lets exactly the removals its question showed go on, each
//!   once (`Engine::mass_agreed`): it ends when the removal is done, when
//!   the plan decides otherwise for the item, when the engine rests, and
//!   with the mount's past (`Engine::void_mass_question`). "Go on" also
//!   carries the rest of the run: no second question until the engine
//!   rests (`Engine::mass_run_let_go`; one question a run, as Nextcloud's
//!   client asks).
//! - No operation that removes or replaces anything on either side, or
//!   moves anything on Hearth, is journalled unless the root marker and
//!   the volume were found to be the ones set up in the same pass (I6).
//! - A pass that a guard stops writes nothing: the listings it decided go
//!   into its batch only once it is sure to be written
//!   (`write_listings`). Whether an item is listed is read from the
//!   store, never kept beside it.
//! - The engine rests only after every waiting item and every listed
//!   item was decided again and none came out otherwise than the store
//!   records it (`decided_otherwise_at_rest`): a wait or a listing that
//!   outlived its reason is found there, whatever changed it, so no wake
//!   of another item has to be placed where that change is made. The
//!   check runs whenever nothing can run now: nothing to plan, nothing
//!   missing, and no operation of the journal due (one that waits for its
//!   retry, a mount held back for days, or for an item held as missing,
//!   does not hold the check back: the review of the simplification,
//!   finding 2; E134).
//! - A decision that only records something ends its pass, and the next
//!   one looks from that node on (`Engine::plan_from`) for the next such
//!   decision alone (`next_record`); with none left, the ordinary pass
//!   from the first node follows in the same step. Begun there each time,
//!   a pile of records behind a pile of operations was planned once for
//!   each pair of them (E136). The nodes planned before a node can change
//!   its answer (names taken, nodes marked busy), but only as another
//!   order of the nodes would, and nothing rests on it.
//! - The rest check wakes an item at most once until the engine rests or
//!   does other work than planning (`rest_woken`): should the check and the pass ever disagree about an
//!   item, the pass's answer stands and the engine still comes to rest
//!   (the same review, note 4), instead of waking it for ever.

use std::cell::Cell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use super::{Engine, EngineResult, PauseReason};
use crate::env::Env;
use crate::ids::{Kind, MountId, NodeId};
use crate::observe::{MassChangeItem, MassChangeView, Side};
use crate::plan::{Decision, PlannedOp, Planner};
use crate::store::{Store, Write};
use crate::tree::{NodeRecord, OpKind, OpRow, OpState, ProblemKind, Subject};
use crate::view;

/// What a planning pass decided of the listings, held until the pass is
/// sure to be written (`Engine::write_listings`).
struct PassListings {
    /// Nodes whose listing ended.
    cleared: Vec<NodeId>,
    /// Files with no hash, for the hash queue unless listed.
    unhashed: Vec<NodeId>,
    /// Listings that begin or are written again.
    problems: Vec<(NodeId, ProblemKind, String)>,
}

/// Whether an operation may only run while the sync root is the one set
/// up (3.11, I6): what removes or replaces something on either side, and
/// a move on Hearth, which a tree that vanished from under the scan could
/// cause as well as a person; and what puts a new item on the disk (a
/// download, a folder made). An item made in a root that replaced the real
/// one is recorded as synced there, and when the real root returns without
/// it, that record reads as the person's delete and goes to Hearth (E68:
/// a folder another device made while this root was replaced was deleted
/// on Hearth).
pub(super) fn needs_root_check(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::DeleteLocal
            | OpKind::RemoveLocalFolder
            | OpKind::Download
            | OpKind::MkdirLocal
            | OpKind::DeleteRemote
            | OpKind::DeleteRemoteFolder
            | OpKind::MoveRemote
            | OpKind::SwapRemote
    )
}

/// The side an operation of this kind removes something on, for the
/// mass-removal question; `None` for a kind that removes nothing. A
/// folder taken off the device is among them so that "keep" finds it; it
/// holds no file by then and adds nothing to the count.
fn removal_side(kind: OpKind) -> Option<Side> {
    match kind {
        OpKind::DeleteLocal | OpKind::RemoveLocalFolder => Some(Side::Local),
        OpKind::DeleteRemote | OpKind::DeleteRemoteFolder => Some(Side::Remote),
        _ => None,
    }
}

/// Whether Hearth still holds the entry of a file that leaves the device:
/// the person's own choice (a folder no longer synced), never counted.
fn stays_on_hearth(rec: &NodeRecord) -> bool {
    rec.remote.as_ref().is_some_and(|r| r.departed.is_none())
}

/// A mass-removal question as `mass_removal` asks it: what the person is
/// shown, and what the engine keeps of it until the answer.
type Asked = (MassChangeView, MassQuestion);

/// How many example paths a mass-removal question names for the person.
const MASS_EXAMPLES: usize = 10;

/// A mass-removal question standing: its token and every removal the plan
/// held when it was asked, each node with the kind of its operation. "Go
/// on" lets exactly these go on (`Engine::mass_agreed`); "keep" drops
/// their bases (`Engine::keep_what_would_be_removed`).
#[derive(Clone, Debug)]
pub(super) struct MassQuestion {
    /// The token of the question (`MassChangeView::token`).
    pub(super) token: u64,
    /// The removals it showed.
    pub(super) removals: BTreeMap<NodeId, OpKind>,
}

/// Whether an operation's creation on Hearth may have been made without
/// this device hearing the answer: a one-request upload tried before (a
/// stop or a lost answer, `start_recover` marks it), or a session whose
/// finish was sent, one being aborted included: its finish may have made
/// the file before the abort came (E74). Until it is settled, an entry of
/// that name that the feed brings may be the device's own.
fn creation_possibly_sent(o: &OpRow) -> Option<crate::ids::Kind> {
    let tried = (o.state == OpState::Planned && o.attempt > 0) || o.state == OpState::Finishing;
    match o.kind {
        OpKind::UploadNew if tried || o.state == OpState::Aborting => Some(crate::ids::Kind::File),
        OpKind::MkdirRemote if tried => Some(crate::ids::Kind::Folder),
        _ => None,
    }
}

/// How many dirty nodes are read from the store at a time.
const DIRTY_PAGE: usize = 1024;

impl<S: Store> Engine<S> {
    /// Nodes (each with the creating node) that hold only Hearth's picture
    /// of an item at the place a
    /// creation of this device's may already have made (contract 8.5):
    /// the device's own echo, not somebody else's new file. They are not
    /// planned (no download) until the creation's operation has settled
    /// what Hearth holds (`settle_own_upload` pairs the entry with the
    /// device's node, or finds none and lets go). Without this, a file
    /// the person removed after the request went out came back from
    /// Hearth as a new file.
    fn possible_own_echoes(&self, ops: &[OpRow]) -> EngineResult<BTreeMap<NodeId, NodeId>> {
        let mut out = BTreeMap::new();
        for o in ops {
            let Some(kind) = creation_possibly_sent(o) else {
                continue;
            };
            let (Some(parent), Some(name)) = (o.target_parent, &o.target_name) else {
                continue;
            };
            let Some(pid) = self
                .store
                .node(parent)?
                .and_then(|r| r.remote)
                .map(|r| r.id)
            else {
                continue;
            };
            let name = crate::names::to_nfc(name);
            for c in self.store.remote_children(&pid)? {
                let Some(rec) = self.store.node(c)? else {
                    continue;
                };
                if let Some(r) = &rec.remote
                    && r.kind == kind
                    && r.name == name
                    && rec.local.is_none()
                    && rec.synced.is_none()
                {
                    out.insert(c, o.node);
                }
            }
        }
        Ok(out)
    }

    /// One planning pass. True when it changed anything (or paused).
    // One pass with the guards around it (3.11), in the order they must run.
    #[allow(clippy::too_many_lines)]
    // `planner` and `planned_at` are the pass's own words.
    #[allow(clippy::similar_names)]
    pub(super) fn plan_pass(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        // The budget from a count: a full journal (the first sync, most of
        // the time) ends the pass before anything is read of it.
        let budget = self
            .cfg
            .max_ops_in_flight
            .saturating_sub(self.store.op_count()?);
        if budget == 0 {
            return Ok(false);
        }
        let Some(root) = self.root else {
            return Ok(false);
        };
        self.settle_lost_database_mounts()?;
        let ops = self.store.ops()?;
        let in_flight = self.nodes_in_flight(&ops)?;
        // The same, kept for the rest check (the planner takes `in_flight`).
        let in_flight_now = in_flight.clone();
        let echoes = self.possible_own_echoes(&ops)?;
        // The names on disk that operations in flight are about to take.
        let mut claimed = BTreeMap::new();
        for o in &ops {
            if matches!(
                o.kind,
                OpKind::Download | OpKind::MkdirLocal | OpKind::MoveLocal
            ) && let (Some(p), Some(name)) = (o.target_parent, &o.target_name)
            {
                claimed.insert(
                    (p, crate::names::key_of_str(name, &self.cfg.volume)),
                    o.node,
                );
            }
        }
        let listed: BTreeMap<NodeId, ProblemKind> = self
            .store
            .problems()?
            .into_iter()
            .filter_map(|p| match p.subject {
                Subject::Node(n) => Some((n, p.kind)),
                Subject::Path(_) => None,
            })
            .collect();
        let mounts: BTreeMap<MountId, _> = self
            .store
            .mounts()?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        let unselected: BTreeSet<NodeId> = self.store.unselected()?.into_iter().collect();
        let name_max = self.hello.as_ref().map_or(250, |h| h.limits.name_bytes_max);
        let next_node = Cell::new(self.ids.node);
        let unconfirmed: BTreeSet<NodeId> = self.missing.keys().copied().collect();
        // The time in a transient name on Hearth (R53), in local time.
        let planned_at = env.clock.now_ns();
        let planned_local_s =
            planned_at.div_euclid(1_000_000_000) + i64::from(env.clock.utc_offset_s(planned_at));
        let mut planned: Vec<(NodeId, PlannedOp)> = Vec::new();
        // The removals past the operations budget, planned for the
        // mass-removal count only (never journalled by this pass).
        let mut ahead: Vec<(NodeId, PlannedOp)> = Vec::new();
        let mut cut = false;
        let mut writes = Vec::new();
        let mut record: Option<Vec<Write>> = None;
        // The listed nodes this pass decides: said only once the pass is
        // written, for a decision that is dropped decided nothing.
        let mut decided: Vec<NodeId> = Vec::new();
        let mut problems: Vec<(NodeId, ProblemKind, String)> = Vec::new();
        let mut cleared: Vec<NodeId> = Vec::new();
        let mut unhashed: Vec<NodeId> = Vec::new();
        self.end_moves_refused_for_a_place_left()?;
        let refused_moves: BTreeSet<NodeId> = self.refused_moves.keys().copied().collect();
        // The engine would rest: nothing to plan, nothing in the journal,
        // no item missing whose removal is not yet confirmed (the scanner
        // finds it or confirms it gone, and that wakes what waits for it).
        // One held for a folder that cannot be read waits for that folder,
        // perhaps for good: the rest is decided without it.
        let nothing_missing = self.missing.is_empty() || self.missing_is_held();
        let nothing_to_plan = nothing_missing && self.store.dirty(None, 1)?.is_empty();
        let at_rest = ops.is_empty() && nothing_to_plan;
        // Nothing can run now: the journal holds only operations that wait
        // for their retry or for an item that is held. The rest check runs
        // then too (finding 2; E134).
        let due_at = self.timeline.now(env.clock);
        let quiet = nothing_to_plan && self.none_can_run(&ops, due_at)?;
        // The pass before ended with a record: this one goes on from there.
        let from = self.plan_from.take().filter(|_| !nothing_to_plan);
        let mut rest_wakes: Vec<NodeId> = Vec::new();
        let mut only_unreadable = BTreeSet::new();
        for n in self.unread.keys() {
            if self.stays_unreadable(*n)? {
                only_unreadable.insert(*n);
            }
        }
        {
            let mut planner = Planner::new(
                &self.store,
                &self.cfg,
                &mounts,
                &unselected,
                &self.absent_roots,
                &unconfirmed,
                &self.ignore,
                &self.ignored_names,
                in_flight,
                &self.split_deletes,
                name_max,
                &listed,
                &refused_moves,
                root,
                &next_node,
                claimed,
                planned_local_s,
            )
            .with_aside_first(self.swap_refused.clone())
            .with_refused_words(
                self.refused_moves
                    .iter()
                    .filter_map(|(n, c)| c.words.clone().map(|w| (*n, w)))
                    .collect(),
            );
            planner.listed_against.clone_from(&self.blocked_on);
            planner.decided_again.clone_from(&self.decided_again);
            planner.own_echoes.clone_from(&echoes);
            planner.only_unreadable = only_unreadable;
            planner
                .clash_not_decided
                .clone_from(&self.clash_not_decided);
            if quiet && !self.rest_checked {
                // An item an operation of the journal acts on is that
                // operation's until it ends (its outcome decides it again):
                // asked here, the planner answers "busy", which is no
                // answer about its wait or its listing (a download waiting
                // for its retry lost its listing so: seed 21045's scene).
                let waiting: Vec<NodeId> = self
                    .store
                    .waiting(usize::MAX)?
                    .into_iter()
                    .filter(|n| !in_flight_now.contains(n))
                    .collect();
                let listed_now: BTreeMap<NodeId, ProblemKind> = listed
                    .iter()
                    .filter(|(n, _)| !in_flight_now.contains(n))
                    .map(|(n, k)| (*n, *k))
                    .collect();
                rest_wakes = Self::decided_otherwise_at_rest(
                    &self.store,
                    &planner,
                    &waiting,
                    &listed_now,
                    &self.plan_listed,
                    &mounts,
                )?;
                // Once each until the engine rests (note 4).
                rest_wakes.retain(|n| self.rest_woken.insert(*n));
            }
            if let Some(from) = from
                && let Some((n, w)) =
                    Self::next_record(&self.store, &planner, from, &echoes, budget)?
            {
                record = Some(w);
                self.plan_from = Some(n);
            }
            let mut after = None;
            'pages: while from.is_none() {
                let page = self.store.dirty(after, DIRTY_PAGE)?;
                let Some(last) = page.last().copied() else {
                    break;
                };
                after = Some(last);
                for n in page {
                    if let Some(creator) = echoes.get(&n) {
                        // Possibly the device's own echo: it waits for the
                        // creation's operation, whose end makes the
                        // creating node dirty and so wakes it.
                        writes.push(Write::Wait(n, *creator));
                        continue;
                    }
                    let decision = planner.plan(n)?;
                    if self.missing.contains_key(&n) {
                        // Something about it changed on Hearth, perhaps
                        // what its hold is to say (`scan::list_held`).
                        self.missing_rest = None;
                    }
                    // An answer to the mass-removal question speaks for the
                    // removal it showed: decided otherwise (not merely
                    // waiting), the item's later removal is a new one.
                    if let Some(kind) = self.mass_agreed.get(&n) {
                        let same = match &decision {
                            Decision::Op(op) => op.kind == *kind,
                            Decision::Wait(_) | Decision::NotReady => true,
                            _ => false,
                        };
                        if !same {
                            self.mass_agreed.remove(&n);
                        }
                    }
                    // A refusal noted against the rights held speaks for
                    // that change only: planned clean, or for another
                    // step, the change is gone (withdrawn by the person,
                    // or overtaken), and so is its note.
                    if let Some(change) = self.refused_against_held_rights.get(&n) {
                        let same = match &decision {
                            Decision::Op(op) => change.is(n, op),
                            Decision::Clean => false,
                            _ => true,
                        };
                        if !same {
                            self.refused_against_held_rights.remove(&n);
                        }
                    }
                    // Decided afresh: what an earlier pass recorded of
                    // this node being listed against a holder ends here,
                    // and is recorded again after the pass if it still
                    // is (`take_blockers`). Kept, a node later listed
                    // `name_clash` for a reason of its own would still
                    // read as listed for its old holder alone
                    // (`Planner::cannot_sync`). No scene tells the
                    // difference: it needs that later listing to come
                    // by another route than a holder's.
                    self.blocked_on.remove(&n);
                    if listed.contains_key(&n) {
                        decided.push(n);
                    }
                    self.clash_not_decided.remove(&n);
                    // R10, R42: a name this device cannot hold, or that
                    // another item here holds, is listed while everything
                    // else about the item syncs.
                    let note = planner.take_note(n);
                    if let Some((kind, why)) = &note
                        && !matches!(decision, Decision::Problem(..))
                    {
                        problems.push((n, *kind, why.clone()));
                    }
                    match decision {
                        Decision::Clean => {
                            self.changed_again.remove(&n);
                            writes.push(Write::ClearDirty(n));
                            if note.is_none() {
                                if self.stays_unreadable(n)? {
                                    self.plan_listed.remove(&n);
                                } else {
                                    cleared.push(n);
                                }
                            }
                        }
                        // Not decidable yet: a content is not known. Its
                        // listing, if any, stays (a file the system
                        // refused to read is not settled clean, E22); a
                        // file of the device with no hash, not listed,
                        // has its read queued, so the hash that ends the
                        // wait is sure to come.
                        Decision::NotReady => {
                            writes.push(Write::ClearDirty(n));
                            unhashed.push(n);
                        }
                        Decision::Wait(on) => {
                            writes.push(Write::Wait(n, on.unwrap_or(crate::store::WAIT_ANY)));
                            if Self::wait_ends_listing(
                                &self.store,
                                &planner,
                                n,
                                on,
                                note.is_some(),
                                &listed,
                                &mounts,
                            )? {
                                cleared.push(n);
                            }
                        }
                        Decision::Record(w) => {
                            // A change of the store alone: applied before
                            // anything else is decided, so no later
                            // decision of this pass rests on the old rows.
                            record = Some(w);
                            self.plan_from = Some(n);
                            break 'pages;
                        }
                        Decision::Problem(k, why) => {
                            writes.push(Write::ClearDirty(n));
                            problems.push((n, k, why));
                        }
                        Decision::Op(op) => {
                            planner.mark_busy(n);
                            for m in &op.swap {
                                planner.mark_busy(m.node);
                            }
                            planned.push((n, op));
                            if planned.len() >= budget {
                                cut = true;
                                break 'pages;
                            }
                        }
                    }
                }
            }
            // The question comes before the plan's first removal: a pass
            // cut at the budget whose plan removes something the person
            // has not let go on plans every other dirty node too, for the
            // count alone (never journalled by this pass; they stay dirty
            // for the passes that journal them). Not once the person let
            // the run go on: nothing more is asked in it.
            // A file of a folder the person stopped syncing is never counted
            // (`stays_on_hearth`) and asks for no look at the rest.
            let mut asks = false;
            if cut && !self.mass_run_let_go {
                for (n, op) in &planned {
                    asks = removal_side(op.kind).is_some()
                        && self.mass_agreed.get(n) != Some(&op.kind)
                        && !(op.kind == OpKind::DeleteLocal
                            && self
                                .store
                                .node(*n)?
                                .is_some_and(|rec| stays_on_hearth(&rec)));
                    if asks {
                        break;
                    }
                }
            }
            if asks {
                let busy: BTreeSet<NodeId> = planned
                    .iter()
                    .flat_map(|(n, op)| std::iter::once(*n).chain(op.swap.iter().map(|m| m.node)))
                    .collect();
                let mut after = None;
                loop {
                    let page = self.store.dirty(after, DIRTY_PAGE)?;
                    let Some(last) = page.last().copied() else {
                        break;
                    };
                    after = Some(last);
                    for n in page {
                        if busy.contains(&n) || echoes.contains_key(&n) {
                            continue;
                        }
                        let decision = planner.plan(n)?;
                        let _ = planner.take_note(n);
                        if let Decision::Op(op) = decision
                            && removal_side(op.kind).is_some()
                        {
                            ahead.push((n, op));
                        }
                    }
                }
            }
            self.nodes_planned += planner.asked.get();
            if from.is_none() {
                self.blocked_on.extend(planner.take_blockers());
            }
        }
        if from.is_some() && record.is_none() {
            // No record is left from there on: the ordinary pass, in this
            // same step (`plan_from` is taken, so it is one).
            return self.plan_pass(env);
        }
        self.plan_was_cut = cut;
        if quiet {
            // Nothing was planned (nothing is dirty). Items decided
            // otherwise than the store records them are planned by the
            // next pass; with none, the engine rests (or, with operations
            // waiting for their retry, waits for them).
            if !rest_wakes.is_empty() {
                self.commit(rest_wakes.into_iter().map(Write::MarkDirty).collect())?;
                return Ok(true);
            }
            self.rest_checked = true;
            self.rest_woken.clear();
            self.end_woken.clear();
            self.decided_again.clear();
        }
        if at_rest {
            // At rest the run's count of removals ends, and an answer to
            // the mass-removal question has let go what it showed and
            // speaks for nothing later.
            self.mass_agreed.clear();
            self.run_removals.clear();
            self.mass_run_let_go = false;
            let now = self.timeline.now(env.clock);
            return self.list_stuck(env, now);
        }
        if next_node.get() != self.ids.node {
            self.ids.node = next_node.get();
            self.ids.changed = true;
        }
        let now = self.timeline.now(env.clock);
        let listings = PassListings {
            cleared,
            unhashed,
            problems,
        };
        if let Some(r) = record {
            self.write_listings(listings, &mut writes, now)?;
            // The decisions made before it stand, and the record comes
            // after them in the batch: what it changes is newer than they
            // are. A node decided clean earlier in this pass that the
            // record then changes (a split moves it into a new folder)
            // must stay dirty; with the record first, its `ClearDirty`
            // undid the record's `MarkDirty`, and the node was never
            // planned again (its old folder waited for it for ever).
            let mut b = writes;
            b.extend(r);
            // The operations planned before it are dropped, and what it
            // changes may end any listing: all are to be decided again.
            self.decided_again.clear();
            self.commit(b)?;
            return Ok(true);
        }
        // The root guard before anything is removed or replaced on either
        // side, or moved on Hearth (3.11, I6): an emptied or unmounted root
        // looks to the scan like everything deleted or moved away, and the
        // plan made from it must never be sent. The executor checks again
        // before each such request (`run_op`).
        if planned.iter().any(|(_, op)| needs_root_check(op.kind)) && !self.root_is_ours(env)? {
            return Ok(true);
        }
        // Counted over the whole plan for the question; of the files
        // counted, those this pass journals join the run's count.
        let (_, question) = self.mass_removal(planned.iter().chain(ahead.iter()), &mounts)?;
        let journalled_removals = self.mass_removal(planned.iter(), &mounts)?.0;
        if let Some((view, question)) = question {
            // Nothing of this pass is written: the pass after the person's
            // answer plans the same again.
            self.mass_shown = Some(question);
            self.pause = Some(PauseReason::MassChange(view));
            return Ok(true);
        }
        // Past the guards, the pass is written: its listings with it.
        self.write_listings(listings, &mut writes, now)?;
        self.decided_again.extend(decided);
        let progressed = !writes.is_empty() || !planned.is_empty();
        for (n, op) in planned {
            let id = self.alloc_op();
            if let Some((k, why)) = &op.problem {
                writes.push(self.problem_write(Subject::Node(n), *k, why.clone(), now)?);
            }
            // A circle carried through on Hearth is journalled on the member
            // that steps aside first, with every member (R53 point 3); each
            // is no longer dirty while it is in the journal.
            let node = op.swap.first().map_or(n, |m| m.node);
            writes.push(Write::PutOp(OpRow {
                id,
                kind: op.kind,
                node,
                state: OpState::Planned,
                attempt: 0,
                next_try_ns: None,
                condition: op.condition,
                target_parent: op.target_parent,
                target_name: op.target_name,
                expect_hash: op.expect_hash,
                created_ns: now,
            }));
            for mut m in op.swap {
                m.op = id;
                writes.push(Write::ClearDirty(m.node));
                writes.push(Write::PutSwapMember(m));
            }
            writes.push(Write::ClearDirty(n));
        }
        let changed = !writes.is_empty();
        self.commit(writes)?;
        self.run_removals.extend(journalled_removals);
        Ok(progressed || changed)
    }

    /// The next decision from `from` on that only records something, for
    /// the pass after one that ended with such a decision. Every other
    /// decision is left to the ordinary pass, and nothing is noted of it:
    /// its node stays dirty. Ends, as that pass does, at the budget.
    fn next_record(
        store: &S,
        planner: &Planner<'_>,
        from: NodeId,
        echoes: &BTreeMap<NodeId, NodeId>,
        budget: usize,
    ) -> EngineResult<Option<(NodeId, Vec<Write>)>> {
        let mut after = from.0.checked_sub(1).map(NodeId);
        let mut operations = 0;
        loop {
            let page = store.dirty(after, DIRTY_PAGE)?;
            let Some(last) = page.last().copied() else {
                return Ok(None);
            };
            after = Some(last);
            for n in page {
                if echoes.contains_key(&n) {
                    continue;
                }
                let decision = planner.plan(n)?;
                let _ = planner.take_note(n);
                match decision {
                    Decision::Record(w) => return Ok(Some((n, w))),
                    Decision::Op(op) => {
                        planner.mark_busy(n);
                        for m in &op.swap {
                            planner.mark_busy(m.node);
                        }
                        operations += 1;
                        if operations >= budget {
                            return Ok(None);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// The listings a pass decided, into the batch that writes the pass:
    /// those that ended, those that begin, and the reads of files that
    /// had no hash. Called only once the pass is sure to be written (past
    /// the root guard and the mass-change pause, or with a record), since
    /// a listing must not be written, or ended, for a pass that a guard then
    /// dropped (the simulator's seed 23577: a name clash whose holder moved
    /// away stayed listed after the item came down, the pass that ended it
    /// dropped by the mass-change pause).
    fn write_listings(
        &mut self,
        listings: PassListings,
        writes: &mut Vec<Write>,
        now: i64,
    ) -> EngineResult<()> {
        for n in listings.cleared {
            if self.missing.contains_key(&n) {
                // Its hold is to be listed again, if it still stands.
                self.missing_rest = None;
            }
            self.clear_problem(n, writes)?;
        }
        for n in listings.unhashed {
            let no_hash = self
                .store
                .node(n)?
                .and_then(|r| r.local)
                .is_some_and(|l| l.kind == crate::ids::Kind::File && l.hash.is_none());
            if no_hash && !self.is_listed(n)? {
                self.hash_queue.insert(n);
            }
        }
        for (n, k, why) in listings.problems {
            writes.push(self.problem_write(Subject::Node(n), k, why, now)?);
            self.plan_listed.insert(n);
        }
        Ok(())
    }

    /// Whether a plan that sets `n` waiting ends the listing `n` has.
    ///
    /// A listing of the item's place (a name clash, a name this device
    /// cannot hold) is the planner's, decided afresh on every plan: one
    /// that waits with no such note has left it (the web moved the item
    /// into a folder listed itself, which covers it: E64). So is a folder
    /// kept for a listed item (R44, `holds_listed`): one that waits holds
    /// none any more (E86).
    ///
    /// So is a listing for the encryption policy (`e2ee_required`) of an
    /// item that is no longer a folder at the top of home that Hearth
    /// does not hold (E91).
    ///
    /// And an item that waits for its mount's folder, which the person
    /// removed from the disk, went with that folder: its own listing ends,
    /// and the folder's one listing (`mount_root_missing`) stands for the
    /// mount (I10; the simulator's seed 20823, E55's rule for a mount that
    /// left). If the folder comes back, the item is decided again and
    /// listed again when its reason holds.
    fn wait_ends_listing(
        store: &S,
        planner: &Planner<'_>,
        n: NodeId,
        on: Option<NodeId>,
        noted: bool,
        listed: &BTreeMap<NodeId, ProblemKind>,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<bool> {
        let Some(kind) = listed.get(&n) else {
            return Ok(false);
        };
        if !noted
            && matches!(
                kind,
                ProblemKind::NameClash | ProblemKind::NameNotHoldable | ProblemKind::HoldsListed
            )
        {
            return Ok(true);
        }
        if noted {
            return Ok(false);
        }
        // A folder is listed for the person's encryption policy where the
        // policy refuses it: on the device at the top of home, not on
        // Hearth (contract (q)). One that waits anywhere else has left
        // that place (the person moved it into another folder, which
        // waits for its own making or is listed itself): what it waits
        // for covers it, and a refusal that is no longer true of it is
        // not shown (I10: listed once, as the folder at the top; E91, the
        // simulator's seeds 90363 and 92155).
        if *kind == ProblemKind::E2eeRequired
            && !store.node(n)?.is_some_and(|rec| {
                rec.remote.is_none()
                    && rec
                        .local
                        .is_some_and(|l| l.kind == Kind::Folder && l.parent == Some(planner.root))
            })
        {
            return Ok(true);
        }
        if let Some(rec) = store.node(n)?
            && let Some(m) = mounts.get(&rec.mount)
            && on == Some(m.root_node)
            && planner.root_absent(m)?
        {
            return Ok(true);
        }
        Ok(false)
    }

    /// The waiting and the listed nodes that the planner, asked again now,
    /// decides otherwise than the store records them: to be planned by the
    /// next pass. Called when the engine would rest (nothing dirty, nothing
    /// in the journal), with the planner of that pass; nothing is written
    /// and nothing the planner would record is taken.
    ///
    /// This is what makes the waits and the listings a derived state: the
    /// planner is a pure function of the store, so whatever changed since
    /// an item was decided, by whichever route, its answer now is the
    /// right one, and a record that differs from it is planned again. The
    /// wakes in `commit` only make that sooner.
    ///
    /// What "otherwise" means, by what the store records of the node:
    ///
    /// - Waiting: any answer but a wait for the same node (or the same
    ///   wait for any operation), or a wait that ends the node's listing
    ///   (`wait_ends_listing`), or one with a note of another kind than
    ///   it is listed with.
    /// - Listed and not waiting: a note or a listing of another kind; a
    ///   wait (but for a node listed `Stuck`, which is a wait that nothing
    ///   ends, reported); a record; and, where the listing is the
    ///   planner's own (`Engine::plan_listed`), a clean answer and an
    ///   operation, which say its reason is over. An item listed by a
    ///   step's outcome is another matter: one the scan listed (a folder
    ///   the disk would not read, a symbolic link) is clean to the planner
    ///   while it is listed, and one Hearth or the disk refused is planned
    ///   to act for as long as it is listed. Each is tried again by its
    ///   own timer or by a change of the item, never here, or every rest
    ///   would send the refused request again.
    fn decided_otherwise_at_rest(
        store: &S,
        planner: &Planner<'_>,
        waiting: &[NodeId],
        listed: &BTreeMap<NodeId, ProblemKind>,
        plan_listed: &BTreeSet<NodeId>,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<Vec<NodeId>> {
        let waits: BTreeSet<NodeId> = waiting.iter().copied().collect();
        // Who waits for a target, read once per target.
        let mut waiters: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        let mut otherwise = Vec::new();
        for n in waits
            .iter()
            .chain(listed.keys().filter(|n| !waits.contains(n)))
        {
            let n = *n;
            if store.node(n)?.is_none() {
                continue;
            }
            // Each node by itself, as the pass that plans it would find it
            // (at rest nothing is in flight, so no name is taken).
            planner.drop_claims();
            let decision = planner.plan(n)?;
            let note = planner.take_note(n).map(|(kind, _)| kind);
            let stored = listed.get(&n).copied();
            // A note lists the item with its kind beside any answer but a
            // listing of its own.
            let noted_otherwise = note.is_some_and(|k| stored != Some(k));
            let differs = if waits.contains(&n) {
                match &decision {
                    Decision::Wait(on) => {
                        let target = on.unwrap_or(crate::store::WAIT_ANY);
                        let on_target = match waiters.entry(target) {
                            Entry::Occupied(o) => o.into_mut(),
                            Entry::Vacant(v) => {
                                v.insert(store.waiters_on(target)?.into_iter().collect())
                            }
                        };
                        !on_target.contains(&n)
                            || noted_otherwise
                            || Self::wait_ends_listing(
                                store,
                                planner,
                                n,
                                *on,
                                note.is_some(),
                                listed,
                                mounts,
                            )?
                    }
                    _ => true,
                }
            } else {
                match (&decision, stored) {
                    (Decision::Clean, _) => {
                        noted_otherwise || (note.is_none() && plan_listed.contains(&n))
                    }
                    (Decision::NotReady, _) => noted_otherwise,
                    (Decision::Problem(kind, _), _) => stored != Some(*kind),
                    (Decision::Wait(_), Some(ProblemKind::Stuck)) => false,
                    (Decision::Wait(_) | Decision::Record(_), _) => true,
                    (Decision::Op(_), _) => plan_listed.contains(&n),
                }
            };
            if differs {
                otherwise.push(n);
            }
        }
        // Nothing the planner noted for the engine while it was asked is
        // kept: the pass that plans the nodes notes it again.
        let _ = planner.take_blockers();
        planner.drop_claims();
        Ok(otherwise)
    }

    /// Nodes that wait for something no operation in flight and no item
    /// missing, not yet confirmed, will bring: a fault in the engine's
    /// reasoning. They are listed (I10) instead of
    /// spinning, and planned again when anything about them changes.
    ///
    /// A node that waits, directly or through other waiting nodes, for a
    /// listed item (the folder it goes into cannot be made because Hearth
    /// refuses its name, say) is not stuck: it is inside that listing
    /// (docs/model-needs.md, `inside_listed`), which covers it, and it is
    /// woken when the listed item changes. Listing it `Stuck` said there
    /// was a fault where there was none (E10).
    ///
    /// Every waiting node was decided again just before (`plan_pass`,
    /// `decided_otherwise_at_rest`), so a wait record here is the planner's
    /// answer now: a node waits behind a listing only where its way passes
    /// that listing (`Planner::wait_on_the_way`); any other wait is `Stuck`.
    ///
    /// Before a node is listed, a wait on a picture of Hearth that cannot
    /// be true is checked against Hearth (`two_entries_at_one_name`).
    fn list_stuck(&mut self, env: &mut Env<'_>, now: i64) -> EngineResult<bool> {
        let waiting = self.store.waiting(usize::MAX)?;
        if waiting.is_empty() {
            return Ok(false);
        }
        let covered = self.inside_listed()?;
        let stuck: Vec<NodeId> = waiting
            .into_iter()
            .filter(|n| !covered.contains(n))
            .collect();
        if stuck.is_empty() {
            return Ok(false);
        }
        if self.two_entries_at_one_name(env, &stuck)? {
            return Ok(true);
        }
        let mut b = Vec::new();
        for n in stuck {
            if self.store.node(n)?.is_none() {
                continue;
            }
            b.push(self.problem_write(
                Subject::Node(n),
                ProblemKind::Stuck,
                "waiting for another item that cannot change; reported as a fault".into(),
                now,
            )?);
            // The engine's own answer for the node, as a planner's listing
            // is: a plan that would act ends it.
            self.plan_listed.insert(n);
            b.push(Write::ClearDirty(n));
        }
        self.commit(b)?;
        Ok(true)
    }

    /// A stuck node whose picture of Hearth shares its exact place (the
    /// folder and the name in NFC) with another entry's: no honest server
    /// holds two entries at one name in one folder at a point where every
    /// feed was read to its end (6.6 rule 7), so the picture is not
    /// Hearth's. That is the past of a server put back from an image the
    /// restore guard never sees (6.8, "what the guard does not catch"):
    /// a marker below the device's cursor is never delivered, and an id
    /// given out again reads as a rename onto the name of an entry that
    /// is gone (the simulator's seed 23686, where a folder waited for good
    /// for a file to leave its name, and was listed `Stuck`). Both entries
    /// are read back by id (6.5): a 404 is noted for the feed to explain
    /// (rule 8; not explained, rule 9 resyncs the mount); an answer that
    /// changes the picture plans both again; an answer that confirms both
    /// at the one name cannot be true, and their mounts are resynced as
    /// `invalid` (6.8). True when any of that was done; false, with
    /// nothing read, when no stuck node shares its place, and when a read
    /// failed otherwise (the node is then listed, and decides again at its
    /// next change, so the read is never repeated in a loop).
    fn two_entries_at_one_name(
        &mut self,
        env: &mut Env<'_>,
        stuck: &[NodeId],
    ) -> EngineResult<bool> {
        let mut pair = None;
        'nodes: for n in stuck {
            let Some(r) = self.store.node(*n)?.and_then(|rec| rec.remote) else {
                continue;
            };
            let Some(parent) = r.parent.as_ref().filter(|_| r.departed.is_none()) else {
                continue;
            };
            for o in self.store.remote_children(parent)? {
                if o == *n {
                    continue;
                }
                if let Some(other) = self.store.node(o)?.and_then(|rec| rec.remote)
                    && other.departed.is_none()
                    && other.parent.as_ref() == Some(parent)
                    && other.name == r.name
                {
                    pair = Some([(*n, r.clone()), (o, other)]);
                    break 'nodes;
                }
            }
        }
        let Some(pair) = pair else {
            return Ok(false);
        };
        let mut changed = false;
        for (n, held) in &pair {
            match self.outside(env)?.remote.entry(&held.id) {
                Ok(info) => {
                    self.take_in_entry(env, *n, &info.entry)?;
                    let now_held = self.store.node(*n)?.and_then(|rec| rec.remote);
                    changed |= now_held.as_ref() != Some(held);
                }
                Err(e) if e.code() == Some(&crate::remote::ErrorCode::NotFound) => {
                    self.note_not_found(&[*n])?;
                    return Ok(true);
                }
                Err(_) => return Ok(false),
            }
        }
        if changed {
            self.commit(pair.iter().map(|(n, _)| Write::MarkDirty(*n)).collect())?;
        } else {
            let mounts = pair.iter().map(|(_, r)| r.mount.clone()).collect();
            self.resync_without_history(env, &mounts)?;
        }
        Ok(true)
    }

    /// The waiting nodes covered by a listing: those that wait for a
    /// listed node, and, through them, those that wait for those.
    fn inside_listed(&self) -> EngineResult<BTreeSet<NodeId>> {
        Ok(crate::observe::waiting_inside_listings(&self.store)?)
    }

    /// The one question before many removals (3.11), as Nextcloud's
    /// client asks it (its `deleteFilesThreshold`; docs/decisions.md,
    /// 2026-12-06, "mass removals"): the files this pass would remove, on
    /// the device after Hearth removed them or on Hearth after the person
    /// removed them, counted for the whole root. More than
    /// `Config::mass_change_count` of them that the person has not let go
    /// on (`Engine::mass_agreed`) pause the engine before any is
    /// journalled, with the question and what it showed.
    ///
    /// Counted: each file a `DeleteLocal` takes off the device because
    /// Hearth no longer holds its entry (a folder the person stopped
    /// syncing is the person's own choice and is not counted, as
    /// Nextcloud leaves its selective sync out); each file a
    /// `DeleteRemote` removes; each file below a `DeleteRemoteFolder`. A
    /// replace is not a removal and is not counted.
    ///
    /// The count is of one run of the engine, as Nextcloud's is of one
    /// sync run: this pass's plan (a pass cut at the operations budget
    /// plans the rest of the dirty nodes for the count, `plan_pass`) and
    /// the files the passes before it journalled for removal since the
    /// engine last rested or the person last answered
    /// (`Engine::run_removals`, memory). So removals that reach the device
    /// a few at a time while it works are one count, and those of another
    /// day are another.
    ///
    /// Answers the files counted in this pass, and the question when the
    /// run is over the line.
    fn mass_removal<'p>(
        &self,
        planned: impl IntoIterator<Item = &'p (NodeId, PlannedOp)>,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<(Vec<NodeId>, Option<Asked>)> {
        let mut removals: BTreeMap<NodeId, OpKind> = BTreeMap::new();
        let mut files: BTreeMap<(MountId, Side), Vec<NodeId>> = BTreeMap::new();
        for (n, op) in planned {
            let Some(side) = removal_side(op.kind) else {
                continue;
            };
            if self.mass_agreed.get(n) == Some(&op.kind) {
                continue;
            }
            let Some(rec) = self.store.node(*n)? else {
                continue;
            };
            let is_file = rec
                .synced
                .as_ref()
                .is_some_and(|s| s.kind == crate::ids::Kind::File);
            let counted = match op.kind {
                OpKind::DeleteRemoteFolder => self.remote_files_below(*n)?,
                // The person's own choice (a folder no longer synced):
                // Hearth still holds the entry.
                OpKind::DeleteLocal if stays_on_hearth(&rec) => continue,
                OpKind::DeleteLocal | OpKind::DeleteRemote if is_file => vec![*n],
                _ => Vec::new(),
            };
            removals.insert(*n, op.kind);
            files
                .entry((rec.mount.clone(), side))
                .or_default()
                .extend(counted);
        }
        // Each file once: one counted in this run already (its removal
        // planned again) is not counted a second time.
        let counted: Vec<NodeId> = files.values().flatten().copied().collect();
        let fresh = counted
            .iter()
            .filter(|n| !self.run_removals.contains(n))
            .count();
        let before = u64::try_from(self.run_removals.len()).unwrap_or(u64::MAX);
        let total = before.saturating_add(u64::try_from(fresh).unwrap_or(u64::MAX));
        // One question a run: once the person let a removal go on, the
        // run's later removals, cut into passes or found later in it, are
        // carried by that answer until the engine rests.
        if total <= self.cfg.mass_change_count || self.mass_run_let_go {
            return Ok((counted, None));
        }
        // The token names exactly the removals shown, so an answer never
        // passes to another plan, also one of the same size.
        let mut token: u64 = 0xcbf2_9ce4_8422_2325;
        for (n, kind) in &removals {
            for b in n.0.to_le_bytes().into_iter().chain([*kind as u8]) {
                token ^= u64::from(b);
                token = token.wrapping_mul(0x0100_0000_01b3);
            }
        }
        let mut items = Vec::new();
        for ((mount, side), nodes) in files {
            if nodes.is_empty() {
                continue;
            }
            let mut examples = Vec::new();
            for n in nodes.iter().take(MASS_EXAMPLES) {
                examples.push(self.example_of(*n, mounts)?);
            }
            items.push(MassChangeItem {
                mount,
                side,
                count: u64::try_from(nodes.len()).unwrap_or(u64::MAX),
                examples,
            });
        }
        Ok((
            counted,
            Some((
                MassChangeView {
                    token,
                    removed_before: before,
                    items,
                },
                MassQuestion { token, removals },
            )),
        ))
    }

    /// The person's "keep the files" to a mass-removal question (as
    /// Nextcloud's "restore files", which clears its record of what was
    /// synced): the base of everything the question would have removed is
    /// dropped, so each item stands on one side with nothing agreed, and
    /// the next plan makes it on the other side again. Nothing is removed
    /// on either side.
    pub(super) fn keep_what_would_be_removed(
        &mut self,
        question: &MassQuestion,
    ) -> EngineResult<()> {
        let mut b = Vec::new();
        for (n, kind) in &question.removals {
            let mut nodes = vec![*n];
            if *kind == OpKind::DeleteRemoteFolder {
                nodes.extend(self.subtree(*n)?);
            }
            for x in nodes {
                if self.store.node(x)?.is_some_and(|r| r.synced.is_some()) {
                    b.push(Write::DelSynced(x));
                }
                b.push(Write::MarkDirty(x));
            }
        }
        self.commit(b)
    }

    /// How a count names an item to the person: its path on the device,
    /// else its path on Hearth.
    fn example_of(
        &self,
        item: NodeId,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<String> {
        Ok(view::local_path(&self.store, item)?
            .map(|p| p.display())
            .or(view::remote_path(&self.store, mounts, item)?.map(|v| v.join("/")))
            .unwrap_or_default())
    }

    /// Ends the note of each refused move whose item no longer stands at
    /// the place the person gave it (`Engine::refused_moves`): moved
    /// again, or back, the item carries another change, which the note
    /// must not undo (the fifth review, F3: a rename made days later was
    /// put back on the device with no request).
    fn end_moves_refused_for_a_place_left(&mut self) -> EngineResult<()> {
        let mut gone = Vec::new();
        for (n, change) in &self.refused_moves {
            let here = self
                .store
                .node(*n)?
                .and_then(|r| r.local)
                .map(|l| (l.parent, l.name.as_str().map(crate::names::to_nfc)));
            let there = (change.target_parent, change.target_name.clone());
            if here != Some(there) {
                gone.push(*n);
            }
        }
        for n in gone {
            self.refused_moves.remove(&n);
        }
        Ok(())
    }

    /// A delete Hearth refused 403 `kept_folder` (changelog (v): a folder
    /// Hearth keeps where it is): the synced rows of the item and of
    /// everything Hearth holds below it are dropped in one batch, so that
    /// the planner sees them on Hearth only and brings them down as new,
    /// with the ordinary rules for a name the person took meanwhile, and
    /// sends no delete again. The refusal's effect is in the store: a
    /// stop, a power cut or a dropped past of Hearth before the folder is
    /// back changes nothing (the review of kept-folders, 2026-12-10, B1:
    /// held in memory, a restart read the pages not yet back as deleted
    /// by the person and deleted them on Hearth). Nothing is listed: the
    /// folder comes back, which the contract's "at most listed" allows.
    pub(super) fn drop_kept_delete(&mut self, n: NodeId) -> EngineResult<()> {
        let mut b = vec![Write::DelSynced(n)];
        let mut stack = vec![n];
        while let Some(x) = stack.pop() {
            let Some(id) = self.store.node(x)?.and_then(|r| r.remote).map(|r| r.id) else {
                continue;
            };
            for c in self.store.remote_children(&id)? {
                b.push(Write::DelSynced(c));
                stack.push(c);
            }
        }
        self.commit(b)
    }

    /// The files on Hearth below a folder (what a folder's delete there
    /// removes, for the mass-removal question).
    fn remote_files_below(&self, n: NodeId) -> EngineResult<Vec<NodeId>> {
        let mut files = Vec::new();
        let mut stack = vec![n];
        while let Some(x) = stack.pop() {
            let Some(r) = self.store.node(x)?.and_then(|r| r.remote) else {
                continue;
            };
            if r.kind == crate::ids::Kind::File {
                files.push(x);
            }
            stack.extend(self.store.remote_children(&r.id)?);
        }
        Ok(files)
    }
}
