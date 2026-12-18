//! E102: a write in the journal for an item in a share's folder, and the
//! person then replaces the share's folder with a folder of their own.
//!
//! A folder of the person's own at a mount's place is theirs: listed
//! `mount_place_taken`, nothing of it sent into the share (E70, the
//! rulings on E49 and E62). The read of the folder above knows that. A
//! step that runs before any such read did not: its looks said the file
//! was the pictured one at its path, and the journalled move, or the
//! upload, went out. A file in the person's own folder was sent into the
//! share (I3).

use super::*;
use crate::engine::Event;
use crate::store::Store;
use crate::tree::{OpKind, ProblemKind};

/// A synced home file, a share `Team` with a file and an empty folder.
fn scene(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], b"a file of home");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Steps until an operation of `kind` is in the journal, not yet sent.
fn until_journalled(w: &mut World, e: &mut Engine<MemStore>, kind: OpKind) {
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == kind)
    {
        steps += 1;
        assert!(steps < BOUND, "never planned: {kind:?}");
        if step_or_wake(w, e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// The person removes the share's folder and makes their own at its
/// place, with `file` (taken out first) put into it.
fn the_shares_folder_replaced_keeping(w: &mut World, file: &str) {
    w.fs.rename(&["Team", file], &[file]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.rename(&[file], &["Team", file]);
}

/// Runs to rest. A failed read of the root's marker stops sync for the
/// root; the person starts it again.
fn rest(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..8 {
        match crate::testkit::run_to_idle(e, w, BOUND).expect("no store failure") {
            crate::testkit::Settled::Idle { .. } => return,
            crate::testkit::Settled::Paused(crate::engine::PauseReason::RootUnavailable) => {
                e.resume();
            }
            other => panic!("did not settle: {other:?}"),
        }
    }
    panic!("stopped for the root again and again");
}

/// The engine goes on with no word from the watcher, then with it.
fn go_on(w: &mut World, e: &mut Engine<MemStore>) {
    rest(w, e);
    w.clock.advance(3_600_000_000_000);
    rest(w, e);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    rest(w, e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    rest(w, e);
}

#[test]
fn e102_a_journalled_move_into_a_share_is_not_sent_from_the_persons_own_folder_at_its_place() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = scene(102_001, rules);
        w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
        e.notify(Event::WatcherOverflow);
        until_journalled(&mut w, &mut e, OpKind::MoveRemote);
        let from = w.remote.log.len();
        the_shares_folder_replaced_keeping(&mut w, "h.txt");
        go_on(&mut w, &mut e);
        let asked = &w.remote.log[from..];
        assert!(
            !asked.iter().any(|r| r.starts_with("move")
                || r.starts_with("delete")
                || r.starts_with("create")),
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            w.remote.read_path(&["h.txt"]).as_deref(),
            Some(&b"a file of home"[..]),
            "{rules:?}: Hearth keeps the file in home"
        );
        assert!(
            w.remote.read_path(&["Team", "h.txt"]).is_none(),
            "{rules:?}: nothing of the person's folder is in the share"
        );
        assert_eq!(
            w.fs.read_file(&["Team", "h.txt"]).as_deref(),
            Some(&b"a file of home"[..]),
            "{rules:?}: the device keeps the file where the person put it"
        );
        let listed: Vec<_> = e
            .observe()
            .expect("observable")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect();
        assert!(
            listed.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
            "{rules:?}: {listed:?}"
        );
        assert_nothing_lost(&w, &[b"a file of home", b"the share's file"]);
    }
}

#[test]
fn e102_a_journalled_upload_into_a_share_is_not_sent_from_the_persons_own_folder_at_its_place() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = scene(102_002, rules);
        w.fs.write(&["Team", "new.txt"], b"made in the share");
        e.notify(Event::WatcherOverflow);
        until_journalled(&mut w, &mut e, OpKind::UploadNew);
        let from = w.remote.log.len();
        the_shares_folder_replaced_keeping(&mut w, "new.txt");
        go_on(&mut w, &mut e);
        let asked = &w.remote.log[from..];
        assert!(
            w.remote.read_path(&["Team", "new.txt"]).is_none(),
            "{rules:?}: nothing of the person's folder is in the share: {asked:?}"
        );
        assert!(
            !asked
                .iter()
                .any(|r| r.starts_with("move") || r.starts_with("delete")),
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            w.fs.read_file(&["Team", "new.txt"]).as_deref(),
            Some(&b"made in the share"[..]),
            "{rules:?}: the device keeps the file"
        );
        assert_nothing_lost(&w, &[b"made in the share", b"the share's file"]);
    }
}

