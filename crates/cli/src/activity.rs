//! The recent activity a desktop app shows: the operations the engine
//! finished, read from its journal of operations in flight.
//!
//! The engine keeps no history of what it did: an operation is a row while
//! it is in flight and is gone when it is done. The host looks at the rows
//! after every step that worked; a row that was there at the last look and
//! is gone now finished, one way or another. It is shown only when the
//! item's state says the operation's effect is there (the content it
//! carried is now the synced content, the item is gone after a removal),
//! and no problem is listed for the item. An operation the engine dropped
//! because the plan changed (a file edited again while it was sent) fails
//! that test and is not shown, and the one that replaced it is.
//!
//! Invariants:
//!
//! - Nothing here changes the engine or its database: every call reads.
//! - `lines` holds at most `ACTIVITY_KEPT` lines, newest first.
//! - `seen` holds only operations of a kind that is shown, and only those
//!   in flight at the last look.
//!
//! What it costs: one read of the journal (the engine's
//! `max_ops_in_flight` rows, 1,000, and at most as many that only wait for a
//! late answer) per step that worked, a path read for
//! each operation when it is first seen and when it ends. The engine's
//! planning pass, which writes operations, is a step of its own
//! (`Engine::step`: a pass returns before any operation runs), so an
//! operation is in the journal at the look after the step that planned
//! it, however quickly it then runs.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use hearth_sync_core::ids::{MountId, NodeId, OpId};
use hearth_sync_core::store::{Store, StoreResult};
use hearth_sync_core::tree::{MountRow, OpKind, OpRow, Subject};
use hearth_sync_core::view;

use crate::status::{ACTIVITY_KEPT, ActivityKind, ActivityLine};

/// An operation in flight at the last look, of a kind that is shown.
struct Seen {
    kind: OpKind,
    node: NodeId,
    /// The content it carries, for uploads and downloads.
    hash: Option<hearth_sync_core::ids::Hash>,
    /// Its item's path when it was first seen: the only one a removal
    /// still has once it is done.
    path: Option<String>,
}

/// The finished operations, and the ones in flight they are found among.
#[derive(Default)]
pub(crate) struct Activity {
    seen: HashMap<OpId, Seen>,
    lines: VecDeque<ActivityLine>,
}

/// What a kind of operation is shown as; none for the kinds that are
/// not shown (folders made or removed, a circle of renames carried
/// through: the files' own lines say enough).
fn shown_as(kind: OpKind) -> Option<ActivityKind> {
    match kind {
        OpKind::Upload | OpKind::UploadNew => Some(ActivityKind::Uploaded),
        OpKind::Download => Some(ActivityKind::Downloaded),
        OpKind::MoveLocal | OpKind::MoveRemote => Some(ActivityKind::Moved),
        OpKind::DeleteLocal | OpKind::DeleteRemote | OpKind::DeleteRemoteFolder => {
            Some(ActivityKind::Removed)
        }
        OpKind::ConflictAsideLocal | OpKind::ConflictAsideRemote => Some(ActivityKind::Conflict),
        OpKind::MkdirLocal
        | OpKind::MkdirRemote
        | OpKind::RemoveLocalFolder
        | OpKind::SwapRemote => None,
    }
}

/// Items' paths from the root as people read them, for one look at the
/// store: the place on disk, else where Hearth has the item. The mounts,
/// needed only for the second, are read once per `Paths` and only when
/// first needed (the review of 2026-12-15, finding 5).
pub(crate) struct Paths<'a> {
    store: &'a dyn Store,
    mounts: Option<BTreeMap<MountId, MountRow>>,
}

impl<'a> Paths<'a> {
    /// Paths read from `store`.
    pub(crate) fn new(store: &'a dyn Store) -> Paths<'a> {
        Paths {
            store,
            mounts: None,
        }
    }

    /// The path of `node`; none while neither side's is known.
    ///
    /// # Errors
    ///
    /// The store's, from its reads.
    pub(crate) fn of(&mut self, node: NodeId) -> StoreResult<Option<String>> {
        if let Some(p) = view::local_path(self.store, node)? {
            return Ok(Some(p.display()));
        }
        if self.mounts.is_none() {
            self.mounts = Some(
                self.store
                    .mounts()?
                    .into_iter()
                    .map(|m| (m.id.clone(), m))
                    .collect(),
            );
        }
        // Set just above; the `else` is never taken.
        let Some(mounts) = self.mounts.as_ref() else {
            return Ok(None);
        };
        Ok(view::remote_path(self.store, mounts, node)?.map(|parts| parts.join("/")))
    }
}

impl Activity {
    /// The lines, newest first.
    pub(crate) fn lines(&self) -> Vec<ActivityLine> {
        self.lines.iter().cloned().collect()
    }

