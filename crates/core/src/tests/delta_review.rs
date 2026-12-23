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
pub(super) fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok")
}

/// A power cut now: every batch not yet durable is lost; the host starts
/// the engine again over what is left.
pub(super) fn power_cut(e: Engine<MemStore>) -> Engine<MemStore> {
    let mut store = e.into_store();
    store.lose_unsynced(0);
    Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok")
}

/// Steps until Hearth's log holds `name` `k` times since `from`.
pub(super) fn step_until_sent(
    w: &mut World,
    e: &mut Engine<MemStore>,
    from: usize,
    name: &str,
    k: usize,
) {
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
pub(super) fn edit_refused(seed: u64, status: u16, code: &str) -> (World, Engine<MemStore>) {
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
        // for; the watch allows it, a whole period after the refusal, and
        // only it.
        let period = i64::try_from(e.config().problem_retry_s).expect("small");
        let from = w.remote.log.len();
        w.clock.advance(period * 1_000_000_000 + 1);
        settle(&mut w, &mut e);
        let sent = w.remote.log[from..]
            .iter()
            .filter(|r| *r == "replace_content")
            .count();
        assert_eq!(sent, 1, "cut {cut}: one slow retry");
        assert_empty(&w.remote.repeated);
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
    // The step that answers idle is durable by itself, before the host's
    // wait (whose request would flush anyway, which is why the settle
    // above cannot tell): a local file removed, its delete on Hearth sent,
    // and the step after it answers idle with nothing pending.
    w.fs.remove(&["b.txt"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let mut steps = 0;
    while !matches!(
        e.step(&mut w.env()).expect("ok"),
        crate::engine::StepOutcome::Idle { .. }
    ) {
        steps += 1;
        assert!(steps < BOUND);
    }
    assert_eq!(
        e.store().unsynced_batches(),
        0,
        "the idle answer is durable"
    );
}

/// A world whose settings make a transfer one of many steps (a download
/// of 64 bytes in ranges of 4, an upload of 16 KiB in chunks of 1 KiB,
/// the fake Hearth's least), synced with a folder `d`, over a store whose
/// durability the disk and Hearth check.
pub(super) fn small_steps(seed: u64) -> (World, Engine<MemStore>) {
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
pub(super) fn in_flight(e: &Engine<MemStore>, kind: OpKind) -> bool {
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
pub(super) fn at_each_offset(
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

/// The writes Hearth was sent after `from` in its log.
fn writes_since(w: &World, from: usize) -> Vec<String> {
    w.remote.log[from..]
        .iter()
        .filter(|l| {
            [
                "create_file",
                "replace_content",
                "make_folder",
                "move",
                "copy",
                "upload_start",
                "upload_finish",
                "delete_file",
                "delete_folder",
            ]
            .contains(&l.as_str())
        })
        .cloned()
        .collect()
}

/// The listings, as kind and path.
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// A share `Team` synced on the device (`a.txt`, `d/b.txt`), then the
/// device's database lost and a new store, with these settings, started
/// over the same disk; `before` runs on the world first (while Hearth is
/// as it was synced).
pub(super) fn share_then_lost_database(
    seed: u64,
    rules: VolumeRules,
    cfg: crate::config::Config,
    before: impl FnOnce(&mut World),
) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["Team", "d", "b.txt"], b"b by ada");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    drop(e);
    before(&mut w);
    let e = Engine::new(new_store(&mut w), cfg).expect("ok");
    (w, e)
}

/// Asserts the share's folder was left as it is and listed: nothing sent,
/// the disk unchanged, Hearth's files as ada wrote them.
#[track_caller]
fn assert_listed_untouched(w: &mut World, e: &mut Engine<MemStore>, what: &str) {
    let from = w.remote.log.len();
    let before = w.fs.user_files();
    settle(w, e);
    assert!(
        listed(e).contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{what}: {:?}",
        listed(e)
    );
    assert_empty(&writes_since(w, from));
    assert_eq!(w.fs.user_files(), before, "{what}: the folder is untouched");
    assert_eq!(
        w.remote.read_path(&["Team", "d", "b.txt"]).as_deref(),
        Some(&b"b by ada"[..]),
        "{what}"
    );
}

/// E108 (seeds 216383 and 215285): the database lost while the root was
/// away; the new engine pauses for the root, the root comes back, and the
/// person confirms it. The share's folder, the same as on Hearth, is the
/// share's, as after any lost database, and goes on syncing. A device that
/// never synced here (no marker in the folder) has lost nothing: a copy of
/// the share there is the person's.
#[test]
fn e108_a_shares_folder_is_taken_up_when_the_root_was_away_at_the_loss() {
    for synced_here in [true, false] {
        let cfg = World::config(VolumeRules::LINUX);
        let (mut w, mut e) = share_then_lost_database(9352, VolumeRules::LINUX, cfg, |w| {
            if !synced_here {
                w.fs.remove(&[crate::names::ENGINE_DIR, "root"]);
            }
            w.fs.set_root_present(false);
        });
        assert!(matches!(
            run_to_idle(&mut e, &mut w, BOUND).expect("no store failure"),
            Settled::Paused(_)
        ));
        w.fs.set_root_present(true);
        e.confirm_replaced_root(&mut w.env()).expect("ok");
        if !synced_here {
            assert_listed_untouched(&mut w, &mut e, "never synced here");
            continue;
        }
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        w.fs.write(&["Team", "a.txt"], b"edited here");
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["Team", "a.txt"]).as_deref(),
            Some(&b"edited here"[..])
        );
        assert_converged(&w, &e);
    }
}

/// F7, Q1 only after a lost database: the person's own `Team`, a copy of
/// the share's files made before the share came, on a store that lost
/// nothing, is the person's folder: listed, nothing in it uploaded.
#[test]
fn review_q1_a_copy_of_the_share_on_a_store_that_lost_nothing_is_listed() {
    let (mut w, mut e) = setup(9350, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "a.txt"], b"a by ada");
    w.fs.write(&["Team", "d", "b.txt"], b"b by ada");
    e.notify(Event::WatcherOverflow);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["Team", "d", "b.txt"], b"b by ada");
    e.notify(Event::RemoteHint);
    assert_listed_untouched(&mut w, &mut e, "not lost");
}

