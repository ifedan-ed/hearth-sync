//! What one engine step did to a disk, and to Hearth, as the
//! mass-change guard counts it (sync.md 3.11, 3.17 R1) and as the rule
//! "one visible change per step" of docs/model-needs.md reads it.
//!
//! Invariants:
//! - A disk has no ids, so a step is read by its shape: the paths it
//!   removed, added and changed. One visible change is one of the shapes
//!   of [`DiskChange`]; anything else is [`DiskChange::Several`].
//! - A loss is counted per path, never netted against equal content
//!   elsewhere (the review of 2026-11-28, finding 9: sixty overwrites
//!   passed, each cancelled by a copy arriving at another path in the
//!   same step). Only two shapes keep a content that leaves a path: the
//!   move of that very item, and a replace that keeps the old content as
//!   a conflict copy ("A replace that keeps both versions under visible
//!   names does not count", 3.11).
//! - On Hearth, whose entries carry ids (R50), a file counts when its
//!   entry is gone or holds another content after the step, wherever
//!   the entry moved.

use std::collections::BTreeSet;

use crate::name::parse_conflict_name;
use crate::tree::{EntryId, Hash, Kind, PathTree, base_name, is_within};

/// The shape of one step's change to a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskChange {
    /// Nothing changed.
    None,
    /// One item (a file, or a folder with all in it) moved from one path
    /// to another, unchanged.
    Moved {
        /// Where it was.
        from: String,
        /// Where it is.
        to: String,
    },
    /// One item was made (a file put in place, a folder made, or a
    /// folder with what is in it).
    Added,
    /// One item was taken away, with all in it.
    Removed,
    /// The item at `path` changed its content or kind (what was in it
    /// leaving or arriving with it); with `copy`, its old content was
    /// kept at that new path, a conflict copy (3.5.1, 3.7 step 5).
    Replaced {
        /// The path whose content changed.
        path: String,
        /// The new path that holds the old content, if any.
        copy: Option<String>,
    },
    /// More than one visible change: a runner that shares a step between
    /// two of them breaks docs/model-needs.md.
    Several,
}

/// Reads what changed from `before` to `after`, both disks by path.
#[must_use]
pub fn disk_change(before: &PathTree, after: &PathTree) -> DiskChange {
    let removed: Vec<&String> = before
        .entries
        .keys()
        .filter(|p| !after.entries.contains_key(*p))
        .collect();
    let added: Vec<&String> = after
        .entries
        .keys()
        .filter(|p| !before.entries.contains_key(*p))
        .collect();
    let changed: Vec<&String> = before
        .entries
        .iter()
        .filter(|(p, k)| after.entries.get(*p).is_some_and(|now| now != *k))
        .map(|(p, _)| p)
        .collect();
    match (removed.is_empty(), added.is_empty(), changed.len()) {
        (true, true, 0) => DiskChange::None,
        (false, false, 0) => moved(before, after, &removed, &added),
        (true, false, 0) if one_top(&added).is_some() => DiskChange::Added,
        (false, true, 0) if one_top(&removed).is_some() => DiskChange::Removed,
        (_, _, 1) => replaced(before, after, changed[0], &removed, &added),
        _ => DiskChange::Several,
    }
}

/// The one path all of `paths` lie at or below (the shortest of them),
/// if there is one.
fn one_top<'a>(paths: &[&'a String]) -> Option<&'a String> {
    let top = paths.iter().min_by_key(|p| p.len())?;
    paths.iter().all(|p| is_within(p, top)).then_some(*top)
}

/// One item moved: everything removed lies under one top, everything
/// added under another, and each added path holds what the removed path
/// it stands for held.
fn moved(
    before: &PathTree,
    after: &PathTree,
    removed: &[&String],
    added: &[&String],
) -> DiskChange {
    let (Some(from), Some(to)) = (one_top(removed), one_top(added)) else {
        return DiskChange::Several;
    };
    let same = removed.len() == added.len()
        && removed.iter().all(|p| {
            let there = format!("{to}{}", &p[from.len()..]);
            after.entries.get(&there) == before.entries.get(*p)
        });
    if same {
        DiskChange::Moved {
            from: from.clone(),
            to: to.clone(),
        }
    } else {
        DiskChange::Several
    }
}

/// One item replaced at `path`: what left or arrived did so below it (a
/// change of kind), and at most one new path elsewhere holds the old
/// file content under a conflict copy's name.
fn replaced(
    before: &PathTree,
    after: &PathTree,
    path: &str,
    removed: &[&String],
    added: &[&String],
) -> DiskChange {
    if !removed.iter().all(|p| is_within(p, path)) {
        return DiskChange::Several;
    }
    let elsewhere: Vec<&&String> = added.iter().filter(|p| !is_within(p, path)).collect();
    match elsewhere.as_slice() {
        [] => DiskChange::Replaced {
            path: path.to_string(),
            copy: None,
        },
        [copy] => {
            let old = before.get(path).and_then(Kind::hash);
            let kept = after.get(copy).and_then(Kind::hash);
            if old.is_some() && old == kept && parse_conflict_name(base_name(copy)).is_some() {
                DiskChange::Replaced {
                    path: path.to_string(),
                    copy: Some((**copy).clone()),
                }
            } else {
                DiskChange::Several
            }
        }
        _ => DiskChange::Several,
    }
}

