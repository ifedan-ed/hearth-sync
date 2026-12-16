//! E100: a file of home moved into the person's own folder that stands
//! where a share's folder was, after they removed the share's folder.
//!
//! The person removes a share's folder from the device (the share stops
//! syncing there, listed `mount_root_missing`: the ruling of 2026-12-02),
//! makes a folder of their own at the same place (theirs, E70, listed
//! `mount_place_taken`, left untouched and sending nothing: the rulings
//! on E49 and E62) and moves a synced file of home into it. The folder
//! is held out of sync, and a synced file moved into a held folder waits
//! with it: Hearth's entry stays where it is, nothing is uploaded and
//! nothing deleted (the held-folder ruling A, point 1). The device
//! deleted the file on Hearth instead.

use super::*;
use crate::engine::Event;
use crate::store::Store;
use crate::tree::{OpKind, ProblemKind};

#[test]
fn e100_a_home_file_moved_into_the_persons_folder_at_a_removed_shares_place_stays_on_hearth() {
    let (mut w, mut e) = setup(100_001, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], b"a file of home");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // The share's folder is removed from the device.
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    // A folder of the person's own at its place, and the home file
    // moved into it.
    w.fs.mkdir_all(&["Team"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    let listed: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("move") || r.starts_with("create")),
        "{asked:?}\nlisted {listed:?}"
    );
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "Hearth keeps the file in home: {listed:?}"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "the device keeps it where the person put it"
    );
    assert!(
        listed.iter().all(|(k, _)| matches!(
            k,
            ProblemKind::MountPlaceTaken | ProblemKind::MountRootMissing
        )),
        "only the folder's own listings: {listed:?}"
    );
    assert!(
        listed
            .iter()
            .any(|(k, _)| *k == ProblemKind::MountPlaceTaken),
        "the person's folder is listed: {listed:?}"
    );
}

/// The order the reader of E98 found (their P4): the file is first moved
/// into the share while its folder still stands, and that move on Hearth
/// is journalled; then the person takes the file out again, removes the
/// share's folder, makes their own folder at its place and puts the file
/// back at the same path. The same end is asked: nothing deleted, moved
/// or made on Hearth, the file kept in home there and in the person's
/// folder here.
#[test]
fn e100_the_same_when_a_move_into_the_share_was_journalled_first() {
    let (mut w, mut e) = setup(100_002, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], b"a file of home");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == OpKind::MoveRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the move was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let from = w.remote.log.len();
    w.fs.rename(&["Team", "h.txt"], &["h.txt"]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    let listed: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("move") || r.starts_with("create")),
        "{asked:?}\nlisted {listed:?}"
    );
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "Hearth keeps the file in home: {listed:?}"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "the device keeps the file where the person put it"
    );
    // The read that found another folder at the share's place could not
    // know where the file had gone: Hearth's entry is brought down again
    // at its place in home (the safe side, as after a lost database).
    assert_eq!(
        w.fs.read_file(&["h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "Hearth's file is on the device at its place again"
    );
    assert!(
        listed.iter().all(|(k, _)| matches!(
            k,
            ProblemKind::MountPlaceTaken | ProblemKind::MountRootMissing
        )),
        "only the folder's own listings: {listed:?}"
    );
    assert_nothing_lost(&w, &[b"a file of home", b"the share's file"]);
}

/// The same order, and then the share leaves and comes back before any
/// read of the disk (the review of E100, finding 1; its P9). The mount
/// come back drops the pictures below its removed folder by another
/// path than the read's (`forget_removed_folder_of_returned_mount`),
/// and the home file among them kept its base there: it read as deleted
/// by the person, and the delete went to Hearth while the device held
/// the file only in the person's own folder.
#[test]
fn e100_the_same_when_the_share_leaves_and_returns_before_any_read() {
    let (mut w, mut e) = setup(100_003, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], b"a file of home");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == OpKind::MoveRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the move was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let from = w.remote.log.len();
    w.fs.rename(&["Team", "h.txt"], &["h.txt"]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    // No word from the watcher: the share leaves, and comes back.
    let at = w
        .remote
        .mounts
        .iter()
        .position(|m| m.id == "team:1")
        .expect("the share");
    let share = w.remote.mounts.remove(at);
    e.notify(Event::RemoteHint);
    // Only until the engine has learned that the share left.
    let mut steps = 0;
    while !w.remote.log[from..].iter().any(|r| r == "mounts") {
        steps += 1;
        assert!(steps < BOUND, "the mounts were never asked for");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    w.remote.mounts.push(share);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    let listed: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("move") || r.starts_with("create")),
        "{asked:?}\nlisted {listed:?}"
    );
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "Hearth keeps the file in home: {listed:?}"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "the device keeps the file where the person put it"
    );
    assert_nothing_lost(&w, &[b"a file of home", b"the share's file"]);
}

/// The third place that drops a mount's pictures (the second reading of
/// E100, finding 7; its probe A): the share leaves, and before one read
/// the person carries the file out of its folder into another folder
/// held out of sync (their own folder at another share's place) and
/// removes the left share's folder. The left mount's pictures went, the
/// home file's among them with its base kept, and it read as deleted by
/// the person: the delete went to Hearth while the device held the file
/// only in the held folder.
#[test]
fn e100_the_same_when_a_share_that_left_has_its_folder_removed() {
    let (mut w, mut e) = setup(100_004, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "bob");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote
        .client_write(&["Club", "club.txt"], b"the club's file");
    w.remote.client_write(&["h.txt"], b"a file of home");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // `Club`'s folder replaced by a folder of the person's own: held.
    w.fs.remove(&["Club", "club.txt"]);
    w.fs.remove(&["Club"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["Club"]);
    w.fs.write(&["Club", "mine.txt"], b"the person's own");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    // The file moved into `Team`, the move in the journal.
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == OpKind::MoveRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the move was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let from = w.remote.log.len();
    // `Team` leaves.
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    // The file carried into the held folder, the left share's folder
    // removed, and then one read.
    w.fs.rename(&["Team", "h.txt"], &["Club", "h.txt"]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("move") || r.starts_with("create")),
        "{asked:?}"
    );
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "Hearth keeps the file in home"
    );
    assert_eq!(
        w.fs.read_file(&["Club", "h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "the device keeps the file where the person put it"
    );
}
