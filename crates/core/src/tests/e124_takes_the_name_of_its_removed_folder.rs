//! E124 (the soak of 2026-12-25, seed 1798183383): the person moves a
//! folder out of another, removes that other one, and gives the first its
//! name. On Hearth the name is free only when the old folder is gone, and
//! the old folder goes only when the first has left it: each waited for the
//! other, both were listed, and the first then got a conflict copy's name.

use super::delta_review::restart;
use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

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
/// way: that file stays, nothing is lost, and nothing is left under a
/// swap's transient name.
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
                && all.iter().any(|n| n.ends_with("new.txt"))
                && !all.iter().any(|n| n.contains("(swap ")),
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
