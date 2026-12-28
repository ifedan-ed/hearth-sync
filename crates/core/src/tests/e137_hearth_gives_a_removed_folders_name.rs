//! E137 (the soak's trial of 2026-12-28, seed 1798450933): E124 as the other
//! device sees it. On Hearth a folder moves out of another, that other one is
//! deleted, and the first gets its name, all before this device has asked. On
//! its disk the name is free only when the old folder is gone, and the old
//! folder goes only when the first has left it. Each waited for the other,
//! both were listed `stuck`, and a listed item counts as one that stays: the
//! deleted folder became a conflict copy and was made again on Hearth.

use super::delta_review::{power_cut, restart};
use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// `top/p/m/sub/in/f.txt` and `top/p/old.txt`, synced.
fn world(seed: u64) -> (World, Engine<MemStore>) {
    synced(
        seed,
        VolumeRules::LINUX,
        &[
            (&["top", "p", "m", "sub", "in", "f.txt"], b"f"),
            (&["top", "p", "old.txt"], b"old"),
        ],
    )
}

/// The three acts, on Hearth.
fn takes_the_name(w: &mut World, e: &mut Engine<MemStore>) {
    w.remote
        .client_move(&["top", "p", "m", "sub"], &["top", "x"]);
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_move(&["top", "x"], &["top", "p"]);
    e.notify(Event::RemoteHint);
}

fn read_all(e: &mut Engine<MemStore>) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["top"])));
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
}

fn names(w: &World) -> Vec<String> {
    w.remote.files().into_keys().collect()
}

fn folders(w: &World) -> Vec<String> {
    let there: Vec<String> = w.remote.folders().into_iter().collect();
    let here: Vec<String> = w.fs.user_folders().into_iter().collect();
    assert_eq!(here, there, "folders on the disk and on Hearth");
    here
}

/// Whether something of the person's stands under one of the engine's names.
fn hidden(w: &World) -> bool {
    let files = w.fs.files();
    files.iter().any(|f| f.path.display().contains(".moving."))
}

fn nothing_listed(e: &Engine<MemStore>) {
    let p = e.observe().expect("observable").problems;
    assert!(p.is_empty(), "{p:#?}");
}

#[test]
fn e137_the_deleted_folder_does_not_come_back() {
    let (mut w, mut e) = world(13_700);
    takes_the_name(&mut w, &mut e);
    let sub = w.remote.id_at(&["top", "p"]);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/p/in/f.txt"]);
    assert_eq!(folders(&w), ["top", "top/p", "top/p/in"]);
    assert_eq!(w.remote.id_at(&["top", "p"]), sub);
    let made = w.remote.log[from..]
        .iter()
        .filter(|r| r.starts_with("make") || *r == "move")
        .count();
    assert_eq!(made, 0, "{:?}", &w.remote.log[from..]);
}

