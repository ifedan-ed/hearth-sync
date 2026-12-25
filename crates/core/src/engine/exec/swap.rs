//! A circle of names the person swapped or rotated on the device, carried
//! through on Hearth as one operation (docs/sync.md 3.17, R53).
//!
//! What this module keeps true:
//!
//! - The operation and every member are in the journal before the first
//!   request (`OpKind::SwapRemote`, `SwapMemberRow`); no member is planned
//!   on its own meanwhile (`Engine::nodes_in_flight`).
//! - Every request is an ordinary move by id with the condition of the
//!   member's last answer (`ifSeq` for a folder, the etag for a file), or
//!   a folder made with `ifNoneMatch`; no move has `replace` and no content
//!   is touched (R27). A refusal's entry is never used to go on.
//! - The transient name is never recorded as a synced place: each answer
//!   is kept in its member's row, and only the last answer writes the
//!   bases of every member, in one batch (point 3). A folder made by the
//!   operation is the person's, at its real place, and is recorded at once.
//! - A refusal after the first move sends the operation back: the moves
//!   answered are undone in reverse order, each with the condition of its
//!   own last answer, the first member last from the transient name
//!   (point 4). A refused undo drops the operation; nothing more is sent
//!   for it, and the members are planned again from the three trees. A
//!   failure 3.10 retries soon is retried in place.
//! - A member whose answer may have been lost, or every member after a
//!   restart, is fetched by id before its next move and compared with the
//!   operation's intent (`verify`, point 5): somewhere the operation did
//!   not put it, it is not moved again.
//! - When the way back is refused while the first member is still under
//!   the transient name as the operation left it, the operation keeps
//!   that member alone (`OpState::Interrupted`), lists it
//!   `swap_interrupted`, and moves it to its place on the device as soon
//!   as that place is free on Hearth (point 6).
//! - A circle of one member is an item that steps out of a folder the
//!   person removed, whose name it is to take (E124,
//!   `Planner::plan_step_out`). Under the transient name it waits for that
//!   folder's removal, which is planned by itself, and for its own new
//!   folder to be on Hearth and outside it (`step_out_next`); if the
//!   removed folder stays after all, the item goes back and is planned
//!   again.

use super::{Fail, Outcome, fail};
use crate::engine::{Engine, EngineResult};
use crate::env::Env;
use crate::failure::{Failure, classify_remote};
use crate::ids::{Kind, MountId, NodeId, RemoteId};
use crate::names::to_nfc;
use crate::remote::{
    Entry, Epochs, ErrorCode, FileCondition, MoveCondition, MoveRequest, RemoteError,
};
use crate::store::{Batch, Store, Write};
use crate::tree::{
    Condition, OpRow, OpState, ProblemKind, Subject, SwapAt, SwapMemberRow, SwapStep,
};

/// The first refusal of a circle that is going back, handled as a single
/// move's once every answered move is undone (R53 point 4).
#[derive(Clone, Debug)]
pub(in crate::engine) struct SwapRefusal {
    /// What the refusal means (3.10's classes).
    failure: Failure,
    /// Refused for lack of rights: the members' moves are undone on the
    /// device (R18).
    no_permission: bool,
    /// Refused 403 `kept_folder` (changelog (v)), with Hearth's words: a
    /// member is a folder Hearth keeps where it is, so the circle is
    /// undone on the device at once (R18), with no read of the mounts and
    /// no second try.
    kept_folder: Option<String>,
}

/// How often an item that stepped out of a removed folder looks whether
/// its place is free before it is listed (`swap_interrupted`) and waits on
/// as any interrupted circle's first member.
const STEP_OUT_WAITS: u32 = 12;

/// What an item under its transient name does next (`step_out_next`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepOut {
    /// Its place is free on Hearth.
    Go,
    /// Its place is still to be freed, or made.
    Wait,
    /// What holds its place stays.
    Back,
}

/// Where one step takes a member.
#[derive(Clone, Debug)]
struct Dest {
    parent: Option<NodeId>,
    name: String,
    at: SwapAt,
}

/// The condition a member's next move carries, from an entry of Hearth's.
fn condition_of(e: &Entry) -> Option<Condition> {
    match e.kind {
        Kind::Folder => Some(Condition::IfSeq(e.seq)),
        Kind::File => e.etag.clone().map(Condition::IfMatch),
    }
}

/// A move's condition in the request's form.
fn move_condition(c: Option<&Condition>) -> Option<MoveCondition> {
    match c? {
        Condition::IfSeq(s) => Some(MoveCondition::Folder(*s)),
        Condition::IfMatch(e) => Some(MoveCondition::File(FileCondition::IfMatch(e.clone()))),
        Condition::IfHash(h) => Some(MoveCondition::File(FileCondition::IfHash(*h))),
        Condition::IfNoneMatch | Condition::UnchangedSince(_) => None,
    }
}

