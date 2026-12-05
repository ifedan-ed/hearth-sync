//! The twelfth review's scenes of the circle rules (docs/reviews/
//! 2026-12-05-core-fixes-12.md in the review's branch): C (a wait for any
//! operation under 300 downloads, N1), D (a deep chain flattened into its
//! deepest folder, F2: the cost of the walk on Hearth's side), H (a folder
//! waiting behind one held open, F5) and I (a wait for a folder whose move
//! meets a name on Hearth, N5). The review's other scenes are the engine
//! author's (`rc18_probes`).

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::ids::NodeId;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, ProblemKind};

/// The node at a path on the disk.
fn node_at(e: &Engine<MemStore>, path: &str) -> NodeId {
    e.observe()
        .expect("observable")
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().map(LocalPath::display).as_deref() == Some(path))
        .unwrap_or_else(|| panic!("no node at {path}"))
        .node
}

/// The listed problems, by kind and path.
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .iter()
        .map(|p| (p.kind, p.path.clone()))
        .collect()
}

/// C (N1). `a/b` synced. On the device `b` goes to the top and `a` into
/// it, so `a`'s move waits on Hearth for `b`'s (a wait for any operation
/// to end). `b`'s move is refused 503 twenty times while Hearth brings 300
/// new files. Counts how often `a` is woken (each wake plans it again,
/// and with it the walk of F2), and checks the end.
#[test]
fn a_wait_for_any_operation_under_300_downloads() {
    let (mut w, mut e) = synced(
        18_003,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
    );
    let a = node_at(&e, "a");
    for _ in 0..20 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "move".into(),
            503,
            "unavailable".into(),
        ));
    }
    w.fs.rename(&["a", "b"], &["b"]);
    w.fs.rename(&["a"], &["b", "a"]);
    let files: Vec<(Vec<String>, Vec<u8>)> = (0..300)
        .map(|i| {
            (
                vec!["z".to_owned(), format!("z{i:03}.txt")],
                format!("z {i}").into_bytes(),
            )
        })
        .collect();
    w.remote.client_write_new_files(&files);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let (mut woken, mut was, mut steps) = (0usize, false, 0usize);
    for _ in 0..200_000 {
        let dirty = e
            .store()
            .dirty(None, usize::MAX)
            .expect("readable")
            .contains(&a);
        if dirty && !was {
            woken += 1;
        }
        was = dirty;
        steps += 1;
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked && w.remote.faults.is_empty() {
            break;
        }
    }
    println!("CIRCLE C a woken {woken} times in {steps} steps under 300 downloads");
    settle(&mut w, &mut e);
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
}

