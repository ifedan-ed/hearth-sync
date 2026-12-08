//! The guarantees of docs/sync.md 2 as functions over what can be observed
//! (docs/observation.md 4). Each returns the violations it finds; an empty
//! list means the guarantee holds for what it was given.
//!
//! These judge single moments. What needs a whole run (I1's history of
//! saved bytes, I7's bound and quiescence, I12's deleted database, I13's
//! identical logs) is the model's and the simulator's: they keep the
//! history and call these at every step. The functions say nothing about
//! how the engine decided; they compare outcomes with the promise.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{Etag, FileId, Hash, Kind, NodeId, RemoteId};
use crate::names::{LocalPath, TEMP_SUFFIX, to_nfc};
use crate::observe::{NodeView, Observation};
use crate::store::{Store, StoreResult, check_consistency};
use crate::tree::{Condition, ConflictRow, OpKind};

/// One broken promise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Which guarantee, `I1` to `I13`.
    pub guarantee: &'static str,
    /// What was found.
    pub detail: String,
}

fn v(guarantee: &'static str, detail: String) -> Violation {
    Violation { guarantee, detail }
}

/// One file on the simulated disk at a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskFile {
    /// Its path under the sync root.
    pub path: LocalPath,
    /// Its content's hash.
    pub hash: Hash,
    /// Its identity.
    pub file_id: FileId,
    /// Its size.
    pub size: u64,
    /// Its modification time.
    pub mtime_ns: i64,
}

/// Every content hash present in the places I1 names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldHashes {
    /// On the device: any file under the sync root, the engine's
    /// temporary places and `.hearthsync/recovered/` included.
    pub device: BTreeSet<Hash>,
    /// On Hearth: current files, versions and trash.
    pub hearth: BTreeSet<Hash>,
}

/// I1: every saved content still exists somewhere it may be (the device,
/// Hearth's files, versions or trash). A moment's
/// check: which of Hearth's versions or trash a removal may count on is
/// the model's, which keeps the history (R52).
#[must_use]
pub fn i1_saved_bytes_present(saved: &BTreeSet<Hash>, world: &WorldHashes) -> Vec<Violation> {
    saved
        .iter()
        .filter(|h| !world.device.contains(h) && !world.hearth.contains(h))
        .map(|h| v("I1", format!("saved content {h} exists nowhere")))
        .collect()
}

/// I2: across one step, every content that was on the disk and was not
/// recorded as synced is still on the disk (under any name).
#[must_use]
pub fn i2_no_unsynced_overwrite(
    before_obs: &Observation,
    before: &[DiskFile],
    after: &[DiskFile],
) -> Vec<Violation> {
    let after_hashes: BTreeSet<Hash> = after.iter().map(|f| f.hash).collect();
    let mut synced: BTreeSet<Hash> = BTreeSet::new();
    for n in &before_obs.nodes {
        if let (Some(l), Some(s)) = (&n.local, &n.synced)
            && l.hash.is_some()
            && l.hash == s.hash
        {
            synced.extend(l.hash);
        }
    }
    before
        .iter()
        .filter(|f| !synced.contains(&f.hash) && !after_hashes.contains(&f.hash))
        .map(|f| {
            v(
                "I2",
                format!("unsynced content {} at {:?} is gone", f.hash, f.path),
            )
        })
        .collect()
}

/// I3: a remote write's condition names a state the engine had received
/// from Hearth: an etag seen for that entry, a hash seen for it, or (for a
/// create) no entry at all. `seen` is every (entry, etag) and every
/// (entry, hash) the engine was told before the write.
// One arm per condition of the contract, each read on its own.
#[allow(clippy::match_same_arms)]
#[must_use]
pub fn i3_condition_seen(
    target: Option<&RemoteId>,
    condition: &Condition,
    seen_etags: &BTreeSet<(RemoteId, Etag)>,
    seen_hashes: &BTreeSet<(RemoteId, Hash)>,
) -> Vec<Violation> {
    match (condition, target) {
        (Condition::IfNoneMatch, _) => Vec::new(),
        (Condition::IfMatch(e), Some(id)) if seen_etags.contains(&(id.clone(), e.clone())) => {
            Vec::new()
        }
        (Condition::IfHash(h), Some(id)) if seen_hashes.contains(&(id.clone(), *h)) => Vec::new(),
        (Condition::IfSeq(_) | Condition::UnchangedSince(_), Some(_)) => Vec::new(),
        (c, t) => vec![v(
            "I3",
            format!("write to {t:?} conditioned on {c:?}, a state never received"),
        )],
    }
}

