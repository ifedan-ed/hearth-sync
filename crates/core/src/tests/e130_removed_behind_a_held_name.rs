//! E130, the soak of 2026-12-26 (round 12 of 12): the person moved a folder
//! `sub` out of `p` to the name of an item `o` that was gone from there, and
//! removed `p`. Another folder could not be read meanwhile, so that nothing
//! missing was confirmed deleted, and `sub` was listed: it waits for its
//! name. Once all could be read again, `p` was decided by that listing, which
//! was over: "a listed item stays on Hearth". `p` was made again, empty, on
//! every device.

use super::*;
use crate::engine::Event;
use crate::names::{LocalName, LocalPath};
use crate::tree::ProblemKind;

fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::OnlyAFullScanConfirms);
    e.notify(Event::WatcherOverflow);
    settle(w, e);
}

fn waits_for_its_name(e: &Engine<MemStore>) -> bool {
    let problems = e.observe().expect("observable").problems;
    problems
        .iter()
        .any(|p| p.path == "top/o" && p.kind == ProblemKind::NameClash)
}

fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    let cfg = e.config().clone();
    Engine::new(e.into_store(), cfg).expect("valid settings")
}

fn as_the_person_left_it(w: &World, e: &Engine<MemStore>, files: &[&str], what: &str) {
    assert_converged(w, e);
    let there: Vec<String> = w.remote.files().into_keys().collect();
    assert_eq!(there, files, "{what}");
    assert!(w.remote.id_at(&["top", "p"]).is_none(), "{what}: on Hearth");
    assert!(!w.fs.exists(&["top", "p"]), "{what}: on the device");
    let problems = e.observe().expect("observable").problems;
    assert!(problems.is_empty(), "{what}: {problems:?}");
}

/// `o` is removed, or moved to where the device cannot look; `sub` is a
/// folder or a file; with and without a stop before all can be read again.
#[test]
fn e130_removed_while_another_folder_could_not_be_read() {
    for case in 0..8_u64 {
        let (moved, file, stop) = (case & 1 != 0, case & 2 != 0, case & 4 != 0);
        let what = format!("o moved {moved}, a file {file}, stopped {stop}");
        let sub: &[&str] = if file {
            &["top", "p", "sub"]
        } else {
            &["top", "p", "sub", "f.txt"]
        };
        let (mut w, mut e) = synced(
            13_000 + case,
            VolumeRules::LINUX,
            &[
                (sub, b"f"),
                (&["top", "o", "g.txt"], b"g"),
                (&["closed", "k.txt"], b"k"),
            ],
        );
        w.fs.denied.push(LocalPath::from_strs(&["closed"]));
        if moved {
            w.fs.rename(&["top", "o"], &["closed", "o"]);
        } else {
            w.fs.remove(&["top", "o"]);
        }
        w.fs.rename(&["top", "p", "sub"], &["top", "o"]);
        look(&mut w, &mut e);
        assert!(waits_for_its_name(&e), "{what}: listed meanwhile");
        w.fs.remove(&["top", "p"]);
        look(&mut w, &mut e);
        if stop {
            e = restarted(e);
            look(&mut w, &mut e);
        }
        w.fs.denied.clear();
        look(&mut w, &mut e);
        let mut files = vec!["closed/k.txt"];
        if moved {
            files.push("closed/o/g.txt");
        }
        files.push(if file { "top/o" } else { "top/o/f.txt" });
        files.sort_unstable();
        as_the_person_left_it(&w, &e, &files, &what);
    }
}

