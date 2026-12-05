//! The readings a volume without birth times leaves open: a trace told
//! again with the person's acts on a mount's folder as the engine may
//! have seen them.
//!
//! On such a volume (the simulator's `nfs`: an ext4 server's export,
//! [`Volume::has_birth_times`] false) a freed file number is handed to the
//! next new item, and a folder is known by its number alone. The engine
//! looks at its disk now and then; between two looks a mount's folder
//! deleted and made again has the old number and no birth time to tell it
//! from the known one, and a folder whose known files all went and whose
//! names are all new looks like one made again. The plan accepts both
//! readings there (docs/core-design.md, "A folder's identity", its five
//! limits; the lead's ruling of 2026-12-04 on the simulator's e61):
//!
//! - the folder made again read as the known one (limits 1, 2, 4 and 5:
//!   made again empty it reads as emptied; with names the mount had, as
//!   the known folder whose files changed; a departed share's leftover so
//!   made again is taken up when the share returns; an empty mount's
//!   folder made again with files has them sent);
//! - a folder whose known files all went and that holds only new names,
//!   never deleted, read as made again (limit 3: the mount stops, listed);
//! - a folder the person moved while it was empty (after all its known
//!   children had left it, E36's inversion `A/B` made `B/A`; or holding
//!   nothing at all), read as deleted and made anew at the target: sync.md
//!   3.4 rule 3, "For folders, at least one known
//!   child must still be inside, or, where the system gives a folder's
//!   birth time ..., the same file id with an unchanged birth time ...
//!   Where no birth time exists, only the known-child test applies. A
//!   child that moved out is never evidence". Only where the folder was
//!   empty when it moved, so that nothing in it goes with the delete;
//!   every former child stays with its own move (the lead, 2026-12-05);
//!   and only where the folder holds no known child at the engine's next
//!   look (a child moved back in before the look makes it the known
//!   folder moved: the ninth review's finding 8).
//!
//! Each reading is the same run with the person's acts on that folder,
//! between two looks of the device's engine, replaced by acts that leave
//! the same disk: deletes and creates inside the folder kept, or the
//! folder deleted and made again with what it holds at the end. A run
//! is judged against the exact reading first; it passes when that or one
//! of these readings passes ([`crate::check::check_trace`]).
//!
//! Invariants: a reading changes only the person's acts of one device
//! on one folder inside one window between two engine steps of that
//! device (for an inversion: the one rename, told as a delete and a new
//! folder), and the device's disk in the steps of that window; every
//! snapshot outside the window, and the disk at the window's end, is the
//! exact trace's. A window in which an act moves or copies something
//! across the folder's edge, or changes the folder's kind, has no
//! reading: what crossed has an identity of its own.

use std::collections::BTreeSet;

use crate::name::Volume;
use crate::scenario::{Act, Side};
use crate::trace::{Event, ListedAt, Shared, Snapshot, Step, Trace};

use crate::tree::{Kind, PathTree, is_within, nfc_path};

/// Every reading of `trace` that a device without birth times leaves
/// open, one folder and one window each. Empty when every device's
/// volume keeps birth times.
#[must_use]
pub fn readings(trace: &Trace) -> Vec<Trace> {
    let mut out = Vec::new();
    for spec in &trace.scenario.devices {
        if spec.volume.has_birth_times() {
            continue;
        }
        for (first, end) in windows(trace, &spec.name) {
            for folder in mount_folders(trace, first, &spec.name, spec.volume) {
                out.extend(reading(trace, &spec.name, spec.volume, &folder, first, end));
            }
            out.extend(inversions(trace, &spec.name, first, end));
        }
    }
    out
}

/// The windows between two looks of `device`'s engine: each as the index
/// of its first step and the index one past its last, holding no engine
/// step of that device.
fn windows(trace: &Trace, device: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, step) in trace.steps.iter().enumerate() {
        if matches!(&step.event, Event::Engine { device: d, .. } if d == device) {
            if i > start {
                out.push((start, i));
            }
            start = i + 1;
        }
    }
    if trace.steps.len() > start {
        out.push((start, trace.steps.len()));
    }
    out
}

/// A mount's folder on a device's disk, for [`reading`]: where it is on
/// the disk, and the names (relative to it, as the volume compares them)
/// of what the device knew in it: the synced rows below the mount's root
/// row, and for a departed share's leftover what the disk held in it as
/// the window began.
struct MountFolder {
    /// The folder's path on the disk (NFC).
    disk: String,
    /// The known children's paths relative to the folder, by the volume's
    /// keys.
    known: BTreeSet<String>,
}

