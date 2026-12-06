//! The thirteenth review of the core fixes (docs/reviews/2026-12-05-core-fixes-13.md):
//! its scenes of the engine author's area (B1, M1 to M3) as written
//! there; the others are the circles family's. Each prints what it found and asserts
//! what the guarantees ask; the review's logs hold the runs. They use no
//! item of the round under review, so the same file runs at 6b0b52f and
//! at e0fca72.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .iter()
        .map(|p| (p.kind, p.path.clone()))
        .collect()
}

/// Runs to rest; prints the outcome, the steps, what is listed, the two
/// trees, the journal, and the I8/I10 findings.
fn report(tag: &str, w: &mut World, e: &mut Engine<MemStore>) -> Settled {
    let out = run_to_idle(e, w, BOUND).expect("no store failure");
    let obs = e.observe().expect("ok");
    println!("RC19 {tag} outcome {out:?}");
    println!("RC19 {tag} listed {:?}", listed(e));
    println!(
        "RC19 {tag} disk {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>()
    );
    println!(
        "RC19 {tag} hearth {:?}",
        w.remote.files().keys().collect::<Vec<_>>()
    );
    println!(
        "RC19 {tag} ops {:?}",
        obs.ops.iter().map(|o| (o.node, o.kind)).collect::<Vec<_>>()
    );
    println!("RC19 {tag} I10 {:?}", guarantees::i10_problems_listed(&obs));
    out
}

/// M1 (F3's merge against I1/I2): case 97501 of the twelfth review, and
/// the person also edits `q`'s file where it now stands. The edit must
/// survive (on Hearth or as a conflict copy) and both sides settle.
#[test]
fn rc19_m1_the_merged_folder_with_an_edited_child() {
    let (mut w, mut e) = setup(681_109, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    for (i, p) in [
        &["a"][..],
        &["a", "p"],
        &["a", "p", "q"],
        &["b"],
        &["b", "r"],
        &["c"],
        &["Team", "s"],
    ]
    .iter()
    .enumerate()
    {
        let mut f = p.to_vec();
        f.push("f.txt");
        w.remote.client_write(&f, format!("initial {i}").as_bytes());
    }
    settle(&mut w, &mut e);
    w.fs.rename(&["a", "p", "q"], &["Team", "s", "m2"]);
    w.fs.rename(&["b", "r"], &["c", "m4"]);
    w.fs.rename(&["a", "p"], &["c", "m4", "m1"]);
    w.fs.write(
        &["Team", "s", "m2", "f.txt"],
        b"q's file, edited on the device",
    );
    w.remote.client_move(&["a", "p", "q"], &["a", "m2"]);
    w.remote.client_delete(&["a", "p"]);
    w.remote.client_move(&["a", "m2"], &["Team", "s", "m2"]);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let out = report("M1", &mut w, &mut e);
    assert!(matches!(out, Settled::Idle { .. }), "{out:?}");
    assert_nothing_lost(&w, &[b"q's file, edited on the device", b"initial 2"]);
    assert_converged(&w, &e);
}

/// M2 (F3's merge against I11): case 97501, the engine stopped (its store
/// kept as it was durable, the disk as it was) after each step in turn
/// up to the 80th, and started again. Every run settles with nothing
/// lost.
#[test]
fn rc19_m2_the_merged_folder_with_a_crash_at_every_step() {
    for k in 1..=80usize {
        let (mut w, mut e) = setup(681_109, VolumeRules::LINUX);
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        for (i, p) in [
            &["a"][..],
            &["a", "p"],
            &["a", "p", "q"],
            &["b"],
            &["b", "r"],
            &["c"],
            &["Team", "s"],
        ]
        .iter()
        .enumerate()
        {
            let mut f = p.to_vec();
            f.push("f.txt");
            w.remote.client_write(&f, format!("initial {i}").as_bytes());
        }
        settle(&mut w, &mut e);
        w.fs.rename(&["a", "p", "q"], &["Team", "s", "m2"]);
        w.fs.rename(&["b", "r"], &["c", "m4"]);
        w.fs.rename(&["a", "p"], &["c", "m4", "m1"]);
        w.remote.client_move(&["a", "p", "q"], &["a", "m2"]);
        w.remote.client_delete(&["a", "p"]);
        w.remote.client_move(&["a", "m2"], &["Team", "s", "m2"]);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        for _ in 0..k {
            step_or_wake(&mut w, &mut e);
        }
        let mut store = e.into_store();
        store.lose_unsynced(0);
        w.fs.power_cut();
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        assert!(
            matches!(out, Settled::Idle { .. }),
            "cut after {k}: {out:?}"
        );
        let held: Vec<Vec<u8>> = (0..7)
            .map(|i| format!("initial {i}").into_bytes())
            .collect();
        let held: Vec<&[u8]> = held.iter().map(Vec::as_slice).collect();
        assert_nothing_lost(&w, &held);
        assert_converged(&w, &e);
        assert_empty(&listed(&e));
    }
    println!("RC19 M2 80 cuts settled");
}

/// M3 (F3's merge against I12): case 97501 with the state database lost
/// right after both sides changed. Nothing is lost.
#[test]
fn rc19_m3_the_merged_folder_with_the_database_lost() {
    let (mut w, mut e) = setup(681_109, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    for (i, p) in [
        &["a"][..],
        &["a", "p"],
        &["a", "p", "q"],
        &["b"],
        &["b", "r"],
        &["c"],
        &["Team", "s"],
    ]
    .iter()
    .enumerate()
    {
        let mut f = p.to_vec();
        f.push("f.txt");
        w.remote.client_write(&f, format!("initial {i}").as_bytes());
    }
    settle(&mut w, &mut e);
    w.fs.rename(&["a", "p", "q"], &["Team", "s", "m2"]);
    w.fs.rename(&["b", "r"], &["c", "m4"]);
    w.fs.rename(&["a", "p"], &["c", "m4", "m1"]);
    w.remote.client_move(&["a", "p", "q"], &["a", "m2"]);
    w.remote.client_delete(&["a", "p"]);
    w.remote.client_move(&["a", "m2"], &["Team", "s", "m2"]);
    for _ in 0..6 {
        step_or_wake(&mut w, &mut e);
    }
    drop(e);
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    let out = report("M3", &mut w, &mut e);
    assert!(matches!(out, Settled::Idle { .. }), "{out:?}");
    let held: Vec<Vec<u8>> = (0..7)
        .map(|i| format!("initial {i}").into_bytes())
        .collect();
    let held: Vec<&[u8]> = held.iter().map(Vec::as_slice).collect();
    assert_nothing_lost(&w, &held);
}
