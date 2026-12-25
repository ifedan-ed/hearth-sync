//! E124 (the soak of 2026-12-25, seed 1798183383): the person moves a
//! folder out of another, removes that other one, and gives the first its
//! name. On Hearth the name is free only when the old folder is gone, and
//! the old folder goes only when the first has left it: each waited for the
//! other, both were listed, and the first then got a conflict copy's name.

use super::delta_review::restart;
use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::{Clock as _, FirstReady};
use crate::names::LocalPath;
use crate::testkit::Fault;

const SECOND: i64 = 1_000_000_000;

/// `top/p/sub/in/f.txt` and `top/p/old.txt`, synced.
fn world(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .client_write(&["top", "p", "sub", "in", "f.txt"], b"f");
    w.remote.client_write(&["top", "p", "old.txt"], b"old");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The person's three acts.
fn takes_the_name(w: &mut World, e: &mut Engine<MemStore>) {
    w.fs.rename(&["top", "p", "sub"], &["top", "x"]);
    w.fs.remove(&["top", "p"]);
    w.fs.rename(&["top", "x"], &["top", "p"]);
    e.notify(Event::WatcherOverflow);
}

fn names(w: &World) -> Vec<String> {
    w.remote.files().into_keys().collect()
}

#[test]
fn e124_the_folder_keeps_the_name_the_person_gave_it() {
    let (mut w, mut e) = world(12_400);
    let sub = w.remote.id_at(&["top", "p", "sub"]);
    takes_the_name(&mut w, &mut e);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(names(&w), ["top/p/in/f.txt"]);
    // Moved, not sent again.
    assert_eq!(w.remote.id_at(&["top", "p"]), sub);
    assert!(w.remote.id_at(&["top", "p", "sub"]).is_none());
}

/// The same for a file that takes its folder's name.
#[test]
fn e124_a_file_takes_the_name_of_its_removed_folder() {
    let (mut w, mut e) = world(12_401);
    w.fs.rename(&["top", "p", "old.txt"], &["top", "x"]);
    w.fs.remove(&["top", "p"]);
    w.fs.rename(&["top", "x"], &["top", "p"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(names(&w), ["top/p"]);
}

/// Another folder takes the removed one's name, and the one that was in it
/// takes that other's: a circle of three.
#[test]
fn e124_a_circle_through_a_third_folder() {
    let (mut w, mut e) = world(12_402);
    w.remote.client_write(&["top", "a", "g.txt"], b"g");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["top", "p", "sub"], &["top", "x"]);
    w.fs.remove(&["top", "p"]);
    w.fs.rename(&["top", "a"], &["top", "p"]);
    w.fs.rename(&["top", "x"], &["top", "a"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(names(&w), ["top/a/in/f.txt", "top/p/g.txt"]);
}

/// Somebody else puts a file into the old folder, at every point of the
/// way: that file stays, and nothing is lost.
#[test]
fn e124_the_old_folder_is_kept_by_somebody_else() {
    for steps in 0..60 {
        let (mut w, mut e) = world(12_403);
        takes_the_name(&mut w, &mut e);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        // Into the old folder while Hearth has it; later the name is the
        // other folder's, and the file goes there.
        w.remote.client_write(&["top", "p", "new.txt"], b"new");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"f", b"new"]);
        let all = names(&w);
        assert!(
            all.iter().any(|n| n.ends_with("in/f.txt"))
                && all.iter().any(|n| n.ends_with("new.txt")),
            "{steps} steps: {all:?}"
        );
    }
}

/// The engine stops and starts again at every point of the way.
#[test]
fn e124_over_a_restart() {
    for steps in 0..60 {
        let (mut w, mut e) = world(12_404);
        takes_the_name(&mut w, &mut e);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        let mut e = restart(e);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["top"])));
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(names(&w), ["top/p/in/f.txt"], "{steps} steps");
    }
}

/// Steps with the program's own choice of what runs next (the lowest
/// operation first), waiting for timers as it does.
fn run_as_the_program(w: &mut World, e: &mut Engine<MemStore>, steps: usize) {
    for _ in 0..steps {
        let out = {
            let mut first = FirstReady;
            let mut env = w.env();
            env.scheduler = &mut first;
            e.step(&mut env).expect("no store failure")
        };
        if let StepOutcome::Idle { wake_at } = out {
            e.wait_remote(&mut w.env(), 0).expect("no store failure");
            match wake_at {
                Some(t) if t - w.clock.now_ns() < 600 * SECOND => {
                    if t > w.clock.now_ns() {
                        w.clock.set(t);
                    }
                }
                _ => return,
            }
        }
    }
    panic!("still at work after {steps} steps: {:?}", w.remote.files());
}