/// D's world: `g0/g1/.../g{k}`, a file in each, and `w` at the top,
/// synced. Hearth moves `w` into `g{k}`; on the device `g{k}` goes into
/// `w` and every other `g{i}` into `g{k}` (the chain flattened into its
/// deepest folder). Every `g{i}` would then go into itself on Hearth, and
/// the walk asks of each folder on its way whether that folder's own move
/// will be sent. Runs to rest; how long it took and whether it converged
/// with nothing listed.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, `k` the depth.
#[allow(clippy::many_single_char_names)]
fn flatten(k: usize) -> (std::time::Duration, bool) {
    let names: Vec<String> = (0..=k).map(|i| format!("g{i}")).collect();
    let path = |n: usize| -> Vec<&str> { names[..=n].iter().map(String::as_str).collect() };
    let mut files: Vec<(Vec<String>, Vec<u8>)> = (0..=k)
        .map(|i| {
            let mut p: Vec<String> = names[..=i].to_vec();
            p.push("f.txt".into());
            (p, format!("f {i}").into_bytes())
        })
        .collect();
    files.push((vec!["w".into(), "w.txt".into()], b"w".to_vec()));
    let (mut w, mut e) = setup(18_004, VolumeRules::LINUX);
    w.remote.client_write_new_files(&files);
    settle(&mut w, &mut e);
    let mut deep: Vec<&str> = path(k);
    deep.push("w");
    w.remote.client_move(&["w"], &deep);
    w.fs.rename(&path(k), &["w", names[k].as_str()]);
    for i in (0..k).rev() {
        w.fs.rename(&path(i), &["w", names[k].as_str(), names[i].as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let t = std::time::Instant::now();
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let took = t.elapsed();
    let ok = matches!(r, Settled::Idle { .. })
        && w.fs.user_files() == w.remote.files()
        && listed(&e).is_empty();
    (took, ok)
}

/// D (F2). The walk asked each folder on its way about its own move,
/// which asked the same of the folders below it: twice the time for every
/// level (24.8 s at k = 24 in a release build, half an hour at 30). Each
/// chain up to 40 deep must converge, each in well under the time a pass
/// may take (5 s here, in a debug build on a shared machine; the measured
/// figures are in docs/performance.md).
#[test]
fn a_deep_chain_flattened_into_its_deepest_folder() {
    for k in (6..=40).step_by(2) {
        let (took, ok) = flatten(k);
        println!("CIRCLE D k={k}: {took:?} to rest, converged {ok}");
        assert!(ok, "k={k}: not converged");
        assert!(
            took < std::time::Duration::from_secs(5),
            "k={k}: {took:?} to rest"
        );
    }
}

/// D, timed for the record (run by name, in a release build on a machine
/// that measures time): k = 10 to 40 by 5.
#[test]
#[ignore = "timings for docs/performance.md: run by name"]
fn a_deep_chain_flattened_timed() {
    for k in (10..=40).step_by(5) {
        let mut best = std::time::Duration::MAX;
        for _ in 0..3 {
            let (took, ok) = flatten(k);
            assert!(ok, "k={k}: not converged");
            best = best.min(took);
        }
        println!("CIRCLE D timed k={k}: best of three {best:?} to rest");
    }
}

/// H (F5). The person moves `b` into `a`; Hearth moves `c` into `b` and
/// `a` into the moved `c`. `b` is held open by another program for good,
/// at its place before and after `a`'s move, so it stays, listed
/// `in_use`. `c` cannot go into `b` while `b` is inside it, and waits.
/// That wait is behind `b`'s listing: `c` is inside it (E10), never listed
/// `Stuck` as a fault of the engine's reasoning; and over two days of the
/// engine's timers its move is planned a few times at most.
#[test]
fn a_folder_waiting_behind_one_held_open_is_inside_its_listing() {
    let rules = VolumeRules::LINUX;
    let mut w = World::new(5, rules);
    let deep: [&[&str]; 6] = [
        &["a"],
        &["a", "p"],
        &["a", "p", "q"],
        &["b"],
        &["b", "r"],
        &["c"],
    ];
    for (i, p) in deep.iter().enumerate() {
        let mut f: Vec<&str> = p.to_vec();
        f.push("f.txt");
        w.remote.client_write(&f, format!("initial {i}").as_bytes());
    }
    let mut e = Engine::new(new_store(&mut w), World::config(rules)).expect("valid settings");
    settle(&mut w, &mut e);
    w.fs.rename(&["b"], &["a", "m3"]);
    w.remote.client_move(&["c"], &["b", "m5"]);
    w.remote.client_move(&["a"], &["b", "m5", "m0"]);
    w.fs.in_use.push(LocalPath::from_strs(&["a", "m3"]));
    w.fs.in_use.push(LocalPath::from_strs(&["c", "m0", "m3"]));
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let c = node_at(&e, "c");
    let until = w.clock.now_ns() + 2 * 86_400 * 1_000_000_000;
    let mut ids = BTreeSet::new();
    for _ in 0..BOUND {
        if w.clock.now_ns() > until {
            break;
        }
        step_or_wake(&mut w, &mut e);
        e.wait_remote(&mut w.env(), 0).expect("ok");
        for o in e.store().ops().expect("readable") {
            if o.node == c && o.kind == OpKind::MoveLocal {
                ids.insert(o.id);
            }
        }
    }
    let problems = listed(&e);
    assert!(ids.len() <= 3, "c's move planned {} times", ids.len());
    assert!(
        !problems.iter().any(|(k, _)| *k == ProblemKind::Stuck),
        "a wait behind an open file listed as a fault: {problems:?}"
    );
    assert!(
        problems.contains(&(ProblemKind::InUse, "c/m0/m3".into())),
        "{problems:?}"
    );
}

/// I (N5). `a/b` synced. On the device `b` goes to the top and `a` into
/// it; `b`'s move to the top then meets, on Hearth, a new folder `b`
/// (variant 0), a new file `b` (1), or a refusal 403 of every move (2).
/// `a`'s move waits for `b`'s. Whatever becomes of `b`, `a` is never
/// listed `Stuck`: it goes, or waits inside `b`'s listing.
#[test]
fn a_wait_for_a_folder_whose_move_meets_a_name_on_hearth() {
    for variant in 0..3 {
        let (mut w, mut e) = synced(
            18_009,
            VolumeRules::LINUX,
            &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
        );
        w.fs.rename(&["a", "b"], &["b"]);
        w.fs.rename(&["a"], &["b", "a"]);
        match variant {
            0 => w.remote.client_write(&["b", "x.txt"], b"hearth's b"),
            1 => w.remote.client_write(&["b"], b"a file named b"),
            _ => {
                for _ in 0..1_000 {
                    w.remote.faults.push_back(Fault::RefuseRequest(
                        "move".into(),
                        403,
                        "no_permission".into(),
                    ));
                }
            }
        }
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let problems = listed(&e);
        assert!(
            !problems.iter().any(|(k, _)| *k == ProblemKind::Stuck),
            "variant {variant}: listed Stuck: {problems:?}"
        );
    }
}

/// J, the rule beside F5: a move to a name Hearth refuses is not sent.
/// `a/b` synced. The person moves `b` to the top under a name Hearth
/// refuses (a `\` in it), and `a` into it. `b` is listed and keeps its
/// place on Hearth; `a`'s move would put `a` into itself there, and with
/// no move on the way that will be sent, Hearth's place wins for it. It
/// waited for `b`'s move instead and was listed `Stuck`.
#[test]
fn a_move_into_a_folder_whose_name_hearth_refuses_is_undone() {
    let (mut w, mut e) = synced(
        18_010,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
    );
    w.fs.rename(&["a", "b"], &["b\\x"]);
    w.fs.rename(&["a"], &["b\\x", "a"]);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let problems = listed(&e);
    assert_eq!(problems, vec![(ProblemKind::NameRefused, "b\\x".into())]);
    assert!(w.fs.exists(&["a", "f.txt"]), "`a` back where Hearth has it");
}

/// F5's other half: a wait on Hearth's side behind a listed folder. `a/b`
/// synced. The person makes a folder at the top under a name Hearth
/// refuses (a `\` in it), moves `b` into it and `a` into `b`. The new
/// folder is listed and never made on Hearth, so `b`'s move (which will
/// be sent once it can) waits for it; `a`'s move would put `a` into
/// itself on Hearth until `b`'s is sent, and waits for `b`. Both waits
/// are inside the folder's listing (E10), never listed `Stuck`.
#[test]
fn a_wait_on_hearth_behind_a_listed_folder_is_inside_its_listing() {
    let (mut w, mut e) = synced(
        18_011,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
    );
    w.fs.mkdir_all(&["x\\y"]);
    w.fs.rename(&["a", "b"], &["x\\y", "b"]);
    w.fs.rename(&["a"], &["x\\y", "b", "a"]);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let problems = listed(&e);
    println!("CIRCLE J2 problems {problems:?}");
    assert!(
        problems.contains(&(ProblemKind::NameRefused, "x\\y".into())),
        "{problems:?}"
    );
    assert!(
        !problems.iter().any(|(k, _)| *k == ProblemKind::Stuck),
        "a wait behind a listed folder listed as a fault: {problems:?}"
    );
}

/// L3 (the thirteenth review, blocking): a node that waits for any
/// operation and carries a planner's note must not wake itself. `a/b`
/// synced on a Windows volume; the device moves `b` to the top and `a`
/// into `b`, so `a`'s move waits on Hearth for `b`'s; Hearth renames `a`
/// to `a:`, a name Windows cannot hold, so `a` is noted `name_not_holdable`
/// at every plan. That note's listing woke the nodes waiting for any
/// operation, `a` among them: planned again at every pass, for ever, the
/// engine never idled and `b`'s move never ran. With and without 503s
/// on the moves, and without the rename as the control, the run comes to
/// rest, nothing `Stuck`, each listing written a few times at most.
#[test]
fn a_noted_wait_for_any_operation_does_not_wake_itself() {
    for (rename, refusals) in [(false, 40), (true, 0), (true, 40)] {
        let (mut w, mut e) = synced(
            19_013,
            VolumeRules::WINDOWS,
            &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
        );
        w.fs.rename(&["a", "b"], &["b"]);
        w.fs.rename(&["a"], &["b", "a"]);
        if rename {
            w.remote.client_move(&["a"], &["a:"]);
        }
        for _ in 0..refusals {
            w.remote.faults.push_back(Fault::RefuseRequest(
                "move".into(),
                503,
                "unavailable".into(),
            ));
        }
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let tag = format!("rename {rename}, {refusals} refusals");
        assert!(matches!(out, Settled::Idle { .. }), "{tag}: {out:?}");
        let problems = listed(&e);
        assert!(
            !problems.iter().any(|(k, _)| *k == ProblemKind::Stuck),
            "{tag}: {problems:?}"
        );
        let rows = e.store().problems().expect("readable");
        assert!(
            rows.iter().all(|p| p.count < 100),
            "{tag}: listings written again and again: {:?}",
            rows.iter().map(|p| (p.kind, p.count)).collect::<Vec<_>>()
        );
    }
}

/// L3 with two such nodes: each waits for any operation and carries a
/// planner's note, and each note is written again at every plan. A
/// listing written again must wake neither: otherwise each node's note
/// woke the other at every pass, for ever. `a/b` and `c/d` synced on a
/// Windows volume; the device moves `b` and `d` to the top and `a` into
/// `b`, `c` into `d`, whose moves Hearth refuses for a while; Hearth
/// renames `a`, and some steps later `c`, to names Windows cannot hold.
#[test]
fn two_noted_waits_for_any_operation_do_not_wake_each_other() {
    let (mut w, mut e) = synced(
        19_014,
        VolumeRules::WINDOWS,
        &[
            (&["a", "f.txt"], b"a"),
            (&["a", "b", "g.txt"], b"b"),
            (&["c", "f.txt"], b"c"),
            (&["c", "d", "g.txt"], b"d"),
        ],
    );
    w.fs.rename(&["a", "b"], &["b"]);
    w.fs.rename(&["a"], &["b", "a"]);
    w.fs.rename(&["c", "d"], &["d"]);
    w.fs.rename(&["c"], &["d", "c"]);
    w.remote.client_move(&["a"], &["a:"]);
    // The moves of `b` and `d` are refused for a while, so `a` and `c`
    // keep waiting.
    for _ in 0..40 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "move".into(),
            503,
            "unavailable".into(),
        ));
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    for _ in 0..50 {
        e.step(&mut w.env()).expect("no store failure");
    }
    // `c`'s note comes in a later pass than `a`'s: the two are never
    // listed in one batch.
    w.remote.client_move(&["c"], &["c:"]);
    e.notify(Event::RemoteHint);
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(matches!(out, Settled::Idle { .. }), "{out:?}");
    let rows = e.store().problems().expect("readable");
    assert!(
        rows.iter().all(|p| p.count < 100),
        "listings written again and again: {:?}",
        rows.iter().map(|p| (p.kind, p.count)).collect::<Vec<_>>()
    );
}

/// The world of J2 at rest: `a/b` synced; the person makes `x\y` (a name
/// Hearth refuses), moves `b` into it and `a` into `b`. `a` waits behind
/// `b`, behind the listed `x\y`.
fn j2_at_rest(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
    );
    w.fs.mkdir_all(&["x\\y"]);
    w.fs.rename(&["a", "b"], &["x\\y", "b"]);
    w.fs.rename(&["a"], &["x\\y", "b", "a"]);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    (w, e)
}

