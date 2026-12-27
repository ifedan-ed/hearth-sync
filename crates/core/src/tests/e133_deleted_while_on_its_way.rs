//! E133, the soak of 2026-12-27 (round 2 of 2+2+4 hours): a folder stood
//! under one of the engine's moving names, and Hearth deleted it before it
//! could go on. A folder in it was read (its files were just being removed),
//! and what was still there sat below a name that does not sync: it was held
//! "in a folder this device is moving". The folder waited for its files to
//! go, and the files for the folder to arrive.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::names::LocalPath;
use crate::tree::ProblemKind;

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
    one_on_its_way_on(seed, told, VolumeRules::LINUX)
}

fn one_on_its_way_on(
    seed: u64,
    told: bool,
    rules: VolumeRules,
) -> (World, Engine<MemStore>, String) {
    let (mut w, mut e) = synced(
        seed,
        rules,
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
            // Once its move is on Hearth, the file is deleted with the folder.
            let before = w.remote.files();
            let at = before.iter().find(|(_, b)| *b == b"keep").map(|(p, _)| p);
            let at = at.unwrap_or_else(|| panic!("{what}: lost: {before:?}"));
            let sent = at != "W/keep.txt";
            assert!(!sent || at.starts_with(['A', 'B']), "{what}: {at}");
            w.remote.client_delete(&["A"]);
            w.remote.client_delete(&["B"]);
            e.notify(Event::RemoteHint);
            the_folders_inside_are_read(&mut e, &name);
            settle(&mut w, &mut e);
            assert_eq!(moving(&w), None, "{what}: {:?}", w.fs.user_files().keys());
            let kept = w.remote.files().into_values().any(|b| b == b"keep");
            assert_eq!(kept, !sent, "{what}: {:?}", w.remote.files().keys());
            assert_converged(&w, &e);
        }
    }
}

fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    let cfg = e.config().clone();
    Engine::new(e.into_store(), cfg).expect("valid settings")
}

/// What the person wrote in it is on Hearth, once, and in a folder with a
/// name of its own.
fn the_persons_file_is_kept(w: &World, e: &Engine<MemStore>, what: &str) {
    assert_eq!(moving(w), None, "{what}: {:?}", w.fs.user_files().keys());
    let there = w.remote.files();
    let kept = there.values().filter(|b| *b == b"the person's").count();
    assert_eq!(kept, 1, "{what}: {there:?}");
    assert_converged(w, e);
}

/// The engine stops at any step after the deletion.
#[test]
fn e133_a_stop_while_a_deleted_folder_is_on_its_way() {
    for edited in [false, true] {
        for cut in 0..40 {
            let what = format!("edited {edited}, stopped after {cut} steps");
            let (mut w, mut e, name) = one_on_its_way(13_304, false);
            if edited {
                w.fs.write(&[name.as_str(), "sub", "1.txt"], b"the person's");
            }
            w.remote.client_delete(&["A"]);
            w.remote.client_delete(&["B"]);
            e.notify(Event::RemoteHint);
            for _ in 0..cut {
                let _ = step_or_wake(&mut w, &mut e);
            }
            e = restarted(e);
            settle(&mut w, &mut e);
            if edited {
                the_persons_file_is_kept(&w, &e, &what);
            } else {
                assert_eq!(moving(&w), None, "{what}");
                assert_eq!(w.fs.user_files().len(), 1, "{what}");
                assert_converged(&w, &e);
            }
        }
    }
}

/// Hearth is restored from a backup that does not have the folder: its
/// entry goes and its base with it.
#[test]
fn e133_hearth_restored_while_a_folder_is_on_its_way() {
    for cut in [0, 1, 3, 6, 10] {
        let what = format!("after {cut} steps");
        let (mut w, mut e, name) = one_on_its_way(13_305, false);
        w.fs.write(&[name.as_str(), "sub", "1.txt"], b"the person's");
        w.remote.client_delete(&["A"]);
        w.remote.client_delete(&["B"]);
        w.remote.new_epoch("restored");
        e.notify(Event::RemoteHint);
        for _ in 0..cut {
            let _ = step_or_wake(&mut w, &mut e);
        }
        settle(&mut w, &mut e);
        the_persons_file_is_kept(&w, &e, &what);
    }
}

/// A link stands at both names it could take: no plan sees a link.
#[test]
fn e133_a_link_has_the_name_it_would_take() {
    for told in [false, true] {
        let (mut w, mut e, name) = one_on_its_way(13_306, told);
        w.fs.write(&[name.as_str(), "sub", "1.txt"], b"the person's");
        w.remote.client_delete(&["A"]);
        w.remote.client_delete(&["B"]);
        for at in ["A", "B"] {
            if w.fs.exists(&[at]) {
                w.fs.remove(&[at]);
            }
            w.fs.symlink(&[at], "W");
        }
        e.notify(Event::RemoteHint);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(moving(&w), None, "told {told}");
        let there = w.remote.files();
        assert!(
            there.values().any(|b| b == b"the person's"),
            "told {told}: {there:?}"
        );
    }
}