/// F7, Q1 only for a mount known at the loss: after a lost database, a
/// share that arrives later is new to the device, and a folder of the
/// same files at its place is the person's.
#[test]
fn review_q1_a_share_new_since_the_loss_does_not_take_a_folder() {
    let (mut w, mut e) = setup(9351, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    drop(e);
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "a.txt"], b"a by ada");
    w.fs.write(&["Team", "d", "b.txt"], b"b by ada");
    e.notify(Event::WatcherOverflow);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["Team", "d", "b.txt"], b"b by ada");
    e.notify(Event::RemoteHint);
    assert_listed_untouched(&mut w, &mut e, "new since the loss");
}

/// F7 (Q1c): after a lost database, a file whose hash Hearth does not know
/// is no proof (R27): the folder is listed, nothing uploaded.
#[test]
fn review_q1_a_hash_hearth_does_not_know_is_no_proof() {
    let (mut w, mut e) = share_then_lost_database(
        9352,
        VolumeRules::LINUX,
        World::config(VolumeRules::LINUX),
        |w| {
            w.remote
                .client_set_hash(&["Team", "d", "b.txt"], false, false);
        },
    );
    assert_listed_untouched(&mut w, &mut e, "hash unknown");
}

/// F7 (Q1d): after a lost database, the share listed in pages of one
/// entry: the folder is compared once the listing is whole, and adopted
/// (a comparison against part of it would list the folder for what the
/// later pages hold).
#[test]
fn review_q1_the_folder_is_compared_with_the_whole_listing() {
    let (mut w, mut e) = share_then_lost_database(
        9353,
        VolumeRules::LINUX,
        World::config(VolumeRules::LINUX),
        |w| w.remote.limits.page_max = 1,
    );
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_empty(&writes_since(&w, from));
    assert_converged(&w, &e);
    assert!(conflict_copies(&w).is_empty());
}