/// The one that takes the name was the folder's own child.
#[test]
fn e137_the_folders_own_child_takes_its_name() {
    let (mut w, mut e) = synced(
        13_701,
        VolumeRules::LINUX,
        &[(&["top", "p", "p", "f.txt"], b"f")],
    );
    w.remote.client_move(&["top", "p", "p"], &["top", "x"]);
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_move(&["top", "x"], &["top", "p"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/p/f.txt"]);
    assert_eq!(folders(&w), ["top", "top/p"]);
}

/// A file takes the name of the folder it was in.
#[test]
fn e137_a_file_takes_the_name_of_its_removed_folder() {
    let (mut w, mut e) = world(13_702);
    w.remote
        .client_move(&["top", "p", "old.txt"], &["top", "x"]);
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_move(&["top", "x"], &["top", "p"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/p"]);
    assert_eq!(folders(&w), ["top"]);
}

/// The same with new content for the file.
#[test]
fn e137_an_edited_file_takes_the_name_of_its_removed_folder() {
    let (mut w, mut e) = world(13_703);
    w.remote
        .client_move(&["top", "p", "old.txt"], &["top", "x"]);
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_move(&["top", "x"], &["top", "p"]);
    w.remote.client_write(&["top", "p"], b"newer");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/p"]);
    assert_eq!(w.fs.user_files()["top/p"], b"newer");
}

/// Another folder takes the removed one's name, and the one that was in it
/// takes that other's: a circle of three.
#[test]
fn e137_a_circle_through_a_third_folder() {
    let (mut w, mut e) = world(13_704);
    w.remote.client_write(&["top", "a", "g.txt"], b"g");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote
        .client_move(&["top", "p", "m", "sub"], &["top", "x"]);
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_move(&["top", "a"], &["top", "p"]);
    w.remote.client_move(&["top", "x"], &["top", "a"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/a/in/f.txt", "top/p/g.txt"]);
    assert_eq!(folders(&w), ["top", "top/a", "top/a/in", "top/p"]);
}

/// A new folder has the removed one's name, and the one that was in it goes
/// into that new folder, directly or further down.
#[test]
fn e137_into_a_new_folder_of_the_removed_ones_name() {
    for to in [
        &["top", "p", "sub"][..],
        &["top", "p", "m", "sub"],
        &["top", "p", "n", "o", "sub"],
    ] {
        let (mut w, mut e) = world(13_705);
        w.remote
            .client_move(&["top", "p", "m", "sub"], &["top", "x"]);
        w.remote.client_delete(&["top", "p"]);
        w.remote.client_move(&["top", "x"], to);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        nothing_listed(&e);
        let file = format!("{}/in/f.txt", to.join("/"));
        assert_eq!(names(&w), [file]);
        assert!(!folders(&w).iter().any(|f| f.contains('(')), "{to:?}");
    }
}

/// Two items leave the removed folder: one for its name, one elsewhere.
#[test]
fn e137_two_leave_the_removed_folder() {
    let (mut w, mut e) = world(13_706);
    w.remote.client_write(&["top", "p", "q", "two.txt"], b"two");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.client_move(&["top", "p", "q"], &["top", "z"]);
    takes_the_name(&mut w, &mut e);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/p/in/f.txt", "top/z/two.txt"]);
    assert_eq!(folders(&w), ["top", "top/p", "top/p/in", "top/z"]);
}

/// The engine stops at every point of the way, by a stop or a power cut.
#[test]
fn e137_over_a_stop() {
    for cut in [false, true] {
        for steps in 0..60 {
            let (mut w, mut e) = world(13_707);
            takes_the_name(&mut w, &mut e);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            let mut e = if cut { power_cut(e) } else { restart(e) };
            read_all(&mut e);
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            assert_eq!(names(&w), ["top/p/in/f.txt"], "{steps} steps, cut {cut}");
            assert_eq!(
                folders(&w),
                ["top", "top/p", "top/p/in"],
                "{steps} steps, cut {cut}"
            );
        }
    }
}

/// The person saves a new file in the old folder, or edits the one in the
/// folder that moves, at every point of the way: nothing is lost, and
/// nothing stays under one of the engine's names.
#[test]
fn e137_the_person_works_in_it_meanwhile() {
    for steps in 0..60 {
        for what in ["new", "edit", "beside"] {
            let (mut w, mut e) = world(13_708);
            takes_the_name(&mut w, &mut e);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            let at: &[&str] = match what {
                "new" => &["top", "p", "new.txt"],
                "edit" if w.fs.exists(&["top", "p", "m", "sub", "in", "f.txt"]) => {
                    &["top", "p", "m", "sub", "in", "f.txt"]
                }
                "edit" => &["top", "p", "in", "f.txt"],
                _ => &["top", "p", "m", "beside.txt"],
            };
            w.fs.write(at, b"person");
            read_all(&mut e);
            settle(&mut w, &mut e);
            read_all(&mut e);
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"person"]);
            let files = w.fs.user_files();
            assert!(
                files.values().any(|b| b == b"person"),
                "{steps} steps, {what}: {files:?}"
            );
            assert!(
                files.keys().any(|n| n.ends_with("in/f.txt")),
                "{steps} steps, {what}: {files:?}"
            );
            assert!(!hidden(&w), "{steps} steps, {what}");
        }
    }
}

/// Hearth deletes the moved folder too, or moves it on, at every point of the
/// way.
#[test]
fn e137_hearth_goes_on_meanwhile() {
    for steps in 0..60 {
        for deleted in [false, true] {
            let (mut w, mut e) = world(13_709);
            takes_the_name(&mut w, &mut e);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if deleted {
                w.remote.client_delete(&["top", "p"]);
            } else {
                w.remote.client_move(&["top", "p"], &["top", "y"]);
            }
            read_all(&mut e);
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            let (files, dirs): (&[&str], &[&str]) = if deleted {
                (&[], &["top"])
            } else {
                (&["top/y/in/f.txt"], &["top", "top/y", "top/y/in"])
            };
            assert_eq!(names(&w), files, "{steps} steps, deleted {deleted}");
            assert_eq!(folders(&w), dirs, "{steps} steps, deleted {deleted}");
        }
    }
}

/// The old folder holds an ignored file, which is never touched: Hearth's
/// folder joins the one that stays for it.
#[test]
fn e137_the_old_folder_holds_an_ignored_file() {
    let (mut w, mut e) = world(13_710);
    let at = ["top", "p", ".DS_Store"];
    w.fs.write(&at, b"mine");
    read_all(&mut e);
    settle(&mut w, &mut e);
    takes_the_name(&mut w, &mut e);
    settle(&mut w, &mut e);
    read_all(&mut e);
    settle(&mut w, &mut e);
    let files = w.fs.user_files();
    assert!(w.fs.exists(&at), "{files:?}");
    assert!(files.contains_key("top/p/in/f.txt"), "{files:?}");
    assert_eq!(names(&w), ["top/p/in/f.txt"]);
    assert!(!hidden(&w));
}

/// The ignored file is further down, so the old folder stays and is no folder
/// to join (R44): the one that should have its name is listed for it, under a
/// name the person sees, and takes its place once the ignored file is gone.
#[test]
fn e137_a_folder_in_the_old_one_holds_an_ignored_file() {
    for steps in 0..60 {
        let (mut w, mut e) = world(13_711);
        let at = ["top", "p", "m", ".DS_Store"];
        w.fs.write(&at, b"mine");
        read_all(&mut e);
        settle(&mut w, &mut e);
        takes_the_name(&mut w, &mut e);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        let mut e = restart(e);
        read_all(&mut e);
        settle(&mut w, &mut e);
        read_all(&mut e);
        settle(&mut w, &mut e);
        let files = w.fs.user_files();
        assert!(w.fs.exists(&at), "{steps} steps: {files:?}");
        assert!(
            files.keys().any(|n| n.ends_with("in/f.txt")),
            "{steps} steps: {files:?}"
        );
        assert!(!hidden(&w), "{steps} steps");
        assert_eq!(names(&w), ["top/p/in/f.txt"], "{steps} steps");
        let listed = e.observe().expect("observable").problems;
        assert!(
            listed.iter().any(|p| p.kind == ProblemKind::NameClash),
            "{steps} steps: {listed:#?}"
        );
        w.fs.remove(&at);
        read_all(&mut e);
        settle(&mut w, &mut e);
        read_all(&mut e);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        nothing_listed(&e);
        assert_eq!(folders(&w), ["top", "top/p", "top/p/in"], "{steps} steps");
    }
}