    /// Looks at the journal: notes the operations new since the last look
    /// and adds a line for each one that finished with its effect in
    /// place. `now_s` is the time stamped on new lines. Answers the
    /// nodes a download or a move put in place in this look (for the
    /// received conflict copies, `crate::received`).
    ///
    /// # Errors
    ///
    /// The store's, from its reads; nothing was changed then, and the
    /// next look sees the same.
    pub(crate) fn look(&mut self, store: &dyn Store, now_s: i64) -> StoreResult<Vec<NodeId>> {
        let mut placed = Vec::new();
        let ops = store.ops()?;
        let mut paths = Paths::new(store);
        let now: HashSet<OpId> = ops.iter().map(|o| o.id).collect();
        // Ended since the last look, lowest id (the oldest) first, so that
        // the newest lands on top.
        let mut ended: Vec<OpId> = self
            .seen
            .keys()
            .filter(|id| !now.contains(id))
            .copied()
            .collect();
        ended.sort_unstable();
        for id in ended {
            if let Some(seen) = self.seen.remove(&id)
                && let Some(line) = finished(store, &mut paths, &seen, now_s)?
            {
                if matches!(line.kind, ActivityKind::Downloaded | ActivityKind::Moved) {
                    placed.push(seen.node);
                }
                self.push(line);
            }
        }
        for op in &ops {
            if self.seen.contains_key(&op.id) {
                continue;
            }
            if let Some(seen) = first_sight(&mut paths, op)? {
                self.seen.insert(op.id, seen);
            }
        }
        Ok(placed)
    }

    /// Adds a line on top, dropping the oldest past the limit.
    fn push(&mut self, line: ActivityLine) {
        self.lines.push_front(line);
        self.lines.truncate(ACTIVITY_KEPT);
    }
}

/// What is kept of an operation seen for the first time; none for a kind
/// that is not shown.
fn first_sight(paths: &mut Paths<'_>, op: &OpRow) -> StoreResult<Option<Seen>> {
    if shown_as(op.kind).is_none() {
        return Ok(None);
    }
    Ok(Some(Seen {
        kind: op.kind,
        node: op.node,
        hash: op.expect_hash,
        path: paths.of(op.node)?,
    }))
}

/// The line for an operation that left the journal, if its effect is in
/// place (see the module's text); none otherwise.
fn finished(
    store: &dyn Store,
    paths: &mut Paths<'_>,
    seen: &Seen,
    now_s: i64,
) -> StoreResult<Option<ActivityLine>> {
    let Some(kind) = shown_as(seen.kind) else {
        return Ok(None);
    };
    if store.problem(&Subject::Node(seen.node))?.is_some() {
        return Ok(None);
    }
    let rec = store.node(seen.node)?;
    let in_place = match seen.kind {
        OpKind::Upload | OpKind::UploadNew | OpKind::Download => {
            rec.as_ref()
                .and_then(|r| r.synced.as_ref())
                .is_some_and(|s| {
                    // An operation that names its content is done when that
                    // content is the synced one; one that names none (a copy
                    // on Hearth's side) when there is a synced record at all.
                    seen.hash.is_none() || s.hash == seen.hash
                })
        }
        OpKind::MoveLocal | OpKind::MoveRemote => rec.as_ref().is_some_and(|r| r.synced.is_some()),
        OpKind::DeleteLocal => rec.as_ref().is_none_or(|r| r.local.is_none()),
        OpKind::DeleteRemote | OpKind::DeleteRemoteFolder => {
            rec.as_ref().is_none_or(|r| r.remote.is_none())
        }
        OpKind::ConflictAsideLocal | OpKind::ConflictAsideRemote => rec.is_some(),
        OpKind::MkdirLocal
        | OpKind::MkdirRemote
        | OpKind::RemoveLocalFolder
        | OpKind::SwapRemote => false,
    };
    if !in_place {
        return Ok(None);
    }
    // Where it is now (a download's file has its place only now, a move's
    // its new one); a removal keeps the path it had.
    let path = match kind {
        ActivityKind::Removed => seen.path.clone(),
        _ => paths.of(seen.node)?.or_else(|| seen.path.clone()),
    };
    Ok(path.map(|path| ActivityLine {
        path,
        kind,
        at: now_s,
    }))
}