/// F7: after a lost database, a file edited on the device before the
/// start is compared by its new hash: it differs, and the folder is
/// listed with nothing uploaded.
#[test]
fn review_q1_a_file_edited_before_the_start_is_compared_by_its_new_hash() {
    let (mut w, mut e) = share_then_lost_database(
        9354,
        VolumeRules::LINUX,
        World::config(VolumeRules::LINUX),
        |w| w.fs.write(&["Team", "d", "b.txt"], b"b edited here"),
    );
    assert_listed_untouched(&mut w, &mut e, "edited");
}

/// F7 (Q1f): after a lost database, a file the system will not let the
/// engine read has no hash (planning waits for every file it can read to
/// be hashed, so a file left unhashed is one it cannot): the folder is
/// never taken for the share's on a file nobody compared. It stays as it
/// is, the share waits, and nothing is uploaded.
#[test]
fn review_q1_a_file_not_hashed_is_never_taken_as_equal() {
    let (mut w, mut e) = share_then_lost_database(
        9358,
        VolumeRules::LINUX,
        World::config(VolumeRules::LINUX),
        |w| {
            w.fs.write(&["Team", "d", "b.txt"], b"b edited here");
            w.fs.denied
                .push(LocalPath::from_strs(&["Team", "d", "b.txt"]));
        },
    );
    let from = w.remote.log.len();
    let before = w.fs.user_files();
    settle(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(w.fs.user_files(), before, "the folder is untouched");
    let root = e
        .store()
        .mounts()
        .expect("ok")
        .into_iter()
        .find(|m| m.id.0 == "share:1")
        .map(|m| m.root_node)
        .expect("the share is known");
    assert!(
        e.store()
            .node(root)
            .expect("ok")
            .is_some_and(|r| r.local.is_none()),
        "not taken: {:?}",
        listed(&e)
    );
    assert_eq!(
        w.remote.read_path(&["Team", "d", "b.txt"]).as_deref(),
        Some(&b"b by ada"[..])
    );
}

/// F7, exact names: on a case-folding disk, a file the share holds as
/// `A.txt` and the device as `a.txt` is not at the same path (Hearth
/// compares names exactly, contract (o)): listed, nothing uploaded.
#[test]
fn review_q1_names_are_compared_exactly() {
    for (seed, rules) in [(9355, VolumeRules::MACOS), (9356, VolumeRules::WINDOWS)] {
        let (mut w, mut e) = share_then_lost_database(seed, rules, World::config(rules), |w| {
            w.fs.rename(&["Team", "a.txt"], &["Team", "A.txt"]);
        });
        assert_listed_untouched(&mut w, &mut e, "case");
    }
}

/// F7, no window: when the share's folder is taken after a lost
/// database, every item in it is linked with its base in the same batch
/// as the folder, so an edit made right after is an edit of a synced
/// file, never a create on both sides (whose conflict copy would go up
/// into the share).
#[test]
fn review_q1_the_adoption_links_the_whole_folder_at_once() {
    let (mut w, mut e) = share_then_lost_database(
        9357,
        VolumeRules::LINUX,
        World::config(VolumeRules::LINUX),
        |_| {},
    );
    let root = |e: &Engine<MemStore>| {
        e.store()
            .mounts()
            .expect("ok")
            .into_iter()
            .find(|m| m.id.0 == "share:1")
            .map(|m| m.root_node)
    };
    let mut steps = 0;
    loop {
        if let Some(r) = root(&e)
            && e.store()
                .node(r)
                .expect("ok")
                .is_some_and(|x| x.local.is_some())
        {
            break;
        }
        steps += 1;
        assert!(steps < BOUND, "the share's folder was never taken");
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let r = root(&e).expect("known");
    for n in e.observe().expect("ok").nodes {
        let under_team = n.local.as_ref().is_some_and(|_| {
            crate::view::local_path(e.store(), n.node)
                .ok()
                .flatten()
                .is_some_and(|p| p.0.first().and_then(|x| x.as_str()) == Some("Team"))
        });
        if under_team {
            assert!(
                n.synced.is_some(),
                "linked with its base: {n:?} (root {r:?})"
            );
        }
    }
    w.fs.write(&["Team", "d", "b.txt"], b"b edited right after");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(conflict_copies(&w).is_empty());
    assert_eq!(
        w.remote.read_path(&["Team", "d", "b.txt"]).as_deref(),
        Some(&b"b edited right after"[..]),
        "an edit of a synced file"
    );
    assert_converged(&w, &e);
}

/// F18 (M18): a restore of Hearth between two pages of one listing, at
/// every page in turn, the last among them. The page under the new epoch
/// is not applied (`restored_under`): the mount is resynced under the new
/// epoch at that page. (The page's changed mounts tag would have the
/// mounts read again before anything is planned, which also ends in a
/// resync: so the test checks the page's own effect, the epoch taken at
/// once.) Nothing leaves either side.
#[test]
fn review_a_restore_before_any_page_of_a_listing_removes_nothing() {
    for pages in 1..=5_usize {
        let (mut w, mut e) = synced(
            9360 + u64::try_from(pages).expect("small"),
            VolumeRules::LINUX,
            &[
                (&["a.txt"], b"a"),
                (&["b.txt"], b"b"),
                (&["c.txt"], b"c"),
                (&["d.txt"], b"d"),
                (&["e.txt"], b"e"),
            ],
        );
        w.remote.limits.page_max = 2;
        w.remote.client_write(&["z.txt"], b"z");
        w.remote.expire_markers();
        e.notify(Event::RemoteHint);
        let before = w.remote.log.len();
        let mut steps = 0;
        let mut finished = false;
        while w.remote.log[before..]
            .iter()
            .filter(|r| *r == "tree")
            .count()
            < pages
        {
            if let StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
                if w.remote.log[before..].iter().any(|r| r == "tree") {
                    finished = true;
                    break;
                }
                let _ = e.wait_remote(&mut w.env(), 0);
            }
            steps += 1;
            assert!(steps < BOUND);
        }
        if finished {
            break;
        }
        w.remote.new_epoch("e2");
        w.remote.dishonest_vanish(&["e.txt"]);
        let start = w.remote.log.len();
        // The next page carries the new epoch: it is not applied, and the
        // mount is resynced under that epoch at once, by the page's own
        // epoch (6.8), not later by the mounts answer its changed tag asks
        // for (the layer that would otherwise catch it).
        let mut steps = 0;
        while !w.remote.log[start..].iter().any(|r| r == "tree") {
            if let StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
                let _ = e.wait_remote(&mut w.env(), 0);
            }
            steps += 1;
            assert!(steps < BOUND);
        }
        assert!(
            !w.remote.log[start..].iter().any(|r| r == "mounts"),
            "{pages}: the page came first"
        );
        let epoch = e
            .observe()
            .expect("ok")
            .mounts
            .iter()
            .find(|m| m.id.0 == "home")
            .map(|m| m.epoch.clone());
        assert_eq!(
            epoch.as_deref(),
            Some("e2"),
            "{pages}: resynced by the page's epoch"
        );
        settle(&mut w, &mut e);
        let asked = w.remote.busy_requests_since(start);
        assert!(
            !asked.iter().any(|r| r.starts_with("delete")),
            "{pages}: {asked:?}"
        );
        assert_eq!(
            w.fs.read_file(&["e.txt"]).as_deref(),
            Some(&b"e"[..]),
            "{pages}"
        );
        assert!(
            e.observe().expect("ok").recovered.is_empty(),
            "{pages}: nothing left the disk"
        );
        assert_converged(&w, &e);
    }
}