/// The second reading of E100, note 8 (its probe B): no cut and no
/// folder put in the share's place. The move into `Team` is in the
/// journal; the person carries the file on into a folder held out of
/// sync (their own folder at another share's place) and removes the
/// share's folder. The journalled move went out all the same: the file
/// landed in the share on Hearth while the device had it only in the
/// held folder.
#[test]
fn e102_a_journalled_move_is_not_sent_after_the_file_was_carried_on_and_the_shares_folder_removed()
{
    let (mut w, mut e) = scene(102_003, VolumeRules::LINUX);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "bob");
    w.remote
        .client_write(&["Club", "club.txt"], b"the club's file");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    // `Club`'s folder replaced by a folder of the person's own: held.
    w.fs.remove(&["Club", "club.txt"]);
    w.fs.remove(&["Club"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["Club"]);
    w.fs.write(&["Club", "mine.txt"], b"the person's own");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    until_journalled(&mut w, &mut e, OpKind::MoveRemote);
    let from = w.remote.log.len();
    w.fs.rename(&["Team", "h.txt"], &["Club", "h.txt"]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    // The watcher tells of all of it before the move's next try.
    e.notify(Event::WatcherOverflow);
    go_on(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("move") || r.starts_with("delete") || r.starts_with("create")),
        "{asked:?}"
    );
    assert!(
        w.remote.read_path(&["Team", "h.txt"]).is_none(),
        "the file is not in the share"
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

/// The review of E102: the look at the share's folder fails once (the
/// disk does not answer), with the folder replaced and no word from the
/// watcher. A look that failed says nothing about whose folder it is,
/// and nothing may be sent on it: the move, and the upload, were sent.
/// Each of the first calls of the disk after the replacement fails in
/// its own run, so the guard's own look is among them whatever comes
/// before it.
#[test]
fn e102_a_failed_look_at_the_shares_folder_sends_nothing() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        for upload in [false, true] {
            for birth_times in [true, false] {
                for nth in 0..8 {
                    let (mut w, mut e) = scene(102_004, rules);
                    w.fs.birth_times = birth_times;
                    let file = if upload {
                        w.fs.write(&["Team", "new.txt"], b"made in the share");
                        e.notify(Event::WatcherOverflow);
                        until_journalled(&mut w, &mut e, OpKind::UploadNew);
                        "new.txt"
                    } else {
                        w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
                        e.notify(Event::WatcherOverflow);
                        until_journalled(&mut w, &mut e, OpKind::MoveRemote);
                        "h.txt"
                    };
                    let from = w.remote.log.len();
                    the_shares_folder_replaced_keeping(&mut w, file);
                    w.fs.fail_at =
                        Some((w.fs.calls.len() + nth, crate::fs::FsError::Io("cut".into())));
                    go_on(&mut w, &mut e);
                    w.fs.fail_at = None;
                    go_on(&mut w, &mut e);
                    let asked = &w.remote.log[from..];
                    let what = format!(
                        "{rules:?}, an upload {upload}, birth times {birth_times}, the disk's call {nth} failing"
                    );
                    assert!(
                        w.remote.read_path(&["Team", file]).is_none(),
                        "{what}: nothing of the person's folder is in the share: {asked:?}"
                    );
                    assert!(
                        !asked
                            .iter()
                            .any(|r| r.starts_with("move") || r.starts_with("delete")),
                        "{what}: {asked:?}"
                    );
                    assert!(
                        w.fs.exists(&["Team", file]),
                        "{what}: the device keeps the file"
                    );
                }
            }
        }
    }
}
