//! Regressions for the independent delta review of 2026-11-29
//! (docs/reviews/2026-11-29-core-delta.md), each named after the scene it
//! keeps, with the finding it answers:
//!
//! - F1: an upload step in `Aborting` made its call with a footprint read
//!   from its node's pictures, which after a resync no longer name the
//!   session's target.
//! - F3: a write refused 423 `locked` went out again unchanged at the next
//!   start (and every code of E23 is checked the same way).
//! - F5: what the person or the host decides, and what an idle engine
//!   committed, are durable when the engine returns.
//!
//! Every world here has the witness of the store's durability on its disk
//! and Hearth (`setup`), and the watch of E23 on Hearth (`World::remote`).

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpState, ProblemKind};

/// The engine over the same store, as the host starts it again.
fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok")
}

/// A power cut now: every batch not yet durable is lost; the host starts
/// the engine again over what is left.
fn power_cut(e: Engine<MemStore>) -> Engine<MemStore> {
    let mut store = e.into_store();
    store.lose_unsynced(0);
    Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok")
}

/// Steps until Hearth's log holds `name` `k` times since `from`.
fn step_until_sent(w: &mut World, e: &mut Engine<MemStore>, from: usize, name: &str, k: usize) {
    let mut steps = 0;
    while w.remote.log[from..].iter().filter(|r| *r == name).count() < k {
        steps += 1;
        assert!(steps < BOUND, "{name} was not sent {k} times");
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// F1: an upload refused 412 `epoch` while several downloads of the same
/// mount are `Transferring`. The resync turns the upload `Aborting`, and
/// the next plan gives the session's target entry to a new node, in a
/// batch not yet durable. The abort names that entry, so it must not go
/// ahead of the batch. Each run puts the restore at another step; the
/// witness fails the run if any call goes ahead of what it depends on.
/// (The reviewer's scene, kept as it was written.)
#[test]
fn review_resync_from_a_transfer_step_clears_others_temps() {
    let mut hits = 0;
    for k in 0..60 {
        let mut cfg = World::config(VolumeRules::LINUX);
        cfg.range_size = 4;
        cfg.small_file_max = 8;
        let mut w = World::new(9100 + k, VolumeRules::LINUX);
        let store = new_store(&mut w);
        w.remote.client_write(&["n1"], b"c1");
        let mut e = Engine::new(store, cfg).expect("ok");
        settle(&mut w, &mut e);
        for i in 0..6 {
            let name = format!("a{i}.bin");
            w.remote.client_write(&[name.as_str()], &[b'x'; 64]);
        }
        let mut edited = false;
        let mut steps = 0u64;
        let mut fired = false;
        let mut idle = 0;
        for _ in 0..4000 {
            let ops = e.store().ops().expect("ok");
            let up = ops.iter().any(|o| o.kind == OpKind::Upload);
            let tr = ops
                .iter()
                .filter(|o| o.kind == OpKind::Download && o.state == OpState::Transferring)
                .count();
            if tr > 0 && !edited {
                w.fs.write(&["n1"], &[b'y'; 40]);
                e.notify(Event::FolderChanged(LocalPath::root()));
                edited = true;
            }
            if up && tr > 0 {
                if steps >= k {
                    w.remote.new_epoch("e2");
                    fired = true;
                    break;
                }
                steps += 1;
            }
            if e.step(&mut w.env()).expect("ok") == StepOutcome::Worked {
                idle = 0;
            } else {
                idle += 1;
                if idle > 5 {
                    break;
                }
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        if fired {
            hits += 1;
            settle(&mut w, &mut e);
        }
    }
    assert!(hits > 0, "the scene was never reached");
}

/// A synced `a.txt` edited on the device, its replace refused with this
/// code once; returns the world and the engine just after the refusal.
fn edit_refused(seed: u64, status: u16, code: &str) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&["a.txt"], b"a edited here");
    e.notify(Event::WatcherOverflow);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "replace_content".into(),
        status,
        code.into(),
    ));
    let from = w.remote.log.len();
    step_until_sent(&mut w, &mut e, from, "replace_content", 1);
    assert!(w.remote.faults.is_empty(), "the refusal was given");
    (w, e)
}

