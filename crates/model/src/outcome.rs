//! The settled outcome: what must be true when a run has settled, beyond
//! the per-step guarantees.
//!
//! Two statements, one exact and one general:
//!
//! - The exact one. Between two settled points where at most one device
//!   changed anything, and that device was offline from the start of the
//!   window until every web change was made, the documents fix the
//!   outcome completely: it is [`reconcile`] of the synced tree, that
//!   device's tree and Hearth's tree (sync.md 3.5; 7.2 "every decision
//!   matches the reference model"). Every other device then holds Hearth's
//!   tree as its volume allows. The checker computes it and compares.
//! - The general one, for every window (several devices changing at
//!   once, faults, restores): the order in which devices reach Hearth is
//!   not fixed, so the outcome is a set, described by versions. Each
//!   content a person made is "live" until a person who saw it replaced
//!   or deleted it. At a settled point every live content is somewhere
//!   people can see it (on Hearth, on a device as a listed item or under
//!   a name outside sync, or in `.hearthsync/recovered/` listed
//!   `recovered`): that is I1. And Hearth holds no content that is not
//!   live: a delete or an edit a person made against what they saw is
//!   never undone (I7, "the settled outcome"). Which version keeps the
//!   name and which becomes the copy is free; I9 bounds the copies: no
//!   content is on Hearth more often than people made it.
//!
//! The general statement is how the model "accepts the allowed set":
//! every interleaving the documents allow satisfies it, and losing,
//! duplicating or resurrecting a version breaks it.
//!
//! Invariants of this module:
//!
//! - Both checks read a [`Trace`] and nothing else, and never panic on
//!   one.
//! - The exact check judges a window only when the documents fix its
//!   outcome completely; every other window is left to the general
//!   check, never judged by a guess. What makes a window inexact is
//!   listed where the window is followed ([`exact_windows`]).
//! - In the general check a content may stay on Hearth after a person
//!   replaced or deleted it only by a named rule (rights, a refused or
//!   denied path, a name Hearth refuses, a resync without history, R8);
//!   each is commented where it is granted, and nothing else grants it.
//!   An allowance lasts to the next settled point and no longer.
//! - Liveness is counted per content and never goes below zero; it is
//!   brought down to what is visible only at a settled point. A file is
//!   retired once however many people replace it: by Hearth's entry
//!   where the trace names it (R50).
//! - A device rename from a name inside sync to one outside it is the
//!   person's delete for sync (R21 part 2), and retires what it takes
//!   out as a delete would, with the rights a delete needs; renamed back
//!   out, the file is a new version (a creation), except where its
//!   engine never saw the first rename: that is a move, and what the
//!   first rename retired is live again, unless another person deleted
//!   or replaced the same file meanwhile. What is replaced or deleted
//!   out there afterwards retires nothing more.

use std::collections::{BTreeMap, BTreeSet};

use crate::apply::{Namespace, apply_act, lookup};
use crate::check::{Guarantee, Violation, act_content, find_on_side, side_key, side_tree};
use crate::listing::Listings;
use crate::name::name_key;
use crate::reconcile::{DeviceContext, MountRule, Settled, perms, reconcile};
use crate::scenario::{Act, AdminOp, FaultOp, Side};
use crate::trace::{
    EngineAction, Event, ListedAt, Outcome, Request, RequestKind, RootState, Shared, Snapshot,
    Trace, WriteOp,
};
use crate::tree::{EntryId, Hash, IdTree, Kind, NodeId, PathTree, is_within, nfc_path};

/// The folders device `d` keeps local and lists so, in NFC, with whether
/// the hold keeps content too: refused `e2ee_required` (contract (p): the
/// move into it waits, and an edit after the move with it) holds all that
/// its person changed inside it; one shut out at a mount's place (the
/// lead's `mount_place_taken`) holds names and moves, never unsent
/// content (the lead's ruling on seed 14152, "Holds keep names and moves,
/// never unsent content"): there only a delete waits, and an edit is sent.
/// The mount's own folder waiting at its old place while the mount waits
/// for the person's folder (probe B) holds nothing of the content either,
/// by the same ruling (seed 14152's acceptance is withdrawn).
fn local_folders_held(d: &crate::trace::DeviceView) -> Vec<(String, bool)> {
    d.listed
        .iter()
        .filter_map(|(at, why)| match at {
            ListedAt::Device(p) if why == "e2ee_required" => Some((nfc_path(p), true)),
            ListedAt::Device(p) if why == "mount_place_taken" => Some((nfc_path(p), false)),
            _ => None,
        })
        .collect()
}

/// Runs the settled-outcome checks over a trace.
#[must_use]
pub fn check_outcomes(trace: &Trace) -> Vec<Violation> {
    let mut out = check_versions(trace);
    out.extend(check_exact(trace));
    out
}

/// Live files by content: how many files people made with each content
/// that no person has since replaced or deleted. A count, not a set: a
/// copy is a second live file with the same content, and editing one of
/// the two retires only that one.
type Live = BTreeMap<Hash, usize>;

/// The folders mounts left behind (R6): each place (NFC) to the identity
/// of the mount that left from it (`MountView::id`). The folder stays the
/// departed mount's until that very mount is back at that place: one
/// that returns elsewhere (contract (o): its place was taken) leaves it
/// as it is, and another mount placed there is "something else" (R6; the
/// lead's Q3; the third review's finding 6).
type Departed = BTreeMap<String, String>;

/// Whether the device path `path` is inside a folder a mount left behind
/// (`departed`) that is not back in `before`: the mount Hearth has at
/// that place, if any, is not the one that left (a restore may bring it
/// back while `away` still keeps its contents).
fn in_departed(departed: &Departed, before: &Snapshot, path: &str) -> bool {
    departed.iter().any(|(place, id)| {
        is_within(&nfc_path(path), place)
            && before
                .server
                .mounts
                .get(place)
                .is_none_or(|now| now.id != *id)
    })
}

/// Whether content `h` of the device file at `path` is one a departed
/// share took away with it when it left (`away`, by the mount's identity,
/// for its return), its folder not back (`in_departed`).
fn kept_for_return(
    departed: &Departed,
    away: &BTreeMap<String, Live>,
    before: &Snapshot,
    path: &str,
    h: &Hash,
) -> bool {
    in_departed(departed, before, path)
        && departed.iter().any(|(place, id)| {
            is_within(&nfc_path(path), place)
                && away.get(id).is_some_and(|kept| kept.contains_key(h))
        })
}

/// The content a program's write of `content` replaced at this step of
/// `device` (`fault edit-after-rename`), for the settled outcome: the one
/// content the disk lost in the step that is now under no temporary name
/// (`check::overwritten_by_program` reads the step the same way for I1),
/// where that content was still the file's live one: its own unsent
/// version (the synced row at its path records another content; seed
/// 21581), or the synced content that Hearth's entry still held (the
/// simulator's seed 21463: the engine moved the file to follow Hearth's
/// rename of it, and the write there was an edit of `c4`). A synced
/// content Hearth's entry no longer holds was replaced or deleted
/// before, by whoever made the engine move the file, and is retired by
/// that act; nothing more is retired for it. With the content, the
/// file's path (NFC).
fn replaced_by_program(
    before: &Snapshot,
    after: &Snapshot,
    device: &str,
    content: &Hash,
    volume: Option<crate::name::Volume>,
) -> Option<(String, Hash)> {
    let (b, a) = (before.device(device)?, after.device(device)?);
    match crate::check::disk_losses(&b.tree, &a.tree).as_slice() {
        [(path, h)] if h != content && !a.temporary.contains(h) => {
            let row = nfc_path(path);
            let unsent = b.synced.hash_at(&row) != Some(h);
            let hearth_has_it = b
                .synced
                .id_at(&row)
                .and_then(|id| before.server.tree.path_of(id))
                // (Not where Hearth has the entry under a name outside
                // sync for this device: the device's write never reaches
                // it, and Hearth's file keeps its content; the
                // simulator's seed 20995.)
                .filter(|p| {
                    volume.is_none_or(|v| !crate::check::outside_sync(&before.server.tree, p, v))
                })
                .is_some_and(|p| before.server.tree.hash_at(p) == Some(h));
            (unsent || hearth_has_it).then(|| (row, h.clone()))
        }
        _ => None,
    }
}

/// Whether the device's file `file` (what its person is replacing or
/// deleting) holds the content Hearth's entry of its synced row holds,
/// while the row itself records another: Hearth's content was put in
/// place and the engine's record does not hold that yet (it died in
/// between).
fn held_unrecorded(d: &crate::trace::DeviceView, hearth: &PathTree, file: &Replaced) -> bool {
    let row = nfc_path(&file.path);
    d.synced.hash_at(&row).is_some_and(|h| *h != file.hash)
        && d.synced
            .id_at(&row)
            .and_then(|id| hearth.path_of(id))
            .is_some_and(|p| hearth.hash_at(p) == Some(&file.hash))
}

/// For a backend act: per content Hearth's files hold in `before` and no
/// longer hold at the same entry in `after`, how many device files of
/// that entry hold it while the device's synced row of the entry records
/// another content (the device sent it and never learned that it
/// arrived).
fn unknowingly_sent(before: &Snapshot, after: &PathTree) -> BTreeMap<Hash, usize> {
    let mut out: BTreeMap<Hash, usize> = BTreeMap::new();
    for (path, kind) in &before.server.tree.entries {
        let (Some(h), Some(id)) = (kind.hash(), before.server.tree.id_at(path)) else {
            continue;
        };
        if after
            .path_of(id)
            .is_some_and(|p| after.hash_at(p) == Some(h))
        {
            continue;
        }
        for d in before.devices.values() {
            let Some(row) = d.synced.path_of(id) else {
                continue;
            };
            let held = d
                .tree
                .entries
                .iter()
                .any(|(q, k)| nfc_path(q) == nfc_path(row) && k.hash() == Some(h));
            if held && d.synced.hash_at(row) != Some(h) {
                *out.entry(h.clone()).or_insert(0) += 1;
            }
        }
    }
    out
}

/// Notes, for each device of `s` and each present mount, the folder on
/// its disk that is the mount's: the place of its synced row of the
/// mount's root, where the disk has a folder there. A place noted before
/// stays while the row stands elsewhere without a folder (the engine has
/// not moved the folder yet) and the disk still has a folder at the
/// place noted.
fn note_mount_folders(folders: &mut BTreeMap<(String, String), String>, s: &Snapshot) {
    for (name, d) in &s.devices {
        if d.root != RootState::Present {
            continue;
        }
        let has_folder = |place: &str| {
            d.tree
                .entries
                .iter()
                .any(|(q, k)| k.is_folder() && nfc_path(q) == place)
        };
        for (m, view) in s.server.mounts.iter().filter(|(m, _)| !m.is_empty()) {
            let key = (name.clone(), view.id.clone());
            let row = s
                .server
                .tree
                .id_at(m)
                .and_then(|root| d.synced.path_of(root))
                .map(|row| nfc_path(row));
            match row {
                Some(row) if has_folder(&row) => {
                    folders.insert(key, row);
                }
                _ => {
                    if folders.get(&key).is_some_and(|place| !has_folder(place)) {
                        folders.remove(&key);
                    }
                }
            }
        }
    }
}

/// Retires one live file with content `h`.
fn retire(live: &mut Live, h: &Hash) {
    if let Some(n) = live.get_mut(h) {
        *n = n.saturating_sub(1);
        if *n == 0 {
            live.remove(h);
        }
    }
}

/// The live files at the start: everything on Hearth or on a disk, each
/// content counted as often as the most any one side holds it (the same
/// file seen on Hearth and on a device is one file).
fn initial_live(s: &Snapshot) -> Live {
    let mut live = s.server.tree.hash_counts();
    for d in s.devices.values() {
        for (h, n) in d.tree.hash_counts() {
            let e = live.entry(h).or_insert(0);
            *e = (*e).max(n);
        }
    }
    live
}

/// Whether `act` of `side` is a device rename from a name inside sync to
/// one outside it (sync.md 3.14, R14, R21 part 2), and if so the path
/// (NFC) it took the item to. `before` and `after` are the snapshots
/// around the act.
fn taken_out_of_sync(
    devices: &[crate::scenario::DeviceSpec],
    side: &Side,
    act: &Act,
    before: &Snapshot,
    after: &Snapshot,
) -> Option<String> {
    let (Side::Device(d), Act::Rename { from, to }) = (side, act) else {
        return None;
    };
    let volume = devices.iter().find(|spec| spec.name == *d)?.volume;
    let (was, now) = (before.device(d)?, after.device(d)?);
    (!crate::check::outside_sync(&was.tree, from, volume)
        && crate::check::outside_sync(&now.tree, to, volume))
    .then(|| nfc_path(to))
}

/// The right a person's act on a device needs on Hearth to replace or
/// remove what the file held: an edit the right to update, a delete (and
/// the delete half of a type change) the right to delete. Zero for acts
/// that replace nothing.
fn right_needed(act: &Act) -> u8 {
    match act {
        Act::Edit { .. } => perms::UPDATE,
        Act::Delete { .. } | Act::Retype { .. } => perms::DELETE,
        Act::Create { .. } | Act::Mkdir { .. } | Act::Rename { .. } | Act::Copy { .. } => 0,
    }
}

/// One file a person's act replaced or deleted.
pub(crate) struct Replaced {
    /// The content it held.
    pub(crate) hash: Hash,
    /// Its path as that side spells it.
    path: String,
    /// The folder it was deleted with, when the act deleted a folder and
    /// not the file itself (as that side spells it).
    with_folder: Option<String>,
}

/// What one device's person made and renamed since the last settled
/// point, in order: enough to follow a file on that disk back to the
/// path it was last synced at.
#[derive(Debug, Clone, Default)]
struct Made {
    acts: Vec<MadeAct>,
}

/// One act that gives a path on the disk a new occupant.
#[derive(Debug, Clone)]
enum MadeAct {
    /// `from` was renamed or moved to `to`, with all below it.
    Renamed { from: String, to: String },
    /// Something new was made at this path (a create, a copy, a new
    /// folder, the new item of a type change).
    New(String),
}

impl Made {
    /// Takes note of an act the person carried out.
    fn note(&mut self, act: &Act) {
        match act {
            Act::Rename { from, to } => self.acts.push(MadeAct::Renamed {
                from: from.clone(),
                to: to.clone(),
            }),
            Act::Create { path, .. } | Act::Mkdir { path } | Act::Retype { path, .. } => {
                self.acts.push(MadeAct::New(path.clone()));
            }
            Act::Copy { to, .. } => self.acts.push(MadeAct::New(to.clone())),
            Act::Edit { .. } | Act::Delete { .. } => {}
        }
    }

    /// The paths the file now at `path` had before, newest first, back
    /// to the last settled point; the walk stops where the file was made.
    fn earlier_paths(&self, volume: Option<crate::name::Volume>, path: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut at = path.to_string();
        for act in self.acts.iter().rev() {
            let key = side_key(volume, &at);
            match act {
                MadeAct::New(made) if is_within(&key, &side_key(volume, made)) => break,
                MadeAct::Renamed { from, to } if is_within(&key, &side_key(volume, to)) => {
                    // Keys keep the number of names: what is below `to`
                    // starts after as many names as `to` has.
                    let below: Vec<&str> = at.split('/').skip(to.split('/').count()).collect();
                    at = std::iter::once(from.as_str())
                        .chain(below)
                        .collect::<Vec<_>>()
                        .join("/");
                    out.push(at.clone());
                }
                MadeAct::New(_) | MadeAct::Renamed { .. } => {}
            }
        }
        out
    }
}

/// Which file of Hearth's a person on `side` just replaced, so that one
/// file two people replace is retired once (sync-api 13: a case-only
/// rename is a rename of the same entry, so two spellings of one path
/// are one file; the review's finding 2): for the web, the entry at the
/// file's path, by its id; for a device, the entry its synced tree
/// records with that content, looked for at the paths the person renamed
/// it from since the last settled point, oldest first, and then at its
/// path, by that row's id (R50). A file the synced tree records at none of
/// them was never sent (a copy made since, seed 1363): it is known by
/// its own path.
fn replaced_file(
    side: &Side,
    file: &Replaced,
    before: &Snapshot,
    made: Option<&Made>,
    volume: Option<crate::name::Volume>,
) -> Place {
    let own = nfc_path(&file.path);
    let device = match side {
        Side::Web => {
            return before
                .server
                .tree
                .id_at(&own)
                .map_or(Place::Path(own), Place::Entry);
        }
        Side::Device(name) => match before.device(name) {
            Some(device) => device,
            None => return Place::Path(own),
        },
    };
    // Oldest first: a row at the file's present path may be another
    // file's that the person moved away before moving this one there,
    // offline, with no sync in between (seed 3744: `n1` renamed to `n3`,
    // then the copy `n2` renamed to `n1` and edited; the edit replaced
    // the copy's entry, not `n1`'s). Where the engine synced a rename
    // already, the older path has no row and the present one is found.
    let earlier = made.map_or_else(Vec::new, |m| m.earlier_paths(volume, &file.path));
    // Last, the Hearth place the file stands for through a pair of
    // listings: an item the device keeps under the name its person gave
    // while Hearth's entry waits at its old one (`name_clash` here, the
    // pointer there), whose synced row is at that old place (seed 24168:
    // the person deleted it there while the web edited the entry; two
    // people replaced one file).
    let paired = Listings::of(device).to_hearth(&file.path);
    earlier
        .iter()
        .rev()
        .map(|p| nfc_path(p))
        .chain([own.clone(), paired])
        .find(|p| device.synced.hash_at(p) == Some(&file.hash))
        .map_or(Place::Path(own), |row| {
            device
                .synced
                .id_at(&row)
                .map_or(Place::Path(row), Place::Entry)
        })
}

/// The entries a file on `side` at `path` (as that side spells it) may
/// stand for, for R8, which names an item: for the web, Hearth's entry at
/// that path; for a device, the synced rows at the places the person
/// renamed it from since the last settled point and at its path (and the
/// Hearth place it stands for through a pair of listings), whatever
/// content they record, since the person may have edited it (seed 32975).
/// More than one only where a disk without ids leaves it open (a row at
/// an earlier place may already be another file's: seed 3744). A file
/// with no row is known by its own path.
fn item_places(
    side: &Side,
    path: &str,
    before: &Snapshot,
    made: Option<&Made>,
    volume: Option<crate::name::Volume>,
) -> BTreeSet<Place> {
    let own = nfc_path(path);
    let device = match side {
        Side::Web => {
            return BTreeSet::from([before
                .server
                .tree
                .id_at(&own)
                .map_or(Place::Path(own), Place::Entry)]);
        }
        Side::Device(name) => match before.device(name) {
            Some(device) => device,
            None => return BTreeSet::from([Place::Path(own)]),
        },
    };
    let earlier = made.map_or_else(Vec::new, |m| m.earlier_paths(volume, path));
    let paired = Listings::of(device).to_hearth(path);
    let rows: BTreeSet<Place> = earlier
        .iter()
        .map(|p| nfc_path(p))
        .chain([own.clone(), paired])
        .filter_map(|p| device.synced.id_at(&p).map(Place::Entry))
        .collect();
    if rows.is_empty() {
        BTreeSet::from([Place::Path(own)])
    } else {
        rows
    }
}

/// A file that was replaced or deleted, as known for retiring it once:
/// Hearth's entry, where the trace names it, or a path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Entry(crate::tree::EntryId),
    Path(String),
}

/// What one device's person replaced or deleted since the last settled
/// point: each content with the path its file has on that device now
/// (followed through that person's renames). While such a file sits
/// under a path Hearth refuses writes at, or the device's disk denies,
/// the change cannot be sent: the item is left as it is on both sides
/// (I10), so the content it replaced stays on Hearth and is no
/// resurrection.
#[derive(Debug, Clone, Default)]
struct Unsent {
    /// (content replaced or deleted, the file's path on the device, the
    /// right the act needs on Hearth, the Hearth entries the file's
    /// synced rows named when the person acted, [`item_places`]: none for
    /// a file the device had not synced).
    files: Vec<(Hash, String, u8, BTreeSet<crate::tree::EntryId>)>,
}