/// The folder that was between the two goes into the one that takes the
/// name: on Hearth its new folder is still inside it when it steps out.
#[test]
fn e124_into_the_folder_that_was_inside_it() {
    for as_the_program in [true, false] {
        let (mut w, mut e) = setup(12_405, VolumeRules::LINUX);
        w.remote
            .client_write(&["top", "x", "a", "q", "f.txt"], b"f");
        settle(&mut w, &mut e);
        w.fs.rename(&["top", "x", "a", "q"], &["top", "q"]);
        w.fs.rename(&["top", "x", "a"], &["top", "q", "a"]);
        w.fs.remove(&["top", "x"]);
        w.fs.rename(&["top", "q"], &["top", "x"]);
        e.notify(Event::WatcherOverflow);
        if as_the_program {
            run_as_the_program(&mut w, &mut e, 2_000);
        }
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(names(&w), ["top/x/f.txt"]);
        let folders = w.fs.user_folders();
        assert!(folders.contains("top/x/a"), "{folders:?}");
        assert!(!folders.iter().any(|f| f.contains('(')), "{folders:?}");
        assert_eq!(w.remote.folders(), folders);
    }
}

/// It goes into a folder that is new too, where another took the removed
/// one's name.
#[test]
fn e124_into_a_new_folder_of_a_freed_name() {
    for as_the_program in [true, false] {
        let (mut w, mut e) = world(12_406);
        w.remote.client_write(&["top", "t", "g.txt"], b"g");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.fs.rename(&["top", "p", "sub"], &["top", "z"]);
        w.fs.remove(&["top", "p"]);
        w.fs.rename(&["top", "t"], &["top", "p"]);
        w.fs.mkdir_all(&["top", "t"]);
        w.fs.rename(&["top", "z"], &["top", "t", "sub"]);
        e.notify(Event::WatcherOverflow);
        if as_the_program {
            run_as_the_program(&mut w, &mut e, 2_000);
        }
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(names(&w), ["top/p/g.txt", "top/t/sub/in/f.txt"]);
    }
}

/// The removed folder is locked on Hearth for a while: once the lock is
/// over, all ends as the person left it.
#[test]
fn e124_the_removed_folder_is_locked() {
    for hours in [0, 9] {
        let (mut w, mut e) = world(12_407);
        w.remote.lock(&["top", "p"]);
        takes_the_name(&mut w, &mut e);
        for _ in 0..400 {
            let _ = e.step(&mut w.env()).expect("no store failure");
            w.clock.advance(SECOND);
        }
        w.clock.advance(hours * 3_600 * SECOND);
        w.remote.locked.clear();
        for _ in 0..4 {
            settle(&mut w, &mut e);
            w.clock.advance(9 * 3_600 * SECOND);
        }
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(names(&w), ["top/p/in/f.txt"], "{hours} hours");
    }
}

/// The person removes the folder too, at every point of the way, also while
/// the old one is locked: nothing of it comes back.
#[test]
fn e124_then_removed_by_the_person() {
    for steps in 0..60 {
        for locked in [false, true] {
            let (mut w, mut e) = world(12_408);
            if locked {
                w.remote.lock(&["top", "p"]);
            }
            takes_the_name(&mut w, &mut e);
            for _ in 0..steps * if locked { 20 } else { 1 } {
                let _ = e.step(&mut w.env()).expect("no store failure");
                if locked {
                    w.clock.advance(5 * SECOND);
                }
            }
            w.fs.remove(&["top", "p"]);
            e.notify(Event::WatcherOverflow);
            w.remote.locked.clear();
            for _ in 0..4 {
                settle(&mut w, &mut e);
                w.clock.advance(9 * 3_600 * SECOND);
            }
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            let folders = w.fs.user_folders();
            assert!(
                names(&w).is_empty() && folders.iter().all(|f| f == "top"),
                "{steps} steps, locked {locked}: {:?} {folders:?}",
                names(&w)
            );
        }
    }
}

/// The removed folder is locked for hours, and somebody else then puts a
/// file at the item's old place in it: all settles, and nothing is lost.
#[test]
fn e124_locked_and_then_kept_by_somebody_else() {
    let (mut w, mut e) = world(12_409);
    w.remote.lock(&["top", "p"]);
    takes_the_name(&mut w, &mut e);
    let from = w.remote.log.len();
    // Twelve hours, stepped in place: `settle` jumps from timer to timer,
    // and two hourly ones out of step (the slow timer's tick, the locked
    // folder's own) never let it rest.
    for _ in 0..1_440 {
        let _ = e.step(&mut w.env()).expect("no store failure");
        w.clock.advance(30 * SECOND);
    }
    // The locked folder's once an hour, and the one of `old.txt`.
    let deletes = w.remote.log[from..]
        .iter()
        .filter(|r| r.starts_with("delete"))
        .count();
    assert!((2..=15).contains(&deletes), "{deletes} deletes sent");
    w.remote
        .client_write(&["top", "p", "sub", "new.txt"], b"new");
    w.remote.locked.clear();
    e.notify(Event::RemoteHint);
    for _ in 0..4 {
        settle(&mut w, &mut e);
        w.clock.advance(9 * 3_600 * SECOND);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"f", b"new"]);
    let all = names(&w);
    assert!(
        all.iter().any(|n| n.ends_with("in/f.txt")) && all.iter().any(|n| n.ends_with("new.txt")),
        "{all:?}"
    );
}

