//! The fourteenth review (docs/reviews/2026-12-05-core-fixes-14.md): P5,
//! an `Aborting` upload meets its share leaving (the round's change of
//! `counts_of_a_departed_mount`). Uses nothing of the round, so it runs at
//! e0fca72 too.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::ids::MountId;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpState, ProblemKind, Side};

/// The listed problems, by kind and path.
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .iter()
        .map(|p| (p.kind, p.path.clone()))
        .collect()
}

/// P5 (judging the round's change of `counts_of_a_departed_mount`: an
/// `Aborting` operation now leaves with a departed mount). The share
/// `Team` with three files; uploads use sessions. The person edits
/// `t000` and `t001`; Hearth refuses `t000`'s finish 423 (its operation
/// is given up: `Aborting`, its session to abort) and refuses the abort
/// 503 for a while, so it waits `Aborting`; `t001` goes up. The share
/// leaves. Prints the marks and counts before and after, then the rest
/// after the abort is answered; asserts that no count of the departed
/// mount keeps a mark of the operation that was given up.
#[test]
// One scene in one place, as the review wrote it.
#[allow(clippy::too_many_lines)]
fn rc20_p5_an_aborting_upload_meets_its_share_leaving() {
    let mut w = World::new(20_120, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 4;
    cfg.chunk_size = 4;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..3 {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i} as it was").as_bytes(),
        );
    }
    let mut e = Engine::new(store, cfg).expect("ok");
    settle(&mut w, &mut e);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "upload_finish".into(),
        423,
        "locked".into(),
    ));
    for _ in 0..30 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "upload_abort".into(),
            503,
            "unavailable".into(),
        ));
    }
    w.fs.write(&["Team", "t000.txt"], b"t 0 edited here");
    w.fs.write(&["Team", "t001.txt"], b"t 1 edited here");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let team = MountId("team:1".into());
    let mut aborting = None;
    for _ in 0..3_000 {
        if let Some(o) = e
            .store()
            .ops()
            .expect("ok")
            .into_iter()
            .find(|o| o.state == OpState::Aborting)
        {
            aborting = Some((o.id, o.node, o.kind, o.counted_in.clone()));
            break;
        }
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    println!("RC20 P5 aborting {aborting:?}");
    let (_, node, _, _) = aborting.expect("an upload waits Aborting");
    let marks = |e: &Engine<MemStore>| {
        (
            e.store()
                .mass_counted_nodes(&team, Side::Remote)
                .expect("ok"),
            e.store().mass_counts().expect("ok"),
        )
    };
    println!(
        "RC20 P5 before the departure: {:?} journal {:?}",
        marks(&e),
        e.store()
            .ops()
            .expect("ok")
            .iter()
            .map(|o| (o.node, o.kind, o.state))
            .collect::<Vec<_>>()
    );
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    for _ in 0..200 {
        if e.store()
            .mounts()
            .expect("ok")
            .iter()
            .any(|m| m.id == team && !m.selected)
        {
            break;
        }
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let (after_marks, after_counts) = marks(&e);
    println!(
        "RC20 P5 after the departure: marks {after_marks:?} counts {after_counts:?} journal {:?}",
        e.store()
            .ops()
            .expect("ok")
            .iter()
            .map(|o| (o.node, o.kind, o.state))
            .collect::<Vec<_>>()
    );
    let log0 = w.remote.log.len();
    for i in 0..40 {
        let t0 = w.clock.now_ns();
        let out = step_or_wake(&mut w, &mut e);
        if out != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
        println!(
            "RC20 P5 step {i}: {out:?} clock +{} ms; asked {:?}; journal {:?}",
            (w.clock.now_ns() - t0) / 1_000_000,
            &w.remote.log[log0.max(w.remote.log.len().saturating_sub(4))..],
            e.store()
                .ops()
                .expect("ok")
                .iter()
                .map(|o| (o.node, o.kind, o.state, o.attempt, o.next_try_ns))
                .collect::<Vec<_>>()
        );
    }
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let tail: Vec<&String> = w.remote.log.iter().rev().take(12).collect();
    println!(
        "RC20 P5 last requests {tail:?}; faults left {}",
        w.remote.faults.len()
    );
    println!(
        "RC20 P5 at rest: {out:?}; marks {:?}; listed {:?}; journal {:?}",
        marks(&e),
        listed(&e),
        e.store()
            .ops()
            .expect("ok")
            .iter()
            .map(|o| (o.node, o.kind, o.state))
            .collect::<Vec<_>>()
    );
    assert_nothing_lost(
        &w,
        &[b"t 0 edited here", b"t 1 edited here", b"t 0 as it was"],
    );
    assert!(
        !after_marks.contains(&node),
        "the given-up upload's mark stayed in the departed share's count"
    );
    assert!(
        matches!(out, Settled::Idle { .. }),
        "did not come to rest: {out:?}"
    );
}

/// P7 (from P5's end): an upload with a session open (`Transferring`)
/// when its share leaves, the most common shape: the departure gives it
/// up (`drop_held_of_mount`: `Aborting`, its session to abort). Hearth
/// answers the abort at once. With the departure (`leave`) and without
/// (control: the person removes the edited file instead, so the upload
/// is given up as well): the run comes to rest, the journal empty, and
/// at rest nothing is sent but the wait.
#[test]
fn rc20_p7_an_upload_in_flight_when_its_share_leaves() {
    let mut failures = Vec::new();
    for leave in [true, false] {
        let mut w = World::new(20_121, VolumeRules::LINUX);
        let store = new_store(&mut w);
        let mut cfg = World::config(VolumeRules::LINUX);
        cfg.small_file_max = 4;
        cfg.chunk_size = 4;
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote
            .client_write(&["Team", "t000.txt"], b"t 0 as it was");
        let mut e = Engine::new(store, cfg).expect("ok");
        settle(&mut w, &mut e);
        for _ in 0..4 {
            w.remote.faults.push_back(Fault::RefuseRequest(
                "upload_chunk".into(),
                503,
                "unavailable".into(),
            ));
        }
        w.fs.write(&["Team", "t000.txt"], b"t 0 edited here, long enough");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        let mut found = false;
        for _ in 0..3_000 {
            if e.store()
                .ops()
                .expect("ok")
                .iter()
                .any(|o| o.state == OpState::Transferring)
            {
                found = true;
                break;
            }
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        assert!(found, "an upload in Transferring");
        if leave {
            w.remote.mount_mut("team:1").listed = false;
            e.notify(Event::RemoteHint);
        } else {
            w.fs.remove(&["Team", "t000.txt"]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        }
        let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let aborts = w.remote.log.iter().filter(|r| *r == "upload_abort").count();
        let journal: Vec<_> = e
            .store()
            .ops()
            .expect("ok")
            .iter()
            .map(|o| (o.node, o.kind, o.state))
            .collect();
        println!(
            "RC20 P7 leave {leave}: {out:?}; upload_abort sent {aborts} times; journal {journal:?}; listed {:?}",
            listed(&e)
        );
        if !matches!(out, Settled::Idle { .. }) || !journal.is_empty() {
            failures.push(leave);
        }
    }
    assert!(
        failures.is_empty(),
        "did not come to rest (leave): {failures:?}"
    );
}

/// P8 (from the search's cases with a share leaving and plain moves, e.g.
/// #20879 and #9973): home's `a/p` and the share's `Team/s/v` synced; the
/// person moves `a/p` into `Team/s/v` as `m1` (a move into a share:
/// a copy there and a removal here, E58); the share leaves (variant 0:
/// before the engine has seen the move; 1: after `steps` steps). The run
/// comes to rest, nothing `Stuck`, nothing lost, every difference listed.
#[test]
fn rc20_p8_a_folder_moved_into_a_share_that_leaves() {
    let mut failures = Vec::new();
    for steps in [0usize, 2, 5, 10, 25] {
        let mut w = World::new(20_130, VolumeRules::LINUX);
        let store = new_store(&mut w);
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        w.remote.client_write(&["a", "f.txt"], b"a");
        w.remote.client_write(&["a", "p", "f.txt"], b"p");
        w.remote.client_write(&["Team", "s", "v", "f.txt"], b"v");
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e);
        w.fs.rename(&["a", "p"], &["Team", "s", "v", "m1"]);
        e.notify(Event::WatcherOverflow);
        for _ in 0..steps {
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        w.remote.mount_mut("share:1").listed = false;
        e.notify(Event::RemoteHint);
        let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let obs = e.observe().expect("ok");
        let i10 = guarantees::i10_problems_listed(&obs);
        let p = listed(&e);
        println!(
            "RC20 P8 after {steps} steps: {out:?}; listed {p:?}; I10 {i10:?}; disk {:?}; hearth {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>()
        );
        assert_nothing_lost(&w, &[b"a", b"p", b"v"]);
        if !matches!(out, Settled::Idle { .. })
            || p.iter().any(|(k, _)| *k == ProblemKind::Stuck)
            || !i10.is_empty()
        {
            failures.push(steps);
        }
    }
    assert!(failures.is_empty(), "failed after steps {failures:?}");
}

/// The fourteenth review's F7 (its search's case 154, seed 949418,
/// traced): Hearth removes `d`, whose `y.txt` the person had edited, so
/// the device keeps `d` and makes it again on Hearth; that making is
/// refused 423 `locked` (listed, for R46's slow retry). `x.txt`, not
/// edited, goes from the device as Hearth removed it, and that removal's
/// end marks `d` to be planned again; then the engine stops and starts.
/// The making is not sent again, unchanged, before the slow period has
/// passed (R46, E23); once it has, it goes once more.
#[test]
fn rc20_f7_a_locked_folder_making_waits_for_its_slow_retry() {
    let (mut w, mut e) = synced(
        20_140,
        VolumeRules::LINUX,
        &[(&["d", "x.txt"], b"x"), (&["d", "y.txt"], b"y")],
    );
    w.fs.write(&["d", "y.txt"], b"y edited here");
    w.remote.client_delete(&["d"]);
    for _ in 0..3 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "make_folder".into(),
            423,
            "locked".into(),
        ));
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    let made = |w: &World| {
        w.remote.log[from..]
            .iter()
            .filter(|r| *r == "make_folder")
            .count()
    };
    for _ in 0..400 {
        if made(&w) > 0 && !w.fs.exists(&["d", "x.txt"]) {
            break;
        }
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(
        !w.fs.exists(&["d", "x.txt"]),
        "x.txt went as Hearth removed it"
    );
    // And across a stop: the hold is the listing's, which is durable.
    let cfg = e.config().clone();
    let mut e = Engine::new(e.into_store(), cfg).expect("valid settings");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    for _ in 0..200 {
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert_eq!(
        made(&w),
        1,
        "sent again before its slow retry: {:?}",
        &w.remote.log[from..]
    );
    assert!(w.remote.repeated.is_empty(), "{:?}", w.remote.repeated);
    w.remote.faults.clear();
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(matches!(out, Settled::Idle { .. }), "{out:?}");
    assert_eq!(made(&w), 2, "tried once more at its slow retry");
    assert_eq!(
        w.remote.read_path(&["d", "y.txt"]).as_deref(),
        Some(&b"y edited here"[..])
    );
    assert!(w.remote.repeated.is_empty(), "{:?}", w.remote.repeated);
}