/// Hearth gave it a name this device cannot hold before deleting it.
#[test]
fn e133_a_name_this_device_cannot_hold() {
    for edited in [false, true] {
        let what = format!("edited {edited}");
        let (mut w, mut e, name) = one_on_its_way_on(13_307, false, VolumeRules::WINDOWS);
        if edited {
            w.fs.write(&[name.as_str(), "sub", "1.txt"], b"the person's");
        }
        w.remote.client_move(&["A"], &["a:1"]);
        w.remote.client_move(&["B"], &["b:1"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.remote.client_delete(&["a:1"]);
        w.remote.client_delete(&["b:1"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        if edited {
            the_persons_file_is_kept(&w, &e, &what);
        } else {
            assert_eq!(moving(&w), None, "{what}");
            assert_converged(&w, &e);
        }
    }
}

/// Two files that trade names, one of them on its way, and Hearth deletes
/// more than the device removes without asking: "keep" keeps that one too.
/// With no question, one the person edited goes up again.
#[test]
fn e133_a_file_deleted_on_its_way() {
    for keep in [false, true] {
        let mut files: Vec<(Vec<String>, Vec<u8>)> = Vec::new();
        for n in ["x.txt", "y.txt", "1.txt", "2.txt", "3.txt"] {
            files.push((vec!["d".into(), n.into()], n.as_bytes().to_vec()));
        }
        let (mut w, e) = setup(13_308, VolumeRules::LINUX);
        let mut cfg = e.config().clone();
        cfg.mass_change_count = if keep { 2 } else { 100 };
        let mut e = Engine::new(e.into_store(), cfg).expect("valid settings");
        w.remote.client_write_new_files(&files);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.remote.client_move(&["d", "x.txt"], &["d", "t.txt"]);
        w.remote.client_move(&["d", "y.txt"], &["d", "x.txt"]);
        w.remote.client_move(&["d", "t.txt"], &["d", "y.txt"]);
        e.notify(Event::RemoteHint);
        let on_its_way = |w: &World| {
            let files = w.fs.files();
            let mut names = files.iter().filter_map(|f| f.path.0.last());
            names
                .find(|n| n.as_str().is_some_and(crate::names::is_moving_name))
                .map(crate::names::LocalName::display)
        };
        let mut steps = 0;
        while on_its_way(&w).is_none() {
            let _ = step_or_wake(&mut w, &mut e);
            steps += 1;
            assert!(steps < BOUND, "neither was parked");
        }
        let name = on_its_way(&w).expect("just seen");
        if !keep {
            w.fs.write(&["d", name.as_str()], b"the person's");
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        }
        for (path, _) in &files {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            w.remote.client_delete(&path);
        }
        e.notify(Event::RemoteHint);
        if keep {
            let mut steps = 0;
            let token = loop {
                if let StepOutcome::Paused(PauseReason::MassChange(v)) =
                    step_or_wake(&mut w, &mut e)
                {
                    break v.token;
                }
                steps += 1;
                assert!(steps < BOUND, "no question");
            };
            e.keep_mass_change(token).expect("ok");
        }
        settle(&mut w, &mut e);
        assert_eq!(on_its_way(&w), None, "keep {keep}");
        let kept = w.remote.files();
        assert_eq!(
            kept.len(),
            if keep { 5 } else { 1 },
            "keep {keep}: {kept:?}"
        );
        if !keep {
            assert!(kept.values().all(|b| b == b"the person's"), "{kept:?}");
        }
        assert_converged(&w, &e);
    }
}

/// The folder on its way is in a share, and the person removes the share's
/// folder from the device before Hearth deletes it: nothing is sent, the
/// device comes to rest, and the share's folder alone is listed.
#[test]
fn e133_the_shares_folder_is_removed_while_one_in_it_is_on_its_way() {
    let (mut w, mut e) = setup(13_309, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "team", "ada");
    for at in ["A", "B"] {
        w.remote.client_write(&["team", at, "1.txt"], at.as_bytes());
    }
    w.remote.client_write(&["team", "keep.txt"], b"keep");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for (from, to) in [("A", "C"), ("B", "A"), ("C", "B")] {
        w.remote.client_move(&["team", from], &["team", to]);
    }
    e.notify(Event::RemoteHint);
    let on_its_way = |w: &World| {
        let files = w.fs.files();
        let mut names = files.iter().filter_map(|f| f.path.0.get(1));
        names.any(|n| n.as_str().is_some_and(crate::names::is_moving_name))
    };
    let mut steps = 0;
    while !on_its_way(&w) {
        let _ = step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "neither was parked");
    }
    w.fs.remove(&["team"]);
    let from = w.remote.log.len();
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.remote.client_delete(&["team", "A"]);
    w.remote.client_delete(&["team", "B"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("move") || r == "make_folder"),
        "{asked:?}"
    );
    assert_eq!(
        w.remote.read_path(&["team", "keep.txt"]).as_deref(),
        Some(&b"keep"[..])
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
        vec![(ProblemKind::MountRootMissing, "team".to_owned())]
    );
}