/// F3: a replace refused 423 `locked`, then the power cut at once (and,
/// apart, a plain stop and start): the next start sends no replace before
/// the slow period, and none of its requests is the refused one again
/// with no news between (E23, the watch). After the slow period the item
/// is tried once (R46) and goes up. Before the fix the start planned the
/// listed item again and sent the same replace at once.
#[test]
fn review_a_locked_refusal_across_a_power_cut() {
    for (seed, cut) in [(9201, true), (9202, false)] {
        let (mut w, e) = edit_refused(seed, 423, "locked");
        let mut e = if cut { power_cut(e) } else { restart(e) };
        settle(&mut w, &mut e);
        assert_empty(&w.remote.repeated);
        assert_eq!(
            w.remote.files().get("a.txt").map(Vec::as_slice),
            Some(&b"a"[..]),
            "cut {cut}: nothing sent before the slow period"
        );
        let listed: Vec<ProblemKind> = e
            .observe()
            .expect("ok")
            .problems
            .iter()
            .map(|p| p.kind)
            .collect();
        assert_eq!(listed, vec![ProblemKind::Locked], "cut {cut}");
        // R46's slow retry: once in the period, the write the trees call
        // for (the watch, which has no clock, counts it as a repeat; R46
        // allows it, and only it).
        let period = i64::try_from(e.config().problem_retry_s).expect("small");
        let from = w.remote.log.len();
        w.clock.advance(period * 1_000_000_000 + 1);
        settle(&mut w, &mut e);
        let sent = w.remote.log[from..]
            .iter()
            .filter(|r| *r == "replace_content")
            .count();
        assert_eq!(sent, 1, "cut {cut}: one slow retry");
        assert_converged(&w, &e);
    }
}

/// F3, every other code of E23 (`failure::refuses_the_assumed_state`): a
/// replace refused so (an answer the fake gives without its state
/// changing, so the feed brings no news), then a power cut at once or a
/// plain restart: the refused request is never sent again with no news
/// between, and the run settles.
#[test]
fn review_every_refusal_of_the_assumed_state_across_a_restart() {
    let codes: [(u16, &str); 8] = [
        (412, "precondition"),
        (412, "epoch"),
        (404, "not_found"),
        (409, "exists"),
        (409, "is_folder"),
        (409, "not_folder"),
        (409, "into_itself"),
        (422, "hash_unknown"),
    ];
    for (i, (status, code)) in codes.into_iter().enumerate() {
        for cut in [true, false] {
            let seed = 9210 + 2 * u64::try_from(i).expect("small") + u64::from(cut);
            let (mut w, e) = edit_refused(seed, status, code);
            let mut e = if cut { power_cut(e) } else { restart(e) };
            settle(&mut w, &mut e);
            assert!(
                w.remote.repeated.is_empty(),
                "{code}, cut {cut}: {:?}",
                w.remote.repeated
            );
        }
    }
}

/// F5 (rule 5 of the boundary): the person's choice is durable before the
/// call returns; a power cut right after it loses nothing of it.
#[test]
fn review_the_persons_choice_is_durable_when_it_returns() {
    let (mut w, mut e) = synced(
        9230,
        VolumeRules::LINUX,
        &[(&["big", "x"], b"x"), (&["keep"], b"k")],
    );
    let big = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| {
            n.local
                .as_ref()
                .is_some_and(|l| l.name.as_str() == Some("big"))
        })
        .map(|n| n.node)
        .expect("big is synced");
    e.unselect(big).expect("ok");
    assert_eq!(e.store().unsynced_batches(), 0, "durable on return");
    let mut e = power_cut(e);
    assert_eq!(e.store().unselected().expect("ok"), vec![big]);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["big", "x"]), None, "the choice stood");
    assert_eq!(w.fs.read_file(&["keep"]).as_deref(), Some(&b"k"[..]));
}

/// F5: an engine that answers idle (or paused) has made durable what it
/// committed: a power cut then loses nothing, and the next start sends no
/// write.
#[test]
fn review_an_idle_engine_has_nothing_to_lose() {
    let (mut w, mut e) = synced(9231, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&["b.txt"], b"b");
    w.remote.client_write(&["c.txt"], b"c");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(e.store().unsynced_batches(), 0, "idle is durable");
    let from = w.remote.log.len();
    let mut e = power_cut(e);
    settle(&mut w, &mut e);
    let writes: Vec<&String> = w.remote.log[from..]
        .iter()
        .filter(|r| {
            [
                "create_file",
                "replace_content",
                "upload_start",
                "make_folder",
                "move",
                "delete_file",
                "delete_folder",
            ]
            .contains(&r.as_str())
        })
        .collect();
    assert_empty(&writes);
    assert_converged(&w, &e);
}