/// I4: no file at a real name is half written: every file outside the
/// engine's own places holds a version that was whole somewhere (saved
/// locally, or committed on Hearth). `known` is every such content.
#[must_use]
pub fn i4_nothing_half_written(disk: &[DiskFile], known: &BTreeSet<Hash>) -> Vec<Violation> {
    disk.iter()
        .filter(|f| !is_engine_path(&f.path))
        .filter(|f| !known.contains(&f.hash))
        .map(|f| {
            v(
                "I4",
                format!("{:?} holds content never whole: {}", f.path, f.hash),
            )
        })
        .collect()
}

/// Whether a path is the engine's own (its folder at the root, or a temp
/// name beside a target).
#[must_use]
pub fn is_engine_path(p: &LocalPath) -> bool {
    p.0.first()
        .is_some_and(|n| n.0 == crate::names::ENGINE_DIR.as_bytes())
        || p.file_name()
            .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// I5: every file the engine records as synced, and that has not changed
/// on disk since it was recorded, holds exactly the recorded content.
#[must_use]
pub fn i5_hashes_verified(obs: &Observation, disk: &[DiskFile]) -> Vec<Violation> {
    let by_path: BTreeMap<&LocalPath, &DiskFile> = disk.iter().map(|f| (&f.path, f)).collect();
    let mut out = Vec::new();
    for n in &obs.nodes {
        let (Some(l), Some(s), Some(p)) = (&n.local, &n.synced, &n.local_path) else {
            continue;
        };
        if l.kind != Kind::File || l.hash.is_none() || l.hash != s.hash {
            continue;
        }
        let Some(f) = by_path.get(p) else { continue };
        let unchanged = f.file_id == l.file_id && f.size == l.size && f.mtime_ns == l.mtime_ns;
        if unchanged && Some(f.hash) != l.hash {
            out.push(v(
                "I5",
                format!("{p:?} recorded as {:?} but holds {}", l.hash, f.hash),
            ));
        }
    }
    out
}

/// Whether an operation removes an item, on either side: the kinds I6
/// watches.
fn is_removal(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::DeleteRemote
            | OpKind::DeleteRemoteFolder
            | OpKind::DeleteLocal
            | OpKind::RemoveLocalFolder
    )
}

/// I6 over one step of the engine, judged from its journal: a missing,
/// empty or unmounted sync root is never read as "the person deleted
/// everything". `before` and `after` are the engine's observations either
/// side of the step; `root_ours` is whether the root set up was there
/// during it: the folder at its place with its marker. A root that
/// vanished before the step, one unmounted, and one emptied with its
/// marker gone (review finding 2's scene, note 38) all count as missing:
/// the world passes false for each.
///
/// The ruling (E25), point by point:
///
/// - Nothing is planned from a scan that met the missing root: no removal
///   enters the journal during the step.
/// - Nothing is sent while the root is missing: a removal already in the
///   journal is not stepped. One that stays has the same state and count
///   of tries; one that left the journal while its mount's epoch and
///   cursor stayed as they were was stepped. (The only other ways out, a
///   resync and the mount leaving, move the cursor or drop the mount, and
///   are not judged here.)
/// - A removal journalled before the root went, from the person's real
///   delete, may wait in the journal. The engine pauses when its next step
///   touches the disk or the removal (the root is checked at the moment of
///   the request), and once the root is back the removal goes ahead or is
///   planned again. Its waiting is no violation, paused or not: an engine
///   whose step read only Hearth's feed has not met the missing root yet.
///
/// The requests themselves are the world's to judge (the simulator logs
/// every one); this is the engine's own second opinion, from its journal.
#[must_use]
pub fn i6_no_deletion_from_missing_root(
    before: &Observation,
    after: &Observation,
    root_ours: bool,
) -> Vec<Violation> {
    if root_ours {
        return Vec::new();
    }
    let was: BTreeMap<_, _> = before.ops.iter().map(|o| (o.id, o)).collect();
    let now: BTreeSet<_> = after.ops.iter().map(|o| o.id).collect();
    let mut out = Vec::new();
    for o in after.ops.iter().filter(|o| is_removal(o.kind)) {
        match was.get(&o.id) {
            None => out.push(v(
                "I6",
                format!(
                    "{:?} of {} planned while the root is missing",
                    o.kind, o.node
                ),
            )),
            Some(b) if b.state != o.state || b.attempt != o.attempt => out.push(v(
                "I6",
                format!(
                    "{:?} of {} stepped while the root is missing ({} to {}, try {} to {})",
                    o.kind, o.node, b.state, o.state, b.attempt, o.attempt
                ),
            )),
            Some(_) => {}
        }
    }
    for b in before.ops.iter().filter(|o| is_removal(o.kind)) {
        if now.contains(&b.id) {
            continue;
        }
        let Some(mount) = before.node(b.node).map(|n| &n.mount) else {
            continue;
        };
        let feed = |obs: &Observation| {
            obs.mounts
                .iter()
                .find(|m| &m.id == mount)
                .map(|m| (m.epoch.clone(), m.cursor.clone()))
        };
        let at_start = feed(before);
        if at_start.is_some() && at_start == feed(after) {
            out.push(v(
                "I6",
                format!("{:?} of {} done while the root is missing", b.kind, b.node),
            ));
        }
    }
    out
}

