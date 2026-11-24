//! The simulator's own checks of the world, beside the engine's guarantee
//! functions.
//!
//! The engine's I8 compares the engine's three pictures of each item with
//! each other; it cannot see a disk that differs from what the engine
//! believes is on it. This compares the world itself: once settled, every
//! device's synced folder (as a person would list it) must hold Hearth's
//! tree, names equal in NFC as the volume compares them, contents equal by
//! hash, except what the device lists as not syncable (I10) and what its
//! ignore rules leave out (docs/sync.md 3.14, 3.17 R16). An item Hearth
//! renamed to a name this device cannot hold is compared under its old
//! name, and a folder's contents below it (3.17 R10): only the name stays
//! behind.

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_core::Config;
use hearth_sync_core::ids::Hash;
use hearth_sync_core::ignore::IgnoreRules;
use hearth_sync_core::names::{ENGINE_DIR, LocalPath, TEMP_SUFFIX};
use hearth_sync_core::observe::Observation;
use hearth_sync_core::tree::ProblemKind;
use unicode_normalization::UnicodeNormalization;

use crate::disk::SimDisk;
use crate::volume::VolumeKind;

/// Whether a path is inside the holding area.
pub fn in_held(p: &LocalPath) -> bool {
    p.0.len() >= 2 && p.0[0].0 == ENGINE_DIR.as_bytes() && p.0[1].0 == b"held"
}

/// Whether a path is inside the engine's temp folder.
pub fn in_tmp(p: &LocalPath) -> bool {
    p.0.len() >= 2 && p.0[0].0 == ENGINE_DIR.as_bytes() && p.0[1].0 == b"tmp"
}

/// Whether a path's last name is a temp name beside a target
/// (`*.hearthtmp`).
pub fn is_temp_name(p: &LocalPath) -> bool {
    p.file_name()
        .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// Whether a path is the engine's own (its folder, or a temp name).
pub fn engine_path(p: &LocalPath) -> bool {
    p.0.first().is_some_and(|n| n.0 == ENGINE_DIR.as_bytes())
        || p.0.iter().any(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// A path's comparison form on a volume: NFC, then the volume's key.
fn key(kind: VolumeKind, path: &str) -> String {
    path.split('/')
        .map(|c| {
            let nfc: String = c.nfc().collect();
            String::from_utf8_lossy(&kind.key(nfc.as_bytes())).into_owned()
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn covered(excused: &BTreeSet<String>, k: &str) -> bool {
    excused
        .iter()
        .any(|e| k == e || k.starts_with(&format!("{e}/")))
}

/// What a device's disk shows a person, by path (NFC text): folders as
/// `None`, files with their content. Names that are not UTF-8 are left
/// out (they cannot sync; the engine lists them).
pub fn person_view(disk: &SimDisk) -> BTreeMap<String, Option<Hash>> {
    let mut out = BTreeMap::new();
    for f in disk.files() {
        if engine_path(&f.path) {
            continue;
        }
        if let Some(p) = utf8_path(&f.path) {
            out.insert(p, Some(f.hash));
        }
    }
    for p in disk.folders() {
        if engine_path(&p) {
            continue;
        }
        if let Some(s) = utf8_path(&p) {
            out.insert(s, None);
        }
    }
    out
}

fn utf8_path(p: &LocalPath) -> Option<String> {
    let parts: Option<Vec<&str>> = p.0.iter().map(|n| n.as_str()).collect();
    Some(parts?.join("/"))
}

/// Compares a settled device with Hearth; one line per difference.
pub fn disk_matches_hearth(
    hearth: &BTreeMap<String, Option<(Hash, i64)>>,
    disk: &SimDisk,
    obs: &Observation,
    cfg: &Config,
) -> Vec<String> {
    let kind = disk.kind();
    let (ignore, _) = IgnoreRules::new(&cfg.ignore);
    let mut excused = BTreeSet::new();
    // Hearth's path prefix -> the device's, for items kept under an old
    // name (R10).
    let mut renamed: Vec<(String, String)> = Vec::new();
    for p in &obs.problems {
        let node = p.node.and_then(|n| obs.node(n));
        let paths = node.map(|n| {
            (
                n.local_path.as_ref().map(|l| l.display()),
                n.remote_path.as_ref().map(|r| r.join("/")),
            )
        });
        match (p.kind, paths) {
            (ProblemKind::NameNotHoldable, Some((Some(l), Some(r)))) if l != r => {
                renamed.push((key(kind, &r), key(kind, &l)));
            }
            (_, paths) => {
                excused.insert(key(kind, &p.path));
                if let Some((l, r)) = paths {
                    excused.extend(l.map(|l| key(kind, &l)));
                    excused.extend(r.map(|r| key(kind, &r)));
                }
            }
        }
    }
    for n in obs.nodes.iter().filter(|n| n.excluded) {
        if let Some(lp) = &n.local_path {
            excused.insert(key(kind, &lp.display()));
        }
        if let Some(rp) = &n.remote_path {
            excused.insert(key(kind, &rp.join("/")));
        }
    }
    let ignored = |path: &str, dir: bool| {
        let parts: Vec<&str> = path.split('/').collect();
        ignore.is_ignored(&parts, dir)
    };
    let local: BTreeMap<String, (String, Option<Hash>)> = person_view(disk)
        .into_iter()
        .map(|(p, h)| (key(kind, &p), (p, h)))
        .collect();
    let map_renamed = |k: String| {
        for (r, l) in &renamed {
            if k == *r {
                return l.clone();
            }
            if let Some(rest) = k.strip_prefix(&format!("{r}/")) {
                return format!("{l}/{rest}");
            }
        }
        k
    };
    let remote: BTreeMap<String, (String, Option<Hash>)> = hearth
        .iter()
        .map(|(p, v)| (map_renamed(key(kind, p)), (p.clone(), v.map(|x| x.0))))
        .collect();
    let mut out = Vec::new();
    for (k, (p, h)) in &remote {
        if covered(&excused, k) || ignored(p, h.is_none()) {
            continue;
        }
        match local.get(k) {
            None => out.push(format!("{p:?} is on Hearth, not on the device")),
            Some((_, lh)) if lh != h => out.push(format!(
                "{p:?} differs: Hearth {}, device {}",
                h.map_or("folder".into(), |x| x.hex()),
                lh.map_or("folder".into(), |x| x.hex())
            )),
            Some(_) => {}
        }
    }
    for (k, (p, h)) in &local {
        if covered(&excused, k) || ignored(p, h.is_none()) || remote.contains_key(k) {
            continue;
        }
        out.push(format!("{p:?} is on the device, not on Hearth"));
    }
    out
}

/// Whether the file an I5 finding names has changed on disk since the
/// engine recorded it, by its change time (the one time no program can
/// set). The finding's text starts with the path in `{:?}` form.
pub fn changed_since_recorded(detail: &str, obs: &Observation, disk: &SimDisk) -> bool {
    obs.nodes.iter().any(|n| {
        let (Some(l), Some(p)) = (&n.local, &n.local_path) else {
            return false;
        };
        detail.starts_with(&format!("{p:?} ")) && disk.ctime(p).is_some_and(|c| c != l.ctime_ns)
    })
}
