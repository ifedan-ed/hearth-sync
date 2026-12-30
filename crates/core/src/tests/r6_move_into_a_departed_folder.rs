//! The ruling of 2026-12-16 on R6: a synced item the person moves into
//! the folder of a mount that left is held there, never deleted on
//! Hearth.
//!
//! A departed mount's folder is shut out of sync (R6). A move into it
//! was read as the item leaving sync, and its entry was deleted on
//! Hearth, and so on every other device. The folder now holds the move:
//! Hearth's entry stays and is not brought down again, nothing is sent,
//! and the folder's one listing (`no_longer_shared`) covers the item.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

const HOME: &[u8] = b"a file of home";

/// A synced home file, and the share `Team` with a file, which then
/// leaves: its folder stays, listed.
fn after_the_share_left(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], HOME);
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::MountGone, "Team".into())]);
    (w, e)
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// The watcher tells, the engine rests; an hour passes and it rests
/// again.
fn go_on(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..2 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(w, e);
        w.clock.advance(3_600_000_000_000);
    }
    e.notify(Event::WatcherOverflow);
    settle(w, e);
}

/// The requests since `from` that remove, move or make something.
fn changes_sent(w: &World, from: usize) -> Vec<&String> {
    w.remote.log[from..]
        .iter()
        .filter(|r| {
            r.starts_with("delete")
                || r.starts_with("move")
                || r.starts_with("create")
                || r.starts_with("make")
                || r.starts_with("replace")
        })
        .collect()
}

#[test]
fn r6_a_home_file_moved_into_a_departed_shares_folder_is_held_not_deleted() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = after_the_share_left(6_001, rules);
        let from = w.remote.log.len();
        w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
        go_on(&mut w, &mut e);
        assert!(
            changes_sent(&w, from).is_empty(),
            "{rules:?}: {:?}",
            changes_sent(&w, from)
        );
        assert_eq!(
            w.remote.read_path(&["h.txt"]).as_deref(),
            Some(HOME),
            "{rules:?}: Hearth keeps the file in home"
        );
        assert_eq!(w.fs.read_file(&["Team", "h.txt"]).as_deref(), Some(HOME));
        assert!(
            !w.fs.exists(&["h.txt"]),
            "{rules:?}: Hearth's entry is not brought down again"
        );
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::MountGone, "Team".into())],
            "{rules:?}: the folder's one listing covers it"
        );
        // An edit of it there is not sent either.
        w.fs.write(&["Team", "h.txt"], b"edited in the departed folder");
        go_on(&mut w, &mut e);
        assert!(changes_sent(&w, from).is_empty(), "{rules:?}");
        assert_eq!(w.remote.read_path(&["h.txt"]).as_deref(), Some(HOME));
    }
}

/// Moved out again to a synced place, it is the same item: a move on
/// Hearth, nothing deleted and nothing made.
#[test]
fn r6_moved_out_again_it_is_the_same_item_moved_on_hearth() {
    let (mut w, mut e) = after_the_share_left(6_002, VolumeRules::LINUX);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    go_on(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename(&["Team", "h.txt"], &["back.txt"]);
    go_on(&mut w, &mut e);
    let sent = changes_sent(&w, from);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].starts_with("move"), "{sent:?}");
    assert_eq!(w.remote.read_path(&["back.txt"]).as_deref(), Some(HOME));
    assert!(w.remote.read_path(&["h.txt"]).is_none());
    assert_eq!(listed(&e), vec![(ProblemKind::MountGone, "Team".into())]);
}

