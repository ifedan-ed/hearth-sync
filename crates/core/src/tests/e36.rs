//! E36 from the simulator, as the lead ruled (option 2) and as the plan's
//! 3.4 rule 3 says at Hearth 517c4d97: a folder found at a new place under
//! the same file id with an unchanged birth time is the same folder,
//! wherever its children went; a reused inode has a new birth time and is
//! a delete and a creation; where the system keeps no birth time only the
//! known-child test applies.

use super::*;
use crate::engine::Event;

/// E36 from the simulator (scenario nextcloud/moves/invert-hierarchy):
/// the person turns `A/B` into `B/A` on the device (`A/B` to `B`, then
/// `A` into `B`). The two moves reach Hearth as moves of the same two
/// entries: both keep their ids (and so their shares and versions), no
/// folder is deleted on Hearth and none is made.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
#[test]
fn e36_a_hierarchy_inverted_on_the_device_moves_both_entries() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(9361, rules, &[(&["A", "B", "f"], b"c1")]);
        let a = w.remote.id_at(&["A"]).expect("A");
        let b = w.remote.id_at(&["A", "B"]).expect("B");
        let f = w.remote.id_at(&["A", "B", "f"]).expect("f");
        let from = w.remote.log.len();
        w.fs.rename(&["A", "B"], &["B"]);
        w.fs.rename(&["A"], &["B", "A"]);
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(w.remote.id_at(&["B"]), Some(b.clone()), "{rules:?}");
        assert_eq!(w.remote.id_at(&["B", "A"]), Some(a.clone()), "{rules:?}");
        assert_eq!(w.remote.id_at(&["B", "f"]), Some(f.clone()), "{rules:?}");
        let asked = w.remote.busy_requests_since(from);
        assert!(
            !asked
                .iter()
                .any(|r| r.starts_with("delete") || r == "make_folder"),
            "{rules:?}: {asked:?}"
        );
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{rules:?}: {problems:#?}");
    }
}

/// The reuse half of the rule: the person moves `A/f.txt` out, deletes
/// `A`, makes a new folder `C` that the volume gives `A`'s inode number
/// (with a new birth time), and puts `f.txt` into it. `C` holds a known
/// child of `A` under `A`'s number, which the known-child test alone took
/// for `A` moved: `A`'s id, shares and versions would pass to a folder the
/// person never shared. With birth times it is a delete of `A` and a new
/// folder `C`; `f.txt` keeps its id.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
#[test]
fn e36_a_reused_inode_with_a_new_birth_time_is_a_delete_and_a_creation() {
    let (mut w, mut e) = synced(9362, VolumeRules::LINUX, &[(&["A", "f.txt"], b"c1")]);
    let a = w.remote.id_at(&["A"]).expect("A");
    let f = w.remote.id_at(&["A", "f.txt"]).expect("f");
    let inode = w.fs.file_id_at(&["A"]).expect("A on disk");
    w.fs.rename(&["A", "f.txt"], &["f.txt"]);
    w.fs.remove(&["A"]);
    w.fs.mkdir_reusing_id(&["C"], inode);
    w.fs.rename(&["f.txt"], &["C", "f.txt"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let c = w.remote.id_at(&["C"]).expect("C made on Hearth");
    assert_ne!(c, a, "a new folder, not A's entry");
    assert!(w.remote.id_at(&["A"]).is_none());
    assert_eq!(w.remote.id_at(&["C", "f.txt"]), Some(f));
}

/// Where the system keeps no birth time, the old rule stands: the folder
/// whose children all moved out is not known again at its new place, and
/// becomes a delete and a creation (it costs an id, never data).
#[test]
fn e36_without_birth_times_only_the_known_child_test_applies() {
    let (mut w, mut e) = setup(9363, VolumeRules::LINUX);
    w.fs.birth_times = false;
    w.remote.client_write(&["A", "B", "f"], b"c1");
    settle(&mut w, &mut e);
    let a = w.remote.id_at(&["A"]).expect("A");
    let b = w.remote.id_at(&["A", "B"]).expect("B");
    w.fs.rename(&["A", "B"], &["B"]);
    w.fs.rename(&["A"], &["B", "A"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["B"]), Some(b), "B kept its child");
    let new_a = w.remote.id_at(&["B", "A"]).expect("B/A");
    assert_ne!(new_a, a, "A had no known child inside");
}

/// A world with home and one more mount at `Team`, of the kind given, on
/// a storage of its own, both synced with a folder `A` (holding `f`) at
/// home and a file `t` in the mount.
fn two_mounts(seed: u64, kind: &str) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.add_mount("m:2", kind, "other:1", "Team", "ada");
    w.remote.client_write(&["A", "f"], b"in A");
    w.remote.client_write(&["Team", "t"], b"in Team");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// E36 across mounts (the lead's ruling; plan 4.3 at Hearth 79c1a8ac): a
/// synced folder the person moves from home into a share, and back out,
/// is one move by id each way, carrying both mounts' epochs. It keeps its
/// id (and so its shares and versions); nothing is deleted, made or
/// uploaded on Hearth.
#[test]
fn e36_a_folder_moved_into_a_share_and_out_again_keeps_its_id() {
    let (mut w, mut e) = two_mounts(9364, "share");
    let a = w.remote.id_at(&["A"]).expect("A");
    let f = w.remote.id_at(&["A", "f"]).expect("f");
    for (from, to) in [(&["A"][..], &["Team", "A"][..]), (&["Team", "A"], &["A"])] {
        let before = w.remote.log.len();
        w.fs.rename(from, to);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        let mut there: Vec<&str> = to.to_vec();
        assert_eq!(w.remote.id_at(&there), Some(a.clone()), "{to:?}");
        there.push("f");
        assert_eq!(w.remote.id_at(&there), Some(f.clone()), "{to:?}");
        let asked = w.remote.busy_requests_since(before);
        assert_eq!(
            asked.iter().filter(|r| *r == "move").count(),
            1,
            "{to:?}: {asked:?}"
        );
        assert!(
            !asked.iter().any(|r| r.starts_with("delete")
                || r == "make_folder"
                || r.starts_with("create")
                || r.starts_with("upload")
                || r == "copy"),
            "{to:?}: {asked:?}"
        );
        let carried = w.remote.write_epochs.last().expect("a write").1.clone();
        assert!(!carried.is_empty(), "the move carries the epochs");
        let problems = e.observe().expect("ok").problems;
        assert!(problems.is_empty(), "{problems:#?}");
    }
}

/// E36 across mounts, a file the web edits while the person moves it into
/// the share (the simulator's third seed, where the old content went up):
/// the move by id carries the etag the device saw, is refused 412, and is
/// planned again from the feed; the file ends in the share with the web's
/// edit, one copy, its id kept, the old content never uploaded.
#[test]
fn e36_a_file_moved_into_a_share_while_the_web_edits_it_keeps_the_edit() {
    let (mut w, mut e) = two_mounts(9365, "share");
    let f = w.remote.id_at(&["A", "f"]).expect("f");
    w.fs.rename(&["A", "f"], &["Team", "f"]);
    e.notify(Event::WatcherOverflow);
    w.remote.client_write(&["A", "f"], b"edited on the web");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["Team", "f"]), Some(f));
    assert_eq!(
        w.remote.read_path(&["Team", "f"]).as_deref(),
        Some(&b"edited on the web"[..])
    );
    assert!(w.remote.id_at(&["A", "f"]).is_none());
    assert!(
        !w.remote
            .log
            .iter()
            .any(|r| r.starts_with("create") || r.starts_with("upload")),
        "the old content never went up: {:?}",
        w.remote.log
    );
    assert_empty(&conflict_copies(&w));
}

