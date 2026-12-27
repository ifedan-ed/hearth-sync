//! E133, the soak of 2026-12-27 (round 2 of 2+2+4 hours): a folder stood
//! under one of the engine's moving names, and Hearth deleted it before it
//! could go on. A folder in it was read (its files were just being removed),
//! and what was still there sat below a name that does not sync: it was held
//! "in a folder this device is moving". The folder waited for its files to
//! go, and the files for the folder to arrive.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// The folder at the root under one of the engine's moving names, if any.
fn moving(w: &World) -> Option<String> {
    let files = w.fs.files();
    let mut tops = files
        .iter()
        .filter(|f| f.path.0.len() > 1)
        .map(|f| f.path.0[0].display());
    tops.find(|n| crate::names::is_moving_name(n))
}

/// Two folders that trade names on Hearth, one of them on its way.
fn one_on_its_way(seed: u64, told: bool) -> (World, Engine<MemStore>, String) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[
            (&["A", "sub", "1.txt"], b"a1"),
            (&["A", "sub", "2.txt"], b"a2"),
            (&["A", "sub", "deep", "3.txt"], b"a3"),
            (&["B", "sub", "1.txt"], b"b1"),
            (&["B", "sub", "2.txt"], b"b2"),
            (&["B", "sub", "deep", "3.txt"], b"b3"),
            (&["W", "keep.txt"], b"keep"),
        ],
    );
    if told {
        e.notify(Event::OnlyAFullScanConfirms);
        settle(&mut w, &mut e);
    }
    w.remote.client_move(&["A"], &["C"]);
    w.remote.client_move(&["B"], &["A"]);
    w.remote.client_move(&["C"], &["B"]);
    e.notify(Event::RemoteHint);
    for _ in 0..BOUND {
        if let Some(name) = moving(&w) {
            return (w, e, name);
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    panic!("neither was parked");
}

fn the_folders_inside_are_read(e: &mut Engine<MemStore>, name: &str) {
    for at in [&[name, "sub"][..], &[name, "sub", "deep"], &[name]] {
        e.notify(Event::FolderChanged(LocalPath::from_strs(at)));
    }
}

/// Both are deleted on Hearth, and the folders inside the one on its way are
/// read after each number of steps.
#[test]
fn e133_deleted_on_hearth_while_on_its_way() {
    for told in [false, true] {
        for cut in 0..60 {
            let what = format!("told {told}, read after {cut} steps");
            let (mut w, mut e, name) = one_on_its_way(13_300, told);
            w.remote.client_delete(&["A"]);
            w.remote.client_delete(&["B"]);
            e.notify(Event::RemoteHint);
            for _ in 0..cut {
                let _ = step_or_wake(&mut w, &mut e);
            }
            the_folders_inside_are_read(&mut e, &name);
            settle(&mut w, &mut e);
            assert_eq!(moving(&w), None, "{what}");
            let problems = e.observe().expect("observable").problems;
            assert!(problems.is_empty(), "{what}: {problems:?}");
            assert_eq!(w.fs.user_files().len(), 1, "{what}");
            assert!(!w.fs.exists(&[name.as_str()]), "{what}: left behind");
            assert_converged(&w, &e);
        }
    }
}

/// It arrives: what is in it is where it was, and nothing is deleted.
#[test]
fn e133_read_inside_while_on_its_way() {
    for told in [false, true] {
        for cut in 0..12 {
            let what = format!("told {told}, read after {cut} steps");
            let (mut w, mut e, name) = one_on_its_way(13_301, told);
            let from = w.remote.log.len();
            for _ in 0..cut {
                let _ = step_or_wake(&mut w, &mut e);
            }
            the_folders_inside_are_read(&mut e, &name);
            settle(&mut w, &mut e);
            assert_eq!(moving(&w), None, "{what}");
            let deletes = w.remote.log[from..].iter();
            let deletes: Vec<_> = deletes.filter(|r| r.starts_with("delete")).collect();
            assert!(deletes.is_empty(), "{what}: {deletes:?}");
            assert_eq!(w.remote.files().len(), 7, "{what}");
            assert_converged(&w, &e);
        }
    }
}

/// The person changes a file in it, adds one or removes one, while Hearth
/// deletes the folder: no work of theirs is lost, and nothing goes on for
/// good.
#[test]
fn e133_the_persons_work_in_a_folder_deleted_on_its_way() {
    for case in 0..8_u64 {
        for cut in [0, 2, 5, 10, 20] {
            let (told, act) = (case & 1 != 0, case >> 1);
            let what = format!("told {told}, act {act}, after {cut} steps");
            let (mut w, mut e, name) = one_on_its_way(13_302, told);
            w.remote.client_delete(&["A"]);
            w.remote.client_delete(&["B"]);
            e.notify(Event::RemoteHint);
            for _ in 0..cut {
                let _ = step_or_wake(&mut w, &mut e);
            }
            let on = name.as_str();
            if !w.fs.exists(&[on, "sub"]) {
                continue;
            }
            match act {
                0 => w.fs.write(&[on, "sub", "1.txt"], b"the person's"),
                1 => w.fs.write(&[on, "sub", "new.txt"], b"the person's"),
                2 => w.fs.write(&[on, "new.txt"], b"the person's"),
                _ => {
                    if w.fs.exists(&[on, "sub", "2.txt"]) {
                        w.fs.remove(&[on, "sub", "2.txt"]);
                    }
                }
            }
            the_folders_inside_are_read(&mut e, &name);
            settle(&mut w, &mut e);
            assert_eq!(moving(&w), None, "{what}: {:?}", w.fs.user_files().keys());
            let there = w.remote.files();
            let kept: Vec<_> = there
                .iter()
                .filter(|(_, b)| *b == b"the person's")
                .collect();
            assert_eq!(kept.len(), usize::from(act < 3), "{what}: {there:?}");
            let named = kept.iter().all(|(p, _)| p.starts_with(['A', 'B']));
            assert!(named, "{what}: under a name of its own: {there:?}");
            let problems = e.observe().expect("observable").problems;
            assert!(problems.is_empty(), "{what}: {problems:?}");
            assert_converged(&w, &e);
        }
    }
}

/// The person moves a file from elsewhere into it, and Hearth deletes both.
#[test]
fn e133_a_file_moved_into_a_folder_deleted_on_its_way() {
    for told in [false, true] {
        for cut in [0, 2, 5, 10, 20] {
            let what = format!("told {told}, after {cut} steps");
            let (mut w, mut e, name) = one_on_its_way(13_303, told);
            w.fs.rename(&["W", "keep.txt"], &[name.as_str(), "sub", "keep.txt"]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
            for _ in 0..cut {
                let _ = step_or_wake(&mut w, &mut e);
            }
            w.remote.client_delete(&["A"]);
            w.remote.client_delete(&["B"]);
            e.notify(Event::RemoteHint);
            the_folders_inside_are_read(&mut e, &name);
            settle(&mut w, &mut e);
            assert_eq!(moving(&w), None, "{what}: {:?}", w.fs.user_files().keys());
            let kept = w.remote.files().into_values().any(|b| b == b"keep");
            assert!(kept, "{what}: {:?}", w.remote.files().keys());
            assert_converged(&w, &e);
        }
    }
}