/// Deleted inside the departed folder, Hearth's entry is not deleted: it
/// comes down again at its old place.
#[test]
fn r6_deleted_in_the_departed_folder_hearths_entry_comes_down_again() {
    let (mut w, mut e) = after_the_share_left(6_003, VolumeRules::LINUX);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    go_on(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.remove(&["Team", "h.txt"]);
    go_on(&mut w, &mut e);
    assert!(
        changes_sent(&w, from).is_empty(),
        "{:?}",
        changes_sent(&w, from)
    );
    assert_eq!(w.remote.read_path(&["h.txt"]).as_deref(), Some(HOME));
    assert_eq!(
        w.fs.read_file(&["h.txt"]).as_deref(),
        Some(HOME),
        "Hearth's entry is on the device at its place again"
    );
}

/// The same mount returns: the folder is set aside with what the person
/// moved into it (E144), and Hearth's entry comes down again at its place.
#[test]
fn r6_the_mount_returns_and_hearths_entry_comes_down_again() {
    let (mut w, mut e) = after_the_share_left(6_004, VolumeRules::LINUX);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    go_on(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote.mount_mut("team:1").listed = true;
    go_on(&mut w, &mut e);
    let sent = changes_sent(&w, from);
    assert!(sent.is_empty(), "{sent:?}\n{:?}", listed(&e));
    assert_eq!(w.remote.read_path(&["h.txt"]).as_deref(), Some(HOME));
    assert_eq!(w.fs.read_file(&["h.txt"]).as_deref(), Some(HOME));
    let l = listed(&e);
    assert!(
        matches!(l.as_slice(), [(ProblemKind::Recovered, _)]),
        "{l:?}"
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[HOME, b"the share's file"]);
}

/// The move was in the journal, not yet sent, when the share left (the
/// review of E100, P3).
#[test]
fn r6_a_move_into_the_share_journalled_before_it_left_is_held_too() {
    use crate::store::Store;
    let (mut w, mut e) = setup(6_005, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], HOME);
    settle(&mut w, &mut e);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::MoveRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the move was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let from = w.remote.log.len();
    w.remote.mount_mut("team:1").listed = false;
    go_on(&mut w, &mut e);
    assert!(
        changes_sent(&w, from).is_empty(),
        "{:?}",
        changes_sent(&w, from)
    );
    assert_eq!(w.remote.read_path(&["h.txt"]).as_deref(), Some(HOME));
    assert_eq!(w.fs.read_file(&["Team", "h.txt"]).as_deref(), Some(HOME));
    assert!(!w.fs.exists(&["h.txt"]));
    assert_eq!(listed(&e), vec![(ProblemKind::MountGone, "Team".into())]);
}

/// "Keep in my files" makes the folder an ordinary one: it goes up, and
/// the held item's move is sent with it, as a move.
#[test]
fn r6_keep_in_my_files_sends_the_held_move() {
    let (mut w, mut e) = after_the_share_left(6_006, VolumeRules::LINUX);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    go_on(&mut w, &mut e);
    let from = w.remote.log.len();
    e.keep_in_my_files(&crate::ids::MountId("team:1".into()))
        .expect("kept");
    go_on(&mut w, &mut e);
    let sent = changes_sent(&w, from);
    assert!(
        sent.iter().any(|r| r.starts_with("move")) && !sent.iter().any(|r| r.starts_with("delete")),
        "{sent:?}"
    );
    assert_eq!(
        w.remote.read_path(&["Team", "h.txt"]).as_deref(),
        Some(HOME),
        "{sent:?}\n{:?}",
        listed(&e)
    );
    assert!(w.remote.read_path(&["h.txt"]).is_none());
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
}

/// A folder of the departed share that does not stand below the share's
/// folder: Hearth moved the home folder `b` into the share, and the share
/// left before the device followed, so `b` stands in home still. A synced
/// file the person moves into it is not deleted on Hearth either, and
/// nothing is left unsynced without a listing.
#[test]
fn r6_a_move_into_a_departed_shares_folder_standing_outside_it_is_not_a_delete() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let (mut w, mut e) = setup(6_007, rules);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote
            .client_write(&["Team", "theirs.txt"], b"the share's file");
        w.remote.client_write(&["b", "in-b.txt"], b"in b");
        w.remote.client_write(&["h.txt"], HOME);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        // Hearth moves `b` into the share, the share leaves, and the
        // person moves the file into `b` where it still stands.
        w.remote.client_move(&["b"], &["Team", "b"]);
        w.remote.mount_mut("team:1").listed = false;
        let from = w.remote.log.len();
        w.fs.rename(&["h.txt"], &["b", "h.txt"]);
        go_on(&mut w, &mut e);
        let asked = &w.remote.log[from..];
        assert!(
            !asked.iter().any(|r| r.starts_with("delete")),
            "{rules:?}: {asked:?}\n{:?}",
            listed(&e)
        );
        assert!(
            w.remote.files().values().any(|b| b == HOME),
            "{rules:?}: Hearth keeps the file: {:?}",
            w.remote.files().keys().collect::<Vec<_>>()
        );
        assert_eq!(w.fs.read_file(&["b", "h.txt"]).as_deref(), Some(HOME));
        let obs = e.observe().expect("observable");
        let v = guarantees::i10_problems_listed(&obs);
        assert!(v.is_empty(), "{rules:?}: I10: {v:#?}");
        // The folder is not the share's to shut out where it stands: it
        // goes up as a folder of home, and the file's move with it.
        assert_eq!(
            w.remote.read_path(&["b", "h.txt"]).as_deref(),
            Some(HOME),
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::MountGone, "Team".into())],
            "{rules:?}"
        );
        assert_nothing_lost(&w, &[HOME, b"in b", b"the share's file"]);
    }
}
