//! The fourteenth review of the core fixes (docs/reviews/2026-12-05-core-fixes-14.md):
//! its scenes. Each prints what it found and asserts what the guarantees
//! ask; the review's logs hold the runs. They use no item of the round
//! under review (only the observation's public fields), so the same file
//! runs at e0fca72 and at 78a4194 where it compiles.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::ids::NodeId;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

/// The node at a path on the disk, if any.
fn node_at(e: &Engine<MemStore>, path: &str) -> Option<NodeId> {
    e.observe()
        .expect("observable")
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().map(LocalPath::display).as_deref() == Some(path))
        .map(|n| n.node)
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

fn no_stuck(tag: &str, e: &Engine<MemStore>) {
    let p = listed(e);
    assert!(
        !p.iter().any(|(k, _)| *k == ProblemKind::Stuck),
        "{tag}: listed Stuck: {p:?}"
    );
}

/// The folder the person makes for the J2 world: a name Hearth refuses
/// (listed `name_refused`, planned again at a start), or an ordinary name
/// whose making Hearth refuses 423 for good (listed `locked`, which a
/// start does not plan again: E23, `waits_for_the_slow_retry`).
#[derive(Clone, Copy, Debug)]
enum Held {
    RefusedName,
    Locked,
}

impl Held {
    fn name(self) -> &'static str {
        match self {
            Held::RefusedName => "x\\y",
            Held::Locked => "y",
        }
    }
}

/// The twelfth review's J2 world at rest, with the held folder of `held`:
/// `a/b` synced; the person makes the folder, moves `b` into it and `a`
/// into `b`. `a` waits behind `b`, behind the held folder's listing.
fn j2(seed: u64, held: Held) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
    );
    if matches!(held, Held::Locked) {
        for _ in 0..3_000 {
            w.remote.faults.push_back(Fault::RefuseRequest(
                "make_folder".into(),
                423,
                "locked".into(),
            ));
        }
    }
    let y = held.name();
    w.fs.mkdir_all(&[y]);
    w.fs.rename(&["a", "b"], &[y, "b"]);
    w.fs.rename(&["a"], &[y, "b", "a"]);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(matches!(out, Settled::Idle { .. }), "{out:?}");
    (w, e)
}

/// P1: a start between a wait behind a listing and the change of its way
/// (`Engine::watching` is memory only). For each held folder (a refused
/// name, planned again at a start; a lock, not), each change of the way
/// (Hearth moves `b` out of `a` to the top as `c`, O1; the person moves
/// `b` out of the held folder to the top, O2), with and without a start
/// between: the run comes to rest with nothing `Stuck`, every difference
/// listed or inside a listing (I10), `a` no longer waiting, and without
/// waiting for the slow timer (an hour) to find what the change made
/// possible.
#[test]
fn rc20_p1_a_start_between_a_wait_behind_a_listing_and_its_way_changing() {
    let mut failures = Vec::new();
    for held in [Held::RefusedName, Held::Locked] {
        for o1 in [true, false] {
            for restart in [false, true] {
                let tag = format!(
                    "{held:?} {} restart {restart}",
                    if o1 { "O1" } else { "O2" }
                );
                let (mut w, mut e) = j2(20_101, held);
                let before = e.observe().expect("ok");
                let a = node_at(&e, &format!("{}/b/a", held.name())).expect("a");
                println!(
                    "RC20 P1 {tag} at rest: listed {:?} inside_listings {:?} a {a:?}",
                    listed(&e),
                    before.inside_listings
                );
                if restart {
                    let store = e.into_store();
                    e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
                }
                if o1 {
                    w.remote.client_move(&["a", "b"], &["c"]);
                    e.notify(Event::RemoteHint);
                } else {
                    w.fs.rename(&[held.name(), "b"], &["b"]);
                    e.notify(Event::WatcherOverflow);
                }
                let t0 = w.clock.now_ns();
                let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
                let secs = (w.clock.now_ns() - t0) / 1_000_000_000;
                let obs = e.observe().expect("ok");
                let i10 = guarantees::i10_problems_listed(&obs);
                println!(
                    "RC20 P1 {tag} end: {out:?} after {secs} s; listed {:?}; inside {:?}; disk {:?}; hearth {:?}; I10 {i10:?}",
                    listed(&e),
                    obs.inside_listings,
                    w.fs.user_files().keys().collect::<Vec<_>>(),
                    w.remote.files().keys().collect::<Vec<_>>()
                );
                if !matches!(out, Settled::Idle { .. })
                    || !i10.is_empty()
                    || listed(&e).iter().any(|(k, _)| *k == ProblemKind::Stuck)
                    || obs.inside_listings.contains(&a)
                    || secs >= 3_600
                {
                    // How long it stays so: the slow timer's period on.
                    let t1 = w.clock.now_ns();
                    w.clock.set(t1 + 3_601 * 1_000_000_000);
                    let out2 = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
                    let obs2 = e.observe().expect("ok");
                    println!(
                        "RC20 P1 {tag} after the slow timer's hour: {out2:?}; listed {:?}; inside {:?}; disk {:?}; hearth {:?}",
                        listed(&e),
                        obs2.inside_listings,
                        w.fs.user_files().keys().collect::<Vec<_>>(),
                        w.remote.files().keys().collect::<Vec<_>>()
                    );
                    failures.push(tag);
                }
            }
        }
    }
    assert!(failures.is_empty(), "failed: {failures:?}");
}