/// After a change of the way, the run comes to rest with every item that
/// differs on the two sides listed or inside a listing (I10), nothing
/// `Stuck`.
fn assert_at_rest_and_listed(w: &mut World, e: &mut Engine<MemStore>) {
    let out = run_to_idle(e, w, BOUND).expect("no store failure");
    assert!(matches!(out, Settled::Idle { .. }), "{out:?}");
    let v = guarantees::i10_problems_listed(&e.observe().expect("observable"));
    assert!(v.is_empty(), "apart and listed nowhere: {v:#?}");
    let problems = listed(e);
    assert!(
        !problems.iter().any(|(k, _)| *k == ProblemKind::Stuck),
        "{problems:?}"
    );
    // The ways kept in memory stand only for waits that are still there.
    let stale = e.stale_ways().expect("readable");
    assert!(stale.is_empty(), "ways kept for no wait: {stale:?}");
}

/// O1 (the thirteenth review's F2, Hearth's side): J2 at rest; another
/// device moves `b` out of `a` on Hearth, to the top as `c`. `b` leaves
/// `x\y` on the disk with `a` in it, and `a`'s move into `b` can be sent.
/// A wait for the listed `x\y` alone was never woken: `a` stayed apart on
/// the two sides, listed nowhere.
#[test]
fn a_wait_behind_a_listing_whose_way_hearth_changes() {
    let (mut w, mut e) = j2_at_rest(19_001);
    w.remote.client_move(&["a", "b"], &["c"]);
    e.notify(Event::RemoteHint);
    assert_at_rest_and_listed(&mut w, &mut e);
}