/// `o` stands under a name that does not sync, for as long as the person
/// leaves it so, and `p` is confirmed removed meanwhile: it is not made again
/// for `sub`, which leaves it once `o` can be placed.
#[test]
fn e130_removed_while_the_names_holder_is_held() {
    for stop in [false, true] {
        let (mut w, mut e) = synced(
            13_010,
            VolumeRules::LINUX,
            &[
                (&["top", "p", "sub", "f.txt"], b"f"),
                (&["top", "o", "g.txt"], b"g"),
            ],
        );
        let odd = LocalPath::from_strs(&["top"]).join(&LocalName(b"o\xff".to_vec()));
        w.fs.rename_path(&LocalPath::from_strs(&["top", "o"]), &odd);
        w.fs.rename(&["top", "p", "sub"], &["top", "o"]);
        look(&mut w, &mut e);
        assert!(waits_for_its_name(&e), "listed meanwhile");
        w.fs.remove(&["top", "p"]);
        look(&mut w, &mut e);
        assert!(!w.fs.exists(&["top", "p"]), "not made again");
        if stop {
            e = restarted(e);
            look(&mut w, &mut e);
            assert!(!w.fs.exists(&["top", "p"]), "nor after a stop");
        }
        w.fs.rename_path(&odd, &LocalPath::from_strs(&["top", "fine"]));
        look(&mut w, &mut e);
        let files = ["top/fine/g.txt", "top/o/f.txt"];
        as_the_person_left_it(&w, &e, &files, "placed again");
    }
}