/// P2: wakes under load. J2 at rest (`a` waits behind `b`, behind the
/// refused `x\y`); Hearth then writes 300 files, one after another, into
/// the folder of `b` on Hearth (`a/b`, on `a`'s way) and 300 into `a`.
/// Counts the passes that found `a` to be planned again: each is a wake.
/// A wake per change of the way is the design; more than that is a storm.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, `a` and `b` the folders.
#[allow(clippy::many_single_char_names)]
#[test]
fn rc20_p2_wakes_of_a_wait_behind_a_listing_under_300_changes_of_its_way() {
    let (mut w, mut e) = j2(20_102, Held::RefusedName);
    let a = node_at(&e, "x\\y/b/a").expect("a");
    let b = node_at(&e, "x\\y/b").expect("b");
    let mut woken_a = 0usize;
    let mut woken_b = 0usize;
    let mut steps = 0usize;
    for i in 0..300 {
        w.remote
            .client_write(&["a", "b", &format!("n{i:03}.txt")], b"new on b");
        w.remote
            .client_write(&["a", &format!("m{i:03}.txt")], b"new on a");
        e.notify(Event::RemoteHint);
        for _ in 0..6 {
            let d = e.store().dirty(None, usize::MAX).expect("ok");
            woken_a += usize::from(d.contains(&a));
            woken_b += usize::from(d.contains(&b));
            steps += 1;
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
    }
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    println!(
        "RC20 P2 600 changes: a planned again at {woken_a} of {steps} steps, b at {woken_b}; end {out:?}; listed {:?}",
        listed(&e)
    );
    assert!(matches!(out, Settled::Idle { .. }), "{out:?}");
    no_stuck("P2", &e);
    assert!(
        woken_a <= 2 * 600 + 10,
        "a woken {woken_a} times for 600 changes"
    );
}

/// P3: the waiting node and the way's nodes removed. J2 at rest; the
/// person removes the refused folder with all in it (variant 0), or
/// Hearth removes `a` with `b` in it (variant 1), or Hearth removes `b`
/// (variant 2). Nothing is left waiting on a node that is gone; the run
/// comes to rest, quiet, consistent, nothing `Stuck`, I10.
#[test]
fn rc20_p3_a_wait_behind_a_listing_whose_nodes_go() {
    for variant in 0..3 {
        let (mut w, mut e) = j2(20_103 + variant, Held::RefusedName);
        match variant {
            0 => {
                w.fs.remove(&["x\\y"]);
                e.notify(Event::WatcherOverflow);
            }
            1 => {
                w.remote.client_delete(&["a"]);
                e.notify(Event::RemoteHint);
            }
            _ => {
                w.remote.client_delete(&["a", "b"]);
                e.notify(Event::RemoteHint);
            }
        }
        let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let obs = e.observe().expect("ok");
        println!(
            "RC20 P3 variant {variant}: {out:?}; listed {:?}; inside {:?}; disk {:?}; hearth {:?}",
            listed(&e),
            obs.inside_listings,
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>()
        );
        assert!(matches!(out, Settled::Idle { .. }), "{variant}: {out:?}");
        no_stuck(&format!("P3 {variant}"), &e);
        let c = check_consistency(e.store()).expect("ok");
        assert!(c.is_empty(), "{variant}: I11 {c:?}");
        let v = guarantees::i10_problems_listed(&obs);
        assert!(v.is_empty(), "{variant}: I10 {v:?}");
        // The ways kept in memory name no node that is gone or no longer
        // waits (the fourteenth review's F6: their upkeep had no test).
        let stale = e.stale_ways().expect("ok");
        assert!(
            stale.is_empty(),
            "{variant}: ways kept for no wait: {stale:?}"
        );
        // At rest: five rounds write nothing.
        let before = e.store().writes_applied();
        for _ in 0..5 {
            let _ = e.step(&mut w.env()).expect("ok");
            e.wait_remote(&mut w.env(), 0).expect("ok");
            let _ = e.step(&mut w.env()).expect("ok");
        }
        assert_eq!(
            e.store().writes_applied(),
            before,
            "{variant}: writes at rest"
        );
    }
}

/// P4: a wait behind a listing in a share, and a way across the share's
/// boundary, when the share leaves and comes back. `Team/a/b` synced in
/// the share `Team`. Variant 0: the person makes `Team/x\y` (refused),
/// moves `b` into it and `a` into `b` (all in the share). Variant 1: the
/// held folder is home's `x\y` (`b` and `a` move out of the share into
/// it: across mounts). At rest, the share leaves; at rest, it comes back.
/// Each rest: nothing `Stuck`, I10, consistent, quiet; nothing lost.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, `a` and `b` the folders.
#[allow(clippy::many_single_char_names)]
#[test]
fn rc20_p4_a_wait_behind_a_listing_when_its_share_leaves_and_returns() {
    for variant in 0..2 {
        let mut w = World::new(20_110 + variant, VolumeRules::LINUX);
        let store = new_store(&mut w);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote.client_write(&["Team", "a", "f.txt"], b"a");
        w.remote.client_write(&["Team", "a", "b", "g.txt"], b"b");
        w.remote.client_write(&["h.txt"], b"h");
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e);
        let base: &[&str] = if variant == 0 { &["Team"] } else { &[] };
        let y: Vec<&str> = base.iter().copied().chain(["x\\y"]).collect();
        let yb: Vec<&str> = y.iter().copied().chain(["b"]).collect();
        let yba: Vec<&str> = yb.iter().copied().chain(["a"]).collect();
        w.fs.mkdir_all(&y);
        w.fs.rename(&["Team", "a", "b"], &yb);
        w.fs.rename(&["Team", "a"], &yba);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        let check = |tag: &str, w: &mut World, e: &mut Engine<MemStore>| {
            let out = run_to_idle(e, w, BOUND).expect("no store failure");
            let obs = e.observe().expect("ok");
            println!(
                "RC20 P4 variant {variant} {tag}: {out:?}; listed {:?}; inside {:?}; disk {:?}; hearth {:?}",
                listed(e),
                obs.inside_listings,
                w.fs.user_files().keys().collect::<Vec<_>>(),
                w.remote.files().keys().collect::<Vec<_>>()
            );
            assert!(matches!(out, Settled::Idle { .. }), "{tag}: {out:?}");
            no_stuck(&format!("P4 {variant} {tag}"), e);
            let c = check_consistency(e.store()).expect("ok");
            assert!(c.is_empty(), "{tag}: I11 {c:?}");
            let v = guarantees::i10_problems_listed(&obs);
            assert!(v.is_empty(), "{variant} {tag}: I10 {v:?}");
            let stale = e.stale_ways().expect("ok");
            assert!(
                stale.is_empty(),
                "{variant} {tag}: ways kept for no wait: {stale:?}"
            );
            assert_nothing_lost(w, &[b"a", b"b", b"h"]);
            let before = e.store().writes_applied();
            let asked = w.remote.log.len();
            for _ in 0..5 {
                let _ = e.step(&mut w.env()).expect("ok");
                e.wait_remote(&mut w.env(), 0).expect("ok");
                let _ = e.step(&mut w.env()).expect("ok");
            }
            assert_eq!(e.store().writes_applied(), before, "{tag}: writes at rest");
            let busy = w.remote.busy_requests_since(asked);
            assert!(busy.is_empty(), "{tag}: requests at rest {busy:?}");
        };
        check("waiting", &mut w, &mut e);
        w.remote.mount_mut("team:1").listed = false;
        e.notify(Event::RemoteHint);
        check("share left", &mut w, &mut e);
        w.remote.mount_mut("team:1").listed = true;
        e.notify(Event::RemoteHint);
        e.notify(Event::WatcherOverflow);
        check("share back", &mut w, &mut e);
    }
}

