//! The twelfth review of the core fixes (docs/reviews/2026-12-05-core-fixes-12.md):
//! its scenes as written there. Each prints what it found; the review's
//! logs hold the runs. They use no item of the round under review, so
//! that the same file runs at ee790c3 and at 6b0b52f.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpRow};

/// Home's `h` with eight files and `k` with twelve, the share `Team` with
/// `x/t000..t004` and twelve more of its own; absolute threshold 6;
/// synced.
fn world(seed: u64) -> (World, Engine<MemStore>) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..8 {
        w.remote
            .client_write(&["h", &format!("h{i:03}.txt")], format!("h {i}").as_bytes());
    }
    for i in 0..12 {
        w.remote
            .client_write(&["k", &format!("k{i:03}.txt")], format!("k {i}").as_bytes());
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    for i in 0..5 {
        w.remote.client_write(
            &["Team", "x", &format!("x{i:03}.txt")],
            format!("x {i}").as_bytes(),
        );
    }
    let mut e = Engine::new(store, cfg).expect("valid settings");
    settle(&mut w, &mut e);
    (w, e)
}

fn ops_of(e: &Engine<MemStore>, kind: OpKind) -> Vec<OpRow> {
    e.store()
        .ops()
        .expect("readable")
        .into_iter()
        .filter(|o| o.kind == kind)
        .collect()
}

/// Steps without waking timers until `f` holds; whether it did.
fn step_until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    mut f: impl FnMut(&World, &Engine<MemStore>) -> bool,
) -> bool {
    for _ in 0..2_000 {
        if f(w, e) {
            return true;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            _ => return f(w, e),
        }
    }
    f(w, e)
}

// ----- (b) a departed mount and the counts its changes were planned in -----

// ----- (c) a wait for any operation under load -----

// ----- N5's other half: a new file moved to another folder between tries -----

/// F-F. A new `d/a.txt`'s creation is refused 503 once; before the retry
/// the person moves it to `e/a.txt` (same name, another folder) and writes
/// a new `d/a.txt`. Planned again from where it is: two creations in all,
/// each file where the person has it, nothing listed.
#[test]
fn rc18_a_new_file_moved_to_another_folder_between_two_tries() {
    let (mut w, mut e) = synced(
        18_006,
        VolumeRules::LINUX,
        &[(&["d", "x.txt"], b"x"), (&["e", "y.txt"], b"y")],
    );
    w.remote.faults.push_back(Fault::RefuseRequest(
        "create_file".into(),
        503,
        "unavailable".into(),
    ));
    w.fs.write(&["d", "a.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut tried = false;
    for _ in 0..200 {
        e.step(&mut w.env()).expect("ok");
        tried = e
            .store()
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::UploadNew && o.attempt > 0);
        if tried {
            break;
        }
    }
    assert!(tried, "the creation was refused once");
    let from = w.remote.log.len();
    w.fs.rename(&["d", "a.txt"], &["e", "a.txt"]);
    w.fs.write(&["d", "a.txt"], b"second");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["e"])));
    settle(&mut w, &mut e);
    let log: Vec<String> = w.remote.log[from..].to_vec();
    let created = log.iter().filter(|r| *r == "create_file").count();
    println!(
        "RC18 F requests after the move: {log:?}; hearth d/a {:?} e/a {:?}; device {:?}",
        w.remote.read_path(&["d", "a.txt"]),
        w.remote.read_path(&["e", "a.txt"]),
        w.fs.user_files()
    );
    assert_eq!(
        w.remote.read_path(&["e", "a.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"second"[..])
    );
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_empty(&e.observe().expect("ok").problems);
    assert_eq!(created, 2, "{log:?}");
}

// ----- (e) a refused creation at the top of home and of a share -----

/// F-G. A new file at the top of home and one at the top of the share
/// Team, each creation refused 503 once: the retry (planned again or
/// sent again) ends in one file each on Hearth, a bounded run, nothing
/// listed; at most two creations each.
#[test]
fn rc18_a_refused_creation_at_the_top_of_a_mount() {
    let (mut w, mut e) = world(18_007);
    for _ in 0..2 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "create_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    let from = w.remote.log.len();
    w.fs.write(&["top.txt"], b"top");
    w.fs.write(&["Team", "top.txt"], b"team top");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    let created = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "create_file")
        .count();
    println!("RC18 G {r:?}: create_file {created}");
    assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_empty(&e.observe().expect("ok").problems);
    assert!(created <= 4, "{created} creations for two files");
}

// ----- (e) the stale-plan guard of `op_move_local`, counted by operations -----

// ----- The engine author's scenes for the twelfth review's F7 -----

/// F7 (n5-parent): a new `d/a.txt`'s creation is refused 503 once; before
/// the retry the person moves it, as it is, to `e/a.txt`. Nothing was
/// made, and the file is not where its creation was planned: it is
/// planned again from where it is, and created there, once. Sent at the
/// folder it left (the name and content alone checked), it was created in
/// `d` and then moved on Hearth: a create and a move where one create
/// does.
#[test]
fn rc18_f7_a_new_file_moved_as_it_is_between_two_tries_is_created_where_it_is() {
    let (mut w, mut e) = synced(
        18_101,
        VolumeRules::LINUX,
        &[(&["d", "x.txt"], b"x"), (&["e", "y.txt"], b"y")],
    );
    w.remote.faults.push_back(Fault::RefuseRequest(
        "create_file".into(),
        503,
        "unavailable".into(),
    ));
    w.fs.write(&["d", "a.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let tried = step_until(&mut w, &mut e, |_, e| {
        ops_of(e, OpKind::UploadNew).iter().any(|o| o.attempt > 0)
    });
    assert!(tried, "the creation was refused once");
    let from = w.remote.log.len();
    w.fs.rename(&["d", "a.txt"], &["e", "a.txt"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["e"])));
    settle(&mut w, &mut e);
    let log: Vec<String> = w.remote.log[from..].to_vec();
    assert_eq!(
        (
            log.iter().filter(|r| *r == "create_file").count(),
            log.iter().filter(|r| *r == "move").count()
        ),
        (1, 0),
        "{log:?}"
    );
    assert_eq!(
        w.remote.read_path(&["e", "a.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_converged(&w, &e);
}