/// F18 (M20, R53 point 5): two folders swapped on the device, carried
/// through on Hearth as one circle; the answer to its first move is lost
/// (the move took effect). Before the circle's next move the member is
/// fetched by id, so the lost answer is learned and not guessed; the run
/// settles with the names swapped and the ids kept.
#[test]
fn review_r53_a_lost_answer_is_fetched_by_id_before_the_next_move() {
    let (mut w, mut e) = synced(
        9370,
        VolumeRules::LINUX,
        &[(&["x", "in-x"], b"x"), (&["y", "in-y"], b"y")],
    );
    let x = w.remote.id_at(&["x"]).expect("on Hearth");
    let y = w.remote.id_at(&["y"]).expect("on Hearth");
    w.fs.rename(&["x"], &["t"]);
    w.fs.rename(&["y"], &["x"]);
    w.fs.rename(&["t"], &["y"]);
    e.notify(Event::WatcherOverflow);
    // Up to the circle in the journal, before its first request.
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("ok")
        .iter()
        .any(|o| o.kind == OpKind::SwapRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the circle was never journalled");
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let lost_at = w.remote.log.len();
    w.remote.faults.push_back(Fault::LostAfter);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.log[lost_at], "move",
        "the first move's answer was lost"
    );
    let after: Vec<&str> = w.remote.log[lost_at + 1..]
        .iter()
        .map(String::as_str)
        .filter(|r| *r == "move" || *r == "entry")
        .collect();
    assert_eq!(after.first(), Some(&"entry"), "{after:?}");
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["y"]), Some(x));
    assert_eq!(w.remote.id_at(&["x"]), Some(y));
}

