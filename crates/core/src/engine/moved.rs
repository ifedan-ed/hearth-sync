//! The old places of the folders the engine moved itself, so that news of
//! a change told under a path that the engine's own rename has since
//! changed is read where the folder is now.
//!
//! Why: a watcher tells a folder some time after the change in it (the
//! quiet period, up to 5 s), and some watchers can only name the path as
//! it was when the change happened. If the engine renamed that folder in
//! between (following Hearth's move, or stepping it aside), the path
//! named no longer exists: the news fell on the nearest folder the tree
//! knows above it, whose read finds the moved folder exactly as the
//! engine recorded it, and nothing looked inside. What the person had
//! saved, added or removed in the folder just before the engine's rename
//! then waited, unsent and unlisted, for the next full scan. The engine
//! does not lean on the host for this: it made the move, so it knows
//! where the news belongs.
//!
//! What it keeps true:
//!
//! - Every folder the engine renamed on the disk since the start (a
//!   local move, a step aside) has its old path here with its node,
//!   until a full scan that began after the rename has read every
//!   folder: that scan has looked into the folder at its new place, so
//!   no news of the old path can tell anything more.
//! - A hint is read at the path it names, as always, and also at every
//!   place its path leads to through these old places (the folder may
//!   have been moved more than once, and a folder above it too). The
//!   place named is read as well because the person may have made
//!   something new there since.
//! - Each old place leads a hint on once, so following it ends whatever
//!   the folders' places are now (E115: a folder moved to a place inside
//!   its own old place led to a longer path at every turn, for ever).
//! - In memory only. A start begins with a full scan (`start_recover`),
//!   which is the same end as above for every move made before it.
//! - An old place may outlive its node until that full scan: it is only
//!   ever asked where its folder is now, and a folder the tree no longer
//!   has is nowhere, so it leads nowhere and no write is made for it.
//! - The node, not the new path, is kept: where the folder is now is
//!   asked of the tree when a hint comes, so a later move of it, by
//!   anyone, needs no bookkeeping here.

use std::collections::BTreeSet;

use crate::ids::NodeId;
use crate::names::{LocalPath, NameKey, name_key};
use crate::store::Store;
use crate::view;

use super::Engine;

/// A folder the engine renamed, by the path it had before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MovedFolder {
    /// The old path, as the keys the volume compares names by (a hint
    /// may spell a name as the volume holds it or as the person typed
    /// it; `hint_at` resolves by the same keys).
    from: Vec<NameKey>,
    /// The folder.
    node: NodeId,
    /// `Engine::full_scans_begun` when it was renamed: a full scan with a
    /// higher number began after the rename.
    scans_begun: u64,
}

impl<S: Store> Engine<S> {
    /// Remembers that the engine itself renamed the folder `node` away
    /// from `from`. A path with a name the volume gives no key (not
    /// UTF-8) is not remembered: no hint for it can be followed either.
    pub(super) fn note_folder_moved_by_the_engine(&mut self, from: &LocalPath, node: NodeId) {
        let Some(keys) = from
            .0
            .iter()
            .map(|n| name_key(n, &self.cfg.volume))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let scans_begun = self.full_scans_begun;
        self.old_places.push(MovedFolder {
            from: keys,
            node,
            scans_begun,
        });
    }

    /// Forgets the moves a finished full scan has read over: those made
    /// before that scan (number `done`) began. One made while it ran
    /// stays for the next, since the scan may have passed the folder's
    /// place before the rename. (No run can tell this half today, mutant
    /// MH5: the engine renames a folder only in an operation's step, and
    /// a running engine takes an operation (`op_work`) only after
    /// `scan_work` found the queue empty, which ends the full scan
    /// first; between the reads of a scan that confirms a delete it steps
    /// files' transfers alone (`choose_transfer`), and R24's window runs
    /// downloads and removals only: neither renames a folder. So no
    /// folder is ever renamed while a full scan runs, and a scan's word
    /// that an item is gone rests on that. The rule here is kept as it
    /// would be needed if that order ever changed.)
    pub(super) fn forget_moves_read_by_a_full_scan(&mut self, done: u64) {
        self.old_places.retain(|m| m.scans_begun >= done);
    }

    /// The places a hint for `path` also belongs to: where each folder
    /// the engine moved away from a place on that path is now, with the
    /// rest of the path below it. Followed step by step, because the
    /// place found may itself lie under another old place (a folder
    /// moved twice, or a folder above it moved after it); every place
    /// passed is returned, and the walk ends when it finds no old place
    /// or comes to a place it has been at (a folder the engine renamed
    /// and renamed back leads to itself, two it exchanged to each
    /// other). The place named may be among them; it is queued once.
    ///
    /// An old place is followed once in a walk. It answers with where
    /// its folder is now, so it has nothing more to tell about the path
    /// it gave; and where that is inside the old place itself (`A` moved
    /// into `B`, then `B` to `A`: the first folder is now at `A/A2`), the
    /// path it gave begins with it again and grows by `A2` at every turn.
    /// No place then comes twice, and the walk took all memory (E115).
    pub(super) fn places_now_of_a_hint(&self, path: &LocalPath) -> Vec<LocalPath> {
        let mut found: Vec<LocalPath> = Vec::new();
        // Speed only, for every hint of a run in which the engine moved
        // no folder: the walk below finds nothing in an empty list
        // either (mutant MH9).
        if self.old_places.is_empty() {
            return found;
        }
        let mut followed = BTreeSet::new();
        let mut cur = path.clone();
        while let Some((at, next)) = self.one_move_on(&cur, &followed) {
            followed.insert(at);
            if found.contains(&next) {
                break;
            }
            found.push(next.clone());
            cur = next;
        }
        found
    }

    /// `path` with the longest old place it begins with replaced by where
    /// that folder is now, and which old place that is (its index in
    /// `old_places`); those in `followed` are passed over. None when it
    /// begins with no other (or that folder has no place on the disk any
    /// more).
    fn one_move_on(
        &self,
        path: &LocalPath,
        followed: &BTreeSet<usize>,
    ) -> Option<(usize, LocalPath)> {
        // The keys of the path's names, as far as the volume gives them.
        let keys: Vec<NameKey> = path
            .0
            .iter()
            .map_while(|n| name_key(n, &self.cfg.volume))
            .collect();
        // The length of the old place, its index, and the path it gives.
        let mut best: Option<(usize, usize, LocalPath)> = None;
        for (at, m) in self.old_places.iter().enumerate() {
            if followed.contains(&at)
                || !keys.starts_with(&m.from)
                || best.as_ref().is_some_and(|(n, _, _)| *n >= m.from.len())
            {
                continue;
            }
            let Ok(Some(now)) = view::local_path(&self.store, m.node) else {
                continue;
            };
            let old = LocalPath(path.0[..m.from.len()].to_vec());
            let Some(moved) = path.moved(&old, &now) else {
                continue;
            };
            best = Some((m.from.len(), at, moved));
        }
        best.map(|(_, at, p)| (at, p))
    }
}
