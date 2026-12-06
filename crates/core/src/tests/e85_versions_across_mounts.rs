//! E85 (the simulator's seed 23185 on 284ffdc) under R55, the owner's
//! ruling of 2026-12-06 ("Hearth is source of truth"), as the owner
//! amended it the same day. A file synced as `c2` in a share that keeps no
//! versions is edited on the web (`c5`) and moved by the web into home.
//! Both mounts are Hearth's own storage: the device follows Hearth and
//! takes the new content with no copy of `c2` in the computer's trash (a
//! replace made on Hearth is someone's choice, not a loss). The siblings
//! (the folder moved instead of the file, a delete after the move, the
//! move the other way, a share leaving in between) follow Hearth too.
//! Only an outside storage (a mount of kind `external` or `remote`) keeps
//! the computer's trash: what Hearth replaced there without versions, or
//! removed there without a trash, goes to it. Content Hearth never had
//! keeps its guards: an edit the device had not sent becomes a conflict
//! copy (I2).

use super::*;
use crate::engine::Event;

/// Home and a share `Team` without versions; `Team/f.txt` synced as `c2`.
fn synced_in_team(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").versions = false;
    w.remote.client_write(&["Team", "f.txt"], b"c2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "f.txt"]).as_deref(),
        Some(&b"c2"[..])
    );
    (w, e)
}

/// The old content is nowhere on the computer: not at a name, not under
/// the engine's places, not in the computer's trash.
#[track_caller]
fn followed_hearth(w: &World, old: &[u8]) {
    let h = Hash::of(old);
    assert!(
        !w.fs.files().iter().any(|f| f.hash == h),
        "{:?}",
        w.fs.user_files()
    );
    assert_empty(&w.fs.trash);
}

