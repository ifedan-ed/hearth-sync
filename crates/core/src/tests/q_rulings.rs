//! The lead's rulings Q1 to Q3 of 2026-11-29 on a mount's place:
//!
//! - Q1: after a lost database (I12), a folder at a mount's place whose
//!   every item is the mount's at the same path, files by the same hash,
//!   is the mount's folder and is adopted: nothing would be uploaded. Any
//!   file that differs, or that the mount lacks, and the folder is listed
//!   `mount_place_taken`, left untouched, and nothing in it is uploaded.
//! - Q2: an unsynced `team` where a mount `Team` arrives, on a
//!   case-folding volume, is R42: `team` goes up into home, and the mount
//!   waits listed `name_clash`.
//! - Q3: a mount that left and comes back at another place (`Team (2)`)
//!   is synced at Hearth's place; the old folder stays `no_longer_shared`
//!   until the person acts, and a home `Team` waits listed `name_clash` on
//!   it.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

/// The listings, as kind and path.
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// The writes Hearth was sent after `from` in its log.
fn writes_since(w: &World, from: usize) -> Vec<String> {
    w.remote.log[from..]
        .iter()
        .filter(|l| {
            [
                "create_file",
                "replace_content",
                "make_folder",
                "move",
                "copy",
                "upload_start",
                "upload_finish",
                "delete_file",
                "delete_folder",
            ]
            .contains(&l.as_str())
        })
        .cloned()
        .collect()
}

/// A share `Team` synced on the device, holding a file and a folder with a
/// file; then the device's database is lost and a new store starts over
/// the same disk.
fn share_then_lost_database(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["Team", "d", "b.txt"], b"b by ada");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    drop(e);
    let e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    (w, e)
}

#[test]
fn q1_a_shares_folder_equal_to_the_share_is_adopted_after_a_lost_database() {
    let (mut w, mut e) = share_then_lost_database(1701);
    let log = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_empty(&writes_since(&w, log));
    assert_eq!(
        w.fs.read_file(&["Team", "d", "b.txt"]).as_deref(),
        Some(&b"b by ada"[..])
    );
    assert!(conflict_copies(&w).is_empty());
}

#[test]
fn q1_a_shares_folder_that_differs_is_listed_after_a_lost_database() {
    for (seed, what) in [(1702, "edited"), (1703, "added")] {
        let (mut w, mut e) = share_then_lost_database(seed);
        if what == "edited" {
            w.fs.write(&["Team", "d", "b.txt"], b"b edited here");
        } else {
            w.fs.write(&["Team", "mine.txt"], b"mine");
        }
        let log = w.remote.log.len();
        let before = w.fs.user_files();
        settle(&mut w, &mut e);
        assert!(
            listed(&e).contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
            "{what}: {:?}",
            listed(&e)
        );
        assert_empty(&writes_since(&w, log));
        assert_eq!(w.fs.user_files(), before, "{what}: the folder is untouched");
        assert_eq!(
            w.remote.read_path(&["Team", "d", "b.txt"]).as_deref(),
            Some(&b"b by ada"[..]),
            "{what}"
        );
    }
}

#[test]
fn q2_an_unsynced_team_where_a_mount_team_arrives_goes_up_into_home() {
    for (seed, rules) in [(1704, VolumeRules::MACOS), (1705, VolumeRules::WINDOWS)] {
        let (mut w, mut e) = setup(seed, rules);
        settle(&mut w, &mut e);
        w.fs.mkdir_all(&["team"]);
        w.fs.write(&["team", "mine.txt"], b"mine");
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        w.remote.client_write(&["Team", "a.txt"], b"a by ada");
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["team", "mine.txt"]).as_deref(),
            Some(&b"mine"[..]),
            "{rules:?}: into home"
        );
        assert!(
            w.remote.read_path(&["Team", "mine.txt"]).is_none(),
            "{rules:?}: nothing into the share"
        );
        let kinds: Vec<ProblemKind> = listed(&e).into_iter().map(|(k, _)| k).collect();
        assert!(
            kinds.contains(&ProblemKind::NameClash),
            "{rules:?}: {:?}",
            listed(&e)
        );
        assert!(!kinds.contains(&ProblemKind::MountPlaceTaken), "{rules:?}");
        assert_eq!(
            w.fs.user_files().into_iter().collect::<Vec<_>>(),
            vec![("team/mine.txt".to_owned(), b"mine".to_vec())],
            "{rules:?}"
        );
    }
}

#[test]
fn q3_a_departed_mount_back_at_another_place_is_synced_there() {
    let (mut w, mut e) = setup(1706, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    settle(&mut w, &mut e);
    // The share leaves; the person edits its folder meanwhile.
    w.remote.mount_mut("share:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(listed(&e).contains(&(ProblemKind::MountGone, "Team".into())));
    w.fs.write(&["Team", "mine.txt"], b"mine");
    // It comes back at `Team (2)`, and home has a `Team` of its own.
    {
        let m = w.remote.mount_mut("share:1");
        m.listed = true;
        m.path = "Team (2)".into();
    }
    w.remote.client_write(&["Team", "home.txt"], b"home's own");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team (2)", "a.txt"]).as_deref(),
        Some(&b"a by ada"[..]),
        "synced at Hearth's place"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "mine.txt"]).as_deref(),
        Some(&b"mine"[..]),
        "the old folder stays as it was"
    );
    assert!(w.fs.read_file(&["Team", "home.txt"]).is_none());
    assert!(w.remote.read_path(&["Team (2)", "mine.txt"]).is_none());
    assert!(w.remote.read_path(&["Team", "mine.txt"]).is_none());
    // Exactly the old folder, once, and home's `Team` waiting on it (E51:
    // the folder's items were listed `not_selected` besides).
    let mut l = listed(&e);
    l.sort();
    let mut want = vec![
        (ProblemKind::NameClash, "Team".to_owned()),
        (ProblemKind::MountGone, "Team".to_owned()),
    ];
    want.sort();
    assert_eq!(l, want);
}

/// E51 (the simulator, `rulings/q3-a-departed-share-back-at-another-place-
/// syncs-there` on sim-fix 4ee8fb3): the departed share's folder, its
/// nodes passed to home when the share came back at `Team (2)`, had its
/// items listed `not_selected` besides its own `no_longer_shared`. Nobody
/// switched syncing off there; R6 lists the folder once. The simulator's
/// order: the person's file is read before home's `Team` and the return.
#[test]
fn e51_a_departed_folders_items_are_not_listed_not_selected() {
    let (mut w, mut e) = setup(1707, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    settle(&mut w, &mut e);
    w.remote.mount_mut("share:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "mine.txt"], b"mine");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.remote.client_write(&["Team", "home.txt"], b"home's own");
    {
        let m = w.remote.mount_mut("share:1");
        m.listed = true;
        m.path = "Team (2)".into();
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let mut l = listed(&e);
    l.sort();
    let mut want = vec![
        (ProblemKind::NameClash, "Team".to_owned()),
        (ProblemKind::MountGone, "Team".to_owned()),
    ];
    want.sort();
    assert_eq!(l, want);
    assert_eq!(
        w.fs.read_file(&["Team (2)", "a.txt"]).as_deref(),
        Some(&b"a by ada"[..])
    );
}
