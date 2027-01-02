//! Whole files sent with no answer, which Hearth may still carry out (E153).
//!
//! Hearth goes on with a request when the one who asked is gone, so a feed
//! round that does not show the file is no proof that nothing was made.
//! Taken for one, a file the person had moved or removed meanwhile came back
//! at its old place as somebody else's. So such an upload, once its file is
//! no longer as it was sent, stays in the journal for `WAIT_S` after its
//! answer was lost (after a start: after the start). If the write shows in
//! that time, it is the device's own (`Engine::own_write_settled`), and the
//! person's move, edit or removal follows it.
//!
//! - Nothing is asked of Hearth for it: the operation sleeps, and the
//!   ordinary feed wakes it when it brings something to its place. The feed
//!   is read once more at the end.
//! - A request that never left the device (`RemoteError::NotSent`) and one
//!   that was answered make nobody wait. A file still as it was sent is sent
//!   again without waiting.
//! - The wait ends when the write can no longer be made: another entry has
//!   the name, the content was replaced, the folder is gone.
//! - An exact match is no proof either: another device may put the same file
//!   there. So where the file is gone here and a removal would follow, an
//!   entry is taken only if its time is the one sent too and the mount has a
//!   trash, in the first round as later (`may_be_taken`). Storage that is not
//!   Hearth's own may change a file's time: nothing is removed there.
//!   Otherwise the entry comes down. The time sent is in the operation's row
//!   (`OpRow::sent_mtime_us`), so a start knows it too.
//! - Sleeping operations are not counted in the operations budget, or a
//!   thousand of them would stop everything else. At most as many as the
//!   budget itself are left out, so the journal never holds more than twice
//!   the budget.

use std::collections::BTreeSet;

use super::{Engine, EngineResult, secs};
use crate::ids::{NodeId, OpId, RemoteId};
use crate::names::to_nfc;
use crate::store::{Store, Write};
use crate::tree::{LocalRow, MountKind, OpKind, OpRow, OpState, RemoteRow};

/// How long a write may still show. In two traces of the real stage it was
/// carried out 2.0 and 4.8 s after the first feed of the new start.
const WAIT_S: u64 = 60;

/// Where a write shows when Hearth has carried it out.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Place {
    /// A new file: its folder on Hearth and its name there.
    New(RemoteId, String),
    /// New content of this node's file.
    Content(NodeId),
}

/// What becomes of an upload whose write does not show
/// (`Engine::wait_for_late_write`).
pub(super) enum Wait {
    /// It sleeps until this time of the timeline, or until something shows.
    Until(i64),
    /// Its time is over: the feed is read once more, now.
    LastLook,
    /// It was not made, or can no longer be: the node is planned again.
    Over,
}

/// An upload whose answer was lost. In memory: the time counts anew from a
/// start.
#[derive(Clone, Debug)]
pub(super) struct Unanswered {
    /// When the wait ends, on the timeline.
    until_ns: i64,
    /// The wait is over, and the feed is read for the last time.
    last_look: bool,
    /// Where it sleeps for the write to show; none while it does not.
    asleep: Option<Place>,
}

impl<S: Store> Engine<S> {
    /// An upload's request went out and no answer came; or it may have, in
    /// the run before this one. `sent` is the file as it is known now: while
    /// its content is the one sent, its time is noted in the operation, which
    /// the caller writes.
    pub(super) fn note_unanswered(&mut self, op: &mut OpRow, sent: Option<&LocalRow>, now: i64) {
        if !whole_upload(op) {
            return;
        }
        if let Some(l) = sent.filter(|l| l.hash.is_some() && l.hash == op.expect_hash) {
            op.sent_mtime_us = Some(l.mtime_ns.div_euclid(1000));
        }
        let u = Unanswered {
            until_ns: now.saturating_add(secs(WAIT_S)),
            last_look: false,
            asleep: None,
        };
        self.unanswered.insert(op.id, u);
    }

    /// The feed was read and does not show this upload's write, and its
    /// file is no longer as it was sent.
    pub(super) fn wait_for_late_write(&mut self, op: &OpRow, now: i64) -> EngineResult<Wait> {
        if !whole_upload(op) || !self.unanswered.contains_key(&op.id) {
            return Ok(Wait::Over);
        }
        let place = self.where_it_may_show(op)?;
        let (Some(place), Some(u)) = (place, self.unanswered.get_mut(&op.id)) else {
            self.unanswered.remove(&op.id);
            return Ok(Wait::Over);
        };
        let next = if now < u.until_ns {
            u.asleep = Some(place);
            Wait::Until(u.until_ns)
        } else if !u.last_look {
            u.last_look = true;
            u.asleep = None;
            Wait::LastLook
        } else {
            self.unanswered.remove(&op.id);
            return Ok(Wait::Over);
        };
        // Settled by a round begun after this one.
        self.settled_ops.remove(&op.id);
        self.awaiting_echo.insert(op.id, self.ids.round);
        Ok(next)
    }