/// O2 (F2, the device's side): J2 at rest; the person moves `b`, with `a`
/// in it, out of `x\y` to the top. `b`'s move is sent; `a`'s after it.
#[test]
fn a_wait_behind_a_listing_whose_way_the_person_changes() {
    let (mut w, mut e) = j2_at_rest(19_002);
    w.fs.rename(&["x\\y", "b"], &["b"]);
    e.notify(Event::WatcherOverflow);
    assert_at_rest_and_listed(&mut w, &mut e);
}

/// The stall's replan (`Engine::stall_replanned`) is once per stall: set
/// when the nodes waiting for any operation are planned once more before
/// a listing `Stuck`, and reset by a pass that plans an operation, so that
/// a later stall has its own replan (the fourteenth review's F6: the
/// reset had no test). A node is set waiting for any operation by hand
/// (the store's own write), the engine stalls; then a new file plans its
/// upload.
#[test]
fn a_stall_replan_is_reset_by_a_planned_operation() {
    let (mut w, mut e) = synced(20_201, VolumeRules::LINUX, &[(&["a", "f.txt"], b"a")]);
    let a = node_at(&e, "a");
    e.store_mut()
        .apply(vec![crate::store::Write::Wait(a, crate::store::WAIT_ANY)])
        .expect("written");
    e.notify(Event::WatcherOverflow);
    run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        e.stall_replanned(),
        "the stall planned its waiters once more"
    );
    w.fs.write(&["n.txt"], b"new");
    e.notify(Event::WatcherOverflow);
    run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(w.remote.id_at(&["n.txt"]).is_some(), "the upload went");
    assert!(
        !e.stall_replanned(),
        "a pass that planned an operation ends the stall"
    );
}