impl Unsent {
    /// The person renamed `from` to `to`: the files below follow.
    fn renamed(&mut self, volume: Option<crate::name::Volume>, from: &str, to: &str) {
        let from_key = side_key(volume, from);
        for (_, path, _, _) in &mut self.files {
            let key = side_key(volume, path);
            if is_within(&key, &from_key) {
                // Keys keep the number of names, so the part below `from`
                // starts after as many names as `from` has.
                let below: Vec<&str> = path.split('/').skip(from.split('/').count()).collect();
                *path = std::iter::once(to)
                    .chain(below)
                    .collect::<Vec<_>>()
                    .join("/");
            }
        }
    }

    /// The contents whose files are now under one of `blocked` (paths in
    /// NFC).
    fn under<'a>(&'a self, blocked: &'a [String]) -> impl Iterator<Item = (usize, &'a Hash)> {
        self.files
            .iter()
            .enumerate()
            .filter_map(move |(i, (h, path, _, _))| {
                let p = nfc_path(path);
                blocked.iter().any(|b| is_within(&p, b)).then_some((i, h))
            })
    }

    /// The contents whose entry Hearth holds, at this moment, under one
    /// of `blocked` (paths in NFC), still with that content: the person's
    /// change of a file of Hearth's that sits at a refused path, or at
    /// one the device's disk denies, cannot be sent, wherever the person
    /// moved the file on the device first (seed 3563: renamed, then
    /// deleted; the rename is listed `other_name` and the delete waits
    /// with it; seed 17825).
    ///
    /// By the entry the file was synced as, never by content alone (the
    /// sixth review's finding 3: with the bytes of a deleted file also in
    /// a removed share, a file brought back passed).
    fn held_under<'a>(
        &'a self,
        blocked: &'a [String],
        hearth: &'a PathTree,
    ) -> impl Iterator<Item = (usize, &'a Hash)> {
        self.files
            .iter()
            .enumerate()
            .filter_map(move |(i, (h, _, _, entries))| {
                entries
                    .iter()
                    .filter_map(|id| hearth.path_of(*id))
                    .any(|p| {
                        hearth.hash_at(p) == Some(h) && blocked.iter().any(|b| is_within(p, b))
                    })
                    .then_some((i, h))
            })
    }

    /// The contents whose files now sit, on the device, at a path holding
    /// a name Hearth refuses (sync.md 3.8: such an item "stays local and
    /// is listed"; 3.5, "Names the other side cannot hold: the item stays
    /// where it is, untouched"). The change cannot be sent, and Hearth
    /// keeps what it had (the review's finding 6, seed 10717).
    fn under_refused_names(&self) -> impl Iterator<Item = (usize, &Hash)> {
        self.files
            .iter()
            .enumerate()
            .filter_map(|(i, (h, path, _, _))| {
                path.split('/')
                    .any(|name| crate::name::hearth_refuses_local(name).is_some())
                    .then_some((i, h))
            })
    }

    /// The contents Hearth holds, at this moment, under a name that is
    /// outside sync for the device with `volume` (an ignored name, one of
    /// the engine's own). Renamed so on Hearth, the file "was deleted on
    /// Hearth" for this device (3.17, R21 part 2): its person's edit goes
    /// up as a new file under the old name (row B) and their delete has
    /// nothing left to delete, while the entry under the ignored name is
    /// "never uploaded, downloaded, deleted, moved or overwritten" and
    /// keeps the old content.
    fn outside_sync<'a>(
        &'a self,
        hearth: &'a crate::trace::ServerView,
        volume: crate::name::Volume,
    ) -> impl Iterator<Item = (usize, &'a Hash)> {
        self.files
            .iter()
            .enumerate()
            .filter_map(move |(i, (h, _, _, _))| {
                hearth
                    .tree
                    .entries
                    .iter()
                    .any(|(p, k)| {
                        k.hash() == Some(h) && crate::check::outside_sync(&hearth.tree, p, volume)
                    })
                    .then_some((i, h))
            })
    }

    /// The contents Hearth holds, at this moment, in a mount whose
    /// rights refuse the act that replaced them. The rights that count
    /// are those of the place the file has on Hearth when the change
    /// would be sent, not those of the path the person worked at: the
    /// file may have been moved out of a read-only mount first (a move
    /// R18 undoes; seed 1952), or into one by someone else meanwhile
    /// (seed 7298). Then "remote version restored" or "downloaded again"
    /// (3.5 Permissions) keeps the old version on Hearth.
    fn refused_by_rights<'a>(
        &'a self,
        hearth: &'a crate::trace::ServerView,
    ) -> impl Iterator<Item = (usize, &'a Hash)> {
        self.files
            .iter()
            .enumerate()
            .filter_map(move |(i, (h, _, needed, _))| {
                hearth
                    .tree
                    .entries
                    .iter()
                    .any(|(p, k)| {
                        k.hash() == Some(h)
                            && hearth
                                .mount_of(p)
                                .is_some_and(|(_, m)| m.perms & needed != *needed)
                    })
                    .then_some((i, h))
            })
    }
}