/// P6: the stall's replan (`stall_replanned`) is once per stall, reset by
/// a pass that plans an operation. A second stall with no operation
/// planned between: the J2 world at rest; then the same shape again in a
/// second pair of folders (`c/d`, behind `u\v`), brought by the person's
/// moves alone (nothing planned but waits and a listing). Nothing is
/// listed `Stuck`.
#[test]
fn rc20_p6_a_second_stall_with_no_operation_between() {
    let (mut w, mut e) = synced(
        20_130,
        VolumeRules::LINUX,
        &[
            (&["a", "f.txt"], b"a"),
            (&["a", "b", "g.txt"], b"b"),
            (&["c", "f.txt"], b"c"),
            (&["c", "d", "g.txt"], b"d"),
        ],
    );
    w.fs.mkdir_all(&["x\\y"]);
    w.fs.rename(&["a", "b"], &["x\\y", "b"]);
    w.fs.rename(&["a"], &["x\\y", "b", "a"]);
    e.notify(Event::WatcherOverflow);
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    println!("RC20 P6 first: {out:?} listed {:?}", listed(&e));
    no_stuck("P6 first", &e);
    w.fs.mkdir_all(&["u\\v"]);
    w.fs.rename(&["c", "d"], &["u\\v", "d"]);
    w.fs.rename(&["c"], &["u\\v", "d", "c"]);
    e.notify(Event::WatcherOverflow);
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    println!("RC20 P6 second: {out:?} listed {:?}", listed(&e));
    no_stuck("P6 second", &e);
    let v = guarantees::i10_problems_listed(&e.observe().expect("ok"));
    assert!(v.is_empty(), "I10 {v:?}");
}