/// The folders on `device`'s disk that are a mount's as the window at
/// step `first` begins: where a present mount's root is synced, a
/// departed share's folder the device lists `no_longer_shared`, and a
/// place the mount had on Hearth before (by its identity) where the disk
/// still has a folder: Hearth moved the mount and the device has not
/// carried the move out yet (the simulator's
/// `races/local-move-mount-remake-nfs`: the folder made again at the old
/// place before the engine's rename; the device's rows already follow).
fn mount_folders(trace: &Trace, first: usize, device: &str, volume: Volume) -> Vec<MountFolder> {
    let at = trace.before(first);
    let Some(d) = at.device(device) else {
        return Vec::new();
    };
    let key = |p: &str| crate::check::side_key(Some(volume), p);
    let below = |tree: &PathTree, folder: &str| -> BTreeSet<String> {
        inside(tree, folder)
            .into_iter()
            .map(|(p, _)| key(&nfc_path(&p)[folder.len() + 1..]))
            .collect()
    };
    let mut out: Vec<MountFolder> = Vec::new();
    for (place, m) in &at.server.mounts {
        if place.is_empty() {
            continue;
        }
        let Some(row) = at
            .server
            .tree
            .id_at(place)
            .and_then(|root| d.synced.path_of(root))
            .map(|p| nfc_path(p))
        else {
            continue;
        };
        let known = below(&d.synced, &row);
        // Its earlier places on Hearth where the disk still has a folder.
        let earlier = std::iter::once(&trace.start)
            .chain(trace.steps[..first].iter().map(|s| &s.after))
            .flat_map(|s| s.server.mounts.iter())
            .filter(|(p, other)| other.id == m.id && !p.is_empty())
            .map(|(p, _)| nfc_path(p))
            .filter(|p| *p != row && d.tree.get(p).is_some_and(Kind::is_folder))
            // Only a folder there that is no other synced entry's: a
            // mount's folder or a home folder standing at the old place
            // with its own row borrows no known names (the tenth review's
            // findings 1 and 2).
            .filter(|p| {
                d.synced
                    .id_at(p)
                    .is_none_or(|id| at.server.tree.id_at(place) == Some(id))
            });
        let mut places: Vec<String> = vec![row.clone()];
        places.extend(earlier);
        places.sort();
        places.dedup();
        for disk in places {
            out.push(MountFolder {
                disk,
                known: known.clone(),
            });
        }
    }
    for (at, why) in &d.listed {
        if let ListedAt::Device(p) = at
            && why == "no_longer_shared"
        {
            let disk = nfc_path(p);
            let known = below(&d.tree, &disk);
            out.push(MountFolder { disk, known });
        }
    }
    out
}

/// The readings of an empty folder's move in the window `first..end` of
/// `device`: each applied rename of a folder that was empty on the disk
/// when the person moved it (E36's inversion, whose known children all
/// left it first; or a folder that held nothing, the simulator's seeds 50
/// and 20700: "no known child, never a move"), told as that folder
/// deleted and a new one made at the target.
fn inversions(trace: &Trace, device: &str, first: usize, end: usize) -> Vec<Trace> {
    let mut out = Vec::new();
    for i in first..end {
        let Event::Person {
            side: Side::Device(d),
            act: Act::Rename { from, to },
            applied: true,
        } = &trace.steps[i].event
        else {
            continue;
        };
        if d != device {
            continue;
        }
        let Some(before) = trace.before(i).device(device) else {
            continue;
        };
        let from_nfc = nfc_path(from);
        let was_folder = before.tree.get(from).is_some_and(Kind::is_folder);
        let empty_now = inside(&before.tree, &from_nfc).is_empty();
        // The plan's test is of what the engine sees, the disk at its next
        // look: a folder holding a child it knew in it there is the known
        // folder moved, however empty it was at the rename (the ninth
        // review's finding 8: `B` moved out, `A` renamed `C`, `B` moved
        // back into `C`).
        if !(was_folder && empty_now)
            || known_child_inside_at_the_look(trace, device, first, end, i)
        {
            continue;
        }
        let mut steps: Vec<Step> = trace.steps[..i].to_vec();
        let event = |act: Act| Event::Person {
            side: Side::Device(device.to_string()),
            act,
            applied: true,
        };
        let mut gone = trace.before(i).clone();
        if let Some(dv) = gone.devices.get_mut(device) {
            let mut t = dv.tree.as_ref().clone();
            t.entries.remove(from.as_str());
            dv.tree = std::sync::Arc::new(t);
        }
        steps.push(Step::new(event(Act::Delete { path: from.clone() }), gone));
        steps.push(Step::new(
            event(Act::Mkdir { path: to.clone() }),
            trace.steps[i].after.clone(),
        ));
        steps.extend(trace.steps[i + 1..].iter().cloned());
        out.push(Trace {
            steps,
            ..trace.clone()
        });
    }
    out
}