/// I8: when idle, every node not listed as a problem and in a synced mount
/// has its three pictures equal: content hashes, kinds and NFC names and
/// places; or none of them. A node inside a listed folder is covered by
/// that listing. Converged or listed, nothing else: a node that waits
/// behind a listed one is not excused here (the lead's ruling on the
/// fourteenth review's F4: the engine's own wait records are no
/// guarantee); I10 excuses it, trusted only by a runner that checks
/// the waits itself.
#[must_use]
pub fn i8_converged(obs: &Observation) -> Vec<Violation> {
    i8_unconverged(obs, &BTreeSet::new())
}

/// I8's check with the nodes `excused` taken as covered too.
fn i8_unconverged(obs: &Observation, excused: &BTreeSet<NodeId>) -> Vec<Violation> {
    let selected: BTreeSet<_> = obs
        .mounts
        .iter()
        .filter(|m| m.selected)
        .map(|m| m.id.clone())
        .collect();
    let problems = listed_nodes(obs);
    let mut inside = inside_listed(obs, &problems);
    inside.extend(excused.iter().copied());
    // Hearth's id of each node, to compare a local parent with a remote
    // one: the same place is the same folder on all three pictures.
    let remote_ids: BTreeMap<NodeId, &RemoteId> = obs
        .nodes
        .iter()
        .filter_map(|n| n.remote.as_ref().map(|r| (n.node, &r.id)))
        .collect();
    let mut out = Vec::new();
    for n in &obs.nodes {
        if !selected.contains(&n.mount)
            || problems.contains(&n.node)
            || inside.contains(&n.node)
            || n.excluded
        {
            continue;
        }
        match (&n.local, &n.remote, &n.synced) {
            (None, None, None) => {}
            (Some(l), Some(r), Some(s)) => {
                let same_kind = l.kind == r.kind && r.kind == s.kind;
                // R19: an unknown hash on Hearth is not a difference; the
                // etag and size recorded when the device verified the file
                // stand in for it.
                let same_hash = l.kind == Kind::Folder
                    || match r.hash {
                        Some(_) => l.hash == r.hash && r.hash == s.hash,
                        None => {
                            l.hash.is_some()
                                && l.hash == s.hash
                                && r.etag == s.remote_etag
                                && r.size == s.size
                        }
                    };
                let lname = l.name.as_str().map(to_nfc);
                // A mount's root has no parent on Hearth, and its place on
                // the device is the mount's, not compared here. Any other
                // node is at one place on all three: the same name (in
                // NFC), and a local parent whose Hearth id is the remote
                // parent, which is also the base's parent (finding 18).
                let same_place = r.parent.is_none()
                    || (lname.as_deref() == Some(r.name.as_str())
                        && s.name == r.name
                        && l.parent == s.parent
                        && l.parent.and_then(|p| remote_ids.get(&p).copied()) == r.parent.as_ref());
                if !same_kind || !same_hash || !same_place {
                    out.push(v(
                        "I8",
                        format!(
                            "{} not converged: local {lname:?} in {:?} {:?}, remote {:?} in {:?} {:?}, base in {:?} {:?}",
                            n.node, l.parent, l.hash, r.name, r.parent, r.hash, s.parent, s.hash
                        ),
                    ));
                }
            }
            _ => out.push(v(
                "I8",
                format!(
                    "{} not converged: local {}, remote {}, base {}",
                    n.node,
                    n.local.is_some(),
                    n.remote.is_some(),
                    n.synced.is_some()
                ),
            )),
        }
    }
    out
}