impl<S: Store> Engine<S> {
    /// One step of a `SwapRemote`: forward, back, or (interrupted) its
    /// first member to its place on the device.
    pub(super) fn op_swap_remote(&mut self, env: &mut Env<'_>, op: OpRow) -> EngineResult<Outcome> {
        let members = self.store.swap_members(op.id)?;
        if members.is_empty() {
            return fail(Fail::replan());
        }
        match op.state {
            OpState::Interrupted => self.swap_interrupted_step(env, &op, &members[0]),
            OpState::Restoring => self.swap_back_step(env, &op, members),
            _ => self.swap_forward_step(env, op, members),
        }
    }

    /// The transient place of the first member: the operation's target.
    fn swap_aside(op: &OpRow) -> Option<Dest> {
        Some(Dest {
            parent: op.target_parent,
            name: op.target_name.clone()?,
            at: SwapAt::Aside,
        })
    }

    /// The member's place before the operation.
    fn swap_from(m: &SwapMemberRow) -> Option<Dest> {
        Some(Dest {
            parent: m.from_parent,
            name: m.from_name.clone()?,
            at: SwapAt::From,
        })
    }

    /// The member's place at the end.
    fn swap_to(m: &SwapMemberRow) -> Dest {
        Dest {
            parent: m.to_parent,
            name: m.to_name.clone(),
            at: SwapAt::To,
        }
    }

    /// Going forward: the first member aside, then the others in their
    /// order, then the first to its place; the last answer writes every
    /// base. A member found where the operation did not put it sends the
    /// operation back.
    fn swap_forward_step(
        &mut self,
        env: &mut Env<'_>,
        op: OpRow,
        members: Vec<SwapMemberRow>,
    ) -> EngineResult<Outcome> {
        let members = self.swap_seen_on_hearth(&op, members)?;
        if members[0].at == SwapAt::Elsewhere {
            // The item under the transient name was moved or renamed by
            // someone else: its place is Hearth's now (cell C), and the
            // members that went before it are where the person put them.
            // Nothing more is sent for the operation.
            return self.swap_drop(env, &op, &members);
        }
        if members.iter().any(|m| m.at == SwapAt::Elsewhere) {
            return self.swap_turn_back(op, None);
        }
        let m0 = &members[0];
        let (i, dest) = match m0.at {
            SwapAt::From => match Self::swap_aside(&op) {
                Some(d) => (0, d),
                None => return fail(Fail::replan()),
            },
            SwapAt::Aside => match members
                .iter()
                .position(|m| m.ord > 0 && m.at == SwapAt::From)
            {
                Some(i) => (i, Self::swap_to(&members[i])),
                None => (0, Self::swap_to(m0)),
            },
            SwapAt::To => return self.swap_done(&members),
            SwapAt::Elsewhere => return self.swap_turn_back(op, None),
        };
        let m = members[i].clone();
        if m.verify {
            return self.swap_verify(env, &op, m);
        }
        let steps_out = members.len() == 1;
        if steps_out && dest.at == SwapAt::To {
            match self.step_out_next(op.node, dest.parent, &dest.name)? {
                StepOut::Go => {}
                StepOut::Back => return self.swap_turn_back(op, None),
                StepOut::Wait if op.attempt >= STEP_OUT_WAITS => {
                    return self.swap_drop(env, &op, &members);
                }
                StepOut::Wait => return fail(Fail::new(Failure::Retry { after_s: None })),
            }
        }
        let Some(epochs) = self.write_epochs(&op)? else {
            return fail(Fail::replan());
        };
        match self.swap_send(env, &m, &dest, &epochs)? {
            Ok(updated) if steps_out && updated.at == SwapAt::Aside => {
                // The tries of the first move are not the waits to come.
                let mut op = op;
                op.attempt = 0;
                op.next_try_ns = None;
                let mut b = vec![Write::PutOp(op), Write::PutSwapMember(updated)];
                self.wake_removed_above(m.from_parent, &mut b)?;
                Ok(Outcome::Continue(b))
            }
            Ok(updated) => {
                if updated.ord == 0 && updated.at == SwapAt::To {
                    let mut all = members;
                    all[0] = updated;
                    return self.swap_done(&all);
                }
                Ok(Outcome::Continue(vec![Write::PutSwapMember(updated)]))
            }
            // A step that cannot go on as planned (`Fail::replan`) once a
            // member may have moved: the circle is dropped as a whole, so
            // every member is planned again from a feed round, never only
            // the first (review 2026-11-29 finding 13).
            Err(Sent::Fail(f)) if f.failure == Failure::Replan => {
                self.swap_drop(env, &op, &members)
            }
            Err(Sent::Fail(f)) => Ok(Outcome::Fail(f)),
            Err(Sent::Cannot(holder)) => Ok(Outcome::Impossible(holder)),
            Err(Sent::Refused(e)) => {
                let refusal = SwapRefusal {
                    failure: classify_remote(&e),
                    no_permission: e.code() == Some(&ErrorCode::NoPermission),
                    kept_folder: crate::engine::kept_folder_words(&e),
                };
                self.swap_refused.insert(m.node);
                if i == 0 && m0.at == SwapAt::From {
                    // The first move: nothing to undo. Handled as a single
                    // move's refusal at once.
                    return self.swap_after_back(env, &op, &members, Some(refusal));
                }
                self.swap_turn_back(op, Some(refusal))
            }
        }
    }