/// Whether the folder the person renamed at step `i` (inside the window
/// `first..end` of `device`) holds, at the window's end (the engine's
/// next look), a child the engine knew in it as the window began: sync.md
/// 3.4 rule 3, "at least one known child must still be inside". Every
/// known item (a synced row with an item at its path on the disk as the
/// window began) is followed through the person's renames and deletes in
/// the window; a folder that was no known item had no known child.
fn known_child_inside_at_the_look(
    trace: &Trace,
    device: &str,
    first: usize,
    end: usize,
    i: usize,
) -> bool {
    let Some(start) = trace.before(first).device(device) else {
        return false;
    };
    // (where the item was as the window began, where it is now; None once
    // deleted)
    let mut places: Vec<(String, Option<String>)> = start
        .synced
        .entries
        .keys()
        .filter(|p| start.tree.get(p).is_some())
        .map(|p| (nfc_path(p), Some(nfc_path(p))))
        .collect();
    let mut folder: Option<String> = None;
    for (j, step) in trace.steps.iter().enumerate().take(end).skip(first) {
        let Event::Person {
            side: Side::Device(d),
            act,
            applied: true,
        } = &step.event
        else {
            continue;
        };
        if d != device {
            continue;
        }
        if j == i
            && let Act::Rename { from, .. } = act
        {
            let from = nfc_path(from);
            folder = places
                .iter()
                .find(|(_, now)| now.as_deref() == Some(from.as_str()))
                .map(|(origin, _)| origin.clone());
        }
        follow(&mut places, act);
    }
    let Some(origin) = folder else {
        return false;
    };
    let Some(Some(now)) = places
        .iter()
        .find(|(o, _)| *o == origin)
        .map(|(_, now)| now.clone())
    else {
        return false;
    };
    places.iter().any(|(o, n)| {
        *o != origin && is_within(o, &origin) && n.as_deref().is_some_and(|n| is_within(n, &now))
    })
}

/// `places` (each item's present path, NFC) after the person's `act`: a
/// rename carries what lies within its source along, a delete or a change
/// of kind ends what lies within its path.
fn follow(places: &mut [(String, Option<String>)], act: &Act) {
    for (_, now) in places.iter_mut() {
        let Some(p) = now.as_deref() else {
            continue;
        };
        match act {
            Act::Rename { from, to } => {
                let (from, to) = (nfc_path(from), nfc_path(to));
                if is_within(p, &from) {
                    *now = Some(format!("{to}{}", &p[from.len()..]));
                }
            }
            Act::Delete { path } | Act::Retype { path, .. } => {
                if is_within(p, &nfc_path(path)) {
                    *now = None;
                }
            }
            Act::Create { .. } | Act::Edit { .. } | Act::Mkdir { .. } | Act::Copy { .. } => {}
        }
    }
}

/// The paths (NFC) an applied act of the person's touches, the first its
/// source where it has one.
fn touched(act: &Act) -> Vec<String> {
    match act {
        Act::Create { path, .. }
        | Act::Edit { path, .. }
        | Act::Mkdir { path }
        | Act::Delete { path }
        | Act::Retype { path, .. } => vec![nfc_path(path)],
        Act::Rename { from, to } | Act::Copy { from, to } => vec![nfc_path(from), nfc_path(to)],
    }
}

/// `tree` restricted to what lies strictly inside `folder` (NFC), each
/// path as the tree spells it.
fn inside(tree: &PathTree, folder: &str) -> Vec<(String, Kind)> {
    tree.entries
        .iter()
        .filter(|(p, _)| {
            let p = nfc_path(p);
            p != folder && is_within(&p, folder)
        })
        .map(|(p, k)| (p.clone(), k.clone()))
        .collect()
}

