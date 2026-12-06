//! The thirteenth review of the core fixes (docs/reviews/2026-12-05-core-fixes-13.md):
//! its scenes of the engine author's area (B1, M1 to M3) as written
//! there; the others are the circles family's. Each prints what it found and asserts
//! what the guarantees ask; the review's logs hold the runs. They use no
//! item of the round under review, so the same file runs at 6b0b52f and
//! at e0fca72.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::store::Store;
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

/// B1 (F7, f2-begun-dropped declared unreachable): a share without a
/// trash on Hearth; another device removes five of its files, so the
/// device takes each off the disk (a share is Hearth's own storage: no
/// copy in the computer's trash since R55). The first removal of a
/// renamed file fails once: that removal waits, begun on the disk, for
/// its retry, while the engine goes on. The share leaves now. The
/// removal stays (`drop_held_of_mount` keeps a begun operation) and is
/// carried out; its mark must stay in the share's count (carried out
/// stays counted, the seventh review's M3).
#[test]
fn rc19_b1_a_departure_meets_a_removal_begun_on_the_disk() {
    use crate::ids::MountId;
    use crate::tree::{OpKind, OpState, Side};
    let mut w = World::new(19_031, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..8 {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    let mut e = Engine::new(store, cfg).expect("valid settings");
    settle(&mut w, &mut e);
    w.remote.mount_mut("team:1").trash = false;
    w.remote.mount_mut("team:1").versions = false;
    w.fs.fail_call = Some(("remove_temp", crate::fs::FsError::Io("busy".into())));
    for i in 0..5 {
        w.remote.client_delete(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let team = MountId("team:1".into());
    let mut begun = None;
    for _ in 0..2_000 {
        let ops = e.store().ops().expect("ok");
        if w.fs.fail_call.is_none()
            && let Some(o) = ops
                .iter()
                .find(|o| o.kind == OpKind::DeleteLocal && o.state != OpState::Planned)
        {
            begun = Some((o.id, o.node, o.state));
            break;
        }
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    println!("RC19 B1 begun {begun:?}");
    let (_, item, _) = begun.expect("a removal waits begun on the disk");
    println!(
        "RC19 B1 before: marks {:?} journal {:?}",
        e.store().mass_counted_nodes(&team, Side::Local),
        e.store()
            .ops()
            .expect("ok")
            .iter()
            .map(|o| (o.node, o.kind, o.state))
            .collect::<Vec<_>>()
    );
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    for _ in 0..50 {
        if e.store().mounts().expect("ok").iter().all(|m| m.id != team)
            || !e.store().ops().expect("ok").iter().any(|o| o.node == item)
        {
            break;
        }
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let marks = e
        .store()
        .mass_counted_nodes(&team, Side::Local)
        .expect("ok");
    let still = e
        .store()
        .ops()
        .expect("ok")
        .iter()
        .map(|o| (o.node, o.kind, o.state))
        .collect::<Vec<_>>();
    println!(
        "RC19 B1 after the departure: mounts {:?} marks {marks:?} journal {still:?} counts {:?}",
        e.store()
            .mounts()
            .expect("ok")
            .iter()
            .map(|m| m.id.clone())
            .collect::<Vec<_>>(),
        e.store().mass_counts()
    );
    assert!(
        !still.iter().any(|(n, _, _)| *n == item) && !w.fs.exists(&["Team", "t000.txt"]),
        "the removal begun on the disk is carried out"
    );
    assert!(
        marks.contains(&item),
        "a removal begun on the disk, carried out after the departure, lost its mark"
    );
}