    /// The place where the upload's write would show, or none when Hearth
    /// would refuse it now.
    fn where_it_may_show(&self, op: &OpRow) -> EngineResult<Option<Place>> {
        let Some(rec) = self.store.node(op.node)? else {
            return Ok(None);
        };
        if !self.mount_of(&rec)?.is_some_and(|m| m.selected) {
            return Ok(None);
        }
        if op.kind == OpKind::Upload {
            let unchanged = match (&rec.remote, &rec.synced) {
                (Some(r), Some(s)) => r.etag == s.remote_etag,
                _ => false,
            };
            return Ok(unchanged.then_some(Place::Content(op.node)));
        }
        let (Some(parent), Some(name)) = (op.target_parent, &op.target_name) else {
            return Ok(None);
        };
        let Some(folder) = self.store.node(parent)?.and_then(|r| r.remote) else {
            return Ok(None);
        };
        let name = to_nfc(name);
        let free = rec.remote.is_none()
            && self
                .store
                .remote_children_named(&folder.id, &name)?
                .is_empty();
        Ok(free.then_some(Place::New(folder.id, name)))
    }

    /// Whether an entry that is what the upload sent may be taken for its
    /// write (the module's text). `l` is the file on the device.
    pub(super) fn may_be_taken(
        &self,
        op: &OpRow,
        l: Option<&LocalRow>,
        r: &RemoteRow,
    ) -> EngineResult<bool> {
        if l.is_some() || !matches!(op.kind, OpKind::Upload | OpKind::UploadNew) {
            return Ok(true);
        }
        Ok(op.sent_mtime_us == Some(r.mtime_us)
            && self.store.mounts()?.iter().any(|m| {
                m.id == r.mount
                    && m.trash
                    && !matches!(m.kind, MountKind::External | MountKind::Remote)
            }))
    }

    /// Takes from a batch what it says to the operations asleep: one that
    /// left the journal is forgotten, and a picture of Hearth's may be the
    /// write one of them waits for (`wake_late_writes`).
    pub(super) fn note_for_late_writes(&mut self, batch: &[Write]) {
        if self.unanswered.is_empty() {
            return;
        }
        for w in batch {
            match w {
                Write::DelOp(id) => {
                    self.unanswered.remove(id);
                }
                Write::PutRemote(r) => {
                    self.late_shown.insert(Place::Content(r.node));
                    if let Some(p) = &r.parent {
                        self.late_shown
                            .insert(Place::New(p.clone(), r.name.clone()));
                    }
                }
                Write::DelRemote(n) => {
                    self.late_shown.insert(Place::Content(*n));
                }
                _ => {}
            }
        }
    }

    /// Steps the operations at whose place something was brought since.
    pub(super) fn wake_late_writes(&mut self) -> EngineResult<()> {
        let shown: BTreeSet<Place> = std::mem::take(&mut self.late_shown);
        if shown.is_empty() {
            return Ok(());
        }
        let woken: Vec<OpId> = self
            .unanswered
            .iter_mut()
            .filter(|(_, u)| u.asleep.as_ref().is_some_and(|p| shown.contains(p)))
            .map(|(id, u)| {
                u.asleep = None;
                *id
            })
            .collect();
        let mut b = Vec::new();
        for id in woken {
            if let Some(mut op) = self.store.op(id)? {
                op.next_try_ns = None;
                b.push(Write::PutOp(op));
            }
        }
        if b.is_empty() {
            return Ok(());
        }
        self.commit(b)
    }

    /// How many operations count in the operations budget (the module's
    /// text).
    pub(super) fn ops_in_budget(&self) -> EngineResult<usize> {
        let asleep = self
            .unanswered
            .values()
            .filter(|u| u.asleep.is_some())
            .count();
        let left_out = asleep.min(self.cfg.max_ops_in_flight);
        Ok(self.store.op_count()?.saturating_sub(left_out))
    }
}

/// Whether the operation sends a whole file in one request, and no session
/// of it is open.
fn whole_upload(op: &OpRow) -> bool {
    matches!(op.kind, OpKind::Upload | OpKind::UploadNew) && op.state == OpState::Planned
}