/// The reading of `device`'s acts on `folder` in the window `first..end`,
/// if the window allows one (see the module's text).
fn reading(
    trace: &Trace,
    device: &str,
    volume: Volume,
    mount: &MountFolder,
    first: usize,
    end: usize,
) -> Option<Trace> {
    let folder = mount.disk.as_str();
    let acts: Vec<usize> = (first..end)
        .filter(|i| match &trace.steps[*i].event {
            Event::Person {
                side: Side::Device(d),
                act,
                applied: true,
            } if d == device => touched(act).iter().any(|p| is_within(p, folder)),
            _ => false,
        })
        .collect();
    let (&k1, &k2) = (acts.first()?, acts.last()?);
    let mut deleted = false;
    let mut renamed_inside = false;
    for i in &acts {
        let Event::Person { act, .. } = &trace.steps[*i].event else {
            continue;
        };
        let paths = touched(act);
        let crossing =
            paths.len() == 2 && is_within(&paths[0], folder) != is_within(&paths[1], folder);
        // (A copy from outside into the folder is a new file there.)
        let copied_in = matches!(act, Act::Copy { .. }) && !is_within(&paths[0], folder);
        if (crossing && !copied_in)
            || matches!(act, Act::Retype { path, .. } if nfc_path(path) == folder)
        {
            return None;
        }
        deleted |= matches!(act, Act::Delete { path } if nfc_path(path) == folder);
        renamed_inside |= matches!(act, Act::Rename { .. });
    }
    let start = trace.before(first).device(device)?;
    let finish = trace.steps[end - 1].after.device(device)?;
    if !finish.tree.get(folder).is_some_and(Kind::is_folder) {
        return None;
    }
    let (s0, s1) = (inside(&start.tree, folder), inside(&finish.tree, folder));
    let made_again_acts = || {
        let mut v = vec![
            Act::Delete {
                path: folder.to_string(),
            },
            Act::Mkdir {
                path: folder.to_string(),
            },
        ];
        v.extend(creates(&s1));
        v
    };
    // The names the folder holds at the window's end, relative to it, as
    // the volume compares them.
    let key = |p: &str| crate::check::side_key(Some(volume), p);
    // What sync leaves alone does not count as something it holds
    // (docs/core-design.md; the ninth review's note 10: a folder made
    // again empty but for an ignored file is made again empty).
    let held: Vec<String> = s1
        .iter()
        .filter(|(p, _)| !crate::check::outside_sync(&finish.tree, p, volume))
        .map(|(p, _)| key(&nfc_path(p)[folder.len() + 1..]))
        .collect();
    let new_acts = if deleted {
        // Made again: read as the known folder, its content changed, only
        // on the disks the plan's limits name: made again empty (limit 1),
        // with an entry under a name the mount had (limit 2; limit 4 for a
        // departed share's leftover), or of a mount synced empty (limit
        // 5). Made again with only new names it is the person's (limit 3,
        // and the exact reading): the ninth review's finding 1.
        let limit = held.is_empty()
            || mount.known.is_empty()
            || held.iter().any(|h| mount.known.contains(h));
        if !limit {
            return None;
        }
        same_folder_acts(&s0, &s1)
    } else {
        // Every known file gone, only new names: read as made again (limit
        // 3). Not where something was renamed inside (a known child may
        // be under a new name), where nothing was known, or where a name
        // the mount had is held.
        let all_new = !held.is_empty() && held.iter().all(|h| !mount.known.contains(h));
        if renamed_inside || mount.known.is_empty() || !all_new {
            return None;
        }
        made_again_acts()
    };
    Some(retold(trace, device, folder, &acts, k1, k2, &s0, &new_acts))
}

/// Acts that turn the folder's content `s0` into `s1` with the folder
/// kept: what went or changed kind is deleted (the topmost of it), then
/// what is new is made, parents first, and what changed content is
/// edited.
fn same_folder_acts(s0: &[(String, Kind)], s1: &[(String, Kind)]) -> Vec<Act> {
    let at = |s: &[(String, Kind)], p: &str| s.iter().find(|(q, _)| q == p).map(|(_, k)| k.clone());
    let mut out = Vec::new();
    let gone: Vec<&String> = s0
        .iter()
        .filter(|(p, k)| at(s1, p).is_none_or(|n| n.is_folder() != k.is_folder()))
        .map(|(p, _)| p)
        .collect();
    for p in &gone {
        if !gone.iter().any(|q| q != p && is_within(p, q)) {
            out.push(Act::Delete { path: (*p).clone() });
        }
    }
    let made: Vec<(String, Kind)> = s1
        .iter()
        .filter(|(p, k)| at(s0, p).is_none_or(|o| o.is_folder() != k.is_folder()))
        .cloned()
        .collect();
    out.extend(creates(&made));
    for (p, k) in s1 {
        if let (Some(old), Some(h)) = (at(s0, p), k.hash())
            && !old.is_folder()
            && !old.same_content(k)
        {
            out.push(Act::Edit {
                path: p.clone(),
                content: h.clone(),
            });
        }
    }
    out
}

