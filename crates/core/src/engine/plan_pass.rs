//! A planning pass over the dirty nodes and the guards around it (the root
//! marker before deletions, the mass-change pause): docs/sync.md 3.5,
//! 3.11.
//!
//! What this module keeps true:
//!
//! - The mass-change guard (R1) keeps the six invariants written in
//!   docs/core-design.md ("The guards around a pass", the mass-change
//!   guard), and carries no number from one pass to the next: a count is
//!   its marks in the store, each file once, since the last answer taken
//!   for that mount and side; its line is read from the store at every
//!   pass that judges it (the files of the mount that stay, and the
//!   count's own items that left); an approval carries an item while the
//!   plan holds that change with the print shown, and ends when the plan
//!   decides otherwise (`approvals_ended_by`), when the operation that
//!   carries it is done, with its node and with its count.
//! - An answer approves exactly the items its question showed, and only
//!   those the plan still holds (`approve_what_was_shown`).
//! - The pause comes before the plan's first removal (R1, R52): journaled
//!   operations overtaken by news are turned back together before a pass
//!   (`Engine::turn_back_overtaken_approvals`), and a pass cut at the
//!   operations budget whose plan holds a change no count holds counts the
//!   rest of the dirty nodes too, before it journals anything.
//! - No operation that removes or replaces anything on either side, or
//!   moves anything on Hearth, is journalled unless the root marker and
//!   the volume were found to be the ones set up in the same pass (I6).
//! - A pass that a guard stops writes nothing and changes nothing the
//!   engine keeps in memory of the listings (`with_problem`): the
//!   listings it decided go into its batch only once it is sure to be
//!   written (`write_listings`), so the memory never says a row is gone
//!   that the store still holds.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use super::{Engine, EngineResult, PauseReason};
use crate::env::{Clock, Env};
use crate::ids::{MountId, NodeId};
use crate::observe::{MassChangeItem, MassChangeView, Side};
use crate::plan::{Decision, PlannedOp, Planner};
use crate::store::{Store, Write};
use crate::tree::{MassCountRow, OpKind, OpRow, OpState, ProblemKind, QuietStamp, Subject};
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

/// Whether an operation's kind may count for the mass-change guard: a
/// removal on either side, or a replace of a content (R1; whether a
/// download counts, a plain overwrite or not, `mass_change` decides).
fn counts_for_mass(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::DeleteLocal
            | OpKind::Download
            | OpKind::DeleteRemote
            | OpKind::Upload
            | OpKind::DeleteRemoteFolder
    )
}

/// The side an operation of this kind removes or overwrites on, for the
/// mass-change guard (R1); `None` for a kind it never counts.
pub(super) fn mass_side(kind: OpKind) -> Option<Side> {
    match kind {
        OpKind::DeleteLocal | OpKind::Download => Some(Side::Local),
        OpKind::DeleteRemote | OpKind::Upload | OpKind::DeleteRemoteFolder => Some(Side::Remote),
        _ => None,
    }
}

/// The files a count holds under a node that is gone, put back since as a
/// new node (point 1): by the node counted then, the node now, the kind of
/// change and the place.
type MovedOn = BTreeMap<NodeId, (NodeId, OpKind, String)>;

/// How many example paths a mass-change count keeps for the person.
const MASS_EXAMPLES: usize = 10;

/// The items a mass-change question showed the person, by mount and
/// side: each node with the kind of the operation it was counted for
/// (`None` for an item of a database older than schema 14) and its print
/// as shown (`mass_print`). The answer approves exactly these, as they
/// were (R1, MQ12: "the person confirms" what was shown); anything planned
/// that is not among them, or no longer as it was, is counted afresh.
pub(super) type ShownItems = BTreeMap<(MountId, Side), BTreeMap<NodeId, (Option<OpKind>, u64)>>;

/// A question the guard asked, kept until the person answers it or it
/// is asked anew: its token and the items it showed.
#[derive(Clone, Debug)]
pub(super) struct ShownMassChange {
    /// The token of the question (`MassChangeView::token`).
    pub(super) token: u64,
    /// The items it showed.
    pub(super) items: ShownItems,
}

/// What the mass-change guard counted in one pass: the counts with this
/// pass added (to be written with the pass's operations), and the pause
/// to ask for, if any count is over the thresholds.
struct MassCounted {
    view: Option<MassChangeView>,
    /// When the guard asks: the items each count it asks about holds.
    shown: ShownItems,
    rows: Vec<MassCountRow>,
    /// The items counted by this pass, to be recorded with the counts
    /// (`Write::PutMassCounted`, and `Write::DelMassCounted` where a file
    /// the count holds is under a new node).
    items: Vec<Write>,
    /// When the guard asks: the counts it asks about as they were stored,
    /// with no quiet reading. A count whose question stands never runs
    /// out, also across a restart, until the next counted change reads it
    /// again (in doubt, the count goes on).
    asked: Vec<MassCountRow>,
}

