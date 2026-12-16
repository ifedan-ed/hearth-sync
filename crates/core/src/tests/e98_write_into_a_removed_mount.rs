//! E98 (the simulator's seed 144215): a write journalled for a share is
//! not sent once the person has removed the share's folder.
//!
//! The ruling of 2026-12-02: a mount whose folder the person removes
//! from the device stops syncing there, listed, and nothing of it is
//! removed on Hearth. The planner plans nothing for such a mount. But a
//! delete planned while the folder still stood (the person had replaced
//! a file in it with a folder) stayed in the journal and went out after
//! the folder was removed: the file left a share that keeps neither
//! trash nor versions.

use super::*;
use crate::engine::Event;
use crate::store::Store;
use crate::tree::{OpKind, ProblemKind};

#[test]
fn e98_a_delete_journalled_before_the_shares_folder_was_removed_is_not_sent() {
    let (mut w, mut e) = setup(144_215, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "team", "ada");
    w.remote
        .client_write(&["team", "f6.txt"], b"the share's file");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // The person puts a folder in the file's place; the file's delete is
    // journalled, and not yet sent.
    w.fs.remove(&["team", "f6.txt"]);
    w.fs.mkdir_all(&["team", "f6.txt"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == OpKind::DeleteRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the delete was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    // Then they remove the share's folder.
    w.fs.remove(&["team", "f6.txt"]);
    w.fs.remove(&["team"]);
    let from = w.remote.log.len();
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
            .any(|r| r.starts_with("delete") || r.starts_with("move") || r == "make_folder"),
        "{asked:?}"
    );
    assert_eq!(
        w.remote.read_path(&["team", "f6.txt"]).as_deref(),
        Some(&b"the share's file"[..]),
        "the share keeps its file"
    );
    let listed: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert_eq!(
        listed,
        vec![(ProblemKind::MountRootMissing, "team".to_owned())],
        "{asked:?}"
    );
}

/// The review's finding 1: a file of home moved by the person into the
/// share, its move on Hearth journalled, and then the share's folder
/// removed. The move's item is home's, not the share's; the place it
/// goes to is in the share. Nothing is sent into the share, the device
/// comes to rest (the same move was planned again without end, on main
/// too), Hearth keeps the file where it was, and the share's folder
/// alone is listed.
#[test]
fn e98_a_move_into_a_share_whose_folder_was_then_removed_is_not_sent_and_settles() {
    let (mut w, mut e) = setup(144_216, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "team", "ada");
    w.remote
        .client_write(&["team", "f6.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], b"a file of home");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["h.txt"], &["team", "h.txt"]);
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
    w.fs.remove(&["team", "h.txt"]);
    w.fs.remove(&["team", "f6.txt"]);
    w.fs.remove(&["team"]);
    let from = w.remote.log.len();
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    assert!(
        !asked.iter().any(|r| {
            r.starts_with("delete") || r.starts_with("move") || r.starts_with("create")
        }),
        "{asked:?}"
    );
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "Hearth keeps the file where it was"
    );
    assert_eq!(
        w.remote.read_path(&["team", "f6.txt"]).as_deref(),
        Some(&b"the share's file"[..])
    );
    let listed: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert_eq!(
        listed,
        vec![(ProblemKind::MountRootMissing, "team".to_owned())],
        "{asked:?}"
    );
}
