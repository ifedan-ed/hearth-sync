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

/// Every name below `top` on the disk that is a conflict copy's.
fn copies(w: &World) -> Vec<String> {
    let folders = w.fs.user_folders().into_iter();
    folders.filter(|f| f.contains(" (conflict ")).collect()
}

/// The old folder has to stay for an ignored file in it, which is never
/// touched: it stays under another name, on this device alone and listed,
/// and what Hearth has is at its place and synced. With a new folder of the
/// name too. The old folder goes with the ignored file.
#[test]
fn e137_the_old_folder_holds_an_ignored_file() {
    for at in [
        &["top", "p", ".DS_Store"][..],
        &["top", "p", "m", ".DS_Store"],
    ] {
        for to in [&["top", "p"][..], &["top", "p", "sub"]] {
            for steps in [0, 1, 2, 3, 5, 8, 13, 21, 34] {
                let (mut w, mut e) = world(13_711);
                w.fs.write(at, b"mine");
                read_all(&mut e);
                settle(&mut w, &mut e);
                w.remote
                    .client_move(&["top", "p", "m", "sub"], &["top", "x"]);
                w.remote.client_delete(&["top", "p"]);
                w.remote.client_move(&["top", "x"], to);
                e.notify(Event::RemoteHint);
                for _ in 0..steps {
                    let _ = e.step(&mut w.env()).expect("no store failure");
                }
                let mut e = restart(e);
                read_all(&mut e);
                settle(&mut w, &mut e);
                read_all(&mut e);
                settle(&mut w, &mut e);
                let case = format!("{at:?} {to:?} {steps} steps");
                let file = format!("{}/in/f.txt", to.join("/"));
                let files = w.fs.user_files();
                assert_eq!(names(&w), std::slice::from_ref(&file), "{case}");
                assert!(files.contains_key(&file), "{case}: {files:?}");
                let kept: Vec<&String> =
                    files.keys().filter(|n| n.ends_with(".DS_Store")).collect();
                assert_eq!(kept.len(), 1, "{case}: {files:?}");
                assert!(!hidden(&w), "{case}");
                assert!(
                    w.remote.folders().iter().all(|f| !f.contains('(')),
                    "{case}"
                );
                let listed = e.observe().expect("observable").problems;
                assert!(
                    listed.iter().all(|p| p.kind == ProblemKind::KeptForIgnored),
                    "{case}: {listed:#?}"
                );
                let kept: Vec<&str> = kept[0].split('/').collect();
                w.fs.remove(&kept);
                read_all(&mut e);
                settle(&mut w, &mut e);
                read_all(&mut e);
                settle(&mut w, &mut e);
                assert_converged(&w, &e);
                nothing_listed(&e);
                assert!(copies(&w).is_empty(), "{case}: {:?}", copies(&w));
                let _ = folders(&w);
            }
        }
    }
}

/// A file in the moved folder is open in another program, which on Windows
/// keeps every folder above it from being renamed: listed, and all ends as
/// on Hearth once the file is closed.
#[test]
fn e137_a_file_in_it_is_open() {
    for to in [&["top", "p"][..], &["top", "p", "sub"]] {
        for restarted in [false, true] {
            let (mut w, mut e) = synced(
                13_712,
                VolumeRules::WINDOWS,
                &[(&["top", "p", "m", "sub", "in", "f.txt"], b"f")],
            );
            w.fs.in_use.push(LocalPath::from_strs(&[
                "top", "p", "m", "sub", "in", "f.txt",
            ]));
            w.remote
                .client_move(&["top", "p", "m", "sub"], &["top", "x"]);
            w.remote.client_delete(&["top", "p"]);
            w.remote.client_move(&["top", "x"], to);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            assert!(w.fs.exists(&["top", "p", "m", "sub", "in", "f.txt"]));
            let listed = e.observe().expect("observable").problems;
            assert!(!listed.is_empty(), "{to:?}");
            let there = w.remote.folders();
            assert!(there.iter().all(|f| !f.contains('(')), "{there:?}");
            w.fs.in_use.clear();
            if restarted {
                let cfg = World::config(VolumeRules::WINDOWS);
                e = Engine::new(e.into_store(), cfg).expect("valid settings");
            }
            let period = World::config(VolumeRules::WINDOWS).problem_retry_s;
            let period = i64::try_from(period).expect("small") * 1_000_000_000 + 1;
            for _ in 0..3 {
                w.clock.advance(period);
                read_all(&mut e);
                settle(&mut w, &mut e);
            }
            assert_converged(&w, &e);
            nothing_listed(&e);
            assert_eq!(names(&w), [format!("{}/in/f.txt", to.join("/"))]);
            assert!(copies(&w).is_empty(), "{to:?}: {:?}", copies(&w));
            let _ = folders(&w);
        }
    }
}