/// The simulator's case: edited in the share, moved into home.
#[test]
fn e85_a_replace_made_in_a_share_without_versions_then_moved_home() {
    let (mut w, mut e) = synced_in_team(8_501);
    w.remote.client_write(&["Team", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "f.txt"], &["f5.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["f5.txt"]).as_deref(), Some(&b"c5"[..]));
    followed_hearth(&w, b"c2");
    assert_nothing_lost(&w, &[b"c5"]);
}

/// Edited in the share, moved home, then removed there.
#[test]
fn e85_a_replace_in_a_share_then_moved_home_and_trashed() {
    let (mut w, mut e) = synced_in_team(8_502);
    w.remote.client_write(&["Team", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "f.txt"], &["f5.txt"]);
    w.remote.client_delete(&["f5.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["f5.txt"]) && !w.fs.exists(&["Team", "f.txt"]));
    followed_hearth(&w, b"c2");
}

/// The other way: a file of home edited on the web and moved into the
/// share.
#[test]
fn e85_a_replace_in_home_then_moved_into_a_share_without_versions() {
    let (mut w, mut e) = setup(8_503, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").versions = false;
    w.remote.client_write(&["h.txt"], b"c2");
    settle(&mut w, &mut e);
    w.remote.client_write(&["h.txt"], b"c5");
    w.remote.client_move(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Team", "h.txt"]).as_deref(),
        Some(&b"c5"[..])
    );
    followed_hearth(&w, b"c2");
    assert_nothing_lost(&w, &[b"c5"]);
}

/// A share leaving in between: edited in the share, moved home, and the
/// share leaves before the device has heard any of it.
#[test]
fn e85_a_replace_in_a_share_then_moved_home_and_the_share_leaves() {
    let (mut w, mut e) = synced_in_team(8_504);
    w.remote.client_write(&["Team", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "f.txt"], &["f5.txt"]);
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["f5.txt"]).as_deref(), Some(&b"c5"[..]));
    followed_hearth(&w, b"c2");
    assert_nothing_lost(&w, &[b"c5"]);
}

/// The file's folder moved home instead of the file.
#[test]
fn e85_a_replace_in_a_share_then_its_folder_moved_home() {
    let (mut w, mut e) = setup(8_505, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").versions = false;
    w.remote.client_write(&["Team", "x", "f.txt"], b"c2");
    settle(&mut w, &mut e);
    w.remote.client_write(&["Team", "x", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "x"], &["x"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["x", "f.txt"]).as_deref(), Some(&b"c5"[..]));
    followed_hearth(&w, b"c2");
    assert_nothing_lost(&w, &[b"c5"]);
}

/// The folder moved home as above, and the file then removed on the web.
#[test]
fn e85_a_replace_in_a_share_then_its_folder_moved_home_and_trashed() {
    let (mut w, mut e) = setup(8_506, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").versions = false;
    w.remote.client_write(&["Team", "x", "f.txt"], b"c2");
    settle(&mut w, &mut e);
    w.remote.client_write(&["Team", "x", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "x"], &["x"]);
    w.remote.client_delete(&["x", "f.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["x", "f.txt"]));
    followed_hearth(&w, b"c2");
}

/// What stays protected: the device had edited the file (`mine`, not yet
/// sent) when the web replaced it and moved it home. The edit is content
/// Hearth never had: it is kept beside Hearth's file as a conflict copy
/// (I2), and Hearth's content takes the name.
#[test]
fn e85_an_unsent_edit_before_the_replace_and_move_is_kept_as_a_conflict_copy() {
    let (mut w, mut e) = synced_in_team(8_507);
    w.fs.write(&["Team", "f.txt"], b"mine");
    w.remote.client_write(&["Team", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "f.txt"], &["f5.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let copies = conflict_copies(&w);
    assert_eq!(
        copies.values().map(Vec::as_slice).collect::<Vec<_>>(),
        vec![&b"mine"[..]],
        "{:?}",
        w.fs.user_files()
    );
    assert_nothing_lost(&w, &[b"mine", b"c5"]);
}

/// An outside storage `Ext` (kind `external`) with `f.txt` synced as
/// `c2`; `versions` and `trash` as given.
fn synced_on_external(seed: u64, versions: bool, trash: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("ext:1", "external", "ext:1", "Ext", "ada");
    w.remote.mount_mut("ext:1").versions = versions;
    w.remote.mount_mut("ext:1").trash = trash;
    w.remote.client_write(&["Ext", "f.txt"], b"c2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Ext", "f.txt"]).as_deref(),
        Some(&b"c2"[..])
    );
    (w, e)
}

/// The computer's trash, as (original path, bytes).
fn in_the_computers_trash(w: &World) -> Vec<(String, Vec<u8>)> {
    w.fs.trash
        .iter()
        .map(|t| (t.original.display(), t.bytes.clone()))
        .collect()
}

/// An outside storage without versions: what Hearth replaced there goes
/// to the computer's trash, and the new content takes the name.
#[test]
fn an_external_mount_without_versions_keeps_a_replaced_file_in_the_computers_trash() {
    let (mut w, mut e) = synced_on_external(8_510, false, true);
    w.remote.client_write(&["Ext", "f.txt"], b"c5");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Ext", "f.txt"]).as_deref(),
        Some(&b"c5"[..])
    );
    assert_eq!(
        in_the_computers_trash(&w),
        vec![("Ext/f.txt".to_string(), b"c2".to_vec())]
    );
}

/// An outside storage without a trash: what Hearth removed there goes to
/// the computer's trash.
#[test]
fn an_external_mount_without_trash_keeps_a_removed_file_in_the_computers_trash() {
    let (mut w, mut e) = synced_on_external(8_511, true, false);
    w.remote.client_delete(&["Ext", "f.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["Ext", "f.txt"]));
    assert_eq!(
        in_the_computers_trash(&w),
        vec![("Ext/f.txt".to_string(), b"c2".to_vec())]
    );
}

/// An outside storage with versions and a trash: Hearth keeps what leaves,
/// and the device follows with no copy.
#[test]
fn an_external_mount_with_versions_and_trash_follows_hearth() {
    let (mut w, mut e) = synced_on_external(8_512, true, true);
    w.remote.client_write(&["Ext", "f.txt"], b"c5");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Ext", "f.txt"]).as_deref(),
        Some(&b"c5"[..])
    );
    assert_empty(&w.fs.trash);
}

/// An outside storage with a trash (review 16, F1): what Hearth removed
/// there is in Hearth's trash, and the device follows with no copy.
#[test]
fn an_external_mount_with_a_trash_follows_hearth_on_a_removal() {
    let (mut w, mut e) = synced_on_external(8_513, false, true);
    w.remote.client_delete(&["Ext", "f.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["Ext", "f.txt"]));
    assert_empty(&w.fs.trash);
}

/// A share from another server (kind `remote`, review 16, F1) is outside
/// storage too: without versions, what Hearth replaced there goes to the
/// computer's trash.
#[test]
fn a_remote_mount_without_versions_keeps_a_replaced_file_in_the_computers_trash() {
    let (mut w, mut e) = setup(8_514, VolumeRules::LINUX);
    w.remote.add_mount("fed:1", "remote", "fed:1", "Fed", "ada");
    w.remote.mount_mut("fed:1").versions = false;
    w.remote.mount_mut("fed:1").trash = true;
    w.remote.client_write(&["Fed", "f.txt"], b"c2");
    settle(&mut w, &mut e);
    w.remote.client_write(&["Fed", "f.txt"], b"c5");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Fed", "f.txt"]).as_deref(),
        Some(&b"c5"[..])
    );
    assert_eq!(
        in_the_computers_trash(&w),
        vec![("Fed/f.txt".to_string(), b"c2".to_vec())]
    );
}