    /// The removed folders an item has stepped out of are planned again:
    /// it was what they waited for.
    fn wake_removed_above(&self, from: Option<NodeId>, b: &mut Batch) -> EngineResult<()> {
        let mut cur = from;
        for _ in 0..10_000 {
            let Some(n) = cur else {
                break;
            };
            let Some(rec) = self.rec(n)? else {
                break;
            };
            if rec.local.is_some() {
                break;
            }
            b.push(Write::MarkDirty(n));
            cur = match rec.remote.and_then(|r| r.parent) {
                Some(id) => self.store.node_by_remote(&id)?,
                None => None,
            };
        }
        Ok(())
    }

    /// What `node`, under its transient name, does about its place
    /// (`name` in `parent`): the folder may still be made there, or stand
    /// inside `node` itself until its own move out, and the name may be
    /// held by what is still to leave it.
    fn step_out_next(
        &self,
        node: NodeId,
        parent: Option<NodeId>,
        name: &str,
    ) -> EngineResult<StepOut> {
        let Some(folder) = self.remote_id(parent)? else {
            let still_made = match parent {
                Some(p) => self.rec(p)?.is_some_and(|r| r.local.is_some()),
                None => false,
            };
            // Neither made there nor to be made: the step finds that out.
            return Ok(if still_made {
                StepOut::Wait
            } else {
                StepOut::Go
            });
        };
        if self.inside_on_hearth(node, parent)? {
            return Ok(StepOut::Wait);
        }
        Ok(match self.remote_name_holder(&folder, name, node)? {
            None => StepOut::Go,
            Some(holder) if self.leaves_its_name(holder)? => StepOut::Wait,
            Some(_) => StepOut::Back,
        })
    }

    /// Whether the folder `start` is `node` or stands inside it on Hearth.
    fn inside_on_hearth(&self, node: NodeId, start: Option<NodeId>) -> EngineResult<bool> {
        let mut cur = start;
        for _ in 0..10_000 {
            let Some(n) = cur else {
                return Ok(false);
            };
            if n == node {
                return Ok(true);
            }
            cur = match self.rec(n)?.and_then(|r| r.remote).and_then(|r| r.parent) {
                Some(id) => self.store.node_by_remote(&id)?,
                None => None,
            };
        }
        Ok(false)
    }