/// The planner's decision for the root of a share at `Team`, after a lost
/// database that knew the share (`MetaKey::LostDatabaseMounts`), where the
/// disk holds a folder `Team` with `a.txt` equal to the share's `a.txt`,
/// and the share's listing in progress or whole.
fn share_root_decision(listing: bool) -> crate::plan::Decision {
    share_root_decision_with(listing, Vec::new(), BTreeSet::new())
}

/// `share_root_decision` with `extra` rows written over that state (nodes
/// 3 and 4 are the device's `Team` and `a.txt`, 2 and 5 the share's), and
/// the nodes `in_flight` busy with an operation.
// One fixed set of rows, written out field by field so the test reads as
// the state it sets up; splitting it would hide that state.
#[allow(clippy::too_many_lines)]
pub(super) fn share_root_decision_with(
    listing: bool,
    extra: Vec<crate::store::Write>,
    in_flight: BTreeSet<crate::ids::NodeId>,
) -> crate::plan::Decision {
    use crate::ids::{Cursor, Etag, FileId, Kind, MountId, NodeId, Perms, RemoteId};
    use crate::names::{LocalName, NameKey};
    use crate::store::{MetaKey, Write};
    use crate::tree::{
        Crypt, ListReason, Listing, LocalRow, MountKind, MountRow, RemoteRow, RowSource,
    };
    let cfg = World::config(VolumeRules::LINUX);
    let h = Hash::of(b"a by ada");
    let mount = |id: &str, kind: MountKind, root: u64, path: Vec<String>| MountRow {
        id: MountId(id.into()),
        kind,
        storage: format!("{id}:1"),
        epoch: "e1".into(),
        root_remote: RemoteId(format!("r{root}")),
        root_node: NodeId(root),
        local_path: path,
        perms: Perms(31),
        owner: id.into(),
        owner_name: id.into(),
        trash: true,
        versions: true,
        prompt_ask: false,
        selected: true,
        cursor: Some(Cursor("c1".into())),
        listing: None,
        caught_up: true,
        caught_up_round: 1,
    };
    let local = |n: u64, parent: Option<u64>, name: &str, kind: Kind, hash| LocalRow {
        node: NodeId(n),
        parent: parent.map(NodeId),
        name: LocalName(name.as_bytes().to_vec()),
        key: NameKey(name.into()),
        kind,
        file_id: FileId {
            volume: 1,
            id: u128::from(n),
        },
        size: 8,
        mtime_ns: 1,
        ctime_ns: 1,
        exec: false,
        hash,
        birth_ns: None,
    };
    let remote = |n: u64, parent: Option<&str>, name: &str, kind: Kind, hash| RemoteRow {
        node: NodeId(n),
        id: RemoteId(format!("r{n}")),
        mount: MountId("share".into()),
        parent: parent.map(|p| RemoteId(p.into())),
        name: name.into(),
        kind,
        size: 8,
        mtime_us: 1,
        etag: Some(Etag(format!("t{n}"))),
        hash,
        exec: false,
        seq: 1,
        crypt: Crypt::None,
        departed: None,
        listed: 0,
        source: RowSource::Listing,
    };
    let home = mount("home", MountKind::Home, 1, vec![]);
    let mut share = mount("share", MountKind::Share, 2, vec!["Team".into()]);
    if listing {
        share.listing = Some(Listing {
            reason: ListReason::First,
            page: Some("p2".into()),
            cursor: None,
            generation: 1,
        });
    }
    let mut store = MemStore::new();
    store
        .apply(vec![
            Write::PutMeta(MetaKey::LostDatabaseMounts, "home\nshare".into()),
            Write::PutMount(home.clone()),
            Write::PutMount(share.clone()),
            Write::PutNode(NodeId(1), home.id.clone()),
            Write::PutNode(NodeId(2), share.id.clone()),
            Write::PutNode(NodeId(3), home.id.clone()),
            Write::PutNode(NodeId(4), home.id.clone()),
            Write::PutNode(NodeId(5), share.id.clone()),
            Write::PutLocal(local(1, None, "", Kind::Folder, None)),
            Write::PutLocal(local(3, Some(1), "Team", Kind::Folder, None)),
            Write::PutLocal(local(4, Some(3), "a.txt", Kind::File, Some(h))),
            Write::PutRemote(remote(2, None, "Team", Kind::Folder, None)),
            Write::PutRemote(remote(5, Some("r2"), "a.txt", Kind::File, Some(h))),
        ])
        .expect("rows");
    store.apply(extra).expect("extra rows");
    let mounts = [(home.id.clone(), home), (share.id.clone(), share)].into();
    let none = BTreeSet::new();
    let problems = BTreeMap::new();
    let ignore = crate::ignore::IgnoreRules::new(&cfg.ignore).0;
    let next = std::cell::Cell::new(10);
    let no_ignored = BTreeMap::new();
    let planner = crate::plan::Planner::new(
        &store,
        &cfg,
        &mounts,
        &none,
        &none,
        &none,
        &ignore,
        &no_ignored,
        in_flight,
        &none,
        250,
        &problems,
        &none,
        NodeId(1),
        &next,
        BTreeMap::new(),
        0,
    );
    planner.plan(NodeId(2)).expect("planned")
}