/// The files a person's act replaces or deletes: what that side held
/// at the act's target just before (what the person saw), the target
/// found the way that side compares names.
pub(crate) fn superseded(
    devices: &[crate::scenario::DeviceSpec],
    act: &Act,
    side: &Side,
    before: &Snapshot,
) -> Vec<Replaced> {
    let Some((tree, volume)) = side_tree(devices, side, before) else {
        return Vec::new();
    };
    // The entry the person means, by its path as stored.
    let target = |path: &str| {
        let want = side_key(volume, path);
        tree.entries.get_key_value(path).or_else(|| {
            tree.entries
                .iter()
                .find(|(p, _)| side_key(volume, p) == want)
        })
    };
    let path = match act {
        Act::Edit { path, .. } | Act::Delete { path } | Act::Retype { path, .. } => path,
        Act::Create { .. } | Act::Mkdir { .. } | Act::Rename { .. } | Act::Copy { .. } => {
            return Vec::new();
        }
    };
    match target(path) {
        Some((stored, Kind::File { hash, .. })) => vec![Replaced {
            hash: hash.clone(),
            path: stored.clone(),
            with_folder: None,
        }],
        // A folder goes with all it holds (an edit of a folder is no act).
        Some((folder, Kind::Folder)) if !matches!(act, Act::Edit { .. }) => tree
            .entries
            .iter()
            .filter(|(p, _)| is_within(p, folder))
            .filter_map(|(p, k)| {
                k.hash().map(|h| Replaced {
                    hash: h.clone(),
                    path: p.clone(),
                    with_folder: Some(folder.clone()),
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// For R8, one file a person's rename or move took somewhere else since
/// the last settled point: whose person, its content, the item's entries,
/// and the folders above the moved item before and after (`places_above`).
type Moved = (
    Side,
    Hash,
    BTreeSet<Place>,
    BTreeSet<Place>,
    BTreeSet<Place>,
);

/// For R8: what a folder that `act` deletes or retypes stands for, it and
/// each folder in it: its path on the acting side and its entry, found
/// through the person's moves (`item_places`), so that either side knows
/// it whatever it has been renamed to. Empty for any other act.
fn folder_places(
    side: &Side,
    act: &Act,
    before: &Snapshot,
    made: Option<&Made>,
    volume: Option<crate::name::Volume>,
) -> BTreeSet<Place> {
    let (Act::Delete { path } | Act::Retype { path, .. }) = act else {
        return BTreeSet::new();
    };
    let tree = match side {
        Side::Web => &before.server.tree,
        Side::Device(d) => match before.device(d) {
            Some(dv) => &dv.tree,
            None => return BTreeSet::new(),
        },
    };
    // The folder as the tree stores it: the person names it as the volume
    // finds it (seed 14398: `D1` deleted on APFS is the disk's `d1`).
    let want = side_key(volume, path);
    let Some(stored) = tree.entries.keys().find(|p| side_key(volume, p) == want) else {
        return BTreeSet::from([Place::Path(nfc_path(path))]);
    };
    let folder = nfc_path(stored);
    let mut out = BTreeSet::from([Place::Path(folder.clone())]);
    for (q, k) in &tree.entries {
        if k.is_folder() && is_within(&nfc_path(q), &folder) {
            out.insert(Place::Path(nfc_path(q)));
            out.extend(item_places(side, q, before, made, volume));
        }
    }
    out
}

/// For R8: the files Hearth holds (entry, content) in the folder a device's
/// person moves from `from`, found by the device's synced row of the
/// folder (its entry), wherever Hearth has the folder now: the engine's
/// move of the folder takes them along on Hearth, also those that reached
/// it there after the device last read (seed 65078). None for the web's
/// own moves (their files are Hearth's tree already) or a folder with no
/// row.
fn moved_folder_on_hearth(
    side: &Side,
    from: &str,
    before: &Snapshot,
    volume: Option<crate::name::Volume>,
) -> Vec<(crate::tree::EntryId, Hash)> {
    let Side::Device(d) = side else {
        return Vec::new();
    };
    let Some(dv) = before.device(d) else {
        return Vec::new();
    };
    let want = side_key(volume, from);
    let Some(row) = dv
        .synced
        .entries
        .keys()
        .find(|p| side_key(volume, p) == want)
    else {
        return Vec::new();
    };
    let server = &before.server.tree;
    let Some(folder) = dv.synced.id_at(row).and_then(|id| server.path_of(id)) else {
        return Vec::new();
    };
    server
        .entries
        .iter()
        .filter(|(p, _)| is_within(p, folder) && *p != folder)
        .filter_map(|(p, k)| Some((server.id_at(p)?, k.hash()?.clone())))
        .collect()
}

/// For R8: the folders above `path` on `side` before the act, each as its
/// path and its entry (`item_places`, through the person's moves), so
/// that a folder is known whatever either side has renamed it to since
/// (seed 32975, third shape: the web renamed `d2` to `d10` after moving
/// the file out of it).
fn places_above(
    side: &Side,
    path: &str,
    before: &Snapshot,
    made: Option<&Made>,
    volume: Option<crate::name::Volume>,
) -> BTreeSet<Place> {
    let tree = match side {
        Side::Web => &before.server.tree,
        Side::Device(d) => match before.device(d) {
            Some(dv) => &dv.tree,
            None => return BTreeSet::new(),
        },
    };
    let mut out = BTreeSet::new();
    let mut up = crate::tree::parent_path(path);
    while !up.is_empty() {
        let want = side_key(volume, up);
        let stored = tree
            .entries
            .keys()
            .find(|p| side_key(volume, p) == want)
            .map_or(up, String::as_str);
        out.insert(Place::Path(nfc_path(stored)));
        out.extend(item_places(side, stored, before, made, volume));
        up = crate::tree::parent_path(up);
    }
    out
}

/// How many more files of each content than are live may be on Hearth
/// in this window, each by a rule named where it is granted (a refused
/// act, a resync without history, R8, ...). Kept only from one settled
/// point to the next: what a rule let stay and is on Hearth at the next
/// settled point is from then on an ordinary file, live like any other,
/// and the allowance ends with the window (the review's finding 12: a
/// lost database's allowance lasted for the rest of the run).
type MayStay = BTreeMap<Hash, usize>;

/// Lets `n` files of content `h` stay on Hearth in this window (the
/// largest of the rules that say so).
fn excuse(may: &mut MayStay, h: &Hash, n: usize) {
    let e = may.entry(h.clone()).or_insert(0);
    *e = (*e).max(n);
}

/// Every content of `tree` with how many files hold it, as allowances.
fn excuse_all(may: &mut MayStay, counts: BTreeMap<Hash, usize>) {
    for (h, n) in counts {
        excuse(may, &h, n);
    }
}

/// After a lost database: every file on `disk` whose content is not
/// Hearth's at its path is kept (as a conflict copy, or uploaded again:
/// I12, R13), so its content is live at least once, and each file of it
/// may stay on Hearth: the first by that life where the content had no
/// other, each other one beside it (seed 8451: the file that came back
/// was a copy of one a person had renamed out of sync, which retired it,
/// and then edited, which retires nothing more). "At its path" is as
/// the device compares names ([`name_key`]): a folder Hearth renamed in
/// case only is the same folder to a device whose volume folds case, and
/// what is in it is found there (seed 7797).
fn differing(
    disk: &PathTree,
    hearth: &PathTree,
    volume: Option<crate::name::Volume>,
) -> BTreeMap<Hash, usize> {
    let on_hearth = files_by_key(hearth, volume);
    let mut out: BTreeMap<Hash, usize> = BTreeMap::new();
    for (p, k) in &disk.entries {
        if let Some(h) = k.hash()
            && !on_hearth.contains(&(path_key(p, volume), h.clone()))
        {
            *out.entry(h.clone()).or_insert(0) += 1;
        }
    }
    out
}

/// A path as the device compares it ([`name_key`] per name), or in NFC
/// where the device is not known.
fn path_key(path: &str, volume: Option<crate::name::Volume>) -> String {
    match volume {
        Some(v) => path
            .split('/')
            .map(|n| name_key(v, n))
            .collect::<Vec<_>>()
            .join("/"),
        None => nfc_path(path),
    }
}

/// The files of `tree`, each as (its path as the device compares it, its
/// content).
fn files_by_key(tree: &PathTree, volume: Option<crate::name::Volume>) -> BTreeSet<(String, Hash)> {
    tree.entries
        .iter()
        .filter_map(|(p, k)| k.hash().map(|h| (path_key(p, volume), h.clone())))
        .collect()
}

/// After a lost database, the files the person moved away from where the
/// disk held them at the loss, before the engine acted again, while
/// Hearth still holds that content at the old path, by content (I12, the
/// review of 2026-11-28, finding 2, seed 16281). Without history a rename
/// is a delete and a create to the engine: "files a person deleted on the
/// device whose deletes had not reached Hearth yet come back", so Hearth's
/// file comes down again at the old name and the moved one goes up as a
/// new file. Counted as the smaller of the files gone from their old
/// place and the files of that content at a place the disk did not hold
/// it at the loss: a move needs both; a delete alone or a copy alone is
/// no move (a delete's return is let stay as Hearth's file at the loss,
/// a copy is live as the person's act).
fn moved_after_loss(
    at_loss: &PathTree,
    now: &PathTree,
    hearth: &PathTree,
    volume: Option<crate::name::Volume>,
) -> BTreeMap<Hash, usize> {
    let on_hearth = files_by_key(hearth, volume);
    let held = files_by_key(at_loss, volume);
    let here = files_by_key(now, volume);
    let mut gone: BTreeMap<Hash, usize> = BTreeMap::new();
    for (p, h) in &held {
        if !here.contains(&(p.clone(), h.clone())) && on_hearth.contains(&(p.clone(), h.clone())) {
            *gone.entry(h.clone()).or_insert(0) += 1;
        }
    }
    let mut arrived: BTreeMap<Hash, usize> = BTreeMap::new();
    for (p, h) in &here {
        if !held.contains(&(p.clone(), h.clone())) {
            *arrived.entry(h.clone()).or_insert(0) += 1;
        }
    }
    gone.into_iter()
        .filter_map(|(h, n)| {
            let m = n.min(arrived.get(&h).copied().unwrap_or(0));
            (m > 0).then_some((h, m))
        })
        .collect()
}

/// After a lost database, of the files still unread (the disk refuses
/// the read: in use, a denied path) that the disk keeps past settled
/// points ([`LostDisk::keep_only`]), those the person deleted while
/// Hearth holds that content at their path, by content (one moved away
/// is [`moved_after_loss`]'s: the files gone less those of that content
/// at a new place). While
/// a file is unread, it and Hearth's entry at its name are two items
/// (the lead's ruling of 2026-12-05 on an unread file); the person's
/// delete of the file is no act on Hearth's entry, which the device has
/// no row of and so cannot send a delete for: Hearth's file stays and
/// comes down, once per such file (I12: "files a person deleted on the
/// device whose deletes had not reached Hearth yet come back"; seed 4336
/// of the proof on 2d15e0e: the file in use, deleted after the resync's
/// settled point, read as a content its person had deleted, back on
/// Hearth).
fn deleted_unread(
    kept: &PathTree,
    now: &PathTree,
    hearth: &PathTree,
    volume: Option<crate::name::Volume>,
) -> BTreeMap<Hash, usize> {
    let on_hearth = files_by_key(hearth, volume);
    let here = files_by_key(now, volume);
    let held = files_by_key(kept, volume);
    let mut gone: BTreeMap<Hash, usize> = BTreeMap::new();
    for f in &held {
        if !here.contains(f) && on_hearth.contains(f) {
            *gone.entry(f.1.clone()).or_insert(0) += 1;
        }
    }
    let arrived = |h: &Hash| {
        here.iter()
            .filter(|f| f.1 == *h && !held.contains(*f))
            .count()
    };
    gone.into_iter()
        .filter_map(|(h, n)| {
            let deleted = n.saturating_sub(arrived(&h));
            (deleted > 0).then_some((h, deleted))
        })
        .collect()
}

/// A disk as its database was lost: without history every local file
/// that differs from Hearth's is kept as a conflict copy (I12), so those
/// are live again. The disk is the one at the loss (never a step later:
/// the next step may be the person's own edit, whose new content would
/// then be counted here and once more as the edit, seed 17); Hearth is
/// compared at every step until the device's engine acts again, since
/// what differs grows when Hearth changes before the device resyncs (seed 3486: the
/// web moved the file away, and the disk's file went up again).
struct LostDisk {
    disk: Shared,
    volume: Option<crate::name::Volume>,
    counted: BTreeMap<Hash, usize>,
    /// Of [`moved_after_loss`], what is already let stay, by content.
    moved: BTreeMap<Hash, usize>,
    /// Whether the disk holds only the files still unread past the
    /// engine's next look ([`Self::keep_only`]).
    unread_only: bool,
    /// Of [`deleted_unread`], what is already let stay, by content.
    deleted: BTreeMap<Hash, usize>,
    /// Whether what the disk holds that differs from Hearth is counted
    /// live here ([`Self::update`]): at a lost database; not at a
    /// restore, whose own recount ([`live_after_restore`]) already took
    /// in every disk. Either way the disk's unread files keep their
    /// allowances ([`deleted_unread`], [`moved_after_loss`]).
    counts_differing: bool,
}

impl LostDisk {
    /// The disk `disk` of a device of `volume` as its database was lost.
    fn new(disk: Shared, volume: Option<crate::name::Volume>) -> Self {
        LostDisk {
            disk,
            volume,
            counted: BTreeMap::new(),
            moved: BTreeMap::new(),
            unread_only: false,
            deleted: BTreeMap::new(),
            counts_differing: true,
        }
    }

    /// The disk `disk` of a device of `volume` as Hearth was restored:
    /// the device resyncs every mount "as after a lost database" (3.17,
    /// R22 part 2), so a file it cannot read then has no history either
    /// (review 13's seed 72537: the person's delete of a denied file,
    /// whose base the restore took, is no act on Hearth's entry, which
    /// stays and comes down). What differs is not counted again here.
    fn at_restore(disk: Shared, volume: Option<crate::name::Volume>) -> Self {
        LostDisk {
            counts_differing: false,
            ..LostDisk::new(disk, volume)
        }
    }

    /// Keeps of the disk only the files at the paths (NFC) `keep` names;
    /// whether any is left.
    fn keep_only(&mut self, keep: impl Fn(&str) -> bool) -> bool {
        let mut disk = self.disk.as_ref().clone();
        disk.entries.retain(|p, _| keep(&nfc_path(p)));
        disk.ids.retain(|p, _| keep(&nfc_path(p)));
        let left = !disk.entries.is_empty();
        self.disk = std::sync::Arc::new(disk);
        self.unread_only = true;
        left
    }

    /// Lets Hearth's file stay once for each file still unread that the
    /// person deleted or moved away since ([`deleted_unread`]); `now` is
    /// the disk with its root there (a root that is away hides the disk,
    /// it deletes nothing).
    fn note_deleted_unread(&mut self, may: &mut MayStay, hearth: &PathTree, now: &PathTree) {
        if !self.unread_only {
            return;
        }
        for (h, n) in deleted_unread(&self.disk, now, hearth, self.volume) {
            let c = self.deleted.entry(h.clone()).or_insert(0);
            if n > *c {
                let allowed = may.get(&h).copied().unwrap_or(0);
                excuse(may, &h, allowed + (n - *c));
                *c = n;
            }
        }
    }

    /// Counts what differs now; only files the disk still holds as they
    /// were at the loss (one the person edited since is the edit's, and
    /// its old content is the person's to replace: seed 17). And a file
    /// the person moved away since: Hearth's file at the old name may
    /// come back beside it ([`moved_after_loss`]); let stay, never
    /// required, since an engine may also find the move by its hash.
    fn update(
        &mut self,
        live: &mut Live,
        may: &mut MayStay,
        hearth: &PathTree,
        now: Option<&PathTree>,
    ) {
        if let Some(now) = now {
            for (h, n) in moved_after_loss(&self.disk, now, hearth, self.volume) {
                let c = self.moved.entry(h.clone()).or_insert(0);
                if n > *c {
                    let allowed = may.get(&h).copied().unwrap_or(0);
                    excuse(may, &h, allowed + (n - *c));
                    *c = n;
                }
            }
        }
        if !self.counts_differing {
            return;
        }
        let mut still = self.disk.as_ref().clone();
        if let Some(now) = now {
            still
                .entries
                .retain(|p, k| now.get(p).is_some_and(|here| here.same_content(k)));
        }
        // What the disk holds outside sync the engine neither keeps nor
        // sends again: it is the person's file there, seen as such, and
        // gives no content life again (seed 17279: Lap renamed `d1` to
        // `Thumbs.db`, a delete for sync, lost its database, and then
        // deleted `Thumbs.db/n2`).
        if let Some(volume) = self.volume {
            let disk = self.disk.as_ref();
            still
                .entries
                .retain(|p, _| !crate::check::outside_sync(disk, p, volume));
        }
        for (h, n) in differing(&still, hearth, self.volume) {
            let c = self.counted.entry(h.clone()).or_insert(0);
            if n > *c {
                // A content no person had any more is live again in the
                // disk's file, and that is its first file's allowance;
                // each other file may stay beside it (seed 8451: Desk
                // took `c4` out of sync and Lap lost its database; Lap's
                // `c4` comes back once, not twice).
                let e = live.entry(h.clone()).or_insert(0);
                let raised = usize::from(*e == 0);
                *e = (*e).max(1);
                let allowed = may.get(&h).copied().unwrap_or(0);
                excuse(may, &h, allowed + (n - *c) - raised);
                *c = n;
            }
        }
    }
}

/// How many files with content `h` device `d` holds that are its own:
/// not recorded in its synced tree with that content at their path, so
/// not merely its copy of a file of Hearth's.
fn files_of_its_own(d: &crate::trace::DeviceView, h: &Hash) -> usize {
    d.tree
        .entries
        .iter()
        .filter(|(path, kind)| {
            kind.hash() == Some(h) && d.synced.hash_at(&nfc_path(path)) != Some(h)
        })
        .count()
}

/// The contents a device holds in `.hearthsync/recovered/` listed
/// `recovered` (3.17, R17, R24 (e), R52): after a crash inside the swap's
/// window and a lost database nothing names the file's path any more;
/// it "goes to `.hearthsync/recovered/`, is listed `recovered`, and is
/// never removed by the engine". That listing is where the person finds
/// the version, so it counts as kept like any listed item.
fn recovered(d: &crate::trace::DeviceView) -> impl Iterator<Item = &Hash> {
    d.listed.iter().filter_map(|(at, code)| match at {
        crate::trace::ListedAt::Recovered(h) if code == "recovered" && d.recovered.contains(h) => {
            Some(h)
        }
        _ => None,
    })
}

/// Every content a person can see at a settled point, with how many
/// files hold it: Hearth's files, and on each device its listed items,
/// what it holds outside sync (seed 2254: a copy under an ignored name
/// was live but not counted) and its listed `recovered/` contents. The
/// computer's trash is not among them: a content only there is no
/// version anybody kept (R52 puts there only what Hearth let go).
/// The files on the devices outside sync (ignored names, engine names),
/// by content: each a file of its own beside whatever Hearth holds.
fn outside_sync_files(trace: &Trace, after: &Snapshot) -> BTreeMap<Hash, usize> {
    let mut out = BTreeMap::new();
    for (name, d) in &after.devices {
        for (p, k) in &d.tree.entries {
            let outside = match trace.scenario.device(name) {
                Some(spec) => crate::check::outside_sync(&d.tree, p, spec.volume),
                None => crate::check::ignored_path(&d.tree, p),
            };
            if outside && let Some(h) = k.hash() {
                *out.entry(h.clone()).or_insert(0) += 1;
            }
        }
    }
    out
}

/// The contents of the files the devices' persons moved out of `folder`,
/// a share leaving at `before`, that stand for Hearth's entry `id` in it:
/// each a device whose synced row of that entry is inside the folder, and
/// whose disk holds that row's content outside the folder at a path its
/// synced tree does not record so (moved out, not yet sent).
fn moved_out_contents(before: &Snapshot, folder: &str, id: crate::tree::EntryId) -> Vec<Hash> {
    let mut out = Vec::new();
    for d in before.devices.values() {
        let Some(row) = d.synced.path_of(id) else {
            continue;
        };
        let Some(old) = d.synced.hash_at(row) else {
            continue;
        };
        if !is_within(&nfc_path(row), folder) {
            continue;
        }
        let outside = d.tree.entries.iter().any(|(q, k)| {
            let q = nfc_path(q);
            k.hash() == Some(old) && !is_within(&q, folder) && d.synced.hash_at(&q) != Some(old)
        });
        if outside {
            out.push(old.clone());
        }
    }
    out
}

/// The mount `after` has and `before` has not, by identity
/// (`MountView::id`), with its place (NFC): where an arriving mount was
/// placed, or, with the two swapped, the place of one that left. A
/// mount's change of place is neither.
fn mount_placed(before: &Snapshot, after: &Snapshot) -> Option<(String, String)> {
    after
        .server
        .mounts
        .iter()
        .find(|(m, view)| !m.is_empty() && before.server.mount_by_id(&view.id).is_none())
        .map(|(m, view)| (nfc_path(m), view.id.clone()))
}

/// What the settled outcome keeps of the mounts that left: their live
/// contents by identity (`away`), and the folders they left (`departed`).
struct Shares<'a> {
    away: &'a mut BTreeMap<String, Live>,
    departed: &'a mut Departed,
    /// Of those away, the ones a device was told are gone, each as
    /// (device, mount).
    told_gone: &'a mut BTreeSet<(String, String)>,
}

/// Mount `id` arrived at `mount` (NFC) between `before` and `after`.
///
/// - A first arrival brings what the share holds: live.
/// - A return brings back what was live of it when it left. At the place
///   it left from, the folder that stayed (R6) is synced with it without
///   history (R5): what it holds may stay, and so may what the returning
///   mount holds (an edit or a delete made in the folder before the mount
///   left cannot be known as one any more, so the mount's version stays
///   beside or instead of it; seed 113). At another place (the lead's
///   Q3: home took the old one), the old folder stays as R6 says, untouched
///   and departed, and the mount is synced afresh where Hearth placed it.
fn share_arrived(
    mount: &str,
    id: &str,
    before: &Snapshot,
    after: &Snapshot,
    shares: &mut Shares<'_>,
    live: &mut Live,
    may: &mut MayStay,
) {
    let on_hearth = || {
        after
            .server
            .tree
            .entries
            .iter()
            .filter(|(p, _)| is_within(p, mount))
            .filter_map(|(_, k)| k.hash().cloned())
    };
    let Some(kept) = shares.away.remove(id) else {
        for h in on_hearth() {
            *live.entry(h).or_insert(0) += 1;
        }
        return;
    };
    // (A share no device was told had left comes back to devices for
    // which it never went: their edits and deletes in it are known as
    // such, and nothing may stay beside them.)
    let told = shares.told_gone.iter().any(|(_, gone)| gone == id);
    shares.told_gone.retain(|(_, gone)| gone != id);
    let left_from_here = shares.departed.get(mount).is_some_and(|left| left == id);
    if left_from_here {
        shares.departed.remove(mount);
    }
    if told && left_from_here {
        let mut there: BTreeMap<Hash, usize> = BTreeMap::new();
        for d in before.devices.values() {
            for (p, k) in &d.tree.entries {
                if is_within(&nfc_path(p), mount)
                    && let Some(h) = k.hash()
                {
                    *there.entry(h.clone()).or_insert(0) += 1;
                }
            }
        }
        for h in on_hearth() {
            *there.entry(h).or_insert(0) += 1;
        }
        excuse_all(may, there);
    }
    for (h, n) in kept {
        *live.entry(h).or_insert(0) += n;
    }
}

/// The files a resync without history leaves undecided at settled point
/// `after`: each a file a device lists `in_use` there, when this window
/// had a restore (`restored`) or the file was undecided at the settled
/// point before (`before`); (device, content), once per file.
fn in_use_undecided(
    after: &Snapshot,
    restored: bool,
    before: &[(String, Hash)],
) -> Vec<(String, Hash)> {
    let mut out = Vec::new();
    for (name, d) in &after.devices {
        for (at, code) in &d.listed {
            let crate::trace::ListedAt::Device(p) = at else {
                continue;
            };
            let Some(h) = d.tree.hash_at(p) else { continue };
            let carried = before.iter().any(|(n, c)| n == name && c == h);
            if code == "in_use" && (restored || carried) {
                out.push((name.clone(), h.clone()));
            }
        }
    }
    out
}

/// Per content, the most files of it any one disk holds (a root that is
/// there).
fn most_on_one_disk(after: &Snapshot) -> BTreeMap<Hash, usize> {
    let mut out: BTreeMap<Hash, usize> = BTreeMap::new();
    for d in after.devices.values() {
        if d.root != RootState::Present {
            continue;
        }
        for (h, n) in d.tree.hash_counts() {
            let e = out.entry(h).or_insert(0);
            *e = (*e).max(n);
        }
    }
    out
}

fn visible(trace: &Trace, after: &Snapshot) -> BTreeMap<Hash, usize> {
    let mut seen = after.server.tree.hash_counts();
    for (name, d) in &after.devices {
        let listings = Listings::of(d);
        let outside = |p: &str| match trace.scenario.device(name) {
            Some(spec) => crate::check::outside_sync(&d.tree, p, spec.volume),
            None => crate::check::ignored_path(&d.tree, p),
        };
        for (p, k) in &d.tree.entries {
            if (listings.explains_device(p) || outside(p))
                && let Some(h) = k.hash()
            {
                *seen.entry(h.clone()).or_insert(0) += 1;
            }
        }
        for h in recovered(d) {
            *seen.entry(h.clone()).or_insert(0) += 1;
        }
    }
    seen
}

/// The disk of device `d` named `name` as a restore finds it: as it is
/// when its root is there; as it was last seen when the root is away,
/// since its files come back with it (the review's finding 17); none
/// when the root was replaced, since those files went with the old root
/// (seeds 387, 869).
fn disk_at_restore<'a>(
    name: &str,
    d: &'a crate::trace::DeviceView,
    last_disk: &'a BTreeMap<String, Shared>,
) -> Option<&'a Shared> {
    match d.root {
        RootState::Present => Some(&d.tree),
        RootState::Missing => last_disk.get(name),
        RootState::Replaced => None,
    }
}

/// The live files after a restore: what the restored Hearth holds and
/// every disk holds ([`disk_at_restore`]), each counted as the most any
/// one side holds it.
fn live_after_restore(after: &Snapshot, last_disk: &BTreeMap<String, Shared>) -> Live {
    let mut live = after.server.tree.hash_counts();
    for (name, d) in &after.devices {
        let disk = disk_at_restore(name, d, last_disk);
        for (h, n) in disk.map_or_default(|t| t.hash_counts()) {
            let e = live.entry(h).or_insert(0);
            *e = (*e).max(n);
        }
    }
    live
}

/// The general statement (see the module comment): at every `Settled`,
/// every live content is visible somewhere (I1); Hearth holds no content
/// a person replaced or deleted, but by a named rule (I7); and no
/// content is on Hearth more often than people made it and the rules
/// let stay (I9: "exactly one conflict copy per losing version", the
/// review's finding 13).
// One arm per kind of event, all reading and writing the same few
// sets (what is live, what may stay, what is unsent): the rule for each
// event is found in one place, beside the ruling it comes from.
#[allow(clippy::too_many_lines)]
#[must_use]
pub fn check_versions(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut live = initial_live(&trace.start);
    // The paths Hearth refuses writes at, and each device's denied paths
    // (NFC); both last for the rest of the run.
    let mut refused: Vec<String> = Vec::new();
    let mut denied: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Each device's files in use (3.10, NFC), while the disk says so.
    let mut in_use: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // (device, content) of each program's write under a temporary name
    // that is set and has not shown yet (`fault edit-after-rename`).
    let mut to_be_written: BTreeSet<(String, Hash)> = BTreeSet::new();
    // What each device's person changed and may not have sent yet.
    let mut unsent: BTreeMap<String, Unsent> = BTreeMap::new();
    // What each device's person made and renamed since the last settled
    // point.
    let mut made: BTreeMap<String, Made> = BTreeMap::new();
    // Files deleted only with their folder since the last settled point:
    // (the item's entries, `item_places`; the deleted folder and the
    // folders in it, `folder_places`; whose person deleted it). R8 names an item, so they are known by
    // entry, never by content (seed 32975: the deleting side had edited
    // the file first).
    let mut with_folder: Vec<(BTreeSet<Place>, BTreeSet<Place>, Side)> = Vec::new();
    // Every file a person's rename or move took somewhere else since the
    // last settled point, each once per move, for R8 (`Moved`).
    let mut moved: Vec<Moved> = Vec::new();
    // Per device, the files its person deleted by themselves since the
    // last settled point that its engine has not yet observed gone from a
    // folder still there: (the item's places, its path as the device
    // spells it; for a file deleted with a folder, that folder's path).
    // Their folder deleted too before any such observation, the engine
    // cannot tell the file's delete from the folder's, and R8 holds for
    // them (the lead's ruling on seed 14383; seed 7452 for a folder).
    let mut unseen_alone: BTreeMap<String, Vec<(BTreeSet<Place>, String)>> = BTreeMap::new();
    // Devices that lost their database, until their disk is seen again.
    let mut lost_db: BTreeSet<String> = BTreeSet::new();
    // The original disks of replaced roots, until they come back or the
    // person confirms the new root (MQ7).
    // What each replacement took out of the live counts, to give back.
    let mut replaced: BTreeMap<String, BTreeMap<Hash, usize>> = BTreeMap::new();
    // The disks as their databases were lost or Hearth was restored
    // (R22 part 2), until the settled point; past it only their unread
    // files ([`LostDisk::keep_only`]).
    let mut lost_disks: BTreeMap<String, LostDisk> = BTreeMap::new();
    // What each departed share held that was live, for its return, by
    // the mount's identity; and the folders mounts left, by place.
    let mut away: BTreeMap<String, Live> = BTreeMap::new();
    let mut departed: Departed = Departed::new();
    // The shares away that some device has been told are gone (a mounts
    // answer, sync-api 4, received since the share left: it alone says
    // which mount left): only such a share left a folder
    // behind anywhere (the lead on seed 20837, 2026-12-04: "Judge by what
    // the device was told ... not Hearth's history").
    // Each as (device, mount).
    let mut told_gone: BTreeSet<(String, String)> = BTreeSet::new();
    // Per (device, mount), the folder on the device's disk that is the
    // mount's: where its synced row of the mount's root last stood with
    // a folder at that place ([`note_mount_folders`]).
    let mut mount_folders: BTreeMap<(String, String), String> = BTreeMap::new();
    // Per device, the contents in a departed share's folder that count as
    // live: made there by its person since the share left, or counted by
    // a restore's recount of the disks.
    let mut made_while_away: BTreeMap<String, BTreeSet<Hash>> = BTreeMap::new();
    // Per device, where its person's acts put each content (NFC path,
    // content): a file the person made is live from the making, so moving
    // it out of their folder at a mount's place makes no second version
    // (seed 30987).
    let mut made_at: BTreeMap<String, BTreeSet<(String, Hash)>> = BTreeMap::new();
    // (content, file) pairs retired since the last settled point or
    // restore (one device's lost database clears nothing: seed 21008).
    let mut retired: BTreeSet<(Hash, Place)> = BTreeSet::new();
    // Per device, since the last settled point: what each rename of its
    // person into a name outside sync retired, as the delete for sync it
    // is (R21 part 2), with the path (NFC) the files went to: (that path,
    // the content, the retired file). A rename back out that its engine
    // never saw the first half of is a move (seed 4783), and gives back
    // what the first half retired.
    let mut taken_out: BTreeMap<String, Vec<(String, Hash, Place)>> = BTreeMap::new();
    // Per device, across settled points: the files its person's renames
    // took out of sync, by the path (NFC) they went to and their content,
    // retired then once and for all. A later replace or delete of such a
    // file out there retires nothing more; renamed back into sync it is
    // a creation, and the record goes.
    let mut retired_out: BTreeMap<String, Vec<(String, Hash)>> = BTreeMap::new();
    // The files each device's person moved out of a departed share's
    // folder, by (device, the path it had there, NFC; content): each goes
    // up once as a file of its own (R6, seeds 12827 and 51322).
    let mut returned: BTreeSet<(String, String, Hash)> = BTreeSet::new();
    // What may stay on Hearth in this window beyond what is live.
    let mut may: MayStay = MayStay::new();
    // Of those, the contents a person's change replaced that only waits
    // to be sent (under a denied path, a refused path, a name Hearth
    // refuses): the change may still go, once the person moves the file
    // out (seed 60), so its allowance outlives the settled point and the
    // content does not become live again.
    let mut waiting: BTreeSet<Hash> = BTreeSet::new();
    // From a restore to the next settled point: the resync then has no
    // base (R22), and every device content that differs from Hearth's
    // goes up as a conflict copy (the lead's ruling MQ10).
    let mut restored = false;
    // Files a resync without history after a restore could not decide
    // yet, because the disk held them in use at its settled point (3.10:
    // nothing is read from such a file): (device, content). The resync's
    // allowance goes on for each to the first settled point at which it
    // is no longer held so (seed 10467: the person moved the folder, the
    // file was no longer in use, and the engine, with no synced row for
    // it, sent it up as the resync does).
    let mut undecided: Vec<(String, Hash)> = Vec::new();
    // Of those copies, how many each device made of each content since
    // the restore: one per losing version, so at most as many as files of
    // that content on its disk (I9; the review of 2026-11-28, finding 6).
    let mut restore_copies: BTreeMap<(String, Hash), usize> = BTreeMap::new();
    // Each device's disk as last seen with its root present: what a
    // replaced root takes away, and what an absent root brings back.
    let mut last_disk: BTreeMap<String, Shared> = trace
        .start
        .devices
        .iter()
        .map(|(name, d)| (name.clone(), d.tree.clone()))
        .collect();
    // The devices whose engine died since the last settled point: the
    // lead's allowance on `crash-replace-file-*` is "after a crash" (the
    // eighth review's note 4: without one it let a needless copy stay
    // where a lost answer alone left the record behind).
    let mut died: BTreeSet<String> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        note_mount_folders(&mut mount_folders, trace.before(i));
        match &step.event {
            Event::Settled => died.clear(),
            Event::Engine {
                device,
                action: crate::trace::EngineAction::Died,
            } => {
                died.insert(device.clone());
            }
            _ => {}
        }
        if let Event::Engine {
            device,
            action:
                crate::trace::EngineAction::Request(crate::trace::Request {
                    kind: crate::trace::RequestKind::Mounts,
                    outcome: crate::trace::Outcome::Done,
                }),
        } = &step.event
        {
            told_gone.extend(away.keys().map(|id| (device.clone(), id.clone())));
        }
        let before = trace.before(i);
        for (name, d) in &before.devices {
            if d.root == RootState::Present {
                last_disk.insert(name.clone(), d.tree.clone());
            }
        }
        // A folder of the person's shut out at a mount's place that the
        // place lets go of because no mount is there any more (it moved
        // away) is a folder of home from then on, and every file in it a
        // version of the person's own, beside whatever of that content
        // Hearth holds (seed 22805: after a lost database `Club` held a
        // copy of the share's file and a file of its own; the share moved
        // to `Club d5`, and the folder went up with both).
        for (name, a) in &step.after.devices {
            let Some(b) = before.device(name) else {
                continue;
            };
            for (at, why) in &b.listed {
                let ListedAt::Device(p) = at else { continue };
                let place = nfc_path(p);
                if why == "mount_place_taken"
                    && !a.listed.contains_key(at)
                    && !step.after.server.mounts.contains_key(&place)
                {
                    // (Not a content the person made in that folder: it
                    // was live from its making, and the folder let go is
                    // the same file; seed 42228: made there, the share
                    // left, the folder went up and the person deleted it,
                    // and counted twice it was looked for after the
                    // delete. Seed 30987's rule, for the folder let go.)
                    let made_in_the_folder = |h: &Hash| {
                        made_at.get(name).is_some_and(|m| {
                            m.iter().any(|(p, made)| made == h && is_within(p, &place))
                        })
                    };
                    // (Nor a synced file the person moved into the folder:
                    // its row still names the content at a place the disk
                    // holds it at no more, and it is the same file, which
                    // its engine moves on Hearth; seed 40177: `n1/n2`
                    // moved into `Club`, made where the share's folder had
                    // been, and the share left. One such row stands for
                    // one file.)
                    let mut moved_in: BTreeMap<&Hash, usize> = BTreeMap::new();
                    for (row, k) in &b.synced.entries {
                        if let Some(h) = k.hash()
                            && !is_within(row, &place)
                            && !b
                                .tree
                                .entries
                                .iter()
                                .any(|(q, kk)| nfc_path(q) == *row && kk.hash() == Some(h))
                        {
                            *moved_in.entry(h).or_insert(0) += 1;
                        }
                    }
                    for (q, k) in &a.tree.entries {
                        if let Some(h) = k.hash()
                            && is_within(&nfc_path(q), &place)
                            && !made_in_the_folder(h)
                        {
                            if let Some(n) = moved_in.get_mut(h)
                                && *n > 0
                            {
                                *n -= 1;
                                continue;
                            }
                            *live.entry(h.clone()).or_insert(0) += 1;
                        }
                    }
                }
            }
        }
        // A database lost while the root was away: counted at the step
        // that brings the disk back (a root's return, a confirmation, the
        // settle), which is never a person's act on that device, so the
        // disk seen is the disk as it was lost.
        for dev in lost_db.clone() {
            if let Some(d) = step.after.device(&dev)
                && d.root == RootState::Present
            {
                let mut lost = LostDisk::new(
                    d.tree.clone(),
                    trace.scenario.device(&dev).map(|spec| spec.volume),
                );
                lost.update(&mut live, &mut may, &step.after.server.tree, None);
                lost_disks.insert(dev.clone(), lost);
                lost_db.remove(&dev);
            }
        }
        // A person's act, or a backend act behind Hearth's back, which
        // the scanner reports as the same change (R37, R52: "a removal
        // on the backend behind Hearth's back is such an act").
        // A program's write into a file under its temporary name is a
        // content its person made: live, as an edit is, from the step
        // that shows it under the device's temporary names (one that
        // never comes about makes nothing).
        if let Event::Fault {
            device,
            fault: FaultOp::EditAfterRename(_, content),
        } = &step.event
        {
            to_be_written.insert((device.clone(), content.clone()));
        }
        // And the content it wrote over is replaced by that person, as by
        // an edit: retired (the simulator's seed 21581: the unsent `c5`
        // of a file moved to its temporary name for a conflict copy was
        // written over there, and the settled outcome still looked for
        // it). [`replaced_by_program`] says which content that is.
        to_be_written.retain(|(device, content)| {
            let shown = step
                .after
                .device(device)
                .is_some_and(|d| d.temporary.contains(content));
            if shown {
                *live.entry(content.clone()).or_insert(0) += 1;
                let volume = trace.scenario.device(device).map(|spec| spec.volume);
                if let Some((path, old)) =
                    replaced_by_program(before, &step.after, device, content, volume)
                {
                    retire(&mut live, &old);
                    // An edit as any other: where the rights refuse it on
                    // Hearth, Hearth keeps the old version (3.5
                    // Permissions; the simulator's seed 23985: Desk's
                    // program wrote into a read-only team's file, and
                    // Hearth's `c1` stayed beside Lap's copy of it).
                    let entries = before
                        .device(device)
                        .and_then(|b| b.synced.id_at(&path))
                        .into_iter()
                        .collect();
                    unsent.entry(device.clone()).or_default().files.push((
                        old,
                        path,
                        perms::UPDATE,
                        entries,
                    ));
                }
            }
            !shown
        });
        // A backend act replaces a content nobody saw and decided
        // against, and Hearth keeps nothing of it (R37, R52). A device
        // whose file of that entry holds the content, while its synced
        // row records another, does not know the content reached Hearth
        // (its upload's answer was lost): it finds Hearth's entry
        // changed against its own edit and keeps its version as a
        // conflict copy, the only copy there is. That content may stay,
        // once per such file (the simulator's seed 21465: reported by I7
        // as "on Hearth again").
        if let Event::Admin(op) = &step.event
            && crate::check::backend_act(op).is_some()
        {
            excuse_all(&mut may, unknowingly_sent(before, &step.after.server.tree));
        }
        let acted = match &step.event {
            Event::Person {
                side,
                act,
                applied: true,
            } => Some((side.clone(), act.clone())),
            // (Only when it happened: Hearth's tree changed at its step.)
            Event::Admin(op) if *before.server.tree != *step.after.server.tree => {
                crate::check::backend_act(op).map(|act| (Side::Web, act))
            }
            _ => None,
        };
        // An edit that leaves the bytes as they are is no change: an edit
        // is decided by hash, never by time (the lead's ruling MQ6, quick
        // seed 74: an unchanged "edit" does not beat Hearth's delete).
        let acted = acted.filter(|(side, act)| match act {
            Act::Edit { content, .. } => !superseded(&trace.scenario.devices, act, side, before)
                .iter()
                .any(|f| f.hash == *content),
            _ => true,
        });
        if let Some((side, act)) = acted {
            let (volume, made_here) = match &side {
                Side::Device(d) => (
                    trace.scenario.device(d).map(|spec| spec.volume),
                    made.get(d),
                ),
                Side::Web => (None, None),
            };
            // A device rename from a name inside sync to one outside it
            // is, for sync, the person's delete of what it takes out (R21
            // part 2: "an item renamed to such a name on one side is
            // deleted there for sync"), with the rights a delete needs
            // (seed 50642: Phone-1 renamed the synced `n1` to `.DS_Store`
            // and the delete went; the file renamed back out to `n3` was
            // one new version, not a second beside a live `n1`).
            let taken_out_to =
                taken_out_of_sync(&trace.scenario.devices, &side, &act, before, &step.after);
            let removal = taken_out_to.as_ref().map_or_else(
                || act.clone(),
                |_| match &act {
                    Act::Rename { from, .. } => Act::Delete { path: from.clone() },
                    other => other.clone(),
                },
            );
            // The places the folder this act deletes stands for, for R8:
            // its own path and, of each folder in it, the place Hearth
            // has its entry at (seed 32975: the person moved `d2` into
            // `d1` and made `d1` a file, while the web moved `d2/n3` into
            // a share; on Hearth the folder deleted with it is `d2`).
            let deleted_folders = folder_places(&side, &removal, before, made_here, volume);
            // The folders of present mounts this act removes on the
            // device: the removal is never sent and nothing of the mount
            // leaves Hearth (the lead, 2026-12-02, `mount_root_missing`),
            // so what is in them is retired by nothing.
            // Each as (the folder on the disk, the mount's place in the
            // device's synced tree). The two differ while the engine has
            // taken Hearth's move of the mount into its synced tree and
            // not yet carried it out on the disk (the simulator's race
            // scenes `local-move-mount-*`: the person deleted the folder
            // at its old place in between, and the files of the share
            // read as deleted by them).
            let removed_mounts: Vec<(String, String)> = match (&side, &act) {
                (Side::Device(d), Act::Delete { path } | Act::Retype { path, .. }) => {
                    before.device(d).map_or_default(|dv| {
                        before
                            .server
                            .mounts
                            .iter()
                            .filter(|(m, _)| !m.is_empty())
                            .filter_map(|(m, view)| {
                                let row = dv.synced.path_of(before.server.tree.id_at(m)?)?;
                                let folder = mount_folders.get(&(d.clone(), view.id.clone()))?;
                                Some((folder.clone(), nfc_path(row)))
                            })
                            .filter(|(folder, _)| {
                                is_within(folder, &nfc_path(path))
                                    && dv
                                        .tree
                                        .entries
                                        .iter()
                                        .any(|(q, k)| k.is_folder() && nfc_path(q) == *folder)
                            })
                            .collect()
                    })
                }
                _ => Vec::new(),
            };
            // The places of the files this act writes a new content into
            // where they stand (an edit), for the new version below.
            let mut written_over: Vec<Place> = Vec::new();
            for file in superseded(&trace.scenario.devices, &removal, &side, before) {
                // The lead on the simulator's race scenes
                // `crash-replace-file-*`: "After a crash the engine may
                // not assume what the person saw; where its own record
                // did not yet hold that the file had Hearth's content,
                // keeping the person's content as a conflict copy beside
                // Hearth's is the safe outcome and is allowed (a content
                // the person replaced may stay once in that case ...). A
                // needless conflict copy after a crash is acceptable; a
                // lost edit never is."
                if let Side::Device(d) = &side
                    && died.contains(d)
                    && before
                        .device(d)
                        .is_some_and(|dv| held_unrecorded(dv, &before.server.tree, &file))
                {
                    excuse(&mut may, &file.hash, 1);
                }
                // (Only what the mount holds on Hearth, a file the device
                // synced there with that content: a file of the person's
                // own made in the folder and never sent leaves with the
                // person's delete like any other; seeds 899, 1375.)
                let at = nfc_path(&file.path);
                let synced_in_a_removed_mount = match &side {
                    Side::Device(d) => before.device(d).is_some_and(|dv| {
                        removed_mounts.iter().any(|(folder, row)| {
                            is_within(&at, folder)
                                && dv.synced.hash_at(&format!("{row}{}", &at[folder.len()..]))
                                    == Some(&file.hash)
                        })
                    }),
                    Side::Web => false,
                };
                if synced_in_a_removed_mount {
                    continue;
                }
                // A file in a departed share's folder on a device is shut
                // out of sync (R6). A content the share held when it left
                // was retired then and kept aside for the share's return:
                // replacing it there retires nothing live elsewhere (seed
                // 12827, second shape: a copy made out of that folder stays
                // live when another device edits its own copy in the
                // folder). What the person made there since, and what the
                // share never took away (made there before it left, never
                // sent: seed 1938 of this work), is live as any edit, and
                // is retired as usual.
                if let Side::Device(d) = &side
                    && kept_for_return(&departed, &away, before, &file.path, &file.hash)
                    && !made_while_away
                        .get(d)
                        .is_some_and(|made| made.contains(&file.hash))
                {
                    continue;
                }
                // A file the person took out of sync was retired by that
                // rename (R21 part 2): replacing or deleting it out there
                // retires nothing more (seed 7352: the synced `n4` renamed
                // to `Thumbs.db` and then edited; the edit read as a
                // second delete of `c3`, while a copy of `c3` the person
                // had made was live at `n2`; seed 13874: also after a
                // settled point between the two).
                if let Side::Device(d) = &side
                    && retired_out.get(d).is_some_and(|out| {
                        out.iter().any(|(went, h)| {
                            *h == file.hash && is_within(&nfc_path(&file.path), went)
                        })
                    })
                {
                    continue;
                }
                let place = replaced_file(&side, &file, before, made_here, volume);
                if matches!(removal, Act::Edit { .. }) {
                    written_over.push(place.clone());
                }
                let item = item_places(&side, &file.path, before, made_here, volume);
                let h = file.hash;
                if let Side::Device(d) = &side {
                    let entries = item
                        .iter()
                        .filter_map(|place| match place {
                            Place::Entry(id) => Some(*id),
                            Place::Path(_) => None,
                        })
                        .collect();
                    unsent.entry(d.clone()).or_default().files.push((
                        h.clone(),
                        nfc_path(&file.path),
                        right_needed(&removal),
                        entries,
                    ));
                }
                match file.with_folder {
                    Some(folder) => {
                        // A folder deleted by itself is, to its engine, no
                        // more than the files in it are: until the engine
                        // sees the folder's own folder still there, a later
                        // delete of a folder above it is all it can tell
                        // (seed 7452: offline, the person deleted `n26`
                        // and then `n15` above it, while the web moved
                        // `n26` out of `n15`; R8 holds for the move out of
                        // `n15`).
                        if let (Side::Device(d), Act::Delete { .. } | Act::Retype { .. }) =
                            (&side, &act)
                        {
                            unseen_alone
                                .entry(d.clone())
                                .or_default()
                                .push((item.clone(), folder));
                        }
                        with_folder.push((item, deleted_folders.clone(), side.clone()));
                    }
                    None => {
                        if let (Side::Device(d), Act::Delete { .. }) = (&side, &act) {
                            unseen_alone
                                .entry(d.clone())
                                .or_default()
                                .push((item, file.path.clone()));
                        }
                    }
                }
                // Two people replacing the same file (one of them stale)
                // retire it once: the file is known by its entry.
                if retired.insert((h.clone(), place.clone())) {
                    retire(&mut live, &h);
                    if let (Side::Device(d), Some(to)) = (&side, &taken_out_to) {
                        retired_out
                            .entry(d.clone())
                            .or_default()
                            .push((to.clone(), h.clone()));
                        taken_out.entry(d.clone()).or_default().push((
                            to.clone(),
                            h.clone(),
                            place,
                        ));
                    }
                } else {
                    // Another person deleted or replaced the file a device
                    // took out of sync: that act stands whatever the
                    // device's rename turns out to be, so a rename back out
                    // unseen gives the file no life again (seed 17864: Lap,
                    // offline, renamed `d1` to `.DS_Store` and back to `n4`
                    // while the web deleted `d1/n2`, moved to `n2` by Desk).
                    for out in taken_out.values_mut() {
                        out.retain(|(_, th, tp)| !(*th == h && *tp == place));
                    }
                }
            }
            // A folder deleted (or made a file) on the device takes along,
            // for R8, the files deleted in it before that the engine never
            // saw gone while the folder was there.
            if let (Side::Device(d), Act::Delete { path } | Act::Retype { path, .. }) =
                (&side, &removal)
                && let Some(files) = unseen_alone.get(d)
            {
                let folder = nfc_path(path);
                for (item, p) in files {
                    if is_within(&nfc_path(p), &folder) && nfc_path(p) != folder {
                        with_folder.push((item.clone(), deleted_folders.clone(), side.clone()));
                    }
                }
            }
            // The files this rename takes along, each from and to where.
            if let Act::Rename { from, to } = &act {
                let tree = match &side {
                    Side::Web => Some(&*before.server.tree),
                    Side::Device(d) => before.device(d).map(|dv| &*dv.tree),
                };
                // Where the move took it from and to, as the folders above
                // the moved item at each end (their entries, and paths).
                let from_up = places_above(&side, from, before, made_here, volume);
                let to_up = places_above(&side, to, before, made_here, volume);
                // (The person names the item as the volume finds it, which
                // may be another spelling of the name the side stores: the
                // eleventh review's finding 9, seed 57715, Lap's FAT
                // `report.pdf` for Hearth's `Report.pdf`; the move out of
                // the folder another device deleted went unrecorded.)
                // (And what Hearth holds in the moved folder's entry: the
                // engine's move of the folder takes it along, also what
                // reached it on Hearth after this device last read; seed
                // 65078 of the generator at cd3c5bd: the web moved `n2`
                // into `d9/d11`, Lap, offline, moved `d9/d11` out of `d9`,
                // and Desk deleted `d9`.)
                let on_hearth = moved_folder_on_hearth(&side, from, before, volume);
                let from = side_key(volume, from);
                for (stored, k) in tree.map(|t| t.entries.iter()).into_iter().flatten() {
                    if let Some(h) = k.hash()
                        && is_within(&side_key(volume, stored), &from)
                    {
                        let item = item_places(&side, stored, before, made_here, volume);
                        moved.push((
                            side.clone(),
                            h.clone(),
                            item,
                            from_up.clone(),
                            to_up.clone(),
                        ));
                    }
                }
                for (id, h) in on_hearth {
                    if !moved
                        .iter()
                        .any(|m| m.0 == side && m.2.contains(&Place::Entry(id)))
                    {
                        moved.push((
                            side.clone(),
                            h,
                            BTreeSet::from([Place::Entry(id)]),
                            from_up.clone(),
                            to_up.clone(),
                        ));
                    }
                }
            }
            if let Side::Device(d) = &side {
                // A file the person moves out of a departed share's folder
                // is theirs again and goes up from where it is (R6: "until
                // ... the person acts in it"; seed 12827): live again.
                // Each device's file so moved out goes up as a file of its
                // own: a content the share took away when it left (retired
                // then, kept for its return) is one more version per such
                // file, once per file however often it moves (seed 51322:
                // Lap and Phone-1 each moved their own copy of the departed
                // folder out, and two files went up). One the person made
                // there since was live from its making.
                if let Act::Rename { from, to } = &act
                    && in_departed(&departed, before, from)
                    && !in_departed(&departed, before, to)
                    && let Some(dv) = step.after.device(d)
                {
                    let (from_n, to_n) = (nfc_path(from), nfc_path(to));
                    for (q, k) in &dv.tree.entries {
                        let q = nfc_path(q);
                        if let Some(h) = k.hash()
                            && is_within(&q, &to_n)
                        {
                            let was_at = format!("{from_n}{}", &q[to_n.len()..]);
                            let kept = kept_for_return(&departed, &away, before, &was_at, h)
                                && !made_while_away.get(d).is_some_and(|made| made.contains(h));
                            let e = live.entry(h.clone()).or_insert(0);
                            if kept && returned.insert((d.clone(), was_at, h.clone())) {
                                *e += 1;
                            } else {
                                *e = (*e).max(1);
                            }
                        }
                    }
                }
                // A file the person moves out of their folder shut out at
                // a mount's place (the lead's `mount_place_taken`: their
                // own, untouched, nothing in it uploaded) goes up from
                // where it lands as a file of its own: one more version
                // a person has, beside whatever of that content Hearth
                // holds (seed 21452: after a lost database Lap's `Team`
                // held its copy of a file Desk had since made a conflict
                // copy; moved out, it went up beside that copy).
                if let Act::Rename { from, to } = &act
                    && let (Some(was), Some(dv)) = (before.device(d), step.after.device(d))
                {
                    let shut_out: Vec<String> = was
                        .listed
                        .iter()
                        .filter_map(|(at, why)| match at {
                            ListedAt::Device(p) if why == "mount_place_taken" => Some(nfc_path(p)),
                            _ => None,
                        })
                        .collect();
                    let inside = |p: &str| shut_out.iter().any(|f| is_within(p, f));
                    let (from_n, to_n) = (nfc_path(from), nfc_path(to));
                    // (Not a content the person made in that folder: it was
                    // live from its making, and moving it out is the same
                    // file; seed 30987: made there, moved out, then edited,
                    // and counted twice it was looked for after the edit.)
                    let made_in_the_folder = |h: &Hash| {
                        made_at.get(d).is_some_and(|m| {
                            m.iter().any(|(p, made)| made == h && is_within(p, &from_n))
                        })
                    };
                    if inside(&from_n) && !inside(&to_n) {
                        for (q, k) in &dv.tree.entries {
                            if let Some(h) = k.hash()
                                && is_within(&nfc_path(q), &to_n)
                                && !made_in_the_folder(h)
                            {
                                *live.entry(h.clone()).or_insert(0) += 1;
                            }
                        }
                    }
                }
                // A file the person renames out of a name outside sync
                // into one inside it is, for sync, a creation (R21: "and
                // renaming one out of it a creation"): one more version a
                // person has, beside whatever of that content Hearth holds
                // (seed 41927: a synced file of a mount without the right
                // to delete renamed to `Thumbs.db`, its delete refused and
                // the file downloaded again, then renamed to `n4`).
                if let Act::Rename { from, to } = &act
                    && let (Some(was), Some(dv), Some(vol)) =
                        (before.device(d), step.after.device(d), volume)
                    && crate::check::outside_sync(&was.tree, from, vol)
                    && !crate::check::outside_sync(&dv.tree, to, vol)
                {
                    let to_n = nfc_path(to);
                    let from_n = nfc_path(from);
                    // (Not a content the person made under that name: it
                    // was live from its making, and the rename is the same
                    // file; seed 2482: made as `.~lock.report.odt#`,
                    // renamed to `n3` and deleted, it was looked for after.)
                    let made_under_it = |h: &Hash| {
                        made_at.get(d).is_some_and(|m| {
                            m.iter().any(|(p, made)| made == h && is_within(p, &from_n))
                        })
                    };
                    // (Nor the synced file itself, renamed through the
                    // name outside sync while its engine saw neither step:
                    // its row still names the content, and the disk holds
                    // it at the row's place no more. The engine finds a
                    // move, as it is; seed 4783: Desk, offline, renamed
                    // `n1` to `.~lock.report.odt#` and on to `n3`.)
                    let a_move_unseen = |h: &Hash| {
                        was.synced.entries.iter().any(|(row, k)| {
                            k.hash() == Some(h)
                                && !was
                                    .tree
                                    .entries
                                    .iter()
                                    .any(|(q, kk)| nfc_path(q) == *row && kk.hash() == Some(h))
                        })
                    };
                    // What comes back into sync is no longer out there.
                    if let Some(out) = retired_out.get_mut(d) {
                        out.retain(|(went, _)| !is_within(went, &from_n));
                    }
                    // (Such a move unseen was no delete for sync either: what
                    // the rename in retired is live again, if the file
                    // brings it back. One edited out there holds the
                    // person's new content: that edit replaced the old one,
                    // which stays retired; seed 69736: a copy renamed to
                    // `Thumbs.db`, edited there and renamed to `n4`, all
                    // offline, which the engine sends as the entry's edit
                    // and move.)
                    let brought_back = |h: &Hash| {
                        dv.tree
                            .entries
                            .iter()
                            .any(|(q, k)| is_within(&nfc_path(q), &to_n) && k.hash() == Some(h))
                    };
                    if let Some(out) = taken_out.get_mut(d) {
                        out.retain(|(went, h, place)| {
                            if !(is_within(went, &from_n) && a_move_unseen(h) && brought_back(h)) {
                                return true;
                            }
                            retired.remove(&(h.clone(), place.clone()));
                            *live.entry(h.clone()).or_insert(0) += 1;
                            false
                        });
                    }
                    for (q, k) in &dv.tree.entries {
                        if let Some(h) = k.hash()
                            && is_within(&nfc_path(q), &to_n)
                            && !made_under_it(h)
                            && !a_move_unseen(h)
                        {
                            *live.entry(h.clone()).or_insert(0) += 1;
                        }
                    }
                }
                if let Act::Rename { from, to } = &act {
                    unsent
                        .entry(d.clone())
                        .or_default()
                        .renamed(volume, from, to);
                    // What the person made goes where the rename takes
                    // it: a later file under the old name is another one
                    // (seed 42299: a copy made as `cache.tmp` was renamed
                    // to `n1`, and the synced file renamed to `cache.tmp`
                    // and back out to `n4` was taken for the copy, made
                    // there, and so for no new version).
                    // A rename that takes them out of sync retired them
                    // (R21 part 2): they are no longer made there, and a
                    // rename back into sync is a creation (seed 26185: an
                    // edit renamed to `cache.tmp` and on to `n4`).
                    if let Some(m) = made_at.get_mut(d) {
                        let (from_n, to_n) = (nfc_path(from), nfc_path(to));
                        let out = taken_out_to.is_some();
                        *m = std::mem::take(m)
                            .into_iter()
                            .filter(|(p, _)| !(out && is_within(p, &from_n)))
                            .map(|(p, h)| {
                                if is_within(&p, &from_n) {
                                    (format!("{to_n}{}", &p[from_n.len()..]), h)
                                } else {
                                    (p, h)
                                }
                            })
                            .collect();
                    }
                }
                made.entry(d.clone()).or_default().note(&act);
            }
            let lands = match &act {
                Act::Create { path, .. } | Act::Edit { path, .. } | Act::Retype { path, .. } => {
                    Some(path)
                }
                Act::Copy { to, .. } | Act::Rename { to, .. } => Some(to),
                Act::Mkdir { .. } | Act::Delete { .. } => None,
            };
            for h in act_content(&trace.scenario.devices, &act, &side, before) {
                if let Side::Device(d) = &side
                    && lands.is_some_and(|p| in_departed(&departed, before, p))
                {
                    made_while_away
                        .entry(d.clone())
                        .or_default()
                        .insert(h.clone());
                }
                if let (Side::Device(d), Some(p)) = (&side, lands) {
                    made_at
                        .entry(d.clone())
                        .or_default()
                        .insert((nfc_path(p), h.clone()));
                }
                // A content written into a file is a new version of that
                // file, however often the same bytes were there before: a
                // later replace retires it again (the simulator's quick
                // seed 71148, M35: the web wrote `c0` into `n6` a second
                // time, after `c8` and `c9`, and then `c10`; the first
                // replace's record of `c0` there held the second for
                // retired already, and `c0` was looked for at the settled
                // point). "Retired once" is for two people replacing one
                // version, never for two versions. The file is known as a
                // later replace will know it: where the act wrote over a
                // file, by that file's place; and by the place its new
                // content has after the act.
                let made_now = match &side {
                    Side::Device(d) => made.get(d),
                    Side::Web => None,
                };
                let landed = lands.map(|p| {
                    let file = Replaced {
                        hash: h.clone(),
                        path: p.clone(),
                        with_folder: None,
                    };
                    replaced_file(&side, &file, &step.after, made_now, volume)
                });
                for place in written_over.iter().chain(landed.iter()) {
                    retired.remove(&(h.clone(), place.clone()));
                }
                *live.entry(h).or_insert(0) += 1;
            }
        }
        match &step.event {
            // A program's write into a file under its temporary name is a
            // content its person made (`fault edit-after-rename`): live
            // from the fault on, as an edit is.
            Event::Admin(AdminOp::Refuse { path, .. }) => {
                // From now on Hearth refuses every write there: what it
                // holds there stays, whatever a device has not sent yet
                // (I10: refused items are left untouched on the side that
                // has them; seed 239).
                let path = nfc_path(path);
                let mut under: BTreeMap<Hash, usize> = BTreeMap::new();
                for (p, k) in &step.after.server.tree.entries {
                    if is_within(p, &path)
                        && let Some(h) = k.hash()
                    {
                        *under.entry(h.clone()).or_insert(0) += 1;
                    }
                }
                excuse_all(&mut may, under);
                refused.push(path);
            }
            Event::Fault {
                device,
                fault: FaultOp::Deny(path),
            } => {
                denied
                    .entry(device.clone())
                    .or_default()
                    .push(nfc_path(path));
            }
            Event::Fault {
                device,
                fault: FaultOp::DenyEnd(path),
            } => {
                if let Some(paths) = denied.get_mut(device) {
                    paths.retain(|p| *p != nfc_path(path));
                }
            }
            // A file in use (3.10) holds back what is to be done with it
            // while the disk reports it so, as a denied path does.
            Event::Fault {
                device,
                fault: FaultOp::InUse(path),
            } if before
                .device(device)
                .is_some_and(|d| crate::listing::has_file(&d.tree, &nfc_path(path))) =>
            {
                in_use
                    .entry(device.clone())
                    .or_default()
                    .push(nfc_path(path));
            }
            Event::Fault {
                device,
                fault: FaultOp::InUseEnd(path),
            } => {
                if let Some(paths) = in_use.get_mut(device) {
                    paths.retain(|p| *p != nfc_path(path));
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::RootBack,
            } if replaced.contains_key(device) => {
                // The original disk is back with everything it held (the
                // lead's ruling MQ7): what was saved there is live again.
                // What the replacement took out of the live counts comes
                // back; what people replaced meanwhile stays replaced (seed
                // 7180: the web edited the file while the root was away).
                if let Some(taken) = replaced.remove(device) {
                    for (h, n) in taken.into_iter().filter(|(_, n)| *n > 0) {
                        *live.entry(h).or_insert(0) += n;
                    }
                }
                // And what the person saved into the folder that stood
                // in the root's place leaves with that folder (the
                // lead's ruling of 2026-12-04, the simulator's quick seed
                // 20843: "It was never in the synced folder ..., so it
                // is no content the engine owes anyone: the model's
                // counts drop it at root-back"). The files the person
                // made there, as that folder held them just before.
                if let (Some(d), Some(made_here)) = (before.device(device), made_at.get(device))
                    && d.root == RootState::Replaced
                {
                    for (p, k) in &d.tree.entries {
                        if let Some(h) = k.hash()
                            && made_here.contains(&(nfc_path(p), h.clone()))
                            && let Some(n) = live.get_mut(h)
                        {
                            *n = n.saturating_sub(1);
                            if *n == 0 {
                                live.remove(h);
                            }
                        }
                    }
                }
            }
            Event::Confirm { device } => {
                // "Go on" with a replaced root: the new, empty root is the
                // root from now on; the old disk does not come back.
                replaced.remove(device);
            }
            Event::Fault {
                device,
                fault: FaultOp::RootReplaced,
            } => {
                let taken = replaced.entry(device.clone()).or_default();
                // The files of the old root went with it, by an act
                // outside the engine (an unplugged disk, a folder
                // replaced). Each content that disk held stays live only
                // as often as a person can still see it elsewhere: among
                // Hearth's files, or on another device's disk as a file
                // of that device's own (one its synced tree does not
                // record at that path), counted as the most any one of
                // them holds. Another device's synced copy stands for
                // Hearth's file and nothing more: where Hearth has since
                // replaced or deleted it, that copy is only waiting to
                // go (seeds 219, 3588). A version kept alive only by the
                // lost disk (a file that differed after a lost database,
                // seed 298) is gone with that disk. Contents the old root
                // did not hold are not touched.
                // A file of Hearth's that another device's person has
                // replaced or deleted, not yet sent, is no place either: it
                // is only waiting to go, as that device's synced copy is
                // (seed 22932: the copy the person made on the old root was
                // the content's one live file, and Hearth's file of it was
                // already edited on another device).
                if let Some(old) = last_disk.get(device) {
                    for h in old.hash_counts().into_keys() {
                        let hearth = &step.after.server.tree;
                        let waiting_to_go = unsent
                            .iter()
                            .filter(|(name, _)| *name != device)
                            .flat_map(|(_, u)| &u.files)
                            .filter(|(c, p, _, _)| {
                                *c == h && hearth.hash_at(&nfc_path(p)) == Some(&h)
                            })
                            .count();
                        let on_hearth = hearth
                            .hash_counts()
                            .get(&h)
                            .map(|n| n.saturating_sub(waiting_to_go));
                        let elsewhere = step
                            .after
                            .devices
                            .iter()
                            .filter(|(name, _)| *name != device)
                            .map(|(_, d)| files_of_its_own(d, &h))
                            .chain(on_hearth)
                            .max()
                            .unwrap_or(0);
                        if let Some(n) = live.get_mut(&h) {
                            let was = *n;
                            *n = (*n).min(elsewhere);
                            *taken.entry(h.clone()).or_insert(0) += was - *n;
                            if *n == 0 {
                                live.remove(&h);
                            }
                        }
                    }
                }
                // Confirmed, the new root starts without history: deletes
                // made on the old one cannot be known, so what Hearth holds
                // comes back (R5).
                excuse_all(&mut may, step.after.server.tree.hash_counts());
            }
            Event::Admin(AdminOp::ShareArrive { .. }) => {
                // Back as it was live when it left; a first arrival brings
                // what the share holds. Known by its identity, where Hearth
                // placed it (contract (o): under a numbered name where home
                // holds its own).
                if let Some((mount, id)) = mount_placed(before, &step.after) {
                    share_arrived(
                        &mount,
                        &id,
                        before,
                        &step.after,
                        &mut Shares {
                            away: &mut away,
                            departed: &mut departed,
                            told_gone: &mut told_gone,
                        },
                        &mut live,
                        &mut may,
                    );
                }
            }
            Event::Admin(AdminOp::ShareLeave { .. }) => {
                // Its files left the person's view; they are the owner's
                // and still on the owner's Hearth (sync-api 4). Kept by the
                // mount's identity; its folder is judged at the place it
                // had, which contract (o) may have numbered.
                if let Some((folder, id)) = mount_placed(&step.after, before) {
                    let mut kept: Live = Live::new();
                    // A file a person had moved out of the share on a device,
                    // not yet sent, is theirs and goes up from where it is
                    // (seed 7525): its content stays live. Known by the entry:
                    // the device's synced row of that very entry is inside the
                    // share (the device held it there), and its disk holds the
                    // content outside the share at a path its synced tree does
                    // not record so. A file the device never held inside the
                    // share is no such file, wherever its person moved it: the
                    // web moved it in, and the share took it along (seed 15003,
                    // a copy left where Hearth had it before, and again with
                    // the device's own rename of it meanwhile).
                    let moved_out = |id: Option<crate::tree::EntryId>, h: &Hash| {
                        before.devices.values().any(|d| {
                            let held_inside = id
                                .and_then(|id| d.synced.path_of(id))
                                .is_some_and(|row| is_within(&nfc_path(row), &folder));
                            held_inside
                                && d.tree.entries.iter().any(|(q, k)| {
                                    let q = nfc_path(q);
                                    k.hash() == Some(h)
                                        && !is_within(&q, &folder)
                                        && d.synced.hash_at(&q) != Some(h)
                                })
                        })
                    };
                    for (p, k) in &before.server.tree.entries {
                        if is_within(p, &folder)
                            && let Some(h) = k.hash()
                            && live.contains_key(h)
                            && !moved_out(before.server.tree.id_at(p), h)
                        {
                            *kept.entry(h.clone()).or_insert(0) += 1;
                            retire(&mut live, h);
                        }
                    }
                    // Such a file may hold a content another person replaced:
                    // an edit of the entry in the share, sent before it left
                    // (seeds 21271 and 25597) or still unsent on that person's
                    // device (seed 25597 on 635ae82). The person's file is
                    // theirs all the same, and goes up from where it is with
                    // the content it has (R6, seed 7525's rule): let stay, once
                    // per such file, a content no longer live.
                    for p in before.server.tree.entries.keys() {
                        let Some(id) = before.server.tree.id_at(p) else {
                            continue;
                        };
                        if !is_within(p, &folder) {
                            continue;
                        }
                        for old in moved_out_contents(before, &folder, id) {
                            if !live.contains_key(&old) {
                                let n = may.get(&old).copied().unwrap_or(0) + 1;
                                may.insert(old, n);
                            }
                        }
                    }
                    away.insert(id.clone(), kept);
                    departed.insert(folder, id);
                }
            }
            Event::Admin(AdminOp::Restore) => {
                restored = true;
                // What was only on Hearth after the backup is gone by the
                // operator's act; everything on a disk comes back by the
                // resync by hashes (sync.md 3.11), and so does the backup.
                // The resync after a restore has no history either: an
                // edit made then is not known as one, so what was there
                // may stay beside it (as I12).
                let old = std::mem::take(&mut live);
                retired.clear();
                live = live_after_restore(&step.after, &last_disk);
                // That count takes in every disk, the folders of shares
                // still away among them: what is there is live from now
                // on, and replacing it there retires it (seed 49).
                for (name, d) in &step.after.devices {
                    for (p, k) in &d.tree.entries {
                        if let Some(h) = k.hash()
                            && in_departed(&departed, &step.after, p)
                        {
                            made_while_away
                                .entry(name.clone())
                                .or_default()
                                .insert(h.clone());
                        }
                    }
                }
                // Every device resyncs alone: each keeps what differs as
                // a conflict copy of its own (R22's price: "what was
                // edited since ... has a conflict copy"), so a content
                // may be on Hearth once for the restored Hearth and once
                // per disk that holds it (seed 56).
                let mut copies = step.after.server.tree.hash_counts();
                for (name, d) in &step.after.devices {
                    let disk = disk_at_restore(name, d, &last_disk);
                    for (h, n) in disk.map_or_default(|t| t.hash_counts()) {
                        *copies.entry(h).or_insert(0) += n;
                    }
                }
                for (h, n) in &old {
                    let c = copies.entry(h.clone()).or_insert(0);
                    *c = (*c).max(*n);
                }
                excuse_all(&mut may, copies);
                // Each device resyncs as after a lost database (R22
                // part 2): its unread files keep that allowance
                // ([`LostDisk::at_restore`]). A device whose database is
                // already lost keeps that disk, which counts more.
                for (name, d) in &step.after.devices {
                    if let Some(disk) = disk_at_restore(name, d, &last_disk) {
                        let volume = trace.scenario.device(name).map(|spec| spec.volume);
                        lost_disks
                            .entry(name.clone())
                            .or_insert_with(|| LostDisk::at_restore(disk.clone(), volume));
                    }
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => {
                // Without history every local file that differs from
                // Hearth's is kept as a conflict copy (I12): [`LostDisk`].
                match step.after.device(device) {
                    Some(d) if d.root == RootState::Present => {
                        let mut lost = LostDisk::new(
                            d.tree.clone(),
                            trace.scenario.device(device).map(|spec| spec.volume),
                        );
                        lost.update(&mut live, &mut may, &step.after.server.tree, None);
                        lost_disks.insert(device.clone(), lost);
                    }
                    _ => {
                        lost_db.insert(device.clone());
                    }
                }
                excuse_all(&mut may, before.server.tree.hash_counts());
                // What was retired stays retired: the files are Hearth's
                // entries, which one device's lost database does not
                // change, and that device's own replaces from now on are
                // known by their paths (no synced row names an entry).
                // Seed 21008: the web replaced `d1/n2`'s `c5`; Lap lost its
                // database; Desk's stale delete of the same entry retired
                // `c5` a second time, and the conflict copy Lap's loss
                // keeps (I12) read as one copy too many.
            }
            Event::Settled => {
                let after = &step.after;
                let seen = visible(trace, after);
                for h in live.keys().filter(|h| !seen.contains_key(*h)) {
                    out.push(Violation {
                        guarantee: Guarantee::I1,
                        step: Some(i),
                        device: None,
                        path: None,
                        expected: format!("content {h}, which no person replaced or deleted, on Hearth or listed on a device"),
                        found: "it is in neither place".into(),
                    });
                }
                let on_hearth = after.server.tree.hash_counts();
                for (p, k) in &after.server.tree.entries {
                    if let Some(h) = k.hash()
                        && !live.contains_key(h)
                        && may.get(h).copied().unwrap_or(0) == 0
                    {
                        out.push(Violation {
                            guarantee: Guarantee::I7,
                            step: Some(i),
                            device: None,
                            path: Some(p.clone()),
                            expected: format!(
                                "content {h} gone: a person replaced or deleted it after seeing it"
                            ),
                            found: "it is on Hearth again".into(),
                        });
                    }
                }
                for (h, n) in &on_hearth {
                    let allowed =
                        live.get(h).copied().unwrap_or(0) + may.get(h).copied().unwrap_or(0);
                    // A content no person made is I7's (above), not a copy.
                    if *n > allowed && allowed > 0 {
                        out.push(Violation {
                            guarantee: Guarantee::I9,
                            step: Some(i),
                            device: None,
                            path: None,
                            expected: format!("content {h} on Hearth at most {allowed} times (once per version people made)"),
                            found: format!("{n} files hold it"),
                        });
                    }
                }
                // What a rule let stay and is on Hearth now is an ordinary
                // file from here on. Two equal files people made
                // separately may have become one (the creation row "equal
                // hash: adopt as one node"): from here on each content is
                // live as often as it is visible, so deleting that one
                // file retires it.
                // Counted where it is visible, not only on Hearth: a file a
                // rule let stay may stand beside one outside sync on a disk
                // that the resync did not know for the same file (seed 2178:
                // a folder renamed to an ignored name after a lost database;
                // Hearth's copy stayed and came down again, and deleting the
                // ignored one leaves Hearth's live).
                // (Outside sync only: a listed item stands for Hearth's own
                // file and is no second one; seed 6580.)
                // And as often as any one disk holds it: every file on a
                // disk is one a person can delete by itself (seed 9733:
                // after a restore the person's copy that stays local,
                // listed `read_only_create`, stands beside Hearth's file
                // that came down again; deleting the local one leaves
                // Hearth's live). A disk holds a file of Hearth's once,
                // so this never counts one file twice.
                let outside = outside_sync_files(trace, after);
                let one_disk = most_on_one_disk(after);
                for (h, n) in &on_hearth {
                    if may.get(h).copied().unwrap_or(0) > 0 && !waiting.contains(h) {
                        let e = live.entry(h.clone()).or_insert(0);
                        *e = (*e)
                            .max(n + outside.get(h).copied().unwrap_or(0))
                            .max(one_disk.get(h).copied().unwrap_or(0));
                    }
                }
                for (h, n) in &mut live {
                    *n = (*n).min(seen.get(h).copied().unwrap_or(0)).max(1);
                }
                retired.clear();
                // What waits in a folder kept local (refused
                // `e2ee_required`, shut out at a mount's place) has not
                // gone up yet: an allowance a rule gave its content lasts
                // until it can (seed 33273: after a restore both devices'
                // copies waited for the policy to lift, past the window).
                let held_files: BTreeSet<&Hash> = after
                    .devices
                    .values()
                    .flat_map(|d| {
                        let held: Vec<String> =
                            local_folders_held(d).into_iter().map(|(p, _)| p).collect();
                        d.tree
                            .entries
                            .iter()
                            .filter(move |(p, _)| held.iter().any(|f| is_within(&nfc_path(p), f)))
                            .filter_map(|(_, k)| k.hash())
                    })
                    .collect();
                may.retain(|h, _| waiting.contains(h) || held_files.contains(h));
                undecided = in_use_undecided(after, restored, &undecided);
                for (_, h) in &undecided {
                    let n = may.get(h).copied().unwrap_or(0) + 1;
                    may.insert(h.clone(), n);
                }
            }
            _ => {}
        }
        // What a lost database's disk holds that differs from Hearth as it
        // is now (Hearth may have moved on since the loss).
        // Only until the device's engine acts again: its resync reads
        // Hearth as it is then, and from there on it has history again
        // (seed 6017: Hearth's later delete of a file the resync had
        // matched is an ordinary delete). Save for a file the disk
        // refuses to read (in use, or under a denied path): the resync
        // cannot read it, it has no history
        // until its read (the lead's ruling of 2026-12-05 on an unread
        // file: then "different [is] a conflict copy sent"), and what
        // Hearth does at its name meanwhile is compared with it as at the
        // loss, past settled points too.
        let acted = crate::check::engine_device(&step.event);
        if matches!(step.event, Event::Settled) || acted.is_some() {
            lost_disks.retain(|dev, lost| {
                if acted.is_some_and(|a| a != dev) {
                    return true;
                }
                let in_use_here = in_use.get(dev).map_or(&[][..], Vec::as_slice);
                let denied_here = denied.get(dev).map_or(&[][..], Vec::as_slice);
                let unread = |p: &str| {
                    in_use_here.iter().any(|u| u == p)
                        || denied_here.iter().any(|d| is_within(p, d))
                };
                let row_less = |p: &str| {
                    step.after
                        .device(dev)
                        .is_some_and(|d| d.synced.get(p).is_none())
                };
                lost.keep_only(|p| unread(p) && row_less(p))
            });
        }
        if let Some(dev) = crate::check::engine_device(&step.event) {
            // The engine's own move of a folder above an unsent change
            // takes the change along on the disk (seed 25353: Hearth renamed
            // the folder, the device followed, and the edited file came to
            // a path its disk denies; the change was then held there).
            if let (Some(b), Some(a)) = (before.device(dev), step.after.device(dev))
                && let crate::check::DiskChange::Moved { from, to } =
                    crate::check::disk_change(&b.tree, &a.tree)
            {
                if let Some(changes) = unsent.get_mut(dev) {
                    let volume = trace.scenario.device(dev).map(|spec| spec.volume);
                    changes.renamed(volume, &from, &to);
                }
                // A file in use goes along too, untouched, and stays in
                // use where it is now (3.10, as `check_in_use` follows it;
                // seed 3669: Hearth renamed `d3` to `D3`, the device
                // followed, and the person's edit of the file in use
                // waited at its new path).
                if let Some(paths) = in_use.get_mut(dev) {
                    let (from, to) = (nfc_path(&from), nfc_path(&to));
                    for p in paths.iter_mut() {
                        if is_within(p, &from) && *p != from {
                            *p = format!("{to}{}", &p[from.len()..]);
                        }
                    }
                }
            }
            // The engine observes its disk: a deleted file whose folder it
            // sees still there is known as deleted on its own (cell D).
            if let (Some(files), Some(disk)) = (unseen_alone.get_mut(dev), before.device(dev)) {
                files.retain(|(_, p)| {
                    let folder = crate::tree::parent_path(p);
                    !folder.is_empty() && disk.tree.get(folder).is_none()
                });
            }
        }
        for (dev, lost) in &mut lost_disks {
            let now = step.after.device(dev).map(|d| &*d.tree);
            lost.update(&mut live, &mut may, &step.after.server.tree, now);
            if let Some(d) = step.after.device(dev)
                && d.root == RootState::Present
            {
                lost.note_deleted_unread(&mut may, &step.after.server.tree, &d.tree);
            }
        }
        // The lead's ruling MQ10 (contract 6.8, R22): after a restore a
        // device compares without a base, and every content of its disk
        // that differs from Hearth's restored one goes up as a conflict
        // copy, which keeps work made after the backup. Such a copy may be
        // on Hearth even when a person had replaced that content (one
        // device's replace reached Hearth, its answer was lost, and the
        // person edited again; another device had downloaded it): no
        // device sent a content it did not hold. Allowed: a new conflict
        // copy on Hearth, made by an engine step of a device whose disk
        // held that content when the step began, one per losing version
        // (I9): each device at most as many copies of a content in the
        // window as its disk held files of it when the step began. A copy
        // of a content the sending device no longer holds stays a finding,
        // and so does a second copy of one file.
        if restored
            && let Some(dev) = crate::check::engine_device(&step.event)
            && let Some(disk) = before.device(dev).map(|d| &d.tree)
        {
            // The losing versions: the disk's files whose content differs
            // from what Hearth holds at that path (MQ10: "every device
            // content that differs from Hearth's restored content"; the
            // third review's note 18: a file equal to Hearth's there is no
            // losing version).
            let mut held: BTreeMap<Hash, usize> = BTreeMap::new();
            for (p, k) in &disk.entries {
                if let Some(h) = k.hash()
                    && before.server.tree.hash_at(&nfc_path(p)) != Some(h)
                {
                    *held.entry(h.clone()).or_insert(0) += 1;
                }
            }
            for (p, k) in &step.after.server.tree.entries {
                if let Some(h) = k.hash()
                    && before.server.tree.get(p).is_none()
                    && crate::name::parse_conflict_name(crate::tree::base_name(p)).is_some()
                {
                    let made = restore_copies
                        .entry((dev.to_string(), h.clone()))
                        .or_insert(0);
                    if *made < held.get(h).copied().unwrap_or(0) {
                        *made += 1;
                        let n = may.get(h).copied().unwrap_or(0) + 1;
                        may.insert(h.clone(), n);
                    }
                }
            }
        }
        if matches!(step.event, Event::Settled) {
            restored = false;
            restore_copies.clear();
        }
        // A change that sits under a refused or denied path, or a name
        // Hearth refuses, is not sent, whichever came first, the change or
        // the refusal (seeds 239, 320, 902, 10717): what it replaced may
        // stay on Hearth.
        // Each unsent change counts once, however many of the rules hold
        // it back (seed 239's companion: a change under a refused path is
        // both "under" it and "held under" it, and was let stay twice).
        let mut held_back: Vec<Hash> = Vec::new();
        waiting.clear();
        // A change made in a share's folder before the share left, not yet
        // sent, is shut out with the folder (R6: "nothing in it is
        // uploaded anywhere"; shrunk seed 25597: Lap moved the file out of
        // the team folder by id while Desk, offline, edited its copy
        // there; the edit stays in Desk's departed folder, and the entry's
        // content in home is no resurrection).
        // (Only on a device that was told the share left: to any other
        // the mount is present and the change still to send, `told_gone`.)
        let departed_now: Vec<(&String, &String)> = departed
            .iter()
            .filter(|(place, id)| {
                step.after
                    .server
                    .mounts
                    .get(*place)
                    .is_none_or(|now| now.id != **id)
            })
            .collect();
        for (device, changes) in &unsent {
            let departed_folders: Vec<String> = departed_now
                .iter()
                .filter(|(_, id)| told_gone.contains(&(device.clone(), (*id).clone())))
                .map(|(place, _)| (*place).clone())
                .collect();
            // The folders this device keeps local: those that hold all
            // their person changed, and those that hold only a delete.
            let (held_all, held_deletes): (Vec<String>, Vec<String>) = {
                let (all, deletes): (Vec<_>, Vec<_>) = step
                    .after
                    .device(device)
                    .map_or_else(Vec::new, local_folders_held)
                    .into_iter()
                    .partition(|(_, content)| *content);
                (
                    all.into_iter().map(|(p, _)| p).collect(),
                    deletes.into_iter().map(|(p, _)| p).collect(),
                )
            };
            let mut pending: BTreeMap<usize, &Hash> = changes.under(&refused).collect();
            // And a change of a file the device lists as refused by
            // Hearth (that the listing is true is I10's business: the
            // last refusal it received, or its owner's used-up quota;
            // the simulator's seed 21301).
            let listed_refused: Vec<String> =
                step.after.device(device).map_or_else(Vec::new, |d| {
                    d.listed
                        .iter()
                        .filter_map(|(at, why)| match at {
                            ListedAt::Device(p) if why.starts_with("refused:") => Some(nfc_path(p)),
                            _ => None,
                        })
                        .collect()
                });
            pending.extend(changes.under(&listed_refused));
            pending.extend(changes.under(&departed_folders));
            pending.extend(changes.held_under(&refused, &step.after.server.tree));
            pending.extend(changes.under_refused_names());
            if let Some(paths) = denied.get(device) {
                pending.extend(changes.under(paths));
                // And a change of a file Hearth has moved to a place the
                // device's disk denies: the item waits there, Hearth's
                // end listed `denied` and the device's pointing at it, as
                // at a refused path (seed 17825: offline, Lap edited
                // `d2/n2` while Desk moved it to `d2/n4`, which Lap's disk
                // denies).
                pending.extend(changes.held_under(paths, &step.after.server.tree));
            }
            // A change inside a folder kept local (a top folder Hearth
            // refused under the encryption policy, one shut out at a
            // mount's place) waits with the folder while it is listed so
            // (contract (p): the person's move into it waits, and an edit
            // after the move with it; seeds 8010, 6480, 3272).
            // (A folder at a mount's place holds only a delete: the
            // edit, its file still on the disk, is sent.)
            if let Some(d) = step.after.device(device) {
                pending.extend(changes.under(&held_all));
                pending.extend(changes.under(&held_deletes).filter(|(i, _)| {
                    !crate::listing::has_file(&d.tree, &nfc_path(&changes.files[*i].1))
                }));
            }
            // And a change of a file Hearth has inside a mount that waits
            // for such a folder at its place: that mount is not synced on
            // this device while it waits, and nothing is written into it
            // (the lead's `mount_place_taken`; seed 23873: the person
            // deleted their file another device had moved into the mount).
            let waiting_mounts: Vec<String> =
                step.after.device(device).map_or_else(Vec::new, |d| {
                    d.listed
                        .iter()
                        .filter_map(|(at, why)| match at {
                            ListedAt::Device(p) if why == "mount_place_taken" => Some(nfc_path(p)),
                            _ => None,
                        })
                        .collect()
                });
            pending.extend(changes.held_under(&waiting_mounts, &step.after.server.tree));
            // And a change of a file Hearth has inside an item of Hearth's
            // that waits on this device (`name_clash`, `device_refused`):
            // the device writes nothing into it (I10; R21 part 3), so the
            // person's delete there waits (seed 37817: Desk made `d1` a
            // file while Lap moved it into `F5.TXT`, which waits on Desk).
            // So does a mount whose folder the person removed (the lead's
            // ruling on seeds 9157, 9276, 14315: "its content stays on
            // Hearth in the share"; the fifth review's probe 5: an edit of
            // a file Hearth moved into it went up as new in home, and the
            // old content rightly stayed in the share).
            let waiting_on_hearth: Vec<String> =
                step.after.device(device).map_or_else(Vec::new, |d| {
                    d.listed
                        .iter()
                        .filter_map(|(at, why)| match at {
                            ListedAt::Hearth(p)
                                if why == "name_clash"
                                    || why == "mount_root_missing"
                                    || why == "out_of_reach"
                                    || why.starts_with("device_refused:") =>
                            {
                                Some(nfc_path(p))
                            }
                            _ => None,
                        })
                        .collect()
                });
            pending.extend(changes.held_under(&waiting_on_hearth, &step.after.server.tree));
            if let Some(paths) = in_use.get_mut(device) {
                // (Only while the disk has the file: 3.10.)
                if let Some(d) = step.after.device(device)
                    && d.root == RootState::Present
                {
                    paths.retain(|p| crate::listing::has_file(&d.tree, p));
                }
                pending.extend(changes.under(paths));
            }
            waiting.extend(pending.values().map(|h| (*h).clone()));
            let mut kept: BTreeMap<usize, &Hash> = pending;
            kept.extend(changes.refused_by_rights(&step.after.server));
            if let Some(spec) = trace.scenario.device(device) {
                kept.extend(changes.outside_sync(&step.after.server, spec.volume));
            }
            held_back.extend(kept.into_values().cloned());
        }
        // R8 (3.17): "an item that one side moved out of a folder which
        // the other side deleted survives, at the place it was moved to,
        // when it was deleted only because its folder was". So a file
        // deleted with its folder may stay on Hearth once for each move a
        // person of another side made since the last settled point that
        // took that content from inside the folder to outside it (seed
        // 3437), before the delete or after it: the moved item is the
        // survivor. "Deleted only because its folder was" is judged by
        // what the deleting device's engine observed (the lead's ruling
        // on seed 14383: `unseen_alone`). A file deleted by itself gets
        // no such allowance (cell D), nor one whose content merely exists
        // elsewhere (the review of 2026-11-28, finding 5: any copy outside
        // the folder let the folder's delete be undone).
        for (mover, h, item, from_up, to_up) in &moved {
            let survives = with_folder.iter().any(|(gone, folders, deleter)| {
                !gone.is_disjoint(item)
                    && deleter != mover
                    && !folders.is_disjoint(from_up)
                    && folders.is_disjoint(to_up)
            });
            if survives {
                held_back.push(h.clone());
            }
        }
        let mut counted: BTreeMap<Hash, usize> = BTreeMap::new();
        for h in held_back {
            *counted.entry(h).or_insert(0) += 1;
        }
        excuse_all(&mut may, counted);
        if matches!(step.event, Event::Settled) {
            // What still waits to be sent is still the person's change.
            for changes in unsent.values_mut() {
                changes.files.retain(|(h, _, _, _)| waiting.contains(h));
            }
            unsent.retain(|_, changes| !changes.files.is_empty());
            made.clear();
            taken_out.clear();
            with_folder.clear();
            moved.clear();
            unseen_alone.clear();
        }
    }
    out
}

/// The window between two settled points, followed act by act on trees
/// by identity, for the exact statement.
struct Window {
    /// Whether the exact outcome is fixed for this window so far.
    clean: bool,
    /// The synced tree at the window's start: Hearth's tree there without
    /// its ignored names (see [`Window::from`]).
    base: IdTree,
    /// Hearth's tree, ignored names included, followed act by act.
    remote: IdTree,
    /// Each device's tree, followed act by act.
    local: BTreeMap<String, IdTree>,
    /// Each node of Hearth's tree at the window's start, to its entry on
    /// Hearth: the exact outcome tells entries apart by it, not by their
    /// paths alone (the tenth review's finding 4: a home file moved
    /// through a share's folder and out again, read as the home entry
    /// moved into the share and a new file made at home, left the same
    /// paths and contents).
    entries: BTreeMap<NodeId, (EntryId, String)>,
    next_id: NodeId,
    /// Devices whose person acted in this window.
    changed: BTreeSet<String>,
    /// Devices that went offline before any web act of the window.
    offline_early: BTreeSet<String>,
    /// Devices that came online again during the window.
    came_online: BTreeSet<String>,
    web_acted: bool,
    /// Hearth's entries removed in the window by a change of their own,
    /// not with a folder above them (R8 reads them: the merge's
    /// [`DeviceContext::removed_alone`]).
    removed_alone: BTreeSet<NodeId>,
    /// A person acted on a device while its engine could sync each act
    /// as it came. With nothing done on Hearth's side in the window the
    /// outcome does not depend on that timing: it is the merge of the
    /// window's start with the person's acts, read from the acts alone
    /// and never from the engine's recorded base (the lead's ruling on
    /// races/rename-before-finish-answer-lost: an engine that undoes a
    /// person's rename is found here).
    online_acted: bool,
    /// The mounts (by identity) whose rights some device acted on in the
    /// window holding others than Hearth's (`History::rights_held_otherwise`
    /// at one of its engine steps): a change of a share's rights reaches
    /// a device by its next mounts answer, and the planning round after
    /// that answer is in the same window, before its settled point. Their
    /// items are left to the general statement in this window; the rest
    /// is exact (the ninth review's finding 4 (a): any `share-perms`
    /// step, of any share, to any rights, ended every exact window for
    /// the rest of the run).
    rights_unread: BTreeSet<String>,
    /// The places (Hearth's paths, NFC) of each write Hearth refused 403
    /// `no_permission` in the window, a move's source and target: what
    /// such a write leaves is judged by the 403 rules
    /// (`check::check_moves_undone_unread`), the item at the place and
    /// what is below it, and the rest of its mount by the exact outcome. (A 403 set the whole mount aside
    /// before, and an undo of another rename there passed:
    /// `ruling_403_companion_a_window_with_a_403_still_reports_an_undo_or_a_loss`.)
    refused_places: BTreeSet<String>,
    /// Every rename, move and copy of the window, on either side: (from,
    /// to). One across the edge of a mount in `rights_unread` makes the
    /// whole window inexact, its outcome on both sides resting on the
    /// rights.
    crossings: Vec<(String, String)>,
    /// The entries an engine's write deleted on Hearth in the window
    /// (a `DeleteFile` or `DeleteFolder` naming its entry, carried out):
    /// an entry the outcome keeps that one of them took is no entry
    /// Hearth merely lost (`entries_misplaced`; the eleventh review's
    /// note 12).
    engine_deleted: BTreeSet<EntryId>,
}

impl Window {
    /// A window starting from an observed settled state. It is clean only
    /// when every device holds exactly Hearth's tree (names outside sync
    /// left out) and lists nothing.
    ///
    /// Each device's tree of the window starts from its own disk, not
    /// from a copy of Hearth's (the review's finding 1, seed 11305): the
    /// entries it shares with Hearth take Hearth's ids, and what the disk
    /// holds outside sync is in it too, with ids of its own, because it
    /// decides outcomes (3.14: a folder holding only ignored files stays;
    /// seeds 9809, 9168). What Hearth holds outside sync is in Hearth's
    /// tree alone.
    ///
    /// The window's synced tree (`base`) is Hearth's tree without its
    /// ignored names, as every device's synced tree is at a clean settled
    /// point: what is under an ignored name was never synced (3.17, R21
    /// part 2). Hearth's tree of the window (`remote`) keeps them. So an
    /// entry Hearth renames out of an ignored name is, for the merge, a
    /// creation on Hearth and comes down (MR-E46: `Thumbs.db` renamed to
    /// `Shown`); with the entry in the synced tree too, it read as a move
    /// on Hearth against a delete on the device, and nothing came down.
    fn from(snapshot: &Snapshot) -> Window {
        let hearth = snapshot.server.tree.to_ids(1);
        let mut next_id = hearth.next_id();
        let mut clean = true;
        let mut local = BTreeMap::new();
        // Hearth's paths in NFC, to their ids in `hearth`.
        let hearth_ids: BTreeMap<String, NodeId> = hearth
            .nodes
            .keys()
            .filter_map(|id| hearth.path(*id).map(|p| (p.join("/"), *id)))
            .collect();
        let synced_only = {
            let mut t = hearth.clone();
            for (path, id) in &hearth_ids {
                if crate::check::ignored_path(&snapshot.server.tree, path) {
                    t.nodes.remove(id);
                }
            }
            t
        };
        for (name, d) in &snapshot.devices {
            if by_hearth_path(&d.tree) != by_hearth_path(&snapshot.server.tree)
                || !d.listed.is_empty()
                || d.root != RootState::Present
                || d.paused.is_some()
            {
                clean = false;
            }
            let mut tree = synced_only.clone();
            // The disk's own entries outside sync, parents first (a
            // prefix sorts before its extensions).
            let mut own: BTreeMap<&str, NodeId> = BTreeMap::new();
            for (path, kind) in &d.tree.entries {
                if !crate::check::ignored_path(&d.tree, path) {
                    continue;
                }
                let folder = crate::tree::parent_path(path);
                let parent = if folder.is_empty() {
                    Some(crate::tree::ROOT)
                } else {
                    own.get(folder)
                        .copied()
                        .or_else(|| hearth_ids.get(&nfc_path(folder)).copied())
                };
                let Some(parent) = parent else {
                    // A disk that is not Hearth's tree: the window is not
                    // clean anyway.
                    clean = false;
                    continue;
                };
                tree.insert(next_id, parent, crate::tree::base_name(path), kind.clone());
                own.insert(path, next_id);
                next_id += 1;
            }
            local.insert(name.clone(), tree);
        }
        let entries = hearth_ids
            .iter()
            .filter_map(|(path, node)| {
                snapshot
                    .server
                    .tree
                    .id_at(path)
                    .map(|e| (*node, (e, path.clone())))
            })
            .collect();
        Window {
            clean,
            entries,
            remote: hearth,
            base: synced_only,
            local,
            next_id,
            changed: BTreeSet::new(),
            offline_early: BTreeSet::new(),
            came_online: BTreeSet::new(),
            web_acted: false,
            removed_alone: BTreeSet::new(),
            online_acted: false,
            rights_unread: BTreeSet::new(),
            refused_places: BTreeSet::new(),
            crossings: Vec::new(),
            engine_deleted: BTreeSet::new(),
        }
    }

    /// A person's act on device `d` in the window.
    fn device_act(&mut self, trace: &Trace, d: &str, act: &Act, after: &Snapshot) {
        if !self.offline_early.contains(d) || self.came_online.contains(d) {
            // Synced act by act: exact only while Hearth's side does
            // nothing in the window.
            if self.web_acted {
                self.clean = false;
            }
            self.online_acted = true;
        }
        self.changed.insert(d.to_string());
        self.note_crossing(act);
        let (Some(spec), Some(seen)) = (trace.scenario.device(d), after.device(d)) else {
            self.clean = false;
            return;
        };
        let mtime = written_mtime(act, &seen.tree, Some(spec.volume));
        let next_id = &mut self.next_id;
        let ok = self
            .local
            .get_mut(d)
            .is_some_and(|t| apply_act(t, Namespace::Device(spec.volume), act, mtime, next_id));
        if !ok {
            self.clean = false;
        }
    }

    /// Takes note of what an engine step of `device` (`action`, Hearth as
    /// `server` before it) shows of the rights: into `rights_unread` the
    /// mounts whose rights it holds otherwise than Hearth (`history`), and
    /// into `refused_places` the places of a write Hearth refused 403
    /// `no_permission`, which shows rights other than the window's merge
    /// reads at its end (taken, perhaps given back since): those places
    /// are judged by the 403 rules (`check::check_moves_undone_unread`),
    /// not by the merge.
    fn note_rights(
        &mut self,
        history: &crate::listing::History,
        device: &str,
        action: &EngineAction,
        server: &crate::trace::ServerView,
    ) {
        self.rights_unread
            .extend(history.rights_held_otherwise(device, server));
        if let EngineAction::Request(Request {
            kind,
            outcome: Outcome::Refused(403, code),
        }) = action
            && code == "no_permission"
        {
            let places = match kind {
                RequestKind::Upload { path, .. } => vec![path],
                RequestKind::Write(write) => match &write.op {
                    WriteOp::Move(to) => vec![&write.path, to],
                    _ => vec![&write.path],
                },
                _ => Vec::new(),
            };
            self.refused_places
                .extend(places.into_iter().map(|p| nfc_path(p)));
        }
    }

    /// Keeps a rename, move or copy among the window's `crossings`.
    fn note_crossing(&mut self, act: &Act) {
        if let Act::Rename { from, to } | Act::Copy { from, to } = act {
            self.crossings.push((nfc_path(from), nfc_path(to)));
        }
    }

    /// The renames, moves and copies of the window that cross the edge of
    /// a mount in `rights_unread`, or of a refused place: their two ends
    /// are set aside with that mount (the tenth review's finding 6: such a
    /// crossing made the whole window inexact, for every mount).
    fn crossing_unread_edges(&self, after: &Snapshot) -> Vec<&(String, String)> {
        let unread = |p: &str| {
            after
                .server
                .mount_of(p)
                .is_some_and(|(_, m)| self.rights_unread.contains(&m.id))
        };
        let refused = |p: &str| self.refused_places.iter().any(|r| is_within(p, r));
        self.crossings
            .iter()
            .filter(|(from, to)| unread(from) != unread(to) || refused(from) != refused(to))
            .collect()
    }

    /// Whether the violation `v` of the exact statement is of an item of
    /// a mount in `rights_unread` (as Hearth's mounts stand at `after`),
    /// at one of the `refused_places` (the item there, or what is below
    /// it), or at either end of a crossing of their edge. (A conflict copy
    /// an edit the rights refuse becomes, R9, comes only where the rights
    /// read differ from those held, and the whole mount is then in
    /// `rights_unread`.)
    fn of_rights_unread(&self, v: &Violation, after: &Snapshot) -> bool {
        v.path.as_deref().is_some_and(|p| {
            let p = nfc_path(p);
            after
                .server
                .mount_of(&p)
                .is_some_and(|(_, m)| self.rights_unread.contains(&m.id))
                || self.refused_places.iter().any(|r| is_within(&p, r))
                || self
                    .crossing_unread_edges(after)
                    .iter()
                    .any(|(from, to)| is_within(&p, from) || is_within(&p, to))
        })
    }

    /// A change on Hearth's side in the window: a web person's act, or a
    /// backend act the scanner reports the same way (R37).
    fn hearth_act(&mut self, act: &Act, after: &Snapshot) {
        if self.online_acted || self.changed.iter().any(|d| self.came_online.contains(d)) {
            self.clean = false;
        }
        self.web_acted = true;
        self.note_crossing(act);
        let mtime = written_mtime(act, &after.server.tree, None);
        let was = self.remote.clone();
        let ok = apply_act(
            &mut self.remote,
            Namespace::Hearth,
            act,
            mtime,
            &mut self.next_id,
        );
        if !ok {
            self.clean = false;
        }
        self.removed_alone
            .extend(was.removed_by_themselves(&self.remote));
    }
}

/// The exact statement (see the module comment), at every `Settled`
/// that ends a window where it applies.
#[must_use]
pub fn check_exact(trace: &Trace) -> Vec<Violation> {
    exact_windows(trace).0
}

/// The exact statement's violations, and how many settled points it
/// applied to (the rest are left to the general statement): for the
/// coverage report.
#[must_use]
pub fn exact_windows(trace: &Trace) -> (Vec<Violation>, usize) {
    let mut compared = 0usize;
    let mut out = Vec::new();
    // A denied, refused or in-use path, the encryption policy and a
    // computer without a trash stay so for the rest of the run, and the
    // merge knows nothing of them (seeds 286, 400, 402, 886): what they
    // bind is set aside from every later exact outcome, the rest is
    // judged (the tenth review: one `admin refuse` anywhere turned the
    // exact outcome off for the whole run).
    let mut set_aside = SetAside::default();
    // The entries whose hash Hearth does not know (R19).
    let unknown_hash = crate::check::hash_unknown_by_step(trace);
    let mut w = Window::from(&trace.start);
    // The rights each device holds, by its mounts answers.
    let mut history = crate::listing::History::default();
    for (i, step) in trace.steps.iter().enumerate() {
        if let Event::Engine { device, action } = &step.event {
            w.note_rights(&history, device, action, &trace.before(i).server);
        }
        history.note(&step.event, trace.before(i), &step.after);
        note_engine_step(&mut set_aside, &mut w, trace, i);
        match &step.event {
            Event::Person { side, act, applied } => {
                if !*applied {
                    continue;
                }
                match side {
                    Side::Web => w.hearth_act(act, &step.after),
                    Side::Device(d) => w.device_act(trace, d, act, &step.after),
                }
            }
            Event::Fault { device, fault } => match fault {
                FaultOp::Offline => {
                    if !w.web_acted && !w.changed.contains(device) {
                        w.offline_early.insert(device.clone());
                    }
                }
                FaultOp::Online => {
                    w.came_online.insert(device.clone());
                }
                FaultOp::NetworkChange
                | FaultOp::Drop(_)
                | FaultOp::Stall(_)
                | FaultOp::LoseAnswer(_)
                | FaultOp::Crash(_)
                | FaultOp::DiskFull(_)
                | FaultOp::Skew(_)
                | FaultOp::Corrupt(_)
                // (The restore this one brings is its own step, `admin
                // restore`, which ends the exact window there.)
                | FaultOp::RestoreUnderWrite => {}
                // A denied path and a computer without a trash last for
                // the rest of the run, and the merge knows nothing of
                // either; nor of a file in use (3.10), which ends no
                // sooner than the run is no longer exact.
                FaultOp::Deny(path)
                | FaultOp::DenyEnd(path)
                | FaultOp::InUse(path)
                | FaultOp::InUseEnd(path) => {
                    set_aside.places.insert(nfc_path(path));
                }
                FaultOp::NoTrash => {
                    set_aside.no_trash.insert(device.clone());
                }
                // (A program's write under the temporary name is a
                // person's edit the window's acts do not name.)
                FaultOp::RootVanish
                | FaultOp::RootVanishAt(_)
                | FaultOp::EditAfterRename(..)
                | FaultOp::RootBack
                | FaultOp::RootReplaced
                | FaultOp::DbDeleted => {
                    w.clean = false;
                }
            },
            Event::Admin(a) => {
                // (So is the encryption policy: what it refuses is kept
                // back for the rest of the run, contract (p). A change of a
                // share's rights, which a device learns only from a mounts
                // answer (R46 and the lead's 403 ruling), is judged item
                // by item: `Window::rights_unread`.)
                match a {
                    AdminOp::Refuse { path, .. } => {
                        set_aside.places.insert(nfc_path(path));
                    }
                    AdminOp::E2eeRequired { on: true } => set_aside.home = true,
                    _ => {}
                }
                if let Some(act) = crate::check::backend_act(a) {
                    // (One that changed nothing changes nothing here.)
                    if *trace.before(i).server.tree != *step.after.server.tree {
                        w.hearth_act(&act, &step.after);
                    }
                } else if !matches!(
                    a,
                    AdminOp::Restart
                        | AdminOp::CursorExpire
                        | AdminOp::EmptyTrash
                        | AdminOp::SharePerms { .. }
                ) {
                    w.clean = false;
                }
            }
            Event::Settled => {
                if w.clean
                    && w.changed.len() <= 1
                    && set_aside.crossed_by(&w.crossings, &step.after)
                    && let Some(found) = compare_exact(trace, &w, i, &unknown_hash[i])
                {
                    compared += 1;
                    out.extend(found.into_iter().filter(|v| {
                        !w.of_rights_unread(v, &step.after) && !set_aside.holds(v, &step.after)
                    }));
                }
                w = Window::from(&step.after);
            }
            // A run that got stuck has no settled point after it. A
            // "Remove" answers a `no_trash` listing, which made the run
            // inexact already.
            Event::Confirm { .. }
            | Event::Remove { .. }
            | Event::Engine { .. }
            | Event::Stuck { .. } => {}
        }
    }
    (out, compared)
}

/// For [`exact_windows`], an engine's step `i` of `trace`: what is set
/// aside follows its move on the disk, and the window takes note of an
/// entry its write deleted.
fn note_engine_step(set_aside: &mut SetAside, w: &mut Window, trace: &Trace, i: usize) {
    set_aside.follow_engine_move(trace, i);
    if let Some(e) = crate::check::carried_delete(&trace.steps[i].event) {
        w.engine_deleted.insert(e);
    }
}

/// What the exact outcome leaves to the general statement for the rest of
/// the run, because the merge knows nothing of it.
///
/// - A path Hearth refuses (`admin refuse`), or a device's disk denies or
///   holds in use (`fault deny`, `in-use`, also after their end, whose
///   listings and kept folders the merge does not know): the item there,
///   what is below it, the folders above it (R44 keeps them on the device
///   for it) and its conflict copies beside it.
/// - The encryption policy (`admin e2ee-required on`): it binds home's
///   root, so every item of home (not of another mount).
/// - A device without a trash (`fault no-trash`): its removals, each kept
///   on that device and listed `no_trash` (R52): the items it lists so,
///   and what is related to them as above.
///
/// A rename, move or copy that touches a set-aside place (inside it, or a
/// folder above it), or goes between home and a mount while home is set
/// aside, makes the window inexact. A place follows an engine's move of
/// it or of a folder above it on the disk, and stays set aside where it
/// was too ([`SetAside::follow_engine_move`]).
#[derive(Default)]
struct SetAside {
    /// Paths (NFC) of refusals, denials and files in use.
    places: BTreeSet<String>,
    /// Whether the encryption policy was switched on.
    home: bool,
    /// The devices that have no trash.
    no_trash: BTreeSet<String>,
}

/// Whether `p` (NFC) is the item at `place`, below it, a folder above it,
/// or a conflict copy of it beside it.
fn related(p: &str, place: &str) -> bool {
    let copy = crate::name::parse_conflict_name(crate::tree::base_name(p)).is_some()
        && crate::tree::parent_path(p) == crate::tree::parent_path(place)
        && crate::name::without_conflict_markers(crate::tree::base_name(p))
            == crate::tree::base_name(place);
    is_within(p, place) || is_within(place, p) || copy
}

impl SetAside {
    /// Whether `p` (NFC) is in home while the policy is on (as Hearth's
    /// mounts stand at `after`).
    fn in_bound_home(&self, p: &str, after: &Snapshot) -> bool {
        self.home && after.server.mount_of(p).is_none_or(|(m, _)| m.is_empty())
    }

    /// The paths (NFC) a device without a trash lists `no_trash`, on
    /// either side.
    fn no_trash_places<'a>(&'a self, after: &'a Snapshot) -> impl Iterator<Item = String> + 'a {
        self.no_trash
            .iter()
            .filter_map(|d| after.devices.get(d))
            .flat_map(|d| d.listed.iter())
            .filter(|(_, code)| code.as_str() == "no_trash")
            .map(|(at, _)| nfc_path(at.path()))
    }

    /// Whether `p` (NFC) is related to what is set aside.
    fn binds(&self, p: &str, after: &Snapshot) -> bool {
        self.places.iter().any(|q| related(p, q))
            || self.in_bound_home(p, after)
            || self.no_trash_places(after).any(|q| related(p, &q))
    }

    /// Whether no rename, move or copy of the window (`crossings`)
    /// touches what is set aside: the window may be exact.
    fn crossed_by(&self, crossings: &[(String, String)], after: &Snapshot) -> bool {
        crossings.iter().all(|(from, to)| {
            !self
                .places
                .iter()
                .any(|q| related(from, q) || related(to, q))
                && self.in_bound_home(from, after) == self.in_bound_home(to, after)
        })
    }

    /// Takes note of an engine's move on its disk at step `i` of `trace`:
    /// a denied path or a file in use at or below the moved item is set
    /// aside at its new place too (3.10: an engine's move of a folder above
    /// a file in use takes the file along, as `History` follows it; seed
    /// 48134 of the generator at 1b0933a: the device followed Hearth's
    /// move of a mount whose file it held in use, and the file waited at
    /// its new path). The old place stays set aside: only ever more.
    fn follow_engine_move(&mut self, trace: &Trace, i: usize) {
        let Some(dev) = crate::check::engine_device(&trace.steps[i].event) else {
            return;
        };
        let (Some(b), Some(a)) = (
            trace.before(i).device(dev),
            trace.steps[i].after.device(dev),
        ) else {
            return;
        };
        if let crate::check::DiskChange::Moved { from, to } =
            crate::check::disk_change(&b.tree, &a.tree)
        {
            let (from, to) = (nfc_path(&from), nfc_path(&to));
            let moved: Vec<String> = self
                .places
                .iter()
                .filter(|p| is_within(p, &from))
                .map(|p| format!("{to}{}", &p[from.len()..]))
                .collect();
            self.places.extend(moved);
        }
    }

    /// Whether the violation `v` of the exact statement is of what is set
    /// aside.
    fn holds(&self, v: &Violation, after: &Snapshot) -> bool {
        v.path
            .as_deref()
            .is_some_and(|p| self.binds(&nfc_path(p), after))
    }
}

/// The time written on the content an act made, read from the side's
/// tree just after it (the model does not decide times; it only needs
/// them to name conflict copies).
fn written_mtime(act: &Act, tree: &PathTree, volume: Option<crate::name::Volume>) -> i64 {
    let path = match act {
        Act::Create { path, .. } | Act::Edit { path, .. } | Act::Retype { path, .. } => path,
        Act::Copy { to, .. } => to,
        _ => return 0,
    };
    match find_on_side(tree, volume, path) {
        Some(Kind::File { mtime, .. }) => *mtime,
        _ => 0,
    }
}

/// The merge context of device `name` at a snapshot: its spec and the
/// mounts with their rights, by node in `remote`.
fn context(
    trace: &Trace,
    name: &str,
    snapshot: &Snapshot,
    remote: &IdTree,
    removed_alone: &BTreeSet<NodeId>,
) -> Option<DeviceContext> {
    let spec = trace.scenario.device(name)?;
    let mounts = snapshot
        .server
        .mounts
        .iter()
        .filter(|(p, _)| !p.is_empty())
        .filter_map(|(p, m)| {
            lookup(remote, Namespace::Hearth, p).map(|root| MountRule {
                root,
                perms: m.perms,
            })
        })
        .collect();
    Some(DeviceContext {
        device: spec.name.clone(),
        utc_offset_secs: spec.utc_offset_secs,
        volume: spec.volume,
        mounts,
        removed_alone: removed_alone.clone(),
    })
}

/// Compares the observed settled state at step `i` with the exact
/// outcome of window `w`.
/// `None` where the window's outcome turns out not to be fixed after all
/// (see `by_names` below).
fn compare_exact(
    trace: &Trace,
    w: &Window,
    i: usize,
    unknown_hash: &BTreeSet<EntryId>,
) -> Option<Vec<Violation>> {
    let after = &trace.steps[i].after;
    let mut out = Vec::new();
    let mut next_id = w.next_id;
    // Two names the engine's key joins and a device's volume keeps apart
    // (NTFS and FAT, whose upcase table leaves `ß`, `ẞ`, final sigma or
    // the Kelvin sign as they are) have two permitted outcomes: both on
    // that disk, as the volume can hold them, or one listed `name_clash`
    // by the engine's key (the lead's ruling on the twelfth review's
    // note 9). Such a window is not exact (the simulator's seeds 24119,
    // 24239, 24311, 23711), whichever device met the two names.
    if after.devices.iter().any(|(name, dv)| {
        trace
            .scenario
            .device(name)
            .is_some_and(|spec| keys_disagree(spec.volume, &[&after.server.tree, &dv.tree]))
    }) {
        return None;
    }
    let changed = w.changed.iter().next();
    let (server, device_outcomes): (IdTree, BTreeMap<String, Settled>) = match changed {
        Some(d) => {
            let (Some(ctx), Some(local)) = (
                context(trace, d, after, &w.remote, &w.removed_alone),
                w.local.get(d),
            ) else {
                return Some(out);
            };
            if mount_folder_replaced(&w.base, local, after) {
                return None;
            }
            // Two names the engine's key joins and the volume keeps apart
            // (NTFS and FAT, whose upcase table leaves `ß`, `ẞ`, final
            // sigma or the Kelvin sign as they are) have two permitted
            // outcomes: both on the disk, as the volume can hold them, or
            // one listed `name_clash` by the engine's key (the lead's ruling
            // on the twelfth review's note 9). Such a window is not exact
            // (the simulator's seeds 24119, 24239, 24311, 23711).
            match reconcile(&w.base, local, &w.remote, &ctx, next_id) {
                // Acts synced one by one meet a name Hearth or the volume
                // refuses or clashes as they come: which of two clashing
                // items took the name first is timing, not a rule (seed
                // 781: `KK` with a Kelvin sign made first, then `kk`
                // renamed to `KK`). Such a window is not exact.
                // (Any listing at all: an item kept back by one rule or
                // another, met act by act, may already be on Hearth where
                // the merge of the window keeps it local; seeds 10114 and
                // 13404, a rename to a name Hearth refuses after the item
                // went up.)
                Ok(s) if w.online_acted && !s.listed.is_empty() => return None,
                // Likewise a mount whose rights refuse some act: an edit
                // after a create, synced one by one, is refused where the
                // merged create is not (seeds 2544, 2829).
                Ok(_)
                    if w.online_acted
                        && after
                            .server
                            .mounts
                            .values()
                            .any(|m| m.perms != crate::reconcile::perms::ALL) =>
                {
                    return None;
                }
                Ok(s) => {
                    next_id = next_id.max(s.server.next_id()).max(s.device.next_id());
                    (s.server.clone(), BTreeMap::from([(d.clone(), s)]))
                }
                Err(e) => {
                    out.push(model_error(i, d, &e));
                    return Some(out);
                }
            }
        }
        None => (w.remote.clone(), BTreeMap::new()),
    };
    let mut devices = device_outcomes;
    for name in after.devices.keys() {
        if devices.contains_key(name) {
            continue;
        }
        let (Some(ctx), Some(local)) = (
            context(trace, name, after, &server, &w.removed_alone),
            w.local.get(name),
        ) else {
            continue;
        };
        match reconcile(&w.base, local, &server, &ctx, next_id) {
            Ok(s) => {
                devices.insert(name.clone(), s);
            }
            Err(e) => out.push(model_error(i, name, &e)),
        }
    }
    let expected_server = server.to_paths();
    let by_path = tree_diff(
        i,
        None,
        &compared(&expected_server),
        &compared(&after.server.tree),
    );
    if by_path.is_empty() {
        out.extend(entries_misplaced(w, &server, after, i));
    }
    out.extend(by_path);
    for (name, s) in &devices {
        // A device that was online while the web changed things saw the
        // steps in between; where its volume refuses or clashes a name,
        // which of those steps it kept depends on timing, so its tree is
        // left to the general checks. Other listings (a folder kept for
        // its ignored files, seed 11305) do not depend on timing.
        let online_through = changed != Some(name);
        let named = s.listed.values().any(by_names);
        if online_through && (named || !s.device_alternatives.is_empty()) {
            continue;
        }
        let Some(observed) = after.device(name) else {
            continue;
        };
        let agreed = with_unknown_hashes_agreed(&observed.tree, after, unknown_hash);
        let observed_tree = &agreed;
        let observed = by_hearth_path(observed_tree);
        let candidates = device_candidates(s);
        if !candidates.iter().any(|c| by_hearth_path(c) == observed) {
            out.extend(tree_diff(
                i,
                Some(name),
                &compared(&candidates[0]),
                &compared(observed_tree),
            ));
        }
    }
    Some(out)
}

/// Whether the device's tree of the window (`local`) holds, at a present
/// mount's place (exactly, contract (o)), a folder that is not the one
/// the window's start held there: its person deleted or moved away the
/// folder the device knew as the mount's and made another there. The
/// lead (probe C of the fourth review): "The engine detects moves by file
/// identity, so the new folder is not the folder the device knew. It is
/// listed `mount_place_taken`, left untouched, with nothing uploaded into
/// the share", and the old folder's disappearance follows the rules for
/// a mount's folder deleted on the device. The merge knows nothing of a
/// mount's place, and would read the new folder as the mount's root with
/// new files to upload; so such a window is not exact. The ruling's own
/// checks judge it (`check::check_mount_place_taken`, the listing's truth
/// in `listing::place_taken`), and the general statement the rest.
///
/// So is a window whose device lost the mount's folder the window began
/// with (its person deleted it or made it a file): the lead (2026-12-02)
/// rules that the removal is never sent and nothing is downloaded back,
/// the mount listed `mount_root_missing`, where the merge would delete
/// the mount on Hearth (`check::check_mount_roots` and the listing's
/// truth judge it).
fn mount_folder_replaced(base: &IdTree, local: &IdTree, after: &Snapshot) -> bool {
    after
        .server
        .mounts
        .keys()
        .filter(|m| !m.is_empty())
        .any(|m| {
            let now = lookup(local, Namespace::Hearth, m);
            let then = lookup(base, Namespace::Hearth, m);
            let replaced = now.is_some_and(|id| local.get(id).is_some_and(|n| n.kind.is_folder()))
                && now != then;
            let removed = then.is_some_and(|id| !local.get(id).is_some_and(|n| n.kind.is_folder()));
            replaced || removed
        })
}

/// A listing whose outcome depends on which name arrived first.
fn by_names(l: &crate::reconcile::Listing) -> bool {
    matches!(
        l,
        crate::reconcile::Listing::DeviceRefused(_)
            | crate::reconcile::Listing::NameClash
            | crate::reconcile::Listing::SecondSpelling
    )
}

fn model_error(i: usize, device: &str, e: &crate::reconcile::ModelError) -> Violation {
    Violation {
        guarantee: Guarantee::Runner,
        step: Some(i),
        device: Some(device.to_string()),
        path: None,
        expected: "trees the model can read".into(),
        found: format!("{e:?}"),
    }
}

/// A tree without its ignored names (sync.md 3.14, 3.17 R16: outside
/// every comparison).
fn without_ignored(tree: &PathTree) -> PathTree {
    PathTree {
        entries: tree
            .entries
            .iter()
            .filter(|(p, _)| !crate::check::ignored_path(tree, p))
            .map(|(p, k)| (p.clone(), k.clone()))
            .collect(),
        ids: BTreeMap::new(),
    }
}

/// A tree as the exact outcome compares it: without its ignored names
/// ([`without_ignored`]), and with the stamp of every folder's conflict
/// copy name left out. A folder carries no time a trace records, so the
/// model cannot know the stamp an engine gives the copy of a folder (the
/// simulator's seed 22960: Desk's folder made at a file's name, which it
/// may not delete, stepped aside as `n3 (conflict Desk, <its time>).md`,
/// and the merge, with no time, stamped it 1970-01-01). A file's copy is
/// stamped with the losing version's time, which the trace has, and is
/// compared whole.
fn compared(tree: &PathTree) -> PathTree {
    let plain = without_ignored(tree);
    let unstamped = |path: &str| -> String {
        let parts: Vec<&str> = path.split('/').collect();
        (0..parts.len())
            .map(|i| {
                let here = parts[..=i].join("/");
                let folder = plain.entries.get(&here).is_some_and(Kind::is_folder);
                match crate::name::parse_conflict_name(parts[i]) {
                    Some(c) if folder => parts[i].replacen(&c.stamp, "(stamp)", 1),
                    _ => parts[i].to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join("/")
    };
    PathTree {
        entries: plain
            .entries
            .iter()
            .map(|(p, k)| (unstamped(p), k.clone()))
            .collect(),
        ids: BTreeMap::new(),
    }
}

/// A tree as Hearth names it, without merging anything: each entry's
/// content filed under its path in NFC, a list per path, ignored names
/// left out. Two local spellings of one name stay two entries (3.17, R4),
/// and a decomposed name on HFS+ meets its NFC original.
fn by_hearth_path(tree: &PathTree) -> BTreeMap<String, Vec<Option<Hash>>> {
    let mut out: BTreeMap<String, Vec<Option<Hash>>> = BTreeMap::new();
    for (p, k) in &compared(tree).entries {
        out.entry(nfc_path(p)).or_default().push(k.hash().cloned());
    }
    for v in out.values_mut() {
        v.sort();
    }
    out
}

/// Every device tree the outcome allows: the default, and one per choice
/// of which clashing item arrived first (3.8), at most 16.
fn device_candidates(s: &Settled) -> Vec<PathTree> {
    let mut trees = vec![s.device.clone()];
    for group in &s.device_alternatives {
        let mut more = Vec::new();
        for t in &trees {
            let Some(shown) = group.iter().find(|id| t.has(**id)) else {
                continue;
            };
            for other in group.iter().filter(|id| *id != shown) {
                let mut alt = t.clone();
                for gone in t.subtree(*shown) {
                    alt.nodes.remove(&gone);
                }
                for id in s.server.subtree(*other) {
                    if let Some(n) = s.server.get(id) {
                        alt.nodes.insert(id, n.clone());
                    }
                }
                more.push(alt);
            }
        }
        trees.extend(more);
        trees.truncate(16);
    }
    trees.iter().map(IdTree::to_paths).collect()
}

/// For [`compare_exact`]: a device's tree with each file of an entry
/// whose hash Hearth does not know taken as Hearth's (the device verified
/// its etag and size only, R19).
fn with_unknown_hashes_agreed(
    tree: &Shared,
    after: &Snapshot,
    unknown_hash: &BTreeSet<EntryId>,
) -> Shared {
    if unknown_hash.is_empty() {
        return tree.clone();
    }
    let mut t = tree.as_ref().clone();
    for (p, k) in &mut t.entries {
        if let Kind::File { hash, .. } = k
            && let Some(id) = after.server.tree.id_at(&nfc_path(p))
            && unknown_hash.contains(&id)
            && let Some(h) = after.server.tree.hash_at(&nfc_path(p))
        {
            hash.clone_from(h);
        }
    }
    std::sync::Arc::new(t)
}

/// For [`compare_exact`] at settled point `i`: each entry of Hearth's
/// tree at the window's start that the outcome (`server`) keeps is at the
/// outcome's place (within its mount: a move between mounts may give a
/// new entry, plan 4.3), whatever stands at the paths.
fn entries_misplaced(w: &Window, server: &IdTree, after: &Snapshot, i: usize) -> Vec<Violation> {
    let mut out = Vec::new();
    for (node, (entry, was)) in &w.entries {
        let Some(want) = server.path(*node).map(|p| p.join("/")) else {
            continue;
        };
        let mount = |p: &str| after.server.mount_of(p).map(|(m, _)| m.clone());
        if mount(was) != mount(&want) || crate::check::ignored_path(&after.server.tree, &want) {
            continue;
        }
        // (An entry Hearth no longer has is no other entry's place: a
        // device's edit of an entry deleted on Hearth goes up as a new
        // file at its last synced path, R52 row B, which the merge
        // keeps as the same node. Unless an engine's write deleted it in
        // the window: the outcome keeps the entry, so the delete took it,
        // and whatever stands at its place is another entry; the eleventh
        // review's note 12, a rename sent as a delete and a new file.)
        let Some(at) = after.server.tree.path_of(*entry).map(|p| nfc_path(p)) else {
            if w.engine_deleted.contains(entry) {
                out.push(Violation {
                    guarantee: Guarantee::I7,
                    step: Some(i),
                    device: None,
                    path: Some(want.clone()),
                    expected: format!(
                        "the model's settled outcome: Hearth's entry {entry} at this path"
                    ),
                    found: "the entry deleted by an engine's write".into(),
                });
            }
            continue;
        };
        if at != nfc_path(&want) {
            out.push(Violation {
                guarantee: Guarantee::I7,
                step: Some(i),
                device: None,
                path: Some(want.clone()),
                expected: format!(
                    "the model's settled outcome: Hearth's entry {entry} at this path"
                ),
                found: format!("the entry at {at:?}"),
            });
        }
    }
    out
}

/// Whether two names in one folder of `trees` are one name by the
/// engine's key ([`name_key`]) and two by the volume's own
/// ([`crate::name::volume_key`], on the names as the disk keeps them):
/// where the engine's estimate joins more than the volume does.
///
/// Only the case of NTFS and FAT counts, and only for two names that
/// differ in NFC: two spellings of one name in NFC are R4's own case, with
/// one ruled outcome.
fn keys_disagree(volume: crate::name::Volume, trees: &[&PathTree]) -> bool {
    use crate::name::Volume;
    if !matches!(volume, Volume::Ntfs | Volume::Fat) {
        return false;
    }
    // Per (folder in NFC, engine's key): each name as (NFC, volume's key).
    let mut by_engine: BTreeMap<(String, String), BTreeSet<(String, String)>> = BTreeMap::new();
    for tree in trees {
        for path in tree.entries.keys() {
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
            by_engine
                .entry((nfc_path(folder), name_key(volume, name)))
                .or_default()
                .insert((
                    crate::name::nfc(name),
                    crate::name::volume_key(volume, name),
                ));
        }
    }
    by_engine.values().any(|names| {
        names
            .iter()
            .any(|a| names.iter().any(|b| a.0 != b.0 && a.1 != b.1))
    })
}

/// The differences between an expected and an observed tree, as
/// violations of I7 (the settled outcome), one per path.
fn tree_diff(
    step: usize,
    device: Option<&String>,
    expected: &PathTree,
    observed: &PathTree,
) -> Vec<Violation> {
    let mut out = Vec::new();
    // Names compared in NFC (I8: "names are equal in NFC"): a device keeps
    // a name as its person typed it (`\u{212b}` for `Å`), which the merge
    // may spell in NFC (the simulator's property seed 3560, exact since a
    // denial elsewhere no longer turns the exact outcome off).
    let nfc_tree = |t: &PathTree| -> BTreeMap<String, Kind> {
        t.entries
            .iter()
            .map(|(p, k)| (nfc_path(p), k.clone()))
            .collect()
    };
    let (expected, observed) = (nfc_tree(expected), nfc_tree(observed));
    let paths: BTreeSet<&String> = expected.keys().chain(observed.keys()).collect();
    for path in paths {
        let (wanted, seen) = (expected.get(path), observed.get(path));
        let same = match (wanted, seen) {
            (Some(one), Some(other)) => one.same_content(other),
            (None, None) => true,
            _ => false,
        };
        if !same {
            out.push(Violation {
                guarantee: Guarantee::I7,
                step: Some(step),
                device: device.cloned(),
                path: Some(path.clone()),
                expected: format!("the model's settled outcome: {}", show(wanted)),
                found: show(seen),
            });
        }
    }
    out
}

fn show(k: Option<&Kind>) -> String {
    match k {
        None => "nothing".into(),
        Some(Kind::Folder) => "a folder".into(),
        Some(Kind::File { hash, .. }) => format!("file {hash}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::name::Volume;
    use crate::scenario::{DeviceSpec, Scenario};
    use crate::trace::{DeviceView, MountView, ServerView, Step};

    fn tree(files: &[(&str, &str)]) -> Shared {
        let mut t = PathTree::new();
        for (path, hash) in files {
            t.entries.insert(
                (*path).to_string(),
                Kind::File {
                    hash: (*hash).to_string(),
                    mtime: 0,
                },
            );
        }
        Shared::new(t)
    }

    /// A device of a test snapshot: its name, its files, its root.
    type Disk<'a> = (&'a str, &'a [(&'a str, &'a str)], RootState);

    fn snapshot(hearth: &[(&str, &str)], devices: &[Disk<'_>]) -> Snapshot {
        let mut mounts = BTreeMap::new();
        mounts.insert(
            String::new(),
            MountView {
                trash: true,
                versions: true,
                perms: perms::ALL,
                epoch: "e0".into(),
                kind: "home".into(),
                id: "home".into(),
            },
        );
        Snapshot {
            time: 0,
            server: ServerView {
                tree: tree(hearth),
                kept: BTreeMap::new(),
                mounts,
            },
            devices: devices
                .iter()
                .map(|(name, files, root)| {
                    (
                        (*name).to_string(),
                        DeviceView {
                            tree: tree(files),
                            synced: tree(files),
                            remote_view: tree(hearth),
                            local_view: tree(files),
                            root: *root,
                            online: true,
                            ..DeviceView::default()
                        },
                    )
                })
                .collect(),
        }
    }

    /// A replaced root takes with it only what its own disk held. A
    /// content that disk never held and that vanished from everywhere
    /// else is still required at the settled point (I1): the root's
    /// replacement must not wipe the slate for unrelated losses.
    #[test]
    fn a_replaced_root_retires_only_what_its_disk_held() {
        let present = RootState::Present;
        let both: &[(&str, &str)] = &[("f", "c1"), ("g", "c2")];
        let only_f: &[(&str, &str)] = &[("f", "c1")];
        let step = Step::new;
        let trace = Trace {
            scenario: Scenario {
                seed: 0,
                devices: ["A", "B"]
                    .iter()
                    .map(|name| DeviceSpec {
                        name: (*name).to_string(),
                        volume: Volume::Ext4,
                        utc_offset_secs: 0,
                    })
                    .collect(),
                mounts: Vec::new(),
                ops: Vec::new(),
            },
            // B never got `g`.
            start: snapshot(both, &[("A", both, present), ("B", only_f, present)]),
            steps: vec![
                // `g` vanishes from Hearth and from A at a step that is
                // no engine's and no person's (so no per-step check and
                // no retirement speaks of it).
                step(
                    Event::Admin(AdminOp::EmptyTrash),
                    snapshot(only_f, &[("A", only_f, present), ("B", only_f, present)]),
                ),
                step(
                    Event::Fault {
                        device: "B".into(),
                        fault: FaultOp::RootReplaced,
                    },
                    snapshot(
                        only_f,
                        &[("A", only_f, present), ("B", &[], RootState::Replaced)],
                    ),
                ),
                step(
                    Event::Confirm { device: "B".into() },
                    snapshot(only_f, &[("A", only_f, present), ("B", only_f, present)]),
                ),
                step(
                    Event::Settled,
                    snapshot(only_f, &[("A", only_f, present), ("B", only_f, present)]),
                ),
            ],
            log: Vec::new(),
        };
        let found = check_versions(&trace);
        assert!(
            found
                .iter()
                .any(|v| v.guarantee == Guarantee::I1 && v.expected.contains("c2")),
            "{found:?}"
        );
        assert!(
            !found.iter().any(|v| v.expected.contains("c1")),
            "{found:?}"
        );
    }
}
