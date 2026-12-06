//! Two refusals the simulator found the engine keeping past their reason
//! (the lead's rulings of 2026-12-06 on seeds 23103 and 22949).
//!
//! - 23103: in a share that allows creating but not deleting, the person
//!   deletes a synced file (refused: it is to come back, R18) and makes a
//!   new file at its name before it is back. Where the volume shows the
//!   new file's identity (its file id or birth time is not the synced
//!   file's), the new file is a new item, not an edit: Hearth's file comes
//!   back at the name and the new file, which the share takes, goes up
//!   beside it under a conflict copy's name.
//! - 22949: a creation listed `read_only_create` in a read-only team
//!   folder, whose folder Hearth then moves into home, where creating is
//!   allowed. The listing's reason is gone with the folder's mount: the
//!   file is planned again and goes up.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

/// The listings, as (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// Steps the engine until `done` says so, with Hearth out of reach (every
/// request lost before it arrives): the device works on its own.
fn step_offline_until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    done: impl Fn(&Engine<MemStore>) -> bool,
) {
    for _ in 0..BOUND {
        if done(e) {
            return;
        }
        if w.remote.faults.len() < 8 {
            for _ in 0..64 {
                w.remote.faults.push_back(Fault::LostBefore);
            }
        }
        step_or_wake(w, e);
    }
    panic!("never reached: {:#?}", e.observe());
}

/// Seed 23103, as the simulator shrank it: `Club` (read and create
/// only) holds a synced `f6.txt`; Hearth's version is edited while the
/// device is out of reach; there the person deletes the file (refused,
/// to come back) and makes a new `f6.txt` before it is back. Hearth's
/// version comes back at the name, the new file goes up beside it as a
/// conflict copy, both sides are equal and nothing is listed for the name.
#[test]
fn s23103_a_new_file_at_the_name_of_a_refused_delete_is_a_new_item() {
    for rules in [VolumeRules::WINDOWS, VolumeRules::LINUX, VolumeRules::MACOS] {
        let tag = format!("{rules:?}");
        let (mut w, mut e) = setup(23103, rules);
        w.remote
            .add_mount("share:1", "share", "home:9", "Club", "ada");
        w.remote.mount_mut("share:1").perms = 5;
        w.remote.mount_mut("share:1").versions = false;
        w.remote.client_write(&["Club", "f6.txt"], b"c3");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        let synced_id = w.fs.file_id_at(&["Club", "f6.txt"]);
        w.remote.client_write(&["Club", "f6.txt"], b"c5");
        w.fs.remove(&["Club", "f6.txt"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
        // The delete is read and refused (the file is listed, to come
        // back) while Hearth is out of reach.
        step_offline_until(&mut w, &mut e, |e| {
            listed(e)
                .iter()
                .any(|(k, p)| *k == ProblemKind::ReadOnly && p == "Club/f6.txt")
        });
        w.fs.write(&["Club", "f6.txt"], b"c6");
        assert_ne!(
            w.fs.file_id_at(&["Club", "f6.txt"]),
            synced_id,
            "{tag}: the new file is another item on the volume"
        );
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
        w.remote.faults.clear();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["Club", "f6.txt"]).as_deref(),
            Some(&b"c5"[..]),
            "{tag}: Hearth's file came back at the name"
        );
        let copies = conflict_copies(&w);
        assert_eq!(
            copies.values().cloned().collect::<Vec<_>>(),
            vec![b"c6".to_vec()],
            "{tag}: the new file is beside it as one conflict copy: {copies:?}"
        );
        assert!(
            listed(&e).iter().all(|(k, _)| *k != ProblemKind::NameClash),
            "{tag}: {:?}",
            listed(&e)
        );
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"c5", b"c6"]);
    }
}

/// 23103's shape with the delete and the new file found in one read of
/// the folder (no read between them). The end is the ruling's: Hearth's
/// version at the name, the person's new content beside it as one
/// conflict copy that went up, both sides equal, nothing lost, nothing
/// listed. (How the read takes the new file, a new item
/// or the old one's edit by path continuity, is not asserted here: on a
/// volume without birth times only the edit reading is open to it.)
#[test]
fn s23103_in_one_read_hearths_file_comes_back_and_the_new_one_goes_up_beside_it() {
    for rules in [VolumeRules::WINDOWS, VolumeRules::LINUX, VolumeRules::MACOS] {
        let tag = format!("{rules:?}");
        let (mut w, mut e) = setup(23104, rules);
        w.remote
            .add_mount("share:1", "share", "home:9", "Club", "ada");
        w.remote.mount_mut("share:1").perms = 5;
        w.remote.mount_mut("share:1").versions = false;
        w.remote.client_write(&["Club", "f6.txt"], b"c3");
        settle(&mut w, &mut e);
        w.remote.client_write(&["Club", "f6.txt"], b"c5");
        w.fs.remove(&["Club", "f6.txt"]);
        w.fs.write(&["Club", "f6.txt"], b"c6");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["Club", "f6.txt"]).as_deref(),
            Some(&b"c5"[..]),
            "{tag}: Hearth's file at the name"
        );
        let copies = conflict_copies(&w);
        assert_eq!(
            copies.values().cloned().collect::<Vec<_>>(),
            vec![b"c6".to_vec()],
            "{tag}: one conflict copy: {copies:?}"
        );
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"c5", b"c6"]);
    }
}

/// Seed 22949, as the simulator shrank it: a folder Hearth moved into the
/// read-only team folder holds a file the person made there (listed
/// `read_only_create`). Hearth moves the folder out into home, where
/// creating is allowed: the file is carried along on the disk, planned
/// again, and goes up; nothing is listed.
#[test]
fn s22949_a_creation_listed_read_only_goes_up_once_its_folder_is_moved_home() {
    for rules in [VolumeRules::WINDOWS, VolumeRules::LINUX] {
        let tag = format!("{rules:?}");
        let (mut w, mut e) = setup(22949, rules);
        let team = w
            .remote
            .add_mount("team:1", "team", "team:1", "Team", "ada");
        w.remote.mounts[team].perms = 1;
        w.remote.mounts[team].trash = false;
        w.remote.client_mkdir(&["d1"]);
        w.remote.client_write(&["d1", "f2.txt"], b"c1");
        w.remote.client_move(&["d1"], &["Team", "d1"]);
        w.remote.client_write(&["Team", "p3"], b"c5");
        settle(&mut w, &mut e);
        w.fs.write(&["Team", "d1", "f7.txt"], b"c8");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "d1"])));
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::ReadOnly, "Team/d1/f7.txt".to_owned())],
            "{tag}"
        );
        w.remote.client_move(&["Team", "d1"], &["d9"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.remote.files().get("d9/f7.txt").map(Vec::as_slice),
            Some(&b"c8"[..]),
            "{tag}: the file went up in its folder's new place"
        );
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"c1", b"c5", b"c8"]);
    }
}