/// I9: conflict copies are named as the plan says, each name once, and
/// never made where the two contents were equal.
///
/// A second copy of one losing version is found when it has that name
/// again. Two copies of the same bytes under two names are not judged
/// here (review note 38): the same content can lose twice, in two
/// conflicts at two times, and be two versions; only a trace with the
/// times tells the two cases apart, and the simulator's checker, which
/// holds one, judges them.
#[must_use]
pub fn i9_conflict_copies(obs: &Observation, copies: &[ConflictRow]) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut names = BTreeSet::new();
    for c in copies {
        if !crate::names::looks_like_conflict_copy(&c.name) {
            out.push(v("I9", format!("conflict copy {:?} misnamed", c.name)));
        }
        if !names.insert((c.node, c.name.clone())) {
            out.push(v("I9", format!("conflict copy {:?} made twice", c.name)));
        }
        if let Some(winner) = obs.node(c.node) {
            let win = winner.remote.as_ref().and_then(|r| r.hash);
            if c.copy != c.node && c.hash.is_some() && c.hash == win {
                out.push(v(
                    "I9",
                    format!("conflict copy {:?} of equal content", c.name),
                ));
            }
        }
    }
    out
}

/// The nodes inside a listed folder: below it on the device or on Hearth,
/// or, for a node with neither picture, below it by its base.
/// Such a node cannot converge while its folder cannot (Hearth refuses the
/// folder's name, the device cannot hold it), and the folder's listing
/// covers it: a runner need not list it again (docs/model-needs.md,
/// `inside_listed`; E10).
/// The nodes a listing covers as itself: each listed node, and a mount's
/// root that is on Hearth only and waits at the place of a listed folder
/// of the person's (the held-folder ruling: that folder's one listing
/// covers everything waiting on it, the mount's root and what is below it
/// included), and a new item of the device's at the place on Hearth a
/// listed item still holds (seed 31239). Nothing else is covered by a
/// place: Hearth's file at the place of a listed file of the device's is
/// a download owed, and unlisted (E66).
fn listed_nodes(obs: &Observation) -> BTreeSet<NodeId> {
    let mut listed: BTreeSet<NodeId> = obs.problems.iter().filter_map(|p| p.node).collect();
    let paths: BTreeSet<&str> = obs.problems.iter().map(|p| p.path.as_str()).collect();
    for n in &obs.nodes {
        let waiting_root =
            n.local.is_none() && n.remote.as_ref().is_some_and(|r| r.parent.is_none());
        if waiting_root
            && n.remote_path
                .as_ref()
                .is_some_and(|p| paths.contains(p.join("/").as_str()))
        {
            listed.insert(n.node);
        }
    }
    // A new item of the device's at the place a listed item still holds
    // on Hearth (its removal there refused: locked, no right): Hearth's
    // name is the listed item's until that changes, so the new one waits
    // on it, and the one listing names the place (the simulator's seed
    // 31239: a file replaced by another while Hearth's is locked).
    let remote_ids: BTreeMap<NodeId, &RemoteId> = obs
        .nodes
        .iter()
        .filter_map(|n| n.remote.as_ref().map(|r| (n.node, &r.id)))
        .collect();
    let holders: Vec<&NodeView> = obs
        .nodes
        .iter()
        .filter(|n| listed.contains(&n.node) && n.local.is_none())
        .collect();
    for n in &obs.nodes {
        let (Some(l), None, None) = (&n.local, &n.remote, &n.synced) else {
            continue;
        };
        let name = l.name.as_str().map(to_nfc);
        let held = holders.iter().any(|h| {
            h.mount == n.mount
                && h.remote.as_ref().is_some_and(|r| {
                    name.as_deref() == Some(r.name.as_str())
                        && r.parent.is_some()
                        && l.parent.and_then(|p| remote_ids.get(&p).copied()) == r.parent.as_ref()
                })
        });
        if held {
            listed.insert(n.node);
        }
    }
    listed
}