/// Many files go into a new folder that then has the old one's name: the
/// planner is asked a few times for each, never once for each pair (E136).
#[test]
fn e137_many_files_go_into_the_new_folder() {
    let n: u64 = 400;
    let (mut w, mut e) = setup(13_713, VolumeRules::LINUX);
    for i in 0..n {
        let name = format!("f{i}.txt");
        w.remote.client_write(&["top", "p", &name], b"f");
    }
    settle(&mut w, &mut e);
    for i in 0..n {
        let name = format!("f{i}.txt");
        w.remote
            .client_move(&["top", "p", &name], &["top", "x", &name]);
    }
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_move(&["top", "x"], &["top", "p"]);
    e.notify(Event::RemoteHint);
    let before = e.nodes_planned();
    settle(&mut w, &mut e);
    let asked = e.nodes_planned() - before;
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(folders(&w), ["top", "top/p"]);
    assert!(asked < 20 * n, "{asked} nodes planned for {n} files");
}

/// Two folders are deleted, and what was in each takes the other's name.
#[test]
fn e137_two_removed_folders_whose_names_cross() {
    let (mut w, mut e) = synced(
        13_714,
        VolumeRules::LINUX,
        &[
            (&["top", "p", "s", "one.txt"], b"one"),
            (&["top", "q", "t", "two.txt"], b"two"),
        ],
    );
    w.remote.client_move(&["top", "p", "s"], &["top", "x"]);
    w.remote.client_move(&["top", "q", "t"], &["top", "y"]);
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_delete(&["top", "q"]);
    w.remote.client_move(&["top", "x"], &["top", "q"]);
    w.remote.client_move(&["top", "y"], &["top", "p"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/p/two.txt", "top/q/one.txt"]);
    assert_eq!(folders(&w), ["top", "top/p", "top/q"]);
}

/// The name differs from the removed folder's in its letters' case only.
#[test]
fn e137_the_name_in_another_case() {
    for rules in [VolumeRules::WINDOWS, VolumeRules::MACOS, VolumeRules::LINUX] {
        let (mut w, mut e) = synced(13_715, rules, &[(&["top", "p", "m", "sub", "f.txt"], b"f")]);
        w.remote
            .client_move(&["top", "p", "m", "sub"], &["top", "x"]);
        w.remote.client_delete(&["top", "p"]);
        w.remote.client_move(&["top", "x"], &["top", "P"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        nothing_listed(&e);
        assert_eq!(names(&w), ["top/P/f.txt"]);
        assert_eq!(folders(&w), ["top", "top/P"]);
    }
}

/// Something else in the old folder stays on the device: another folder in
/// it, made before or after the one around the item, holds a deleted file
/// and an ignored one, or there is a link in the old folder. The item may be
/// the old folder's own child. The old folder still gives its name over.
#[test]
fn e137_something_else_in_the_old_folder_stays() {
    for (from, first) in [
        (&["top", "p", "m", "sub"][..], true),
        (&["top", "p", "m", "sub"], false),
        (&["top", "p", "sub"], true),
        (&["top", "p", "sub"], false),
    ] {
        for link in [false, true] {
            for new_folder in [false, true] {
                let case = format!("{from:?} first {first}, link {link}, new {new_folder}");
                let (mut w, mut e) = setup(13_716, VolumeRules::LINUX);
                let mut file = from.to_vec();
                file.push("f.txt");
                let old = ["top", "p", "n", "old.txt"];
                let order: [(&[&str], &[u8]); 2] = [(&file, b"f"), (&old, b"old")];
                for i in if first { [0, 1] } else { [1, 0] } {
                    w.remote.client_write(order[i].0, order[i].1);
                    e.notify(Event::RemoteHint);
                    settle(&mut w, &mut e);
                }
                if link {
                    w.fs.symlink(&["top", "p", "n", "link"], "elsewhere");
                } else {
                    w.fs.write(&["top", "p", "n", ".DS_Store"], b"mine");
                }
                read_all(&mut e);
                settle(&mut w, &mut e);
                w.remote.client_move(from, &["top", "x"]);
                w.remote.client_delete(&["top", "p"]);
                let to: &[&str] = if new_folder {
                    &["top", "p", "sub"]
                } else {
                    &["top", "p"]
                };
                w.remote.client_move(&["top", "x"], to);
                e.notify(Event::RemoteHint);
                for _ in 0..3 {
                    settle(&mut w, &mut e);
                    read_all(&mut e);
                }
                settle(&mut w, &mut e);
                let file = format!("{}/f.txt", to.join("/"));
                let here = w.fs.user_files();
                assert_eq!(names(&w), std::slice::from_ref(&file), "{case}");
                assert!(here.contains_key(&file), "{case}: {here:?}");
                assert!(!here.keys().any(|n| n.ends_with("old.txt")), "{case}");
                assert!(!hidden(&w), "{case}");
                let there = w.remote.folders();
                assert!(there.iter().all(|f| !f.contains('(')), "{case}: {there:?}");
                assert_eq!(copies(&w).len(), 2, "{case}: {:?}", copies(&w));
                let listed = e.observe().expect("observable").problems;
                assert!(
                    !listed.is_empty()
                        && listed.iter().all(|p| matches!(
                            p.kind,
                            ProblemKind::KeptForIgnored
                                | ProblemKind::HoldsListed
                                | ProblemKind::Symlink
                        )),
                    "{case}: {listed:#?}"
                );
            }
        }
    }
}

/// A deleted file in the old folder is open in another program (Windows):
/// nothing is made on Hearth for it, and all ends well once it is closed.
#[test]
fn e137_a_deleted_file_in_the_old_folder_is_open() {
    let (mut w, mut e) = synced(
        13_717,
        VolumeRules::WINDOWS,
        &[
            (&["top", "p", "m", "sub", "f.txt"], b"f"),
            (&["top", "p", "n", "old.txt"], b"old"),
        ],
    );
    let open = LocalPath::from_strs(&["top", "p", "n", "old.txt"]);
    w.fs.in_use.push(open);
    w.remote
        .client_move(&["top", "p", "m", "sub"], &["top", "x"]);
    w.remote.client_delete(&["top", "p"]);
    w.remote.client_move(&["top", "x"], &["top", "p"]);
    e.notify(Event::RemoteHint);
    let period = World::config(VolumeRules::WINDOWS).problem_retry_s;
    let period = i64::try_from(period).expect("small") * 1_000_000_000 + 1;
    for _ in 0..3 {
        settle(&mut w, &mut e);
        w.clock.advance(period);
        read_all(&mut e);
    }
    settle(&mut w, &mut e);
    let there: Vec<String> = w.remote.folders().into_iter().collect();
    assert_eq!(there, ["top", "top/p"]);
    w.fs.in_use.clear();
    for _ in 0..3 {
        w.clock.advance(period);
        read_all(&mut e);
        settle(&mut w, &mut e);
    }
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/p/f.txt"]);
    assert_eq!(folders(&w), ["top", "top/p"]);
}

/// The old folder stands inside the one that waits, and giving its name over
/// would not end that wait: it keeps its name, and nothing is renamed again
/// and again.
#[test]
fn e137_the_old_folder_is_not_renamed_for_another_wait() {
    let (mut w, mut e) = synced(
        13_718,
        VolumeRules::WINDOWS,
        &[
            (&["top", "x", "p", "t", "t.txt"], b"t"),
            (&["top", "x", "p", "u", "v", "v.txt"], b"v"),
            (&["top", "h"], b"h"),
        ],
    );
    w.fs.in_use.push(LocalPath::from_strs(&["top", "h"]));
    w.remote.client_delete(&["top", "h"]);
    w.remote
        .client_move(&["top", "x", "p", "u", "v"], &["top", "h"]);
    w.remote
        .client_move(&["top", "x", "p", "t"], &["top", "x", "p", "u", "v"]);
    w.remote
        .client_move(&["top", "x", "p", "u"], &["top", "u1"]);
    w.remote.client_delete(&["top", "x", "p"]);
    w.remote
        .client_move(&["top", "x"], &["top", "u1", "v", "x"]);
    w.remote.client_move(&["top", "u1"], &["top", "x"]);
    e.notify(Event::RemoteHint);
    let renames = |w: &World| w.fs.calls.iter().filter(|c| **c == "rename").count();
    let before = renames(&w);
    settle(&mut w, &mut e);
    let made = renames(&w) - before;
    assert!(made < 30, "{made} renames");
    w.fs.in_use.clear();
    let period = World::config(VolumeRules::WINDOWS).problem_retry_s;
    let period = i64::try_from(period).expect("small") * 1_000_000_000 + 1;
    for _ in 0..4 {
        w.clock.advance(period);
        read_all(&mut e);
        settle(&mut w, &mut e);
    }
    assert_converged(&w, &e);
    nothing_listed(&e);
    assert_eq!(names(&w), ["top/h/v.txt", "top/x/v/t.txt"]);
    assert!(copies(&w).is_empty(), "{:?}", copies(&w));
}