    /// Whether the item that holds a name on Hearth is still to leave it:
    /// moved away on the device and not on Hearth, or removed on the device
    /// with nothing in it on Hearth that the device has not seen. Not one
    /// that is listed: it stays while it is, unless the slow timer sends its
    /// step again (a lock), as the planner has it.
    fn leaves_its_name(&self, holder: NodeId) -> EngineResult<bool> {
        let Some(rec) = self.rec(holder)? else {
            return Ok(false);
        };
        let (Some(r), Some(base)) = (&rec.remote, crate::view::base_place(&rec)) else {
            return Ok(false);
        };
        if self
            .store
            .problem(&Subject::Node(holder))?
            .is_some_and(|p| !p.kind.retried_by_slow_timer())
            || self.remote_id(base.parent)?.as_ref() != r.parent.as_ref()
            || to_nfc(&base.name) != r.name
        {
            return Ok(false);
        }
        if rec.local.is_some() {
            return Ok(crate::view::local_place(&rec).as_ref() != Some(&base));
        }
        let mut left = vec![holder];
        while let Some(n) = left.pop() {
            let Some(rec) = self.rec(n)? else {
                return Ok(false);
            };
            let (Some(r), Some(s)) = (&rec.remote, &rec.synced) else {
                return Ok(false);
            };
            if n != holder && self.store.problem(&Subject::Node(n))?.is_some() {
                return Ok(false);
            }
            // Moved out by the person: it leaves by its own move.
            if rec.local.is_some() {
                continue;
            }
            match r.kind {
                Kind::Folder => left.extend(self.store.remote_children(&r.id)?),
                Kind::File => {
                    let as_synced = match r.hash {
                        Some(h) => Some(h) == s.hash,
                        None => r.etag == s.remote_etag,
                    };
                    if !as_synced {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    /// Turns the operation back (R53 point 4), keeping its first refusal
    /// for when the going back ends.
    // A step's answer, returned as every step's is.
    #[allow(clippy::unnecessary_wraps)]
    fn swap_turn_back(
        &mut self,
        mut op: OpRow,
        refusal: Option<SwapRefusal>,
    ) -> EngineResult<Outcome> {
        if let Some(r) = refusal {
            self.swap_refusal.insert(op.id, r);
        }
        op.state = OpState::Restoring;
        op.attempt = 0;
        op.next_try_ns = None;
        Ok(Outcome::Continue(vec![Write::PutOp(op)]))
    }

    /// Going back: the last answered move first, the first member last
    /// from the transient name. A folder the operation made stays.
    fn swap_back_step(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        members: Vec<SwapMemberRow>,
    ) -> EngineResult<Outcome> {
        let members = self.swap_seen_on_hearth(op, members)?;
        let mut next = None;
        for m in members.iter().skip(1).rev() {
            match (m.at, m.step) {
                (SwapAt::From, _) | (SwapAt::To, SwapStep::Make) => {}
                (SwapAt::To | SwapAt::Aside, SwapStep::Move) => {
                    next = Some(m.clone());
                    break;
                }
                // Not where this operation left it: its move back would be
                // refused, so it is not sent (point 4).
                _ => return self.swap_drop(env, op, &members),
            }
        }
        let m = if let Some(m) = next {
            m
        } else {
            let m0 = &members[0];
            match m0.at {
                SwapAt::From => {
                    let r = self.swap_refusal.remove(&op.id);
                    return self.swap_after_back(env, op, &members, r);
                }
                SwapAt::Aside | SwapAt::To => m0.clone(),
                SwapAt::Elsewhere => return self.swap_drop(env, op, &members),
            }
        };
        if m.verify {
            return self.swap_verify(env, op, m);
        }
        let Some(dest) = Self::swap_from(&m) else {
            return self.swap_drop(env, op, &members);
        };
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        match self.swap_send(env, &m, &dest, &epochs)? {
            Ok(updated) => Ok(Outcome::Continue(vec![Write::PutSwapMember(updated)])),
            Err(Sent::Fail(f)) if f.failure == Failure::Replan => self.swap_drop(env, op, &members),
            Err(Sent::Fail(f)) => Ok(Outcome::Fail(f)),
            Err(Sent::Cannot(holder)) => Ok(Outcome::Impossible(holder)),
            Err(Sent::Refused(_)) => self.swap_drop(env, op, &members),
        }
    }

    /// The members as Hearth's picture shows them now: one that the feed
    /// shows at a place this operation did not give it (moved, renamed or
    /// gone by someone else) is `Elsewhere`, and nothing more is sent for
    /// it (R53 point 4). The rows are brought up to date in the store when
    /// one changes.
    fn swap_seen_on_hearth(
        &mut self,
        op: &OpRow,
        mut members: Vec<SwapMemberRow>,
    ) -> EngineResult<Vec<SwapMemberRow>> {
        let mut b = Vec::new();
        for m in &mut members {
            // A member whose answer may have been lost is fetched by id
            // first (`swap_verify`): Hearth's picture may show it where the
            // lost answer put it.
            if m.verify
                || m.at == SwapAt::Elsewhere
                || (m.step == SwapStep::Make && m.at == SwapAt::From)
            {
                continue;
            }
            let expected = match m.at {
                SwapAt::From => Self::swap_from(m),
                SwapAt::Aside => Self::swap_aside(op),
                SwapAt::To | SwapAt::Elsewhere => Some(Self::swap_to(m)),
            };
            let remote = self.rec(m.node)?.and_then(|r| r.remote);
            let there = match (&expected, &remote) {
                (Some(d), Some(r)) => {
                    self.remote_id(d.parent)?.as_ref() == r.parent.as_ref()
                        && r.name == to_nfc(&d.name)
                }
                _ => false,
            };
            if !there {
                m.at = SwapAt::Elsewhere;
                m.verify = false;
                b.push(Write::PutSwapMember(m.clone()));
            }
        }
        if !b.is_empty() {
            self.commit(b)?;
        }
        Ok(members)
    }

    /// Sends one step: a member's move to `dest`, or a folder made there.
    /// `Ok` is the member's row as the answer leaves it (committed);
    /// otherwise a failure to retry in place (3.10's soon; after a lost
    /// answer the member is fetched by id first), or a refusal.
    fn swap_send(
        &mut self,
        env: &mut Env<'_>,
        m: &SwapMemberRow,
        dest: &Dest,
        epochs: &Epochs,
    ) -> EngineResult<Result<SwapMemberRow, Sent>> {
        let Some(rec) = self.rec(m.node)? else {
            return Ok(Err(Sent::Fail(Box::new(Fail::replan()))));
        };
        let Some(parent) = self.remote_id(dest.parent)? else {
            return Ok(Err(Sent::Fail(Box::new(Fail::replan()))));
        };
        let answer = match (m.step, &rec.remote) {
            (SwapStep::Make, None) if dest.at == SwapAt::To => {
                match self
                    .outside(env)?
                    .remote
                    .make_folder(&parent, &dest.name, epochs)
                {
                    // A folder of that name made meanwhile, or by this very
                    // request whose answer was lost: the two new folders are
                    // one (3.5, "folder and folder").
                    Err(e) => match e.entry().filter(|x| {
                        e.code() == Some(&ErrorCode::Exists)
                            && x.kind == Kind::Folder
                            && x.parent.as_ref() == Some(&parent)
                            && x.name == to_nfc(&dest.name)
                    }) {
                        Some(x) => Ok(x.clone()),
                        None => Err(e),
                    },
                    ok => ok,
                }
            }
            (SwapStep::Move, Some(r)) => {
                let Some(condition) = move_condition(m.condition.as_ref()) else {
                    return Ok(Err(Sent::Fail(Box::new(Fail::replan()))));
                };
                let req = MoveRequest {
                    parent: parent.clone(),
                    name: dest.name.clone(),
                    condition,
                };
                self.outside(env)?.remote.move_entry(&r.id, &req, epochs)
            }
            _ => return Ok(Err(Sent::Fail(Box::new(Fail::replan())))),
        };
        let entry = match answer {
            Ok(e) => e,
            Err(e @ RemoteError::Lost(_)) => {
                // It may have been made: the member is fetched by id
                // before anything more is sent for it (point 5).
                let mut again = m.clone();
                again.verify = m.step == SwapStep::Move;
                self.commit(vec![Write::PutSwapMember(again)])?;
                return Ok(Err(Sent::Fail(Box::new(Fail::remote(&e)))));
            }
            Err(e) => {
                return Ok(Err(match classify_remote(&e) {
                    // 412 `epoch` is no refusal of this step: the whole
                    // operation was planned in a past a restore took away,
                    // and it goes with the resync of its mounts (8.1, 6.8),
                    // not into its way back.
                    Failure::Retry { .. } | Failure::Stop(_) | Failure::Resync => {
                        Sent::Fail(Box::new(Fail::remote(&e)))
                    }
                    Failure::WaitForChange(..) | Failure::Replan => Sent::Refused(e),
                }));
            }
        };
        // Rule 9, as for a single move or creation (review 2026-11-29
        // finding 13): an entry of another kind than held, a folder made
        // under an id another node holds, or a move answered at another
        // place than the one sent cannot be true.
        if Self::answer_changed_kind(&rec, &entry).is_some() {
            return Ok(Err(Sent::Cannot(None)));
        }
        if m.step == SwapStep::Make
            && let Some(Outcome::Impossible(holder)) =
                self.creation_cannot_be_true(&rec, &entry, Kind::Folder, true)?
        {
            return Ok(Err(Sent::Cannot(holder)));
        }
        if entry.parent.as_ref() != Some(&parent) || entry.name != to_nfc(&dest.name) {
            return Ok(Err(Sent::Cannot(None)));
        }
        let mut b: Batch = Vec::new();
        if !self.remote_answer_writes(&rec, &entry, &mut b)? {
            // Another node, more than this write's echo, holds the id.
            let holder = match self.store.node_by_remote(&entry.id)? {
                Some(o) => self.rec(o)?.and_then(|r| r.remote).map(|r| r.mount),
                None => None,
            };
            return Ok(Err(Sent::Cannot(holder)));
        }
        if m.step == SwapStep::Make {
            // A folder made is the person's, at its real place: recorded at
            // once, and kept on the way back.
            if let Some(l) = &rec.local {
                let mut base = Self::base_from(l, None);
                base.parent = dest.parent;
                base.name = to_nfc(&dest.name);
                b.push(Write::PutSynced(base));
            }
        }
        let mut updated = m.clone();
        updated.at = dest.at;
        updated.condition = condition_of(&entry);
        updated.verify = false;
        b.push(Write::PutSwapMember(updated.clone()));
        self.commit(b)?;
        Ok(Ok(updated))
    }

    /// Fetches a member by id and compares it with the operation's intent
    /// (point 5): at a place the operation gave it, that is where it is
    /// (its condition from the entry, when an answer was lost); anywhere
    /// else, or gone, it is `Elsewhere`, and nothing more is sent for it.
    fn swap_verify(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        mut m: SwapMemberRow,
    ) -> EngineResult<Outcome> {
        let Some(id) = self.rec(m.node)?.and_then(|r| r.remote).map(|r| r.id) else {
            m.at = SwapAt::Elsewhere;
            m.verify = false;
            return Ok(Outcome::Continue(vec![Write::PutSwapMember(m)]));
        };
        let entry = match self.outside(env)?.remote.entry(&id) {
            Ok(info) => Some(info.entry),
            Err(e) => match classify_remote(&e) {
                Failure::Retry { .. } | Failure::Stop(_) => return fail(Fail::remote(&e)),
                // Gone (a 404 removes nothing from the pictures: R22 part
                // 4), or refused: not where the operation left it. (A read
                // carries no epochs: `Resync` is never its answer.)
                Failure::WaitForChange(..) | Failure::Replan | Failure::Resync => None,
            },
        };
        // Rule 9: an entry of another kind than held cannot be true.
        if let Some(x) = &entry
            && let Some(rec) = self.rec(m.node)?
            && let Some(out) = Self::answer_changed_kind(&rec, x)
        {
            return Ok(out);
        }
        let mut places = vec![Self::swap_to(&m)];
        places.extend(Self::swap_from(&m));
        if m.ord == 0 {
            places.extend(Self::swap_aside(op));
        }
        let mut found = SwapAt::Elsewhere;
        if let Some(e) = &entry {
            for p in &places {
                if self.remote_id(p.parent)?.as_ref() == e.parent.as_ref()
                    && e.name == to_nfc(&p.name)
                {
                    found = p.at;
                }
            }
        }
        if found != m.at
            && found != SwapAt::Elsewhere
            && let Some(e) = &entry
        {
            // The answer that was lost: the entry's condition is the one
            // of the move that put it there.
            m.condition = condition_of(e);
        }
        m.at = found;
        m.verify = false;
        let mut b = vec![Write::PutSwapMember(m.clone())];
        // Hearth's picture takes what was fetched, with the member's place:
        // the next step compares the two (`swap_seen_on_hearth`). Left as
        // it was before the lost answer, it said that somebody else had
        // moved the member, the circle was given up, and the item stayed
        // on every device under its transient name (E118).
        if found != SwapAt::Elsewhere
            && let Some(e) = &entry
            && let Some(rec) = self.rec(m.node)?
            && !self.remote_answer_writes(&rec, e, &mut b)?
        {
            return Ok(Outcome::Impossible(None));
        }
        Ok(Outcome::Continue(b))
    }

    /// The last answer: every member's base at its place (a folder made is
    /// recorded already), every member planned again (point 3).
    fn swap_done(&mut self, members: &[SwapMemberRow]) -> EngineResult<Outcome> {
        let mut b = Vec::new();
        for m in members {
            b.push(Write::MarkDirty(m.node));
            self.swap_refused.remove(&m.node);
            if m.ord > 0 {
                self.clear_problem(m.node, &mut b)?;
            }
            if m.step != SwapStep::Move {
                continue;
            }
            b.extend(self.swap_member_base(m)?);
        }
        Ok(Outcome::Done(b))
    }

    /// The base of a member whose move to its place Hearth has made.
    fn swap_member_base(&self, m: &SwapMemberRow) -> EngineResult<Option<Write>> {
        let Some(rec) = self.rec(m.node)? else {
            return Ok(None);
        };
        let Some(mut s) = rec.synced.clone() else {
            return Ok(None);
        };
        s.parent = m.to_parent;
        s.name = to_nfc(&m.to_name);
        // The etag changed with the moves, not the content: the base
        // takes the last answer's where it holds Hearth's content.
        if let Some(r) = &rec.remote
            && r.kind == Kind::File
            && r.hash.is_some()
            && r.hash == s.hash
        {
            s.remote_etag.clone_from(&r.etag);
        }
        Ok(Some(Write::PutSynced(s)))
    }

    /// Notes each member's own move, to the place the person gave it, as
    /// refused (`Engine::refused_moves`): R18 then undoes the circle on
    /// the device. `words`: Hearth's code and words, where its refusal
    /// has a code of its own (`RefusedChange::words`).
    fn note_circle_refused(&mut self, members: &[SwapMemberRow], words: Option<&str>) {
        for m in members {
            if m.step == SwapStep::Move {
                self.refused_moves.insert(
                    m.node,
                    crate::engine::RefusedChange {
                        kind: crate::tree::OpKind::MoveRemote,
                        target_parent: m.to_parent,
                        target_name: Some(m.to_name.clone()),
                        words: words.map(str::to_owned),
                    },
                );
            }
        }
    }

    /// The going back is over: every answered move is undone, and the
    /// first refusal is handled as for a single move (point 4): planned
    /// again from what Hearth now says, every member listed with its code,
    /// or their moves undone on the device for lack of rights or
    /// because a member is a folder Hearth keeps (R18).
    fn swap_after_back(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        members: &[SwapMemberRow],
        refusal: Option<SwapRefusal>,
    ) -> EngineResult<Outcome> {
        let mut b = Vec::new();
        let others = members.iter().filter(|m| m.node != op.node);
        match refusal {
            Some(SwapRefusal {
                kept_folder: Some(words),
                ..
            }) => {
                // A folder Hearth keeps is in the circle (the review of
                // kept-folders, 2026-12-10, S1): every member's move is
                // undone on the device (R18), as a single kept folder's
                // is, and nothing is listed.
                self.note_circle_refused(members, Some(&words));
                for m in others {
                    b.push(Write::MarkDirty(m.node));
                }
                Ok(Outcome::Done(b))
            }
            Some(SwapRefusal {
                no_permission: true,
                ..
            }) => {
                // The lead's ruling of 2026-12-05 (the sixth review, N5):
                // a circle's first refusal is handled as a single move's
                // (point 4). Refused against the rights the device holds,
                // and not refused so before, the mounts are read once and
                // the members planned again on the answer, which sends the
                // circle once more where the rights allow it; a second
                // such refusal is undone below (R18). Before, the first
                // refusal undid the person's swap at once.
                // The same circle refused before: every member noted with
                // the place this circle gives it.
                let noted = members.iter().all(|m| {
                    self.refused_against_held_rights.get(&m.node)
                        == Some(&crate::engine::RefusedChange::circle(m))
                });
                if !noted && self.held_rights_allow(op)? {
                    self.circle_refused_first = members
                        .iter()
                        .map(|m| (m.node, crate::engine::RefusedChange::circle(m)))
                        .collect();
                    self.mounts_stale = true;
                    for m in others {
                        b.push(Write::MarkDirty(m.node));
                    }
                    return Ok(Outcome::Done(b));
                }
                self.note_circle_refused(members, None);
                // The mounts are read for a refusal the rights held
                // explain, as for a single move; not for the repeat of
                // one they did not explain (it was just read: no further
                // request).
                if !noted {
                    self.mounts_stale = true;
                }
                for m in others {
                    b.push(Write::MarkDirty(m.node));
                }
                Ok(Outcome::Done(b))
            }
            Some(SwapRefusal {
                failure: Failure::WaitForChange(kind, why),
                ..
            }) => {
                let now = self.timeline.now(env.clock);
                for m in others {
                    b.push(self.problem_write(Subject::Node(m.node), kind, why.clone(), now)?);
                    b.push(Write::ClearDirty(m.node));
                }
                Ok(Outcome::Listed(b, kind, why))
            }
            _ => {
                // Hearth is not as the plan assumed (or the reason went
                // with a restart): its state is read before the members
                // are planned again.
                for m in members {
                    self.feed_round_before_planning(m.node, &mut b)?;
                }
                for m in others {
                    b.push(Write::MarkDirty(m.node));
                }
                Ok(Outcome::Done(b))
            }
        }
    }

    /// A move back was refused, or a member is not where the operation
    /// left it: the operation is dropped and nothing more is sent for it;
    /// the members are planned again from the three trees. If the first
    /// member is still under the transient name as the operation left it,
    /// the operation keeps it alone (point 6).
    fn swap_drop(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        members: &[SwapMemberRow],
    ) -> EngineResult<Outcome> {
        self.swap_refusal.remove(&op.id);
        let mut b = Vec::new();
        for m in members.iter().filter(|m| m.node != op.node) {
            self.feed_round_before_planning(m.node, &mut b)?;
            // Where Hearth has it by this operation's own move: that is
            // its base. Without it the move was taken for somebody
            // else's, and an item the person then removed with its old
            // folder came back (E122). One still to be fetched after a
            // stop counts too: its move there was answered. Not on the
            // way back, where the move away from there may have been made.
            if m.step == SwapStep::Move
                && m.at == SwapAt::To
                && (!m.verify || op.state != OpState::Restoring)
            {
                b.extend(self.swap_member_base(m)?);
            }
            b.push(Write::MarkDirty(m.node));
        }
        if members[0].at != SwapAt::Aside {
            self.feed_round_before_planning(op.node, &mut b)?;
            return Ok(Outcome::Done(b));
        }
        let op = self.interrupted_keeping_its_first_member(op, &members[0], &mut b);
        b.push(
            self.problem_write(
                Subject::Node(op.node),
                ProblemKind::SwapInterrupted,
                "swap_interrupted: names swapped on this device could not be carried through on \
             Hearth, and the item is there under a transient name until its place is free"
                    .into(),
                self.timeline.now(env.clock),
            )?,
        );
        Ok(Outcome::Continue(b))
    }

    /// The operation that holds an interrupted circle's first member
    /// alone (point 6), in place of `op`: a new row with that one member,
    /// written into `b` with the removal of `op` and of all its member
    /// rows.
    ///
    /// The other members are planned on their own from here on
    /// (`nodes_in_flight`), so they must not stay written down as members
    /// of anything. Left in the store under the interrupted operation,
    /// they were still "acted on" for the store: when one of them was
    /// then deleted by the person and its node was to be removed, the
    /// store refused the batch ("removed while an operation acts on it")
    /// and the engine stopped, syncing nothing more (E103, the
    /// simulator's seed 159033). The rows of the others also named their
    /// mounts among those the kept member's move reads
    /// (`mounts_a_write_reads`).
    pub(in crate::engine) fn interrupted_keeping_its_first_member(
        &mut self,
        op: &OpRow,
        first: &SwapMemberRow,
        b: &mut Vec<Write>,
    ) -> OpRow {
        self.runtime.remove(&op.id);
        let mut kept = op.clone();
        kept.id = self.alloc_op();
        kept.state = OpState::Interrupted;
        kept.attempt = 0;
        kept.next_try_ns = None;
        let mut member = first.clone();
        member.op = kept.id;
        member.ord = 0;
        b.push(Write::DelOp(op.id));
        b.push(Write::PutOp(kept.clone()));
        b.push(Write::PutSwapMember(member));
        kept
    }

    /// An interrupted circle's first member (point 6): moved by its
    /// condition to the place it has on the device as soon as that place
    /// is free on Hearth; until then it stays listed and the step waits
    /// with the backoff. Moved or renamed there by someone else, or gone
    /// from the device, it is no longer this operation's: planned again.
    fn swap_interrupted_step(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        m: &SwapMemberRow,
    ) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        // An item that stepped out of a removed folder stands under its
        // transient name outside the folder its base names. Removed by the
        // person now, and planned from there, it was read as moved out on
        // Hearth and came back; so it goes to its place first, which its
        // base then names, and its removal follows from there.
        let stepped_out = m.from_parent != op.target_parent;
        let place = crate::view::local_place(&rec).or_else(|| {
            stepped_out.then(|| crate::view::Place {
                parent: m.to_parent,
                name: m.to_name.clone(),
            })
        });
        let (Some(r), Some(place)) = (rec.remote.clone(), place) else {
            return Ok(Outcome::Done(Vec::new()));
        };
        let aside_parent = self.remote_id(op.target_parent)?;
        let still_aside = r.parent == aside_parent
            && Some(r.name.clone()) == op.target_name.as_deref().map(to_nfc);
        if !still_aside {
            return Ok(Outcome::Done(Vec::new()));
        }
        if stepped_out {
            match self.step_out_next(op.node, place.parent, &place.name)? {
                // What holds its place stays after all: back to where it
                // was, if that is still there, and planned again. Not at
                // the first look: the way back may have been refused just
                // before.
                StepOut::Back if op.attempt > 0 && self.remote_id(m.from_parent)?.is_some() => {
                    return self.swap_turn_back(op.clone(), None);
                }
                StepOut::Back | StepOut::Wait => {
                    return fail(Fail::new(Failure::Retry { after_s: None }));
                }
                StepOut::Go => {}
            }
        }
        let Some(parent) = self.remote_id(place.parent)? else {
            // The person removed the item, and its folder is gone too:
            // nothing to wait for.
            if rec.local.is_none() {
                return Ok(Outcome::Done(Vec::new()));
            }
            return fail(Fail::new(Failure::Retry { after_s: None }));
        };
        if self.inside_on_hearth(op.node, place.parent)?
            || self.remote_name_taken(&parent, &place.name, op.node)?
        {
            return fail(Fail::new(Failure::Retry { after_s: None }));
        }
        let Some(condition) = move_condition(m.condition.as_ref()) else {
            return Ok(Outcome::Done(Vec::new()));
        };
        let req = MoveRequest {
            parent: parent.clone(),
            name: place.name.clone(),
            condition,
        };
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        match self.outside(env)?.remote.move_entry(&r.id, &req, &epochs) {
            Ok(entry) => {
                let mut b = Vec::new();
                if !self.remote_answer_writes(&rec, &entry, &mut b)? {
                    return fail(Fail::replan());
                }
                if let Some(mut s) = rec.synced.clone() {
                    s.parent = place.parent;
                    s.name = to_nfc(&place.name);
                    if entry.hash.is_some() && entry.hash == s.hash {
                        s.remote_etag.clone_from(&entry.etag);
                    }
                    b.push(Write::PutSynced(s));
                }
                Ok(Outcome::Done(b))
            }
            Err(e) => match (classify_remote(&e), e.code()) {
                // A stop, a retry, or 412 `epoch`, whose resync drops the
                // operation (8.1, 6.8).
                (Failure::Retry { .. } | Failure::Stop(_) | Failure::Resync, _) => {
                    fail(Fail::remote(&e))
                }
                // Taken again meanwhile, or locked: it waits on.
                (_, Some(ErrorCode::Exists | ErrorCode::Locked)) => {
                    fail(Fail::new(Failure::Retry { after_s: None }))
                }
                // Its condition failed, and the entry is still under the
                // transient name (edited on the web, R15): still this
                // operation's. The member takes the entry's present
                // condition and the picture its present state, and it
                // waits on, listed (R53 points 6 and 7; review 2026-11-29
                // finding 12). Only an entry moved or renamed away from
                // the transient name is no longer the operation's.
                (_, Some(ErrorCode::Precondition)) => {
                    let present = match e.entry() {
                        Some(x) => Some(x.clone()),
                        None => match self.outside(env)?.remote.entry(&r.id) {
                            Ok(info) => Some(info.entry),
                            Err(e) => match classify_remote(&e) {
                                Failure::Retry { .. } | Failure::Stop(_) => {
                                    return fail(Fail::remote(&e));
                                }
                                _ => None,
                            },
                        },
                    };
                    match present {
                        Some(x)
                            if x.id == r.id
                                && x.parent == r.parent
                                && x.name == r.name
                                && x.kind == r.kind =>
                        {
                            self.take_in_entry(env, op.node, &x)?;
                            let mut updated = m.clone();
                            updated.condition = condition_of(&x);
                            Ok(Outcome::Continue(vec![Write::PutSwapMember(updated)]))
                        }
                        _ => {
                            let mut b = Vec::new();
                            self.feed_round_before_planning(op.node, &mut b)?;
                            Ok(Outcome::Done(b))
                        }
                    }
                }
                // Changed by someone else: no longer this operation's.
                _ => {
                    let mut b = Vec::new();
                    self.feed_round_before_planning(op.node, &mut b)?;
                    Ok(Outcome::Done(b))
                }
            },
        }
    }

    /// Whether another node's picture of Hearth holds this name in this
    /// folder there (as Hearth compares names: NFC, exact case).
    fn remote_name_taken(&self, parent: &RemoteId, name: &str, me: NodeId) -> EngineResult<bool> {
        Ok(self.remote_name_holder(parent, name, me)?.is_some())
    }

    /// The node that does, if one does.
    fn remote_name_holder(
        &self,
        parent: &RemoteId,
        name: &str,
        me: NodeId,
    ) -> EngineResult<Option<NodeId>> {
        let name = to_nfc(name);
        for c in self.store.remote_children(parent)? {
            if c != me
                && self
                    .store
                    .node(c)?
                    .and_then(|x| x.remote)
                    .is_some_and(|x| x.name == name)
            {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }
}

/// What a step that did not go through comes to.
enum Sent {
    /// Retry in place with the backoff (3.10's soon), stop, or resync the
    /// mounts the operation was planned on (412 `epoch`).
    Fail(Box<Fail>),
    /// Hearth refused it (R53 point 4).
    Refused(RemoteError),
    /// An answer that cannot be true (contract 6.6 rule 9): not applied,
    /// the operation is dropped without being sent again, and the mount
    /// (with the one that holds the id, when another does) is resynced.
    Cannot(Option<MountId>),
}
