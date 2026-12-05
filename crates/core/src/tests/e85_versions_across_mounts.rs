//! E85 (the simulator's seed 23185 on 284ffdc; world and model agree, a
//! loss, I1): which mount's versions keep the content a replace or a
//! removal takes from the device when the file moved between mounts. A
//! file synced in a share that keeps no versions is edited on the web
//! (the share keeps no version of the old content) and moved by the web
//! into home, which keeps versions. The device follows the move and
//! downloads the new content over the old: home's versions do not hold
//! the old content, so it must go to the computer's trash (I1, R52).
//! The rule kept: Hearth keeps what the device's copy held only where the
//! mount the file is in now AND the mount its synced content was in both
//! keep versions.

use super::*;
use crate::engine::Event;

/// Home and a share `Team`; `Team/f.txt` synced as `c2`. `versions` says
/// whether the share keeps versions.
fn synced_in_team(seed: u64, versions: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").versions = versions;
    w.remote.client_write(&["Team", "f.txt"], b"c2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "f.txt"]).as_deref(),
        Some(&b"c2"[..])
    );
    (w, e)
}

/// The simulator's case: edited in the share, moved into home.
#[test]
fn e85_a_replace_made_in_a_share_without_versions_then_moved_home() {
    let (mut w, mut e) = synced_in_team(8_501, false);
    w.remote.client_write(&["Team", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "f.txt"], &["f5.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["f5.txt"]).as_deref(), Some(&b"c5"[..]));
    assert_nothing_lost(&w, &[b"c2", b"c5"]);
}

/// A sibling: edited in the share, moved into home, then removed there
/// (to Hearth's trash, in a mount with versions): the trash holds `c5`,
/// and `c2` nowhere on Hearth.
#[test]
fn e85_a_replace_in_a_share_then_moved_home_and_trashed() {
    let (mut w, mut e) = synced_in_team(8_502, false);
    w.remote.client_write(&["Team", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "f.txt"], &["f5.txt"]);
    w.remote.client_delete(&["f5.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"c2", b"c5"]);
}

/// The other way: a file of home (versions) edited on the web and moved
/// into a share that keeps none; the device's old content is a version in
/// home, so nothing is lost either way, and the copy that goes is safe.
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
    assert_nothing_lost(&w, &[b"c2", b"c5"]);
}

/// A share leaving in between: edited in the share, moved home, and the
/// share leaves before the device has heard any of it.
#[test]
fn e85_a_replace_in_a_share_then_moved_home_and_the_share_leaves() {
    let (mut w, mut e) = synced_in_team(8_504, false);
    w.remote.client_write(&["Team", "f.txt"], b"c5");
    w.remote.client_move(&["Team", "f.txt"], &["f5.txt"]);
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"c2", b"c5"]);
}

/// A sibling: the file is edited in a folder of the share, and the web
/// moves the folder (not the file) into home. The file's own place in its
/// folder does not change; its folder's mount does.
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
    assert_eq!(w.fs.read_file(&["x", "f.txt"]).as_deref(), Some(&b"c5"[..]));
    assert_nothing_lost(&w, &[b"c2", b"c5"]);
}

/// A sibling: the folder moved home as above, and the file then removed
/// on the web (to home's trash, which keeps versions of `c5` only).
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
    assert_nothing_lost(&w, &[b"c2", b"c5"]);
}