/// The soak's own order: the closed folder is opened, and another is closed
/// again after each number of steps, so that some of what is missing is
/// confirmed gone and some is not. `p` goes before the first opening, or while
/// the second folder is closed.
#[test]
fn e130_removed_with_a_short_look_between_two_closed_folders() {
    let mut wrong = Vec::new();
    for cut in 0..60_usize {
        for late in [false, true] {
            let (mut w, mut e) = synced(
                13_100 + cut as u64,
                VolumeRules::LINUX,
                &[
                    (&["top", "p", "sub", "in", "f.txt"], b"f"),
                    (&["top", "p", "x.txt"], b"x"),
                    (&["top", "o", "g.txt"], b"g"),
                    (&["one", "k.txt"], b"k"),
                    (&["two", "m.txt"], b"m"),
                ],
            );
            w.fs.denied.push(LocalPath::from_strs(&["one"]));
            look(&mut w, &mut e);
            w.fs.remove(&["top", "o"]);
            w.fs.rename(&["top", "p", "sub"], &["top", "o"]);
            look(&mut w, &mut e);
            if !late {
                w.fs.remove(&["top", "p"]);
                look(&mut w, &mut e);
            }
            w.fs.denied.clear();
            e.notify(Event::OnlyAFullScanConfirms);
            e.notify(Event::WatcherOverflow);
            for _ in 0..cut {
                step_or_wake(&mut w, &mut e);
            }
            w.fs.denied.push(LocalPath::from_strs(&["two"]));
            if late {
                w.fs.remove(&["top", "p"]);
            }
            look(&mut w, &mut e);
            w.fs.rename(&["top", "o", "in"], &["top", "o", "again"]);
            look(&mut w, &mut e);
            w.fs.denied.clear();
            look(&mut w, &mut e);
            let there: Vec<String> = w.remote.files().into_keys().collect();
            if there != ["one/k.txt", "top/o/again/f.txt", "two/m.txt"]
                || w.remote.id_at(&["top", "p"]).is_some()
                || w.fs.exists(&["top", "p"])
            {
                wrong.push((cut, late, there));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}

/// Where `sub` goes when the name it was given is kept on Hearth by an item
/// that cannot leave it (R11).
const ASIDE: &str = "top/o (conflict Laptop, 1970-01-01 00.00.01)/f.txt";

/// The listing's reason ends and `p` goes between two looks: `sub` stood
/// under a name Hearth refuses and gets a good one (the review of the first
/// fix, finding 3), or `o` did, and gets a good one or is removed.
#[test]
fn e130_removed_as_the_listing_ends() {
    let mut wrong = Vec::new();
    for case in 0..12_u64 {
        let (how, first, stop) = (case % 3, case / 3 % 2 == 0, case >= 6);
        let (mut w, mut e) = synced(
            13_200 + case,
            VolumeRules::LINUX,
            &[
                (&["top", "p", "sub", "f.txt"], b"f"),
                (&["top", "o", "g.txt"], b"g"),
            ],
        );
        let mut listed = Vec::new();
        let files: &[&str] = match how {
            0 | 1 => {
                w.fs.rename(&["top", "o"], &["top", "o\\x"]);
                w.fs.rename(&["top", "p", "sub"], &["top", "o"]);
                look(&mut w, &mut e);
                listed = e.observe().expect("observable").problems;
                if how == 0 {
                    w.fs.rename(&["top", "o\\x"], &["top", "fine"]);
                    &["top/fine/g.txt", ASIDE]
                } else {
                    w.fs.remove(&["top", "o\\x"]);
                    &[ASIDE]
                }
            }
            _ => {
                w.fs.rename(&["top", "p", "sub"], &["top", "a\\b"]);
                look(&mut w, &mut e);
                w.fs.rename(&["top", "a\\b"], &["top", "ab"]);
                &["top/ab/f.txt", "top/o/g.txt"]
            }
        };
        if !first {
            look(&mut w, &mut e);
        }
        w.fs.remove(&["top", "p"]);
        if stop {
            e = restarted(e);
        }
        look(&mut w, &mut e);
        let there: Vec<String> = w.remote.files().into_keys().collect();
        if there != files || w.remote.id_at(&["top", "p"]).is_some() || w.fs.exists(&["top", "p"]) {
            wrong.push((case, listed, there));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}

/// As on a real disk: only the folder that can be read again is read, by its
/// hint, and no hint is ever lost. `p` goes before that, or after any number
/// of steps; another folder may be closed meanwhile (the soak's order).
#[test]
fn e130_removed_while_only_hints_are_read() {
    let hint = |e: &mut Engine<MemStore>, p: &[&str]| {
        e.notify(Event::FolderChanged(LocalPath::from_strs(p)));
    };
    let mut wrong = Vec::new();
    for case in 0..160_u64 {
        let (cut, early, close) = (case / 4, case & 1 != 0, case & 2 != 0);
        let (mut w, mut e) = synced(
            13_300 + case,
            VolumeRules::LINUX,
            &[
                (&["top", "p", "sub", "f.txt"], b"f"),
                (&["top", "o", "g.txt"], b"g"),
                (&["one", "k.txt"], b"k"),
                (&["two", "m.txt"], b"m"),
            ],
        );
        e.notify(Event::OnlyAFullScanConfirms);
        w.fs.denied.push(LocalPath::from_strs(&["one"]));
        hint(&mut e, &["one"]);
        settle(&mut w, &mut e);
        w.fs.remove(&["top", "o"]);
        w.fs.rename(&["top", "p", "sub"], &["top", "o"]);
        hint(&mut e, &["top"]);
        hint(&mut e, &["top", "p"]);
        settle(&mut w, &mut e);
        let listed = waits_for_its_name(&e);
        if early {
            w.fs.remove(&["top", "p"]);
            hint(&mut e, &["top"]);
            settle(&mut w, &mut e);
        }
        w.fs.denied.clear();
        hint(&mut e, &["one"]);
        for _ in 0..cut {
            step_or_wake(&mut w, &mut e);
        }
        if close {
            w.fs.denied.push(LocalPath::from_strs(&["two"]));
            hint(&mut e, &["two"]);
        }
        if !early {
            w.fs.remove(&["top", "p"]);
            hint(&mut e, &["top"]);
        }
        settle(&mut w, &mut e);
        w.fs.denied.clear();
        hint(&mut e, &["two"]);
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        let there: Vec<String> = w.remote.files().into_keys().collect();
        if there != ["one/k.txt", "top/o/f.txt", "two/m.txt"]
            || w.remote.id_at(&["top", "p"]).is_some()
            || w.fs.exists(&["top", "p"])
        {
            wrong.push((cut, early, close, listed, there));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}

/// The soak of 2026-12-27: `sub` waits for its new name, `p` is confirmed
/// removed, and then `sub` goes too while another folder is closed: it is
/// listed as held ("it may be in there"), which is no reason to stay.
#[test]
fn e130_removed_and_then_the_moved_folder_is_held() {
    let mut wrong = Vec::new();
    for case in 0..240_u64 {
        let (cut, full, late) = (case / 4, case & 1 != 0, case & 2 != 0);
        let (mut w, mut e) = synced(
            13_500 + case,
            VolumeRules::LINUX,
            &[
                (&["top", "p", "sub", "f.txt"], b"f"),
                (&["top", "o", "g.txt"], b"g"),
                (&["one", "k.txt"], b"k"),
                (&["two", "m.txt"], b"m"),
            ],
        );
        let hint = |e: &mut Engine<MemStore>, p: &[&str]| {
            e.notify(Event::FolderChanged(LocalPath::from_strs(p)));
            if full {
                e.notify(Event::WatcherOverflow);
            }
        };
        e.notify(Event::OnlyAFullScanConfirms);
        w.fs.denied.push(LocalPath::from_strs(&["one"]));
        hint(&mut e, &["one"]);
        settle(&mut w, &mut e);
        w.fs.remove(&["top", "o"]);
        w.fs.rename(&["top", "p", "sub"], &["top", "o"]);
        if !late {
            w.fs.remove(&["top", "p"]);
        }
        hint(&mut e, &["top"]);
        settle(&mut w, &mut e);
        w.fs.denied.clear();
        if late {
            w.fs.remove(&["top", "p"]);
        }
        hint(&mut e, &["one"]);
        hint(&mut e, &["top"]);
        for _ in 0..cut {
            step_or_wake(&mut w, &mut e);
        }
        w.fs.remove(&["top", "o"]);
        w.fs.denied.push(LocalPath::from_strs(&["two"]));
        hint(&mut e, &["top"]);
        hint(&mut e, &["two"]);
        settle(&mut w, &mut e);
        let back = w.fs.exists(&["top", "p"]);
        w.fs.denied.clear();
        hint(&mut e, &["two"]);
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        let there: Vec<String> = w.remote.files().into_keys().collect();
        if back
            || there != ["one/k.txt", "two/m.txt"]
            || w.remote.id_at(&["top", "p"]).is_some()
            || w.fs.exists(&["top", "p"])
        {
            wrong.push((cut, full, late, back, there));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}

/// Other listings of a moment: the file moved out of `p` is open in a
/// program, or the folder `d` that `sub` went to is itself missing (the third
/// review's findings). `p` is not made again for either.
#[test]
fn e130_removed_behind_a_listing_of_a_moment() {
    let mut wrong = Vec::new();
    for cut in 0..40_usize {
        let (mut w, mut e) = synced(
            13_800 + cut as u64,
            VolumeRules::LINUX,
            &[
                (&["top", "p", "f.txt"], b"f"),
                (&["top", "q", "sub", "g.txt"], b"g"),
                (&["d", "k.txt"], b"k"),
            ],
        );
        e.notify(Event::OnlyAFullScanConfirms);
        w.fs.rename(&["top", "p", "f.txt"], &["top", "f.txt"]);
        w.fs.write(&["top", "f.txt"], b"written by a program");
        w.fs.in_use.push(LocalPath::from_strs(&["top", "f.txt"]));
        w.fs.rename(&["top", "q", "sub"], &["d", "s\\x"]);
        look(&mut w, &mut e);
        w.fs.remove(&["top", "p"]);
        w.fs.remove(&["top", "q"]);
        e.notify(Event::WatcherOverflow);
        for _ in 0..cut {
            step_or_wake(&mut w, &mut e);
        }
        w.fs.remove(&["d"]);
        look(&mut w, &mut e);
        let back = w.fs.exists(&["top", "p"]);
        w.fs.in_use.clear();
        look(&mut w, &mut e);
        let there: Vec<String> = w.remote.files().into_keys().collect();
        // `q` may be back while `sub` stands under a refused name; it goes
        // with nothing in it only where `d` was gone in the same look.
        if back || there != ["top/f.txt"] || w.remote.id_at(&["top", "p"]).is_some() {
            wrong.push((cut, back, there));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}
