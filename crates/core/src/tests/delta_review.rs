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

/// A world whose settings make a transfer one of many steps (a download
/// of 64 bytes in ranges of 4, an upload of 16 KiB in chunks of 1 KiB,
/// the fake Hearth's least), synced with a folder `d`, over a store whose
/// durability the disk and Hearth check.
fn small_steps(seed: u64) -> (World, Engine<MemStore>) {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.range_size = 4;
    cfg.small_file_max = 8;
    cfg.chunk_size = 1 << 10;
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    w.remote.client_write(&["d", "keep.txt"], b"k");
    let mut e = Engine::new(store, cfg).expect("ok");
    settle(&mut w, &mut e);
    (w, e)
}

/// Whether an operation of this kind is in flight in a state past its
/// first step (its own rows durable by then, so its later steps may go
/// ahead of other items' batches).
fn in_flight(e: &Engine<MemStore>, kind: OpKind) -> bool {
    e.store()
        .ops()
        .expect("ok")
        .iter()
        .any(|o| o.kind == kind && o.state >= OpState::Transferring && o.state < OpState::Aborting)
}

/// Runs `start` (which begins a transfer of `kind`), then, at each of the
/// first `tries` offsets in turn (a fresh world each time), `k` steps into
/// the transfer, does `meanwhile` to the world, and settles. The witness
/// fails the run if a call of the transfer goes ahead of a batch it
/// depends on; the engine must flush first. Returns how many runs met the
/// transfer still in flight when `meanwhile` happened.
fn at_each_offset(
    seed: u64,
    tries: u64,
    kind: OpKind,
    start: impl Fn(&mut World, &mut Engine<MemStore>),
    meanwhile: impl Fn(&mut World, &mut Engine<MemStore>),
) -> usize {
    let mut hits = 0;
    for k in 0..tries {
        let (mut w, mut e) = small_steps(seed + k);
        start(&mut w, &mut e);
        let mut offset = 0;
        let mut steps = 0;
        loop {
            steps += 1;
            assert!(steps < BOUND, "the transfer was not reached");
            if in_flight(&e, kind) {
                if offset == k {
                    break;
                }
                offset += 1;
            } else if offset > 0 {
                // Done before the k-th offset: the later offsets add
                // nothing.
                return hits;
            }
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        meanwhile(&mut w, &mut e);
        // The batch that records what happened is committed by the steps
        // that follow; the transfer's next call must not go ahead of it.
        let mut more = 0;
        while in_flight(&e, kind) && more < 200 {
            more += 1;
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        hits += 1;
        settle(&mut w, &mut e);
    }
    hits
}

/// F4, the disk's place a download goes to: while Hearth's new `d/n.bin`
/// downloads, the person makes a file of that name, and a batch takes
/// the place for it. The download's look at its target (its swap) must
/// not go ahead of that batch (D3, D11).
#[test]
fn review_a_download_waits_for_a_batch_that_takes_its_place() {
    let hits = at_each_offset(
        9240,
        24,
        OpKind::Download,
        |w, e| {
            w.remote.client_write(&["d", "n.bin"], &[b'h'; 64]);
            e.notify(Event::RemoteHint);
        },
        |w, e| {
            w.fs.write(&["d", "n.bin"], b"the person's own");
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        },
    );
    assert!(hits > 0);
}

/// F4, a place another item leaves: as above, and the person's file then
/// leaves the name again, by a rename, while the download is in flight;
/// the batch that records the rename takes the place from it, and the
/// download's look at its target must not go ahead of it (D13).
#[test]
fn review_a_download_waits_for_a_batch_that_leaves_its_place() {
    let hits = at_each_offset(
        9270,
        24,
        OpKind::Download,
        |w, e| {
            w.remote.client_write(&["d", "n.bin"], &[b'h'; 64]);
            e.notify(Event::RemoteHint);
            let mut steps = 0;
            while !in_flight(e, OpKind::Download) {
                steps += 1;
                assert!(steps < BOUND);
                if step_or_wake(w, e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            w.fs.write(&["d", "n.bin"], b"the person's own");
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        },
        |w, e| {
            if w.fs.read_file(&["d", "n.bin"]).as_deref() == Some(&b"the person's own"[..]) {
                w.fs.rename(&["d", "n.bin"], &["d", "m.bin"]);
                e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
            }
        },
    );
    assert!(hits > 0);
}

/// F4, Hearth's place an upload goes to: while the person's new
/// `d/n.bin` uploads in chunks, someone on the web makes a file of that
/// name, and the feed's batch gives it the place. The upload's next
/// chunk names that place (the session's target) and must not go ahead
/// of the batch (D3, D12).
#[test]
fn review_an_upload_waits_for_a_batch_that_takes_its_place_on_hearth() {
    let hits = at_each_offset(
        9300,
        24,
        OpKind::UploadNew,
        |w, e| {
            w.fs.write(&["d", "n.bin"], &[b'p'; 16 << 10]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        },
        |w, e| {
            w.remote.client_write(&["d", "n.bin"], b"made on the web");
            e.notify(Event::RemoteHint);
        },
    );
    assert!(hits > 0);
}

/// F16 (3.13, I10): a file the person makes one folder deep inside a
/// folder they chose not to sync is listed `not_selected`, and goes
/// nowhere: the folder unselected is not a departed mount's (E51).
#[test]
fn review_a_new_file_inside_an_unselected_folder_is_listed_not_selected() {
    let (mut w, mut e) = synced(
        9330,
        VolumeRules::LINUX,
        &[(&["big", "sub", "x"], b"x"), (&["keep"], b"k")],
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
    settle(&mut w, &mut e);
    w.fs.write(&["big", "sub", "mine.txt"], b"made here");
    e.notify(Event::WatcherOverflow);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    let listed: Vec<(ProblemKind, String)> = e
        .observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert!(
        listed.contains(&(ProblemKind::NotSelected, "big/sub/mine.txt".into())),
        "{listed:?}"
    );
    assert!(
        !w.remote.log[from..]
            .iter()
            .any(|r| r == "create_file" || r == "upload_start"),
        "nothing goes up"
    );
    assert_eq!(
        w.fs.read_file(&["big", "sub", "mine.txt"]).as_deref(),
        Some(&b"made here"[..])
    );
}

/// A synced folder `F` holding `f.txt` and `g.txt`; the device moves
/// `f.txt` out of it to the top, and meanwhile the web deletes `F`, after
/// deleting `f.txt` by itself when `alone`. Returns the world after both
/// sides' news settled.
fn moved_out_of_a_folder_the_web_deleted(seed: u64, alone: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["F", "f.txt"], b"f"), (&["F", "g.txt"], b"g")],
    );
    w.fs.rename(&["F", "f.txt"], &["f.txt"]);
    if alone {
        w.remote.client_delete(&["F", "f.txt"]);
    }
    w.remote.client_delete(&["F"]);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    (w, e)
}

/// F6, R8 both ways. The web deleted only the folder: the file the device
/// had moved out of it survives at its new place and goes up again (R8).
/// The web deleted the file by itself first, and its own marker says so:
/// cell D, the delete applied, and the file is not uploaded again; its
/// bytes stay in Hearth's trash (I1).
#[test]
fn review_r8_keeps_only_what_the_web_did_not_delete_by_itself() {
    let (w, e) = moved_out_of_a_folder_the_web_deleted(9340, false);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["f.txt"]).as_deref(), Some(&b"f"[..]));
    assert_eq!(w.remote.read_path(&["f.txt"]).as_deref(), Some(&b"f"[..]));
    assert_eq!(w.fs.read_file(&["F", "g.txt"]), None);

    let (w, e) = moved_out_of_a_folder_the_web_deleted(9341, true);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["f.txt"]),
        None,
        "cell D: the delete applied"
    );
    assert_eq!(w.remote.read_path(&["f.txt"]), None, "not uploaded again");
    assert_eq!(w.fs.read_file(&["F", "g.txt"]), None);
    assert_nothing_lost(&w, &[b"f", b"g"]);
}
