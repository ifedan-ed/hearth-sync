//! The looks of a local move finished after a stop, and the look before
//! a step aside whose copy is never uploaded (review of 2026-12-04,
//! second round, N11 and N12): an item the engine's rename moved is
//! taken up again only if it is the item, by its identity; and a
//! conflict copy's picture never carries a hash of content it does not
//! hold.

use super::*;
use crate::engine::Event;
use crate::names::{LocalName, LocalPath};
use crate::store::Store;
use crate::tree::{LocalRow, ProblemKind};
use crate::view;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// A device on a volume that hands freed numbers out again, with the
/// share `team` (two files of other people's) synced.
fn share_on(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    w.fs.reuse_freed_ids();
    w.remote
        .add_mount("team:1", "share", "team:1", "team", "ada");
    w.remote.client_write(&["team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["team", "plan.txt"], b"plan v2");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// What Hearth holds in the share itself.
fn in_share(w: &World) -> Vec<String> {
    w.remote
        .files()
        .into_iter()
        .map(|(k, v)| format!("{k}={}", String::from_utf8_lossy(&v)))
        .collect()
}

/// The engine's names in the sync root's top folder (the temporary name
/// of a two-step rename is one).
fn temp_names(w: &World) -> Vec<String> {
    let mut out: Vec<String> =
        w.fs.files()
            .into_iter()
            .filter_map(|f| view::path_strs(&f.path).map(|p| p[0].to_owned()))
            .filter(|p| p.ends_with(crate::names::TEMP_SUFFIX))
            .collect();
    out.dedup();
    out
}

/// N11. Hearth renames the share `team` to `Team`: on a volume that
/// folds case a rename through a temporary name. The engine stops
/// inside it (`after` 0: the second rename refused, the folder under
/// the temporary name; `after` 1: the second rename made, its record
/// not; and on a volume that does not fold case the one rename made,
/// its record not). Before the start
/// the person removes the folder where it stands and makes one of that
/// name with a file, under the freed number. The start does not take
/// the person's folder for the share's: nothing of it goes into the
/// share, nothing of the share is deleted on Hearth. By the number
/// alone it was recorded as the share's folder, the person's file sent
/// into the share and the share's files deleted.
#[test]
fn rv8_n11_a_shares_folder_made_again_inside_a_two_step_rename_cut_by_a_stop() {
    // With `restart` the engine stops at the cut; without, the person
    // acts between the step that failed and its next try.
    for (rules, after, restart) in [
        (VolumeRules::MACOS, 0, true),
        (VolumeRules::MACOS, 0, false),
        (VolumeRules::MACOS, 1, true),
        (VolumeRules::MACOS, 1, false),
        (VolumeRules::LINUX, 1, true),
        (VolumeRules::LINUX, 1, false),
    ] {
        let fold = rules == VolumeRules::MACOS;
        // The index of the last rename among the engine's calls.
        let second = {
            let (mut w, mut e) = share_on(48_200, rules);
            w.remote.mount_mut("team:1").path = "Team".into();
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            assert!(w.fs.exists(&["Team", "plan.txt"]));
            (0..w.fs.calls.len())
                .rfind(|i| w.fs.calls[*i] == "rename_noreplace")
                .expect("a rename was made")
        };
        let (mut w, mut e) = share_on(48_200, rules);
        w.remote.mount_mut("team:1").path = "Team".into();
        e.notify(Event::RemoteHint);
        w.fs.fail_at = Some((second + after, crate::fs::FsError::Io("cut".into())));
        for _ in 0..BOUND {
            if w.fs.fail_at.is_none() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert!(
            w.fs.fail_at.is_none(),
            "fold {fold}, after {after}, restart {restart}: the cut was met"
        );
        let temps = temp_names(&w);
        let at: String = if after == 0 {
            assert_eq!(temps.len(), 1, "the folder is under the temporary name");
            temps[0].clone()
        } else {
            assert!(temps.is_empty(), "the second rename was made");
            "Team".to_owned()
        };
        let old = w.fs.file_id_at(&[at.as_str()]);
        w.fs.remove(&[at.as_str()]);
        w.fs.mkdir_all(&[at.as_str()]);
        assert_eq!(
            w.fs.file_id_at(&[at.as_str()]),
            old,
            "the number was reused"
        );
        w.fs.write(&[at.as_str(), "private.txt"], b"private");
        let mut e = if restart {
            Engine::new(e.into_store(), World::config(rules)).expect("valid settings")
        } else {
            e
        };
        settle(&mut w, &mut e);
        // The failed step's own next try.
        w.clock.advance(3_600_000_000_000);
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        look(&mut w, &mut e);
        // Read with the share alone: nothing of home is at its path.
        let up = in_share(&w);
        assert!(
            up.contains(&"Team/plan.txt=plan v2".to_owned())
                && up.contains(&"Team/theirs.txt=theirs".to_owned()),
            "fold {fold}, after {after}, restart {restart}: the share lost files: {up:?}"
        );
        assert!(
            !up.iter().any(|f| f.starts_with("Team/private")),
            "fold {fold}, after {after}, restart {restart}: the person's file entered the share: {up:?}"
        );
        assert!(
            w.fs.user_files().values().any(|v| v == b"private")
                || w.fs.files().iter().any(|f| f.hash == Hash::of(b"private")),
            "fold {fold}, after {after}, restart {restart}: the person's file is on the disk"
        );
    }
}

/// N12 (the look before a step aside, mutant X3): the person removes
/// the folder `n1` and makes a file of that name while the web edits a
/// file below the folder: the folder stays, and the person's file steps
/// aside as a copy. Just before that rename the person saves the file
/// again, of equal size, the old time put back. At the moment the copy
/// stands under its new name, before anything is uploaded, its picture
/// and its record carry no hash of the content before the save. By the
/// number alone they did; an upload that follows reads the file and
/// finds out, but a copy that is not uploaded (its folder held, a share
/// without the right to create) would keep the wrong hash.
#[test]
fn rv8_n12_a_save_just_before_the_step_aside_never_leaves_the_copy_a_hash_of_older_content() {
    for restart in [false, true] {
        let mut tried = 0;
        for steps in 0..24 {
            let (mut w, mut e) = synced(
                48_220 + steps,
                VolumeRules::LINUX,
                &[(&["n1", "n3"], b"c1")],
            );
            w.remote.client_write(&["n1", "n3"], b"c0");
            w.fs.remove(&["n1"]);
            w.fs.write(&["n1"], b"mine, v2..");
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.read_file(&["n1"]).as_deref() != Some(&b"mine, v2.."[..]) {
                continue;
            }
            tried += 1;
            w.fs.write_keeping_mtime(&["n1"], b"mine, v3!!");
            let mut e = if restart {
                Engine::new(e.into_store(), World::config(VolumeRules::LINUX))
                    .expect("valid settings")
            } else {
                e
            };
            // Until the copy stands under its new name, and no further.
            for _ in 0..BOUND {
                if !conflict_copies(&w).is_empty() {
                    break;
                }
                let _ = step_or_wake(&mut w, &mut e);
            }
            let tag = format!("restart {restart}, steps {steps}");
            assert_eq!(conflict_copies(&w).len(), 1, "{tag}: the copy is made");
            let obs = e.observe().expect("observable");
            for n in &obs.nodes {
                let Some(path) = n.local_path.as_ref().and_then(view::path_strs) else {
                    continue;
                };
                let rec = e.store().node(n.node).expect("readable");
                let Some(l) = rec.and_then(|r| r.local) else {
                    continue;
                };
                if let (Some(h), Some(bytes)) = (l.hash, w.fs.read_file(&path)) {
                    assert_eq!(h, Hash::of(&bytes), "{tag}: the picture of {path:?}");
                }
            }
            for c in e.store().conflicts().expect("readable") {
                assert!(
                    c.hash.is_none() || c.hash == Some(Hash::of(b"mine, v3!!")),
                    "{tag}: the copy's record"
                );
            }
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            assert!(listed(&e).is_empty(), "{tag}: {:?}", listed(&e));
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"mine, v3!!", b"c0"]);
        }
        assert!(tried > 0, "restart {restart}: the window was met");
    }
}

/// `LocalRow::same_metadata` knows a kind: a folder under a file's
/// number is not the file, whatever its size and times.
#[test]
fn rv8_n11_same_metadata_never_takes_a_folder_for_a_file() {
    let name = LocalName::from_str_nfc("f");
    let m = crate::fs::Meta {
        kind: crate::fs::EntryKind::File,
        file_id: crate::ids::FileId { volume: 1, id: 7 },
        size: 3,
        mtime_ns: 5,
        ctime_ns: 6,
        exec: false,
        birth_ns: Some(4),
    };
    let l = LocalRow {
        node: crate::ids::NodeId(2),
        parent: None,
        key: crate::names::name_key(&name, &VolumeRules::LINUX).expect("holdable"),
        name,
        kind: crate::ids::Kind::File,
        file_id: m.file_id,
        size: 3,
        mtime_ns: 5,
        ctime_ns: 6,
        exec: false,
        hash: None,
        birth_ns: Some(4),
    };
    assert!(l.same_metadata(&m));
    let folder = crate::fs::Meta {
        kind: crate::fs::EntryKind::Folder,
        ..m
    };
    assert!(!l.same_metadata(&folder));
    let _ = LocalPath::root();
}