fn inside_listed(obs: &Observation, listed: &BTreeSet<NodeId>) -> BTreeSet<NodeId> {
    let by_remote: BTreeMap<&RemoteId, NodeId> = obs
        .nodes
        .iter()
        .filter_map(|n| n.remote.as_ref().map(|r| (&r.id, n.node)))
        .collect();
    let nodes: BTreeMap<NodeId, &NodeView> = obs.nodes.iter().map(|n| (n.node, n)).collect();
    let mut inside = BTreeSet::new();
    for n in &obs.nodes {
        // Up the device's folders, then up Hearth's: each walk ends at a
        // top, and a guard bounds it should the pictures ever hold a
        // circle.
        let mut up = n.local.as_ref().and_then(|l| l.parent);
        for _ in 0..nodes.len() {
            let Some(p) = up else { break };
            if listed.contains(&p) {
                inside.insert(n.node);
                break;
            }
            up = nodes
                .get(&p)
                .and_then(|v| v.local.as_ref())
                .and_then(|l| l.parent);
        }
        let mut up = n.remote.as_ref().and_then(|r| r.parent.as_ref());
        for _ in 0..nodes.len() {
            let Some(p) = up.and_then(|id| by_remote.get(id)).copied() else {
                break;
            };
            if listed.contains(&p) {
                inside.insert(n.node);
                break;
            }
            up = nodes
                .get(&p)
                .and_then(|v| v.remote.as_ref())
                .and_then(|r| r.parent.as_ref());
        }
        // A node with neither a local nor a remote picture (both sides
        // took it away while its folder is held) has one place: its
        // base's. Up the bases, it is inside a listed folder as much as a
        // node below it on either side (the simulator's seed 23415, the
        // lead's ruling of 2026-12-06: a file Hearth deletes in a share
        // whose folder the person removed keeps its base, which a put-back
        // of the folder needs to take Hearth's deletion, R55).
        if n.local.is_none() && n.remote.is_none() {
            let mut up = n.synced.as_ref().and_then(|s| s.parent);
            for _ in 0..nodes.len() {
                let Some(p) = up else { break };
                if listed.contains(&p) {
                    inside.insert(n.node);
                    break;
                }
                up = nodes
                    .get(&p)
                    .and_then(|v| v.synced.as_ref())
                    .and_then(|s| s.parent);
            }
        }
    }
    inside
}

/// I10: when idle, every node that is not converged is listed with a
/// reason (or waits in an operation in flight).
///
/// A node that waits behind a listed one (E10, `Observation::
/// inside_listings`) counts as listed here: that listing covers it. The
/// wait is the engine's own record, so a runner that relies on this
/// checks the waits itself (the test kit's `waits_hold_when_decided_again`:
/// every waiting node decided again at rest changes nothing); without
/// that, a stale wait would pass (the fourteenth review, F4).
#[must_use]
pub fn i10_problems_listed(obs: &Observation) -> Vec<Violation> {
    let busy: BTreeSet<NodeId> = obs.ops.iter().map(|o| o.node).collect();
    let behind: BTreeSet<NodeId> = obs.inside_listings.iter().copied().collect();
    i8_unconverged(obs, &behind)
        .into_iter()
        .filter(|x| {
            // The node id is the first word of I8's detail.
            let id = x
                .detail
                .split_whitespace()
                .next()
                .and_then(|w| w.strip_prefix('n'))
                .and_then(|w| w.parse::<u64>().ok());
            id.is_none_or(|i| !busy.contains(&NodeId(i)))
        })
        .map(|x| v("I10", format!("unlisted: {}", x.detail)))
        .collect()
}

/// I11: the state database keeps the schema's promises after a crash.
///
/// # Errors
///
/// The store's, from its reads (`Io`, `Corrupt`).
pub fn i11_store_consistent(store: &dyn Store) -> StoreResult<Vec<Violation>> {
    Ok(check_consistency(store)?
        .into_iter()
        .map(|d| v("I11", d))
        .collect())
}