/// P7: a start between a wait behind a listing and the change of its way
/// wakes the wait at once, not one stall later by the stall's replan (the
/// fifteenth review's F4: the start's wake of the listings' waiters,
/// `waiters_of_listings`, changed no end any test saw, because
/// `list_stuck` decides every waiting node again at the first stall). The
/// J2 world at rest, for each held folder; then one change of the way, with
/// and without a start between: Hearth moves `b` out of `a` to the top as
/// `c` (O1), or the person moves `b` out of the held folder to the top
/// (O2). The run comes to rest converged as P1 asks, and no stall after the
/// change had to plan the waiting nodes again (nothing waits at the end).
/// Without the start's wake, a lock (which a start does not plan again)
/// leaves the wait unwatched, and O1 and O2 after a start need a stall.
#[test]
fn rc20_p7_a_change_of_the_way_wakes_the_wait_without_a_stall() {
    let mut failures = Vec::new();
    for held in [Held::RefusedName, Held::Locked] {
        for change in ["O1", "O2"] {
            for restart in [false, true] {
                let tag = format!("{held:?} {change} restart {restart}");
                let (mut w, mut e) = j2(20_107, held);
                let a = node_at(&e, &format!("{}/b/a", held.name())).expect("a");
                if restart {
                    let store = e.into_store();
                    e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
                }
                let before = e.stall_replans();
                if change == "O1" {
                    w.remote.client_move(&["a", "b"], &["c"]);
                    e.notify(Event::RemoteHint);
                } else {
                    w.fs.rename(&[held.name(), "b"], &["b"]);
                    e.notify(Event::WatcherOverflow);
                }
                let out = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
                let replans = e.stall_replans() - before;
                let obs = e.observe().expect("ok");
                let i10 = guarantees::i10_problems_listed(&obs);
                println!(
                    "RC20 P7 {tag}: {out:?}; stall replans after the change {replans}; listed {:?}; inside {:?}; I10 {i10:?}",
                    listed(&e),
                    obs.inside_listings
                );
                if !matches!(out, Settled::Idle { .. })
                    || !i10.is_empty()
                    || listed(&e).iter().any(|(k, _)| *k == ProblemKind::Stuck)
                    || obs.inside_listings.contains(&a)
                    || replans != 0
                {
                    failures.push(tag);
                }
            }
        }
    }
    assert!(failures.is_empty(), "failed: {failures:?}");
}