/// The other half of the ruling: to or from external storage (by the
/// mount's kind) a move is a copy there and a delete here, by hash, as
/// Hearth refuses it (9.5, 409 `cross_storage`): the file is created in
/// the external mount under a new id and deleted at home; no move is sent.
#[test]
fn e36_a_file_moved_into_external_storage_is_a_copy_and_a_delete() {
    let (mut w, mut e) = two_mounts(9366, "external");
    let f = w.remote.id_at(&["A", "f"]).expect("f");
    let before = w.remote.log.len();
    w.fs.rename(&["A", "f"], &["Team", "f"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let now = w
        .remote
        .id_at(&["Team", "f"])
        .expect("in the external mount");
    assert_ne!(now, f, "a new entry there");
    assert!(w.remote.id_at(&["A", "f"]).is_none(), "deleted here");
    let asked = w.remote.busy_requests_since(before);
    assert!(!asked.iter().any(|r| r == "move"), "{asked:?}");
    assert!(asked.iter().any(|r| r.starts_with("delete")), "{asked:?}");
}

/// E42 from the simulator, by the lead's ruling: a mount is external
/// storage only by its `kind`, never because its trash or versions are
/// off. A file moved into a share without either is still one move by id,
/// keeping its id.
#[test]
fn e42_a_share_without_trash_or_versions_is_still_the_primary_store() {
    let (mut w, mut e) = setup(9367, VolumeRules::LINUX);
    w.remote.add_mount("m:2", "share", "other:1", "Club", "ada");
    w.remote.mount_mut("m:2").trash = false;
    w.remote.mount_mut("m:2").versions = false;
    w.remote.client_write(&["f"], b"a file");
    w.remote.client_write(&["Club", "t"], b"in Club");
    settle(&mut w, &mut e);
    let f = w.remote.id_at(&["f"]).expect("f");
    let before = w.remote.log.len();
    w.fs.rename(&["f"], &["Club", "f"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["Club", "f"]), Some(f));
    let asked = w.remote.busy_requests_since(before);
    assert!(asked.iter().any(|r| r == "move"), "{asked:?}");
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("create")),
        "{asked:?}"
    );
}