/// Acts that make `items`, parents first (paths sort parents first).
fn creates(items: &[(String, Kind)]) -> Vec<Act> {
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    sorted
        .into_iter()
        .map(|(path, k)| match k.hash() {
            Some(h) => Act::Create {
                path,
                content: h.clone(),
            },
            None => Act::Mkdir { path },
        })
        .collect()
}

/// `trace` with the person's acts at `acts` (inside `k1..=k2`) replaced
/// by `new_acts` at the place of the last of them; from `k1` to there the
/// device's disk shows the folder's content as `s0` had it.
#[allow(
    clippy::too_many_arguments,
    reason = "one retelling's inputs: the trace, the device and folder, the acts replaced and where, the content before"
)]
fn retold(
    trace: &Trace,
    device: &str,
    folder: &str,
    acts: &[usize],
    k1: usize,
    k2: usize,
    s0: &[(String, Kind)],
    new_acts: &[Act],
) -> Trace {
    let with_folder = |tree: &PathTree, content: &[(String, Kind)], folder_kind: Option<Kind>| {
        let mut t = tree.clone();
        t.entries.retain(|p, _| !is_within(&nfc_path(p), folder));
        if let Some(k) = folder_kind {
            t.entries.insert(folder.to_string(), k);
            for (p, k) in content {
                t.entries.insert(p.clone(), k.clone());
            }
        }
        std::sync::Arc::new(t)
    };
    let set_disk = |s: &mut Snapshot, tree: Shared| {
        if let Some(d) = s.devices.get_mut(device) {
            d.tree = tree;
        }
    };
    let folder_kind0 = trace
        .before(k1)
        .device(device)
        .and_then(|d| d.tree.get(folder).cloned());
    let mut steps: Vec<Step> = Vec::with_capacity(trace.steps.len() + new_acts.len());
    for (i, step) in trace.steps.iter().enumerate() {
        if i < k1 || i > k2 {
            steps.push(step.clone());
            continue;
        }
        if !acts.contains(&i) {
            // The window before the retold acts: the folder as it was.
            let mut s = step.clone();
            if let Some(d) = s.after.device(device) {
                let t = with_folder(&d.tree, s0, folder_kind0.clone());
                set_disk(&mut s.after, t);
            }
            steps.push(s);
        }
        if i == k2 {
            let mut after = trace.steps[k2].after.clone();
            let mut disk = after
                .device(device)
                .map_or_else(PathTree::default, |d| d.tree.as_ref().clone());
            let ending = disk.clone();
            // The disk as the window began, for the folder, then each act.
            disk = with_folder(&disk, s0, folder_kind0.clone())
                .as_ref()
                .clone();
            for (n, act) in new_acts.iter().enumerate() {
                apply_act(&mut disk, &ending, act);
                // (The last leaves the disk as the window ended, times
                // and all.)
                if n + 1 == new_acts.len() {
                    disk = ending.clone();
                }
                set_disk(&mut after, std::sync::Arc::new(disk.clone()));
                steps.push(Step::new(
                    Event::Person {
                        side: Side::Device(device.to_string()),
                        act: act.clone(),
                        applied: true,
                    },
                    after.clone(),
                ));
            }
        }
    }
    Trace {
        steps,
        ..trace.clone()
    }
}

/// One of the retold acts on `disk`, each item made as `ending` (the
/// disk at the window's end) has it, so the last act leaves that disk.
fn apply_act(disk: &mut PathTree, ending: &PathTree, act: &Act) {
    let made = |p: &str| ending.get(p).cloned();
    match act {
        Act::Delete { path } => disk.entries.retain(|p, _| !is_within(&nfc_path(p), path)),
        Act::Mkdir { path } | Act::Create { path, .. } | Act::Edit { path, .. } => {
            if let Some(k) = made(path) {
                disk.entries.insert(path.clone(), k);
            }
        }
        Act::Rename { .. } | Act::Copy { .. } | Act::Retype { .. } => {}
    }
}