/// Its new folder is removed with it before Hearth has that folder.
#[test]
fn e124_removed_with_its_new_folder() {
    for steps in 0..60 {
        let (mut w, mut e) = world(12_410);
        w.remote.client_write(&["top", "t", "g.txt"], b"g");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.fs.rename(&["top", "p", "sub"], &["top", "z"]);
        w.fs.remove(&["top", "p"]);
        w.fs.rename(&["top", "t"], &["top", "p"]);
        w.fs.mkdir_all(&["top", "t"]);
        w.fs.rename(&["top", "z"], &["top", "t", "sub"]);
        e.notify(Event::WatcherOverflow);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.fs.remove(&["top", "t"]);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(names(&w), ["top/p/g.txt"], "{steps} steps");
        let folders: Vec<String> = w.fs.user_folders().into_iter().collect();
        assert_eq!(folders, ["top", "top/p"], "{steps} steps");
    }
}

/// Hearth keeps the item where it is (403 `kept_folder`): the refused step
/// out is not sent again and again, and the item is not lost.
#[test]
fn e124_a_folder_hearth_keeps() {
    let (mut w, mut e) = world(12_411);
    w.remote.keep(&["top", "p", "sub"]);
    takes_the_name(&mut w, &mut e);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"f"]);
    assert_eq!(names(&w), ["top/p/sub/in/f.txt"]);
    assert!(w.fs.exists(&["top", "p", "sub", "in", "f.txt"]));
    let moves = w.remote.log[from..].iter().filter(|r| *r == "move").count();
    assert!(moves <= 2, "{moves} moves sent");
}

/// The item's own name is taken beside the removed folder, by the folder
/// itself: `p/p` becomes `p`.
#[test]
fn e124_of_the_same_name_as_its_folder() {
    let (mut w, mut e) = setup(12_412, VolumeRules::LINUX);
    w.remote.client_write(&["top", "p", "p", "f.txt"], b"f");
    settle(&mut w, &mut e);
    w.fs.rename(&["top", "p", "p"], &["top", "x"]);
    w.fs.remove(&["top", "p"]);
    w.fs.rename(&["top", "x"], &["top", "p"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(names(&w), ["top/p/f.txt"]);
    let folders: Vec<String> = w.remote.folders().into_iter().collect();
    assert_eq!(folders, ["top", "top/p"]);
}

/// The item's own name beside the removed folder is the place of a mount
/// this device does not sync: the step out goes to another name.
#[test]
fn e124_beside_a_mount_not_synced() {
    let (mut w, mut e) = setup(12_413, VolumeRules::LINUX);
    let i = w
        .remote
        .add_mount("team:1", "share", "team:1", "sub", "ada");
    w.remote.mounts[i].prompt = "ask".into();
    w.remote.client_write(&["p", "sub", "f.txt"], b"f");
    settle(&mut w, &mut e);
    let sub = w.remote.id_at(&["p", "sub"]);
    w.fs.rename(&["p", "sub"], &["x"]);
    w.fs.remove(&["p"]);
    w.fs.rename(&["x"], &["p"]);
    e.notify(Event::WatcherOverflow);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.user_files().into_keys().collect::<Vec<_>>(),
        ["p/f.txt"]
    );
    assert_eq!(w.remote.id_at(&["p"]), sub);
    let moves = w.remote.log[from..].iter().filter(|r| *r == "move").count();
    assert_eq!(moves, 2, "out, and to its place");
}

/// The answer to the step out is lost, and the person then moves the item
/// on, or removes it.
#[test]
fn e124_the_answer_to_the_step_out_is_lost() {
    for removed in [false, true] {
        for steps in 0..40 {
            let (mut w, mut e) = world(12_414);
            w.remote
                .faults
                .push_back(Fault::LoseAnswerTo("move".into()));
            takes_the_name(&mut w, &mut e);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if removed {
                w.fs.remove(&["top", "p"]);
            } else {
                w.fs.rename(&["top", "p"], &["top", "z"]);
            }
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            let wanted: &[&str] = if removed { &[] } else { &["top/z/in/f.txt"] };
            assert_eq!(names(&w), wanted, "{steps} steps, removed {removed}");
        }
    }
}