/// Whether an operation's creation on Hearth may have been made without
/// this device hearing the answer: a one-request upload tried before (a
/// stop or a lost answer, `start_recover` marks it), or a session whose
/// finish was sent. Until it is settled, an entry of that name that the
/// feed brings may be the device's own.
fn creation_possibly_sent(o: &OpRow) -> Option<crate::ids::Kind> {
    let tried = (o.state == OpState::Planned && o.attempt > 0) || o.state == OpState::Finishing;
    match o.kind {
        OpKind::UploadNew if tried => Some(crate::ids::Kind::File),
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
        // The person's answer comes first, before anything is planned: it
        // approves exactly the items its question showed that the plan
        // still holds, and this pass's decisions then end the approval of
        // any item whose change has gone (`approvals_ended_by`). Taken
        // after the planning, an item restored by news read after the
        // answer was decided clean before it was approved, and its
        // approval was never ended (the sixth review, F2).
        if let Some(answer) = self.mass_approved.take() {
            self.approve_what_was_shown(answer, env.clock)?;
        }
        // Journaled operations whose approved change news overtook went
        // back to the plan together (`turn_back_overtaken_approvals`);
        // nothing is planned while one of them is still leaving the
        // journal, so that one pass counts them all (point 5).
        // Only a download whose temp file's removal failed stays to leave
        // (only operations not yet swapped are turned back): scene
        // `mass_guard_edges::a_download_turned_back_whose_temp_file_waits_holds_the_plan`.
        if self.turned_back_still_leaving()? {
            return Ok(false);
        }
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
        // The removals and overwrites past the operations budget, planned
        // for the mass-change count only (never journalled by this pass).
        let mut ahead: Vec<(NodeId, PlannedOp)> = Vec::new();
        let mut cut = false;
        let mut writes = Vec::new();
        let mut record: Option<Vec<Write>> = None;
        let mut problems: Vec<(NodeId, ProblemKind, String)> = Vec::new();
        let mut cleared: Vec<NodeId> = Vec::new();
        let mut unhashed: Vec<NodeId> = Vec::new();
        // The approvals this pass's decisions end (point 4), written before
        // the count reads the marks.
        let mut ends: Vec<Write> = Vec::new();
        // The counts whose quiet period has run out: their marks no longer
        // hold anything (`counted_already`).
        // A count whose quiet day ran out ends before anything is planned
        // (`end_count`), so nothing of this pass is judged against it.
        for r in self.store.mass_counts()? {
            if self.quiet_ran_out(&r, env.clock)? {
                self.end_count(env, &r.mount, r.side)?;
            }
        }
        self.end_moves_refused_for_a_place_left()?;
        let refused_moves: BTreeSet<NodeId> = self.refused_moves.keys().copied().collect();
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
            .with_aside_first(self.swap_refused.clone());
            planner.listed_against.clone_from(&self.blocked_on);
            planner
                .clash_not_decided
                .clone_from(&self.clash_not_decided);
            let mut after = None;
            'pages: loop {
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
                    ends.extend(self.approvals_ended_by(n, &decision, &mounts)?);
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
                    Self::unlist(&mut self.blocked_on, &mut self.listed_for, n);
                    Self::unwatch(&mut self.watching, &mut self.watched_by, n);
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
                                cleared.push(n);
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
                            // A listing of the item's place (a name clash,
                            // a name this device cannot hold) is the
                            // planner's, decided afresh on every pass: one
                            // that waits with no such note has left it (the
                            // web moved the item into a folder listed
                            // itself, which covers it: E64). So is a folder
                            // kept for a listed item (R44, `holds_listed`):
                            // one that waits holds none any more (E86: its
                            // file was read again once a denial ended, and
                            // the folder, waiting for Hearth's file at its
                            // name, stayed listed; that file, listed only
                            // against the folder, was never decided again,
                            // and the file's edit never went up).
                            if note.is_none()
                                && matches!(
                                    listed.get(&n),
                                    Some(
                                        ProblemKind::NameClash
                                            | ProblemKind::NameNotHoldable
                                            | ProblemKind::HoldsListed
                                    )
                                )
                            {
                                cleared.push(n);
                            }
                            // An item that waits for its mount's folder,
                            // which the person removed from the disk, went
                            // with that folder: its own listing ends, and
                            // the folder's one listing (`mount_root_missing`)
                            // stands for the mount (I10; the simulator's
                            // seed 20823, E55's rule for a mount that left).
                            // If the folder comes back, the item is decided
                            // again and listed again when its reason holds.
                            else if listed.contains_key(&n)
                                && let Some(rec) = self.store.node(n)?
                                && let Some(m) = mounts.get(&rec.mount)
                                && on == Some(m.root_node)
                                && planner.root_absent(m)?
                            {
                                cleared.push(n);
                            }
                        }
                        Decision::Record(w) => {
                            // A change of the store alone: applied before
                            // anything else is decided, so no later
                            // decision of this pass rests on the old rows.
                            record = Some(w);
                            break 'pages;
                        }
                        Decision::Problem(k, why) => {
                            writes.push(Write::ClearDirty(n));
                            // A mount's folder found removed: what is
                            // listed of the mount below it is decided
                            // again, so that its listing ends with it (the
                            // wait above). Nothing else would wake an item
                            // whose own rows did not change.
                            if k == ProblemKind::MountRootMissing
                                && let Some(root) = self.store.node(n)?
                            {
                                for other in listed.keys().filter(|o| **o != n) {
                                    if self
                                        .store
                                        .node(*other)?
                                        .is_some_and(|r| r.mount == root.mount)
                                    {
                                        writes.push(Write::MarkDirty(*other));
                                    }
                                }
                            }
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
            // R1 (R52: "the pause comes before the plan's first removal"):
            // a pass cut at the budget would journal its removals before
            // the rest of the plan is counted, and a mass change larger
            // than one pass would start before the question. So a cut pass
            // whose plan holds a counted change that no count holds yet
            // (news brought it) plans every other dirty node too, for the
            // count alone. What it counts is recorded with the pass, so the
            // next cut pass of the same burst finds nothing new and does
            // not plan ahead again; the nodes it planned stay dirty for the
            // passes that journal them. Read from the store, not kept as a
            // flag: a flag set for one burst hid the next one that came
            // while operations were in the journal (the sixth review, F5).
            if cut && self.holds_a_change_no_count_holds(&planned, &mounts)? {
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
                        ends.extend(self.approvals_ended_by(n, &decision, &mounts)?);
                        if let Decision::Op(op) = decision
                            && counts_for_mass(op.kind)
                        {
                            ahead.push((n, op));
                        }
                    }
                }
            }
            for (listed, holder) in planner.take_blockers() {
                Self::list_against(&mut self.blocked_on, &mut self.listed_for, listed, holder);
            }
            for (waiter, way) in planner.take_ways() {
                Self::watch(&mut self.watching, &mut self.watched_by, waiter, way);
            }
        }
        if next_node.get() != self.ids.node {
            self.ids.node = next_node.get();
            self.ids.changed = true;
        }
        if !ends.is_empty() {
            // Ending an approval is the safe side (the item counts afresh),
            // so it is written at once, on its own.
            self.commit(ends)?;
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
        let mut counted =
            self.mass_change(planned.iter().chain(ahead.iter()), &mounts, env.clock)?;
        if let Some(view) = &counted.view {
            // Nothing of this pass is written, its count ahead included:
            // the pass after the person's answer counts the same plan
            // again, after approving what was shown.
            self.mass_shown = Some(ShownMassChange {
                token: view.token,
                items: std::mem::take(&mut counted.shown),
            });
            self.pause = Some(PauseReason::MassChange(view.clone()));
            let asked = std::mem::take(&mut counted.asked);
            self.commit(asked.into_iter().map(Write::PutMassCount).collect())?;
            return Ok(true);
        }
        // Past the guards, the pass is written: its listings with it.
        self.write_listings(listings, &mut writes, now)?;
        // The counts and their items go in the batch that journals what
        // they count.
        writes.extend(counted.rows.into_iter().map(Write::PutMassCount));
        writes.extend(counted.items);
        let progressed = !writes.is_empty() || !planned.is_empty();
        let planned_any = !planned.is_empty();
        for (n, op) in planned {
            let id = self.alloc_op();
            if let Some((k, why)) = &op.problem {
                writes.push(self.problem_write(Subject::Node(n), *k, why.clone(), now)?);
            }
            // A circle carried through on Hearth is journalled on the member
            // that steps aside first, with every member (R53 point 3); each
            // is no longer dirty while it is in the journal.
            let node = op.swap.first().map_or(n, |m| m.node);
            let counted_in = match mass_side(op.kind) {
                Some(_) => self.store.node(n)?.map(|r| r.mount),
                None => None,
            };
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
                counted_in,
            }));
            for mut m in op.swap {
                m.op = id;
                writes.push(Write::ClearDirty(m.node));
                writes.push(Write::PutSwapMember(m));
            }
            writes.push(Write::ClearDirty(n));
        }
        let changed = !writes.is_empty();
        if planned_any {
            self.stall_replanned = false;
        }
        self.commit(writes)?;
        // Waiting while an item is missing, not yet confirmed, is not
        // stuck: the scanner finds it or confirms it gone, and that wakes
        // what waits for it.
        if !progressed
            && self.missing.is_empty()
            && self.store.op_count()? == 0
            && !self.store.waiting(1)?.is_empty()
            && self.list_stuck(env, now)?
        {
            return Ok(true);
        }
        Ok(progressed || changed)
    }

    /// The listings a pass decided, into the batch that writes the pass:
    /// those that ended, those that begin, and the reads of files that
    /// had no hash. Called only once the pass is sure to be written (past
    /// the root guard and the mass-change pause, or with a record), since
    /// the memory of who is listed (`with_problem`) changes here with the
    /// batch: changed for a pass that a guard then dropped, a listing that
    /// ended was forgotten in memory while its row stayed, and no later
    /// pass took the row away (the simulator's seed 23577: a name clash
    /// whose holder moved away stayed listed after the item came down,
    /// the pass that ended it dropped by the mass-change pause).
    fn write_listings(
        &mut self,
        listings: PassListings,
        writes: &mut Vec<Write>,
        now: i64,
    ) -> EngineResult<()> {
        for n in listings.cleared {
            self.clear_problem(n, writes);
        }
        for n in listings.unhashed {
            let no_hash = self
                .store
                .node(n)?
                .and_then(|r| r.local)
                .is_some_and(|l| l.kind == crate::ids::Kind::File && l.hash.is_none());
            if no_hash && !self.with_problem.contains(&n) {
                self.hash_queue.insert(n);
            }
        }
        for (n, k, why) in listings.problems {
            writes.push(self.problem_write(Subject::Node(n), k, why, now)?);
        }
        Ok(())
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
    /// Once per stall, every waiting node decides again first, covered or
    /// not (the lead's ruling on the fourteenth review's F4): a wait record
    /// is the planner's answer when it was made, and the way it named may
    /// have changed since with nothing to wake it (a restart lost the
    /// watch, Hearth moved a folder on the way). Decided again now, a node
    /// waits behind a listing only where its way passes that listing
    /// (`Planner::wait_on_the_way`); any other wait is `Stuck` at the next
    /// stall. Spared by its old record alone, a node apart on the two sides
    /// counted as covered for good (the review's F2 and F3).
    ///
    /// Before a node is listed, a wait on a picture of Hearth that cannot
    /// be true is checked against Hearth (`two_entries_at_one_name`).
    fn list_stuck(&mut self, env: &mut Env<'_>, now: i64) -> EngineResult<bool> {
        let waiting = self.store.waiting(usize::MAX)?;
        if waiting.is_empty() {
            return Ok(false);
        }
        if !self.stall_replanned {
            self.stall_replanned = true;
            #[cfg(test)]
            {
                self.stall_replans += 1;
            }
            self.commit(waiting.iter().map(|n| Write::MarkDirty(*n)).collect())?;
            return Ok(true);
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

    /// The mass-change guard (3.11, R1): the files this pass would delete
    /// or overwrite, per mount and side, added to the count of that mount
    /// and side (its marks in the store: every file planned for a counted
    /// change since the last answer taken for it, each once), judged
    /// against the thresholds. The invariants are those of
    /// docs/core-design.md ("The guards around a pass", the mass-change
    /// guard, points 1 to 6).
    ///
    /// Why the count spans passes: a pass plans at most the operations
    /// budget, so a count of one pass never reaches a quarter of a mount
    /// four times that size, and a large removal would go through pass by
    /// pass without a question. The count is kept in the store, so a stop
    /// does not reset it either. Each item is counted once (E31): an item
    /// planned again (a refused request, an operation dropped at a
    /// restart, a resync) was counted once per pass, and one file of a
    /// mount of one paused the engine as "51 of 1". An item an approval
    /// carries is skipped while its change is the one shown
    /// (`counted_already`).
    ///
    /// The line is read at every pass that counts a change into a count
    /// over the absolute threshold (`mass_line`), never kept: a line kept from the count's
    /// first crossing outlived the mount it was taken from, and 199 of a
    /// mount's 249 files went with no question (the sixth review, F1).
    ///
    /// A count ends after `Config::mass_change_quiet_s` of quiet, on the
    /// machine's elapsed time (R1, Maintainer 2026-11-28: "fewer questions"):
    /// a count that has run out is left out here, and what this pass
    /// counts there starts from zero. Every counted change reads the
    /// quiet period afresh.
    // The mass-change guard (R1) in one place: the counts, the thresholds and
    // the pause.
    #[allow(clippy::too_many_lines)]
    fn mass_change<'p>(
        &self,
        planned: impl IntoIterator<Item = &'p (NodeId, PlannedOp)>,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
        clock: &dyn Clock,
    ) -> EngineResult<MassCounted> {
        let stored: BTreeMap<(MountId, Side), MassCountRow> = self
            .store
            .mass_counts()?
            .into_iter()
            .map(|r| ((r.mount.clone(), r.side), r))
            .collect();
        // A count whose quiet day ran out ended at the start of the pass
        // (`end_count`): every count here is running.
        let mut counts = stored.clone();
        // The counts this pass adds to: each is judged at this pass.
        let mut touched: BTreeSet<(MountId, Side)> = BTreeSet::new();
        // The items this pass counts for the first time, by mount and side,
        // with the kind of operation each is counted for and its place.
        let mut new_items: BTreeMap<(MountId, Side), BTreeMap<NodeId, (OpKind, String)>> =
            BTreeMap::new();
        // Files the count holds already under another node (put back as a
        // new node since it was counted, point 1: each file once): by the
        // node counted then, the node now, its kind and its place.
        let mut rekeyed: BTreeMap<(MountId, Side), MovedOn> = BTreeMap::new();
        for (n, op) in planned {
            let Some((mount, side, items)) = self.counted_change(*n, op)? else {
                continue;
            };
            let key = (mount.clone(), side);
            let row = counts.entry(key.clone()).or_insert_with(|| MassCountRow {
                mount: mount.clone(),
                side,
                count: 0,
                examples: Vec::new(),
                quiet: None,
            });
            let fresh = new_items.entry(key.clone()).or_default();
            for item in items {
                if fresh.contains_key(&item)
                    || self.counted_already(&mount, side, item, op.kind, mounts)?
                {
                    continue;
                }
                let place = self.mass_place(item, side, mounts)?;
                if let Some(old) = self.counted_at_place(&mount, side, item, &place)? {
                    rekeyed
                        .entry(key.clone())
                        .or_default()
                        .insert(old, (item, op.kind, place));
                    continue;
                }
                fresh.insert(item, (op.kind, place));
                row.count = row.count.saturating_add(1);
                // A new count's reading starts with its first item; after
                // that the quiet day runs from the last change carried out
                // (`Engine::carried_out_for_a_count`), not from the plan.
                if row.quiet.is_none() {
                    row.quiet = Some(QuietStamp::fresh(clock));
                }
                if row.examples.len() < MASS_EXAMPLES {
                    row.examples.push(self.example_of(item, mounts)?);
                }
                touched.insert(key.clone());
            }
        }
        let mut items = Vec::new();
        let mut shown: ShownItems = BTreeMap::new();
        let mut rows = Vec::new();
        // The synced files of each mount, read once per pass for every
        // count of that mount judged in it.
        let mut synced_files: BTreeMap<MountId, BTreeSet<NodeId>> = BTreeMap::new();
        for key in touched {
            let Some(row) = counts.remove(&key) else {
                continue;
            };
            if row.count > self.cfg.mass_change_count {
                let fresh: BTreeSet<NodeId> = new_items
                    .get(&key)
                    .map_or_else(BTreeSet::new, |f| f.keys().copied().collect());
                let moved_on = rekeyed.get(&key).cloned().unwrap_or_default();
                if !synced_files.contains_key(&row.mount) {
                    let files = self.synced_files_of(&row.mount, mounts)?;
                    synced_files.insert(row.mount.clone(), files);
                }
                let files = synced_files
                    .get(&row.mount)
                    .map_or_else(BTreeSet::new, Clone::clone);
                let line =
                    self.mass_line(&row.mount, row.side, &files, &fresh, &moved_on, mounts)?;
                if row.count.saturating_mul(1000)
                    > self.cfg.mass_change_per_mille.saturating_mul(line)
                {
                    // What this count holds: the items counted since the
                    // last answer, and this pass's.
                    let mut holds: BTreeMap<NodeId, (Option<OpKind>, u64)> = BTreeMap::new();
                    for n in self.store.mass_counted_nodes(&row.mount, row.side)? {
                        if let Some((now, kind, _)) = moved_on.get(&n) {
                            // The file under the node it is now.
                            holds.insert(*now, (Some(*kind), self.mass_print(*now, mounts)?));
                        } else if let Some(i) = self.store.mass_counted(&row.mount, row.side, n)?
                            && !i.approved
                        {
                            holds.insert(n, (i.kind, self.mass_print(n, mounts)?));
                        }
                    }
                    for (n, (kind, _)) in new_items.get(&key).into_iter().flatten() {
                        holds.insert(*n, (Some(*kind), self.mass_print(*n, mounts)?));
                    }
                    shown.insert(key.clone(), holds);
                    items.push(MassChangeItem {
                        mount: row.mount.clone(),
                        side: row.side,
                        count: row.count,
                        total: line,
                        examples: row.examples.clone(),
                    });
                }
            }
            rows.push(row);
        }
        let mut counted: Vec<Write> = Vec::new();
        for ((m, side), set) in new_items {
            for (n, (kind, place)) in set {
                counted.push(Write::PutMassCounted(m.clone(), side, n, kind, place));
            }
        }
        for ((m, side), set) in rekeyed {
            for (old, (now, kind, place)) in set {
                counted.push(Write::DelMassCounted(m.clone(), side, old));
                counted.push(Write::PutMassCounted(m.clone(), side, now, kind, place));
            }
        }
        if items.is_empty() {
            return Ok(MassCounted {
                view: None,
                shown,
                rows,
                items: counted,
                asked: Vec::new(),
            });
        }
        let asked = items
            .iter()
            .filter_map(|i| stored.get(&(i.mount.clone(), i.side)))
            .map(|r| MassCountRow {
                quiet: None,
                ..r.clone()
            })
            .collect();
        // The token names exactly these counts and the items they hold,
        // so an answer does not carry over to another plan, also one of
        // the same size (the fourth review, N1: with the counts alone,
        // fifty-one other files took the answer to fifty-one shown).
        let mut token: u64 = 0xcbf2_9ce4_8422_2325;
        for i in &items {
            let held = shown
                .get(&(i.mount.clone(), i.side))
                .into_iter()
                .flat_map(|m| m.iter())
                .flat_map(|(n, (_, print))| {
                    n.0.to_le_bytes().into_iter().chain(print.to_le_bytes())
                });
            for b in i
                .mount
                .as_str()
                .bytes()
                .chain(i.count.to_le_bytes())
                .chain([i.side as u8])
                .chain(held)
            {
                token ^= u64::from(b);
                token = token.wrapping_mul(0x0100_0000_01b3);
            }
        }
        Ok(MassCounted {
            view: Some(MassChangeView { token, items }),
            shown,
            rows,
            items: counted,
            asked,
        })
    }

    /// What a planned operation counts for (R1, point 1): its mount, the
    /// side it removes or overwrites on, and the files counted. A plain
    /// overwrite of a synced file counts; a replace that keeps the local
    /// version as a conflict copy does not. For a folder's delete on
    /// Hearth the files are those below it. `None` for anything else.
    fn counted_change(
        &self,
        n: NodeId,
        op: &PlannedOp,
    ) -> EngineResult<Option<(MountId, Side, Vec<NodeId>)>> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(None);
        };
        let (side, items) = match op.kind {
            OpKind::DeleteLocal => (Side::Local, vec![n]),
            OpKind::Download
                if rec.local.as_ref().is_some_and(|l| {
                    l.hash.is_some() && rec.synced.as_ref().is_some_and(|s| s.hash == l.hash)
                }) =>
            {
                (Side::Local, vec![n])
            }
            OpKind::DeleteRemote | OpKind::Upload => (Side::Remote, vec![n]),
            OpKind::DeleteRemoteFolder => (Side::Remote, self.remote_files_below(n)?),
            _ => return Ok(None),
        };
        Ok(Some((rec.mount, side, items)))
    }

    /// An item's place for the count of `side` (`MassItem::place`): its
    /// whole path within the mount as that side names it, in NFC, as
    /// Hearth compares names (R4): on the device's side the device's path,
    /// on Hearth's side Hearth's, the other one where the item has none
    /// there any more. Keyed by the folder's node instead, a file put back
    /// inside a folder that was itself put back (a new node) was another
    /// file. Empty for an item with neither path.
    fn mass_place(
        &self,
        n: NodeId,
        side: Side,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<String> {
        let local = view::local_path(&self.store, n)?.map(|p| p.display());
        let remote = view::remote_path(&self.store, mounts, n)?.map(|v| v.join("/"));
        let path = match side {
            Side::Local => local.or(remote),
            Side::Remote => remote.or(local),
        };
        Ok(path.map_or_default(|p| crate::names::to_nfc(&p)))
    }

    /// The node under which the count of `mount` and `side` holds the file
    /// at `place`, when that node is gone and is not `item`: the same file
    /// counted before, put back as a new node since (the seventh review, F3: a
    /// share of five files removed and put back eleven times asked about
    /// "55 of 55").
    fn counted_at_place(
        &self,
        mount: &MountId,
        side: Side,
        item: NodeId,
        place: &str,
    ) -> EngineResult<Option<NodeId>> {
        if place.is_empty() {
            return Ok(None);
        }
        // Only a node that is gone: one still in the tree under another name
        // is another file, which a new file at its old place is not
        // (`mass_guard_edges::a_new_file_at_the_place_of_a_counted_file_moved_away_is_counted`).
        let Some(old) = self.store.mass_counted_at(mount, side, place)? else {
            return Ok(None);
        };
        if old == item || self.store.node(old)?.is_some() {
            return Ok(None);
        }
        Ok(Some(old))
    }

    /// Whether an item planned for a change of kind `kind` is in the count
    /// of its mount and side already: counted since the last answer (once,
    /// for any change: R1 counts files), or carried by the last answer for
    /// the very change approved, as it was shown (the same kind, the same
    /// print: MQ12; any other change of it is new).
    fn counted_already(
        &self,
        mount: &MountId,
        side: Side,
        item: NodeId,
        kind: OpKind,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<bool> {
        Ok(match self.store.mass_counted(mount, side, item)? {
            None => false,
            Some(m) if !m.approved => true,
            Some(m) => {
                m.kind == Some(kind)
                    && m.shown.is_some()
                    && m.shown == Some(self.mass_print(item, mounts)?)
            }
        })
    }

    /// Whether the plan of a cut pass holds a counted change that no count
    /// holds yet (point 5): then the rest of the dirty nodes are counted
    /// ahead before anything is journaled.
    fn holds_a_change_no_count_holds(
        &self,
        planned: &[(NodeId, PlannedOp)],
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<bool> {
        for (n, op) in planned {
            let Some((mount, side, items)) = self.counted_change(*n, op)? else {
                continue;
            };
            for item in items {
                if !self.counted_already(&mount, side, item, op.kind, mounts)?
                    && self
                        .counted_at_place(
                            &mount,
                            side,
                            item,
                            &self.mass_place(item, side, mounts)?,
                        )?
                        .is_none()
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Point 4: the approvals that node `n`'s decision ends. An approval
    /// carries an item while the plan holds that change with the print
    /// shown: decided clean, or for an operation that is not the approved
    /// one (another kind, or the same kind with another print), the change
    /// is gone, and so is the approval. A node that waits, is listed or is
    /// not yet decidable keeps it (the change still stands, held up; ended
    /// there, an item that waits would be asked about, approved and asked
    /// about again with no end); its print changing ends it at its next
    /// plan, and its count's end ends it.
    ///
    /// A file below a folder's delete on Hearth is carried by the folder's
    /// operation, not its own: its own plan ends that approval by any
    /// operation, or by being decided clean while it is on the device
    /// again (the person's removal no longer stands for it).
    ///
    /// Kept, an approval whose change went away carried a removal days
    /// later: the web put back sixty files of a question before the
    /// answer, and when it removed the same sixty three days later they
    /// went with no question (the sixth review, F2).
    fn approvals_ended_by(
        &self,
        n: NodeId,
        decision: &Decision,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<Vec<Write>> {
        let planned = match decision {
            Decision::Clean => None,
            Decision::Op(op) => Some(op.kind),
            _ => return Ok(Vec::new()),
        };
        let Some(rec) = self.store.node(n)? else {
            return Ok(Vec::new());
        };
        let mut approved = false;
        let mut carried = false;
        for side in [Side::Local, Side::Remote] {
            let Some(m) = self.store.mass_counted(&rec.mount, side, n)? else {
                continue;
            };
            if !m.approved {
                continue;
            }
            approved = true;
            carried |= if m.kind == Some(OpKind::DeleteRemoteFolder) {
                planned.is_none() && rec.local.is_none()
            } else {
                planned.is_some()
                    && planned == m.kind
                    && m.shown == Some(self.mass_print(n, mounts)?)
            };
        }
        Ok(if approved && !carried {
            vec![Write::DelApprovedMassCounted(n)]
        } else {
            Vec::new()
        })
    }

    /// The person's answer to a mass-change question (point 3): exactly
    /// the items it showed are approved, each with the change and the
    /// print it was shown with, and the counts it named start afresh (R1:
    /// between two confirmations, never more than the thresholds). The
    /// answer is taken before the pass plans anything, so an item whose
    /// change went away (put back on Hearth, say) loses its approval at
    /// its plan in this pass (`approvals_ended_by`). An item shown whose
    /// change was already carried out, or whose node is gone, is approved
    /// too and carries nothing: its print was of the state before the
    /// change, which the change itself ended, and node numbers are never
    /// given again. An item planned now that the question did not show is not
    /// approved: the count after this counts it, and asks about it once it
    /// is over the line.
    ///
    /// Judged by the counts alone, an answer was taken for a plan that
    /// was never shown: the files shown put back and as many others
    /// changed before the pass after the answer went with no question,
    /// and the count of them was set to nothing (the fourth review, must
    /// fix 2 and N1). Taken only for the very count shown, it was lost
    /// when the plan shrank before that pass, and nine more files brought
    /// a second question naming sixty (the simulator's seed 21253): the
    /// items still planned are among those shown, so they are approved.
    ///
    /// A count whose quiet period had run out when the question was asked
    /// was counted from zero by that question: its stored row and marks
    /// are of the count that ended. They end first (`DelMassCount`, in
    /// the batch before the approvals), and the answered count starts as
    /// a new one. Written back with the old row's stamp, the count that
    /// followed found it ended again, set the approvals aside, and asked
    /// the same question after every answer until the slow timer's next
    /// reading (the fifth review, F1).
    fn approve_what_was_shown(
        &mut self,
        answer: ShownMassChange,
        clock: &dyn Clock,
    ) -> EngineResult<()> {
        let mut b = Vec::new();
        let kept = self.store.mass_counts()?;
        let mounts: BTreeMap<MountId, crate::tree::MountRow> = self
            .store
            .mounts()?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        for ((mount, side), items) in answer.items {
            // A file the question showed under the node it is now, counted
            // under a node that is gone (put back since: point 1, each file
            // once; `counted_at_place`): its old mark goes with the answer.
            // Kept, unapproved, it stayed in the count beside the approved
            // file and the next question named that file twice, seven
            // files against a line of six (the R1 property's case on the
            // Ubuntu runner at dc9d29f, seed 0).
            let mut rekeyed = BTreeSet::new();
            for n in items.keys() {
                let place = self.mass_place(*n, side, &mounts)?;
                if let Some(old) = self.counted_at_place(&mount, side, *n, &place)? {
                    b.push(Write::DelMassCounted(mount.clone(), side, old));
                    rekeyed.insert(old);
                }
            }
            let row = kept.iter().find(|r| r.mount == mount && r.side == side);
            let ran_out = match row {
                Some(r) => self.quiet_ran_out(r, clock)?,
                None => false,
            };
            if ran_out {
                b.push(Write::DelMassCount(mount.clone(), side));
            }
            for (n, (kind, print)) in &items {
                // One of a database older than schema 14 has no kind to
                // carry: it is left counted, and stays in the count (in
                // doubt, the guard asks).
                let Some(kind) = kind else {
                    continue;
                };
                b.push(Write::ApproveMassItem(
                    mount.clone(),
                    side,
                    *n,
                    *kind,
                    *print,
                ));
            }
            // An item counted since the last answer that the question
            // did not show stays counted, not approved, and stays in the
            // count (none is expected: nothing is counted while the
            // question stands).
            if ran_out {
                continue;
            }
            let unshown = self
                .store
                .mass_counted_nodes(&mount, side)?
                .into_iter()
                .filter(|n| !items.contains_key(n) && !rekeyed.contains(n))
                .count();
            // The answered count starts its reading now (point 6): what
            // the answer carries ends with it a quiet day after the last
            // change carried out. Written back with no reading, as the
            // question stored it, an answered count never ran out, and its
            // approvals carried sixty removals made three days later (the
            // seventh review, F2). A count first met at the question has no
            // row; it gets one, for the same end.
            b.push(Write::PutMassCount(MassCountRow {
                mount: mount.clone(),
                side,
                count: u64::try_from(unshown).unwrap_or(u64::MAX),
                examples: Vec::new(),
                quiet: Some(QuietStamp::fresh(clock)),
            }));
        }
        self.commit(b)
    }

    /// The items of `op` whose change an approval carries (MQ12) but
    /// which are no longer as the question showed them: their print
    /// (`mass_print`) differs from the one approved. Asked before the
    /// operation has changed anything (a download until its swap, any
    /// other counted kind before its first step): the approval of each
    /// is withdrawn and the operation planned again, so the plan counts
    /// what it now plans afresh (or not at all, where the change is no
    /// longer one the guard counts). An item with no print (approved by
    /// an engine before schema 15) is counted afresh at its next plan,
    /// not here.
    ///
    /// An item's mark is looked for in every mount: it stays under the
    /// mount the item was approved in, and the item may have left it since
    /// (Hearth moved its folder into a share). Looked for under the node's
    /// present mount only, the approval of such an item was not found, so
    /// not checked, and fourteen approved downloads ran at their new place
    /// with no question (the R1 property's case c, seed
    /// 71839618025794333; MQ12: an approved item whose place changed
    /// counts afresh). Its print, which names the whole path on Hearth,
    /// is then not the one shown.
    pub(super) fn approvals_no_longer_as_shown(&self, op: &OpRow) -> EngineResult<Vec<NodeId>> {
        let Some(side) = mass_side(op.kind) else {
            return Ok(Vec::new());
        };
        if super::exec::begun_for_mass(op) {
            return Ok(Vec::new());
        }
        if self.store.node(op.node)?.is_none() {
            return Ok(Vec::new());
        }
        let items = self.op_items(op)?;
        let mounts: BTreeMap<MountId, crate::tree::MountRow> = self
            .store
            .mounts()?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        let mut stale = Vec::new();
        for item in items {
            let mut now = None;
            for mount in mounts.keys() {
                let Some(mark) = self.store.mass_counted(mount, side, item)? else {
                    continue;
                };
                let Some(shown) = mark
                    .shown
                    .filter(|_| mark.approved && mark.kind == Some(op.kind))
                else {
                    continue;
                };
                if now.is_none() {
                    now = Some(self.mass_print(item, &mounts)?);
                }
                if now != Some(shown) {
                    stale.push(item);
                    break;
                }
            }
        }
        Ok(stale)
    }

    /// The items of `op` counted, unapproved, in the count of a mount they
    /// have left since, with that mount: the lead's ruling of 2026-12-05
    /// on the R1 property's case e2 (seed 15525091295021556792). A
    /// counted change belongs to the mount the file is in when the change
    /// is carried out: one counted and journaled whose item has since
    /// been heard in another mount (Hearth moved its folder into a share)
    /// leaves the old count and is counted afresh in the new mount's,
    /// before it is carried out, so a question that is due is asked of
    /// the mount where the person sees the file go. Left in the old count,
    /// five overwrites planned in home ran in the share, and the share's
    /// count, which asked of eleven, never held them. (It extends MQ12,
    /// approved items whose place changed, to unapproved ones; it errs
    /// toward more questions, never fewer.)
    ///
    /// The count the change was planned in is the operation's own
    /// (`OpRow::counted_in`, schema 19): the item leaves that count, and
    /// no other, when it is in another mount now. A mark the mount it is
    /// in now holds is of another change of the same file, carried out
    /// there before, and stays that count's (the eleventh review, F3: read
    /// as this change's, a change counted in the share and carried out in
    /// home stayed in the share's count, and the share asked "7 of 13"
    /// naming a file no longer in it). An operation journaled before
    /// schema 19 has no such mount: only an item the mount it is in now
    /// does not count leaves the other counts, as before.
    /// Asked, as `approvals_no_longer_as_shown`, before the operation has
    /// begun; a begun one finishes in the count it was counted in.
    pub(super) fn counted_in_a_mount_left(
        &self,
        op: &OpRow,
    ) -> EngineResult<Vec<(MountId, NodeId)>> {
        let Some(side) = mass_side(op.kind) else {
            return Ok(Vec::new());
        };
        if super::exec::begun_for_mass(op) || self.store.node(op.node)?.is_none() {
            return Ok(Vec::new());
        }
        let own = |mark: Option<crate::tree::MassItem>| {
            mark.is_some_and(|m| !m.approved && m.kind == Some(op.kind))
        };
        let mounts = self.store.mounts()?;
        let mut left = Vec::new();
        for item in self.op_items(op)? {
            let Some(here) = self.store.node(item)?.map(|r| r.mount) else {
                continue;
            };
            if let Some(planned) = &op.counted_in {
                if *planned != here && own(self.store.mass_counted(planned, side, item)?) {
                    left.push((planned.clone(), item));
                }
                continue;
            }
            if self.store.mass_counted(&here, side, item)?.is_some() {
                continue;
            }
            for m in &mounts {
                if m.id != here && own(self.store.mass_counted(&m.id, side, item)?) {
                    left.push((m.id.clone(), item));
                }
            }
        }
        Ok(left)
    }

    /// What a mount that leaves takes out of the mass-change counts (the
    /// eleventh review's F2; the lead's ruling on the twelfth review's
    /// F1, one rule for both directions): every operation that leaves the
    /// journal with the mount (`drop_held_of_mount`: one of a node of the
    /// mount, not begun on the disk) takes its marks out of the count it
    /// was planned in (`OpRow::counted_in`), whatever mount that is; one
    /// that stays (its item is in another mount now) keeps its marks until
    /// its own turn back moves them (`counted_in_a_mount_left`). Every
    /// approval of the departed mount that no staying operation carries
    /// ends too (what an approval carries is not yet carried out). What
    /// was carried out stays counted: those files left, and a share that
    /// leaves and comes back in the middle of a count is still asked
    /// about once it is over the line (the seventh review's M3). A count
    /// left with no mark ends; one lowered shows the items it keeps
    /// (`count_without`).
    ///
    /// Judged by the departed mount's counts alone, a change planned in
    /// the share and heard in home since lost its mark with the share
    /// while its operation stayed, and ran in no count (seven removed, no
    /// question); one planned in home and dropped with the share kept its
    /// mark in home's count for good ("7 of 20", a false number).
    pub(super) fn counts_of_a_departed_mount(&self, mount: &MountId) -> EngineResult<Vec<Write>> {
        let nodes: BTreeSet<NodeId> = self.store.mount_nodes(mount)?.into_iter().collect();
        let mut leaving: BTreeMap<(MountId, Side), BTreeSet<NodeId>> = BTreeMap::new();
        let mut staying: BTreeMap<Side, BTreeSet<NodeId>> = BTreeMap::new();
        for op in self.store.ops()? {
            let Some(side) = mass_side(op.kind) else {
                continue;
            };
            let members = self.nodes_in_flight(std::slice::from_ref(&op))?;
            // An operation being given up (`Aborting`: an upload's session
            // being aborted, a download's temp file being cleared) carries
            // out nothing more; it leaves with the mount, though it stays in
            // the journal until its abort is answered (the thirteenth
            // review, F4: taken for a staying one, its marks outlived a
            // change that would not happen).
            let leaves = !members.is_disjoint(&nodes) && !super::startup::begun_on_disk(&op);
            let items = self.op_items(&op)?;
            if !leaves {
                staying.entry(side).or_default().extend(items);
                continue;
            }
            let planned = match &op.counted_in {
                Some(m) => m.clone(),
                None => match self.store.node(op.node)? {
                    Some(r) => r.mount,
                    None => continue,
                },
            };
            for item in items {
                if self.store.mass_counted(&planned, side, item)?.is_some() {
                    leaving
                        .entry((planned.clone(), side))
                        .or_default()
                        .insert(item);
                }
            }
        }
        for side in [Side::Local, Side::Remote] {
            for n in self.store.mass_approved_nodes(mount, side)? {
                if !staying.get(&side).is_some_and(|s| s.contains(&n)) {
                    leaving.entry((mount.clone(), side)).or_default().insert(n);
                }
            }
        }
        let mounts: BTreeMap<MountId, crate::tree::MountRow> = self
            .store
            .mounts()?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        let rows: BTreeMap<(MountId, Side), MassCountRow> = self
            .store
            .mass_counts()?
            .into_iter()
            .map(|r| ((r.mount.clone(), r.side), r))
            .collect();
        let mut writes = Vec::new();
        for ((m, side), items) in leaving {
            for n in &items {
                writes.push(Write::DelMassCounted(m.clone(), side, *n));
            }
            if let Some(row) = rows.get(&(m.clone(), side)) {
                writes.push(self.lowered_or_ended(row.clone(), &items, &mounts)?);
            }
        }
        Ok(writes)
    }

    /// The write that takes the items `leaving` out of the count `row`
    /// (their marks go in writes of their own): the count lowered
    /// (`count_without`), or ended where no mark of it, counted or
    /// approved, stays. Ended in one place for both its callers: after a
    /// turn back that took a count's last item, the count was written
    /// again with no mark behind it, a reading and examples of nothing (the
    /// thirteenth review, N4).
    fn lowered_or_ended(
        &self,
        row: MassCountRow,
        leaving: &BTreeSet<NodeId>,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<Write> {
        let kept_any = self
            .store
            .mass_counted_nodes(&row.mount, row.side)?
            .into_iter()
            .chain(self.store.mass_approved_nodes(&row.mount, row.side)?)
            .any(|n| !leaving.contains(&n));
        if kept_any {
            Ok(Write::PutMassCount(
                self.count_without(row, leaving, mounts)?,
            ))
        } else {
            Ok(Write::DelMassCount(row.mount, row.side))
        }
    }

    /// A count with the items `leaving` taken out of it: its number
    /// lowered by those it counted (not by approved ones, which an answer
    /// took out of its number already), and its examples those of the
    /// items it keeps, as they are named now (the twelfth review, F6:
    /// kept, the question named "7 of 17" with three files on both sides
    /// and being removed nowhere).
    fn count_without(
        &self,
        row: MassCountRow,
        leaving: &BTreeSet<NodeId>,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<MassCountRow> {
        let counted = self.store.mass_counted_nodes(&row.mount, row.side)?;
        let gone = counted.iter().filter(|n| leaving.contains(n)).count();
        let mut examples = Vec::new();
        for n in counted.iter().filter(|n| !leaving.contains(n)) {
            if examples.len() >= MASS_EXAMPLES {
                break;
            }
            examples.push(self.example_of(*n, mounts)?);
        }
        Ok(MassCountRow {
            count: row
                .count
                .saturating_sub(u64::try_from(gone).unwrap_or(u64::MAX)),
            examples,
            ..row
        })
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

    /// The writes that end what news overtook of `op`'s counted items
    /// before it has begun (point 5): the approvals no longer as shown
    /// (`approvals_no_longer_as_shown`) and the marks of a mount the item
    /// has left (`counted_in_a_mount_left`, each taken off its count, the
    /// count's number with it). Empty when nothing was overtaken; else the
    /// operation goes back to the plan, which counts its items afresh.
    pub(super) fn overtaken_marks(&self, op: &OpRow) -> EngineResult<Vec<Write>> {
        let mut writes: Vec<Write> = self
            .approvals_no_longer_as_shown(op)?
            .into_iter()
            .map(Write::DelApprovedMassCounted)
            .collect();
        let left = self.counted_in_a_mount_left(op)?;
        if left.is_empty() {
            return Ok(writes);
        }
        let side = mass_side(op.kind).unwrap_or(Side::Local);
        let mut by_mount: BTreeMap<MountId, BTreeSet<NodeId>> = BTreeMap::new();
        for (mount, item) in left {
            writes.push(Write::DelMassCounted(mount.clone(), side, item));
            by_mount.entry(mount).or_default().insert(item);
        }
        let mounts: BTreeMap<MountId, crate::tree::MountRow> = self
            .store
            .mounts()?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        for row in self.store.mass_counts()? {
            if row.side != side {
                continue;
            }
            if let Some(items) = by_mount.get(&row.mount) {
                writes.push(self.lowered_or_ended(row, items, &mounts)?);
            }
        }
        Ok(writes)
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

    /// The print of a counted item as it stands (`MassItem::shown`): its
    /// entry on Hearth with its etag and hash, its contents on both sides,
    /// its folder and name on the device, and its whole path on Hearth, so
    /// that a move of a folder above it there changes it too. An approval
    /// carries an item only while this is what the question showed (MQ12).
    /// The etag is in it because a file whose hash Hearth does not know
    /// (contract 7, R19) has no other mark of its content there: without
    /// it, sixty replaces approved for one content went with the next,
    /// which no question showed (the sixth review, F3). The same hash
    /// function as the question's token: deterministic, from the store
    /// alone.
    fn mass_print(
        &self,
        n: NodeId,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<u64> {
        let rec = self.store.node(n)?;
        let mut print: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |bytes: &[u8]| {
            // Each part's length first, so that two parts never run into
            // each other.
            for b in u64::try_from(bytes.len())
                .unwrap_or(u64::MAX)
                .to_le_bytes()
                .iter()
                .chain(bytes.iter())
            {
                print ^= u64::from(*b);
                print = print.wrapping_mul(0x0100_0000_01b3);
            }
        };
        let remote = rec.as_ref().and_then(|r| r.remote.as_ref());
        let local = rec.as_ref().and_then(|r| r.local.as_ref());
        feed(remote.map_or("", |r| r.id.0.as_str()).as_bytes());
        feed(
            remote
                .and_then(|r| r.etag.as_ref())
                .map_or("", |e| e.0.as_str())
                .as_bytes(),
        );
        feed(
            remote
                .and_then(|r| r.hash.as_ref())
                .map_or(&[][..], |h| &h.0[..]),
        );
        feed(
            local
                .and_then(|l| l.hash.as_ref())
                .map_or(&[][..], |h| &h.0[..]),
        );
        // The place on the device as the folder it is in and its name:
        // the engine's own move of a folder above it, following Hearth's,
        // is told by Hearth's place below, and is no change of the
        // person's. Hearth's place by its whole path: a move of a folder
        // above it there is a new decision (MQ12, seed 20619).
        feed(
            &local
                .and_then(|l| l.parent)
                .map_or(0, |p| p.0)
                .to_le_bytes(),
        );
        feed(
            local
                .map_or_else(String::new, |l| l.name.display())
                .as_bytes(),
        );
        let there = view::remote_path(&self.store, mounts, n)?.map(|v| v.join("/"));
        feed(there.as_deref().unwrap_or("").as_bytes());
        Ok(print)
    }

    /// Whether a count has ended by its quiet day (R1, point 6): at least
    /// `mass_change_quiet_s` of the machine's elapsed time since its last
    /// counted change carried out, and none of its items in the journal
    /// (the lead's ruling of 2026-12-05 on the seventh review's F1: a count
    /// whose removals wait in the journal, Hearth not reached, never runs
    /// out). Measured from the plan, a count ran out a day after it was
    /// made while its removals waited, and the next fifty went within the
    /// hour with no question. A count without a reading (one the guard
    /// asks about, or one from an older schema) never runs out.
    pub(super) fn quiet_ran_out(
        &self,
        row: &MassCountRow,
        clock: &dyn Clock,
    ) -> EngineResult<bool> {
        let limit_ns = self.cfg.mass_change_quiet_s.saturating_mul(1_000_000_000);
        let quiet = row
            .quiet
            .as_ref()
            .is_some_and(|q| q.read_again(clock).quiet_ns >= limit_ns);
        if !quiet {
            return Ok(false);
        }
        Ok(!self.count_waits_in_journal(&row.mount, row.side)?)
    }

    /// The reading a count takes when `op`, which carries one of its items
    /// (counted or approved), is carried out: its quiet day runs from the
    /// last counted change carried out (the lead's ruling of 2026-12-05 on
    /// the seventh review's F1). Nothing for an operation of no count, or
    /// of a count with a question standing (it keeps no reading).
    ///
    /// The count is the one that holds the item, whatever mount the node
    /// is in now: an operation begun before Hearth moved its item into
    /// another mount finishes in the count it was counted in (point 5;
    /// one not begun leaves it, `counted_in_a_mount_left`). Found by the
    /// node's present mount, such a change carried out left the count it
    /// was counted in without its reading (the triage's note on cases c
    /// and e2).
    pub(super) fn carried_out_for_a_count(
        &self,
        op: &OpRow,
        clock: &dyn Clock,
    ) -> EngineResult<Vec<Write>> {
        let Some(side) = mass_side(op.kind) else {
            return Ok(Vec::new());
        };
        if self.store.node(op.node)?.is_none() {
            return Ok(Vec::new());
        }
        let mut b = Vec::new();
        for row in self.store.mass_counts()? {
            if row.side != side
                || row.quiet.is_none()
                || !self.op_carries_an_item(op, &row.mount, side)?
            {
                continue;
            }
            b.push(Write::PutMassCount(MassCountRow {
                quiet: Some(QuietStamp::fresh(clock)),
                ..row
            }));
        }
        Ok(b)
    }

    /// Whether an operation in the journal carries an item counted in the
    /// count of `mount` and `side` (not one an approval carries: what an
    /// answer approved ends with the count's quiet day, `end_count`).
    fn count_waits_in_journal(&self, mount: &MountId, side: Side) -> EngineResult<bool> {
        for op in self.store.ops()? {
            if mass_side(op.kind) != Some(side) {
                continue;
            }
            // A failed read is no answer: it goes up (in doubt, the count
            // goes on, and no read error ends it).
            for item in self.op_items(&op)? {
                if self
                    .store
                    .mass_counted(mount, side, item)?
                    .is_some_and(|m| !m.approved)
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// The items an operation of a counted kind carries: its node, or for
    /// a folder's delete on Hearth the files below it.
    fn op_items(&self, op: &OpRow) -> EngineResult<Vec<NodeId>> {
        if op.kind == OpKind::DeleteRemoteFolder {
            self.remote_files_below(op.node)
        } else {
            Ok(vec![op.node])
        }
    }

    /// A count ends by its quiet day (point 6), with all its marks. What
    /// its approvals carried and is not begun goes back to the plan first,
    /// to be counted afresh: ended with the count, an approval no longer
    /// stands, and an operation it let into the journal is not let through
    /// by nothing (the seventh review, F2: sixty approved removals waiting
    /// for Hearth went three days later with no question).
    fn end_count(&mut self, env: &mut Env<'_>, mount: &MountId, side: Side) -> EngineResult<()> {
        let mut back = Vec::new();
        for op in self.store.ops()? {
            if mass_side(op.kind) != Some(side) || super::exec::begun_for_mass(&op) {
                continue;
            }
            let mut carried = false;
            for item in self.op_items(&op)? {
                carried |= self
                    .store
                    .mass_counted(mount, side, item)?
                    .is_some_and(|m| m.approved);
            }
            if carried {
                back.push(op);
            }
        }
        self.commit(vec![Write::DelMassCount(mount.clone(), side)])?;
        for op in back {
            self.turn_back(env, op, Vec::new())?;
        }
        Ok(())
    }

    /// Whether `op` carries an item of the count of `mount` and `side`.
    pub(super) fn op_carries_an_item(
        &self,
        op: &OpRow,
        mount: &MountId,
        side: Side,
    ) -> EngineResult<bool> {
        for item in self.op_items(op)? {
            if self.store.mass_counted(mount, side, item)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The slow timer's reading of the quiet periods (R1): each count is
    /// read again and stored, so that a reboot, after which elapsed time
    /// starts again, loses at most one period of the timer's quiet time
    /// (never adds any); a count whose quiet period ran out ends.
    pub(super) fn read_quiet_periods(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        let clock = env.clock;
        let mut b = Vec::new();
        for row in self.store.mass_counts()? {
            let Some(q) = &row.quiet else {
                continue;
            };
            if self.quiet_ran_out(&row, clock)? {
                self.end_count(env, &row.mount, row.side)?;
            } else {
                b.push(Write::PutMassCount(MassCountRow {
                    quiet: Some(q.read_again(clock)),
                    ..row
                }));
            }
        }
        self.commit(b)
    }

    /// The files of a mount's synced tree (point 2; the lead's ruling of
    /// 2026-12-05 on the eighth review's F1): a file counts in a mount's
    /// line where its synced base's place is, up the synced tree to the
    /// mount's root, and the file is still the mount's as heard. A file
    /// the web moved into another mount, alone or in a folder, which the
    /// device has not followed yet, is out of the line of the mount it
    /// left once the move is heard (ruling (a)) and not yet in the line of
    /// the mount it went to; removed there meanwhile, it is in no line.
    /// Counted by the mount it was heard in, three such files were in
    /// home's line (57 where 54 were home's); counted by the mount of the
    /// folder its base is in, a folder of 200 files moved into a share
    /// was in the share's line at once (the ninth review's F3: 70 of 240
    /// removed with no question).
    ///
    /// Cost: one read of each file of the mount, and of each folder above
    /// them once (`places`).
    fn synced_files_of(
        &self,
        mount: &MountId,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<BTreeSet<NodeId>> {
        let roots: BTreeMap<NodeId, &MountId> =
            mounts.values().map(|m| (m.root_node, &m.id)).collect();
        // The mount each synced folder's place is in, as found.
        let mut places: BTreeMap<NodeId, Option<MountId>> = BTreeMap::new();
        let mut files = BTreeSet::new();
        for x in self.store.mount_nodes(mount)? {
            let Some(base) = self.store.node(x)?.and_then(|r| r.synced) else {
                continue;
            };
            if base.kind != crate::ids::Kind::File {
                continue;
            }
            let at = match base.parent {
                Some(p) => self.place_mount(p, &roots, &mut places)?,
                None => Some(mount.clone()),
            };
            if at.as_ref() == Some(mount) {
                files.insert(x);
            }
        }
        Ok(files)
    }

    /// The mount whose synced tree holds the synced place of folder `f`:
    /// the mount whose root is found up its bases' parents. None where
    /// the walk meets a folder with no base (not synced yet).
    fn place_mount(
        &self,
        f: NodeId,
        roots: &BTreeMap<NodeId, &MountId>,
        places: &mut BTreeMap<NodeId, Option<MountId>>,
    ) -> EngineResult<Option<MountId>> {
        let mut walked = Vec::new();
        let mut cur = Some(f);
        let mut found = None;
        // Bounded by the depth of the synced tree; a guard against a
        // circle the store should never hold.
        for _ in 0..100_000 {
            let Some(n) = cur else { break };
            if let Some(m) = places.get(&n) {
                found.clone_from(m);
                break;
            }
            if let Some(m) = roots.get(&n) {
                found = Some((*m).clone());
                walked.push(n);
                break;
            }
            walked.push(n);
            cur = self
                .store
                .node(n)?
                .and_then(|r| r.synced)
                .and_then(|s| s.parent);
        }
        for n in walked {
            places.insert(n, found.clone());
        }
        Ok(found)
    }

    /// The guard's line (point 2), read from the store at the pass that
    /// judges the count: the files of the mount's synced tree (`files`)
    /// that are to stay, and the count's own items that have left it.
    ///
    /// "To stay" leaves out the files an approval carries for a removal
    /// not yet carried out, on either side (the lead's ruling of
    /// 2026-12-05 on R1's denominator): counted in, they made the line of
    /// a second removal while the first was under way, and 240 of the 500
    /// files the person kept went with no question (the sixth review, F4).
    /// "Left it" is the count's items (`fresh` are this pass's, not yet in
    /// the store) that are not synced files of the mount: its removals
    /// carried out, files on Hearth below a folder's delete that the device
    /// did not hold, items moved out of the mount. So the count's own
    /// removals do not shrink the line, everything else that left the
    /// mount does, and the count never exceeds it.
    fn mass_line(
        &self,
        mount: &MountId,
        side: Side,
        files: &BTreeSet<NodeId>,
        fresh: &BTreeSet<NodeId>,
        moved_on: &MovedOn,
        mounts: &BTreeMap<MountId, crate::tree::MountRow>,
    ) -> EngineResult<u64> {
        // This count's items: those counted before, and this pass's.
        // A file under a new node is counted under that node, not as the
        // forgotten one that left (point 1: each file once).
        let mut counted: BTreeSet<NodeId> = self
            .store
            .mass_counted_nodes(mount, side)?
            .into_iter()
            .map(|n| moved_on.get(&n).map_or(n, |(now, _, _)| *now))
            .collect();
        counted.extend(fresh.iter().copied());
        // Files an approval carries for a removal not yet carried out, and
        // which this count does not hold afresh: an item counted again in
        // this pass (its approved change no longer as shown) still has its
        // approved mark until the pass is written, and is this count's
        // planned change, which stays in the line as every planned one
        // does (the ruling's 351 of 400). Taken for going, the question
        // named 60 files against a line of 1 (the simulator's seed 20607).
        let mut going = BTreeSet::new();
        for s in [Side::Local, Side::Remote] {
            for x in self.store.mass_approved_nodes(mount, s)? {
                if counted.contains(&x) || !files.contains(&x) {
                    continue;
                }
                let removal = self.store.mass_counted(mount, s, x)?.is_some_and(|m| {
                    matches!(
                        m.kind,
                        Some(
                            OpKind::DeleteLocal | OpKind::DeleteRemote | OpKind::DeleteRemoteFolder
                        )
                    )
                });
                if removal {
                    going.insert(x);
                }
            }
        }
        // The count's items that left: not a synced file of the mount, and
        // not a file put back at its place either (a new node, synced: it
        // stays, and is counted once, as the file it is; point 1).
        let mut gone: Vec<NodeId> = counted
            .iter()
            .copied()
            .filter(|x| !files.contains(x))
            .collect();
        let mut any_forgotten = false;
        for x in &gone {
            any_forgotten |= self.store.node(*x)?.is_none();
        }
        if any_forgotten {
            let mut back = BTreeSet::new();
            for x in &gone {
                if self.store.node(*x)?.is_none()
                    && let Some(place) = self
                        .store
                        .mass_counted(mount, side, *x)?
                        .and_then(|m| m.place)
                {
                    back.insert(place);
                }
            }
            if !back.is_empty() {
                let mut held = BTreeSet::new();
                for f in files {
                    let place = self.mass_place(*f, side, mounts)?;
                    if back.contains(&place) {
                        held.insert(place);
                    }
                }
                let mut kept = Vec::new();
                for x in gone {
                    let put_back = self.store.node(x)?.is_none()
                        && self
                            .store
                            .mass_counted(mount, side, x)?
                            .and_then(|m| m.place)
                            .is_some_and(|p| held.contains(&p));
                    if !put_back {
                        kept.push(x);
                    }
                }
                gone = kept;
            }
        }
        let left = gone.len();
        let stay = files.len().saturating_sub(going.len());
        Ok(u64::try_from(stay.saturating_add(left)).unwrap_or(u64::MAX))
    }

    /// The files on Hearth below a folder (the mass-change guard's items
    /// for the folder's delete).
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