/// The files of a disk that lost their content at this step, counted
/// per path (3.11, R1): (path, the content that left it). Nothing for a
/// move of the item or a replace that keeps the old content as a
/// conflict copy; every path otherwise, also in a step of several
/// changes (which [`disk_change`] reports as the runner's slip).
#[must_use]
pub fn disk_losses(before: &PathTree, after: &PathTree) -> Vec<(String, Hash)> {
    match disk_change(before, after) {
        DiskChange::None
        | DiskChange::Moved { .. }
        | DiskChange::Added
        | DiskChange::Replaced { copy: Some(_), .. } => Vec::new(),
        DiskChange::Removed | DiskChange::Replaced { copy: None, .. } | DiskChange::Several => {
            before
                .entries
                .iter()
                .filter_map(|(p, k)| {
                    let h = k.hash()?;
                    (after.hash_at(p) != Some(h)).then(|| (p.clone(), h.clone()))
                })
                .collect()
        }
    }
}

/// The entries of Hearth that lost their file content at this step, by
/// id (R50): (the entry's path before the step, the content). An entry
/// that moved keeps its content wherever it is; one that is gone, or
/// holds another content, lost it.
#[must_use]
pub fn hearth_losses(before: &PathTree, after: &PathTree) -> Vec<(String, Hash)> {
    let now: BTreeSet<(EntryId, &Hash)> = after
        .ids
        .iter()
        .filter_map(|(p, id)| after.hash_at(p).map(|h| (*id, h)))
        .collect();
    before
        .entries
        .iter()
        .filter_map(|(p, k)| {
            let h = k.hash()?;
            let kept = before.id_at(p).is_some_and(|id| now.contains(&(id, h)));
            (!kept).then(|| (p.clone(), h.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(entries: &[(&str, Option<&str>)]) -> PathTree {
        let mut t = PathTree::new();
        for (p, h) in entries {
            let kind = match h {
                Some(h) => Kind::File {
                    hash: (*h).into(),
                    mtime: 0,
                },
                None => Kind::Folder,
            };
            t.entries.insert((*p).into(), kind);
        }
        t
    }

    #[test]
    fn one_move_keeps_its_contents_and_two_moves_are_several() {
        let before = tree(&[("d", None), ("d/a", Some("c1")), ("b", Some("c2"))]);
        let after = tree(&[("e", None), ("e/a", Some("c1")), ("b", Some("c2"))]);
        assert_eq!(
            disk_change(&before, &after),
            DiskChange::Moved {
                from: "d".into(),
                to: "e".into()
            }
        );
        assert_eq!(disk_losses(&before, &after), Vec::new());
        let both = tree(&[("e", None), ("e/a", Some("c1")), ("x", Some("c2"))]);
        assert_eq!(disk_change(&before, &both), DiskChange::Several);
        assert_eq!(disk_losses(&before, &both).len(), 2);
    }

    /// Finding 9's shape: an overwrite and a copy of the old content at
    /// another, ordinary name in one step count the overwrite.
    #[test]
    fn an_overwrite_is_not_cancelled_by_its_content_arriving_elsewhere() {
        let before = tree(&[("n", Some("c1"))]);
        let after = tree(&[("n", Some("c2")), ("m", Some("c1"))]);
        assert_eq!(disk_change(&before, &after), DiskChange::Several);
        assert_eq!(
            disk_losses(&before, &after),
            vec![("n".into(), "c1".into())]
        );
    }

    #[test]
    fn a_replace_that_keeps_a_conflict_copy_counts_nothing() {
        let before = tree(&[("n.txt", Some("c1"))]);
        let copy = "n (conflict Lap, 2026-11-25 14.04.02).txt";
        let after = tree(&[("n.txt", Some("c2")), (copy, Some("c1"))]);
        assert_eq!(
            disk_change(&before, &after),
            DiskChange::Replaced {
                path: "n.txt".into(),
                copy: Some(copy.into())
            }
        );
        assert_eq!(disk_losses(&before, &after), Vec::new());
        let plain = tree(&[("n.txt", Some("c2"))]);
        assert_eq!(disk_losses(&before, &plain).len(), 1);
    }

    #[test]
    fn hearth_counts_by_entry() {
        let mut before = tree(&[("a", Some("c1")), ("b", Some("c1"))]);
        before.ids.insert("a".into(), 1);
        before.ids.insert("b".into(), 2);
        // `a` moved to `x`; `b` deleted while a new entry of its content
        // arrives at `y`.
        let mut after = tree(&[("x", Some("c1")), ("y", Some("c1"))]);
        after.ids.insert("x".into(), 1);
        after.ids.insert("y".into(), 3);
        assert_eq!(
            hearth_losses(&before, &after),
            vec![("b".into(), "c1".into())]
        );
    }
}