/// F7 (Q1d): the share's folder is compared only with the share's whole
/// listing. With a listing in progress the root waits; once it is whole
/// the same folder is adopted. (The engine plans nothing while a selected
/// mount is listed, `ready_to_plan`; the planner's own check is what
/// holds where that is not so, and is checked here on its own.)
#[test]
fn review_q1_the_planner_compares_only_with_a_whole_listing() {
    use crate::plan::Decision;
    assert!(
        matches!(share_root_decision(true), Decision::Wait(_)),
        "{:?}",
        share_root_decision(true)
    );
    assert!(
        matches!(share_root_decision(false), Decision::Record(_)),
        "{:?}",
        share_root_decision(false)
    );
}

/// E52 from the simulator (quick seed 23,
/// `e52-a-root-back-asks-a-deleted-entry-for-ever`): a write refused for
/// the state it assumed leaves a hold on the node, kept across a start
/// (F3); before the next write the entry is read by its id. Here the web
/// deletes the file meanwhile, so that read is answered 404, after the
/// feed has brought the removal. The 404 is the read the hold waited for:
/// it is asked once, and the edit goes up as a new file. Before, the hold
/// stayed, the node was planned again, and the same read went out at every
/// pass, for ever (I7).
#[test]
fn review_e52_a_hold_whose_entry_is_gone_is_read_once() {
    for (seed, status, code) in [(9240, 412, "precondition"), (9241, 423, "locked")] {
        let (mut w, e) = edit_refused(seed, status, code);
        let mut e = restart(e);
        w.remote.client_delete(&["a.txt"]);
        e.notify(Event::RemoteHint);
        let from = w.remote.log.len();
        settle(&mut w, &mut e);
        let reads = w.remote.log[from..]
            .iter()
            .filter(|r| *r == "entry")
            .count();
        assert!(reads <= 1, "{code}: the entry asked {reads} times");
        // The feed's removal ended the hold: no read of the gone entry,
        // and no whole listing for a 404 nothing explains (V9 of the
        // delta review of 2026-11-30 found the resync).
        let listings = w.remote.log[from..].iter().filter(|r| *r == "tree").count();
        assert_eq!(listings, 0, "{code}: the mount was listed again");
        assert_empty(&w.remote.repeated);
        if status == 412 {
            assert_eq!(
                w.remote.read_path(&["a.txt"]).as_deref(),
                Some(&b"a edited here"[..]),
                "the edit went up"
            );
            assert_converged(&w, &e);
        }
    }
}
