//! Regressions for the simulator's fresh range 23200 to 24399, each named
//! after the cause it keeps and the seeds that found it.
//!
//! - Seeds 23805 and 23589: a write refused 412 `epoch` from a transfer's
//!   step resyncs its mount (`resync_without_history`), and the resync
//!   clears the temporary file of every other download of the mount
//!   (`drop_held_of_mount`). That removal went out under the transfer's
//!   own footprint (rule 2 of the durability boundary), which covers only
//!   the step's own item: the other download's progress rows, written by
//!   its own step and not yet durable, were on the very file removed. A
//!   power cut then kept the removal and lost the rows, which still named
//!   the file the next start would resume from.
//!
//! - Seeds 24188 and 23408: a process that dies after the person
//!   confirmed a new instance and before its first mounts answer starts
//!   again over a store with no mount rows and its nodes under their
//!   mounts' ids, as E49 makes it on purpose. The engine was right; the
//!   consistency check's "every node of a mount the store has" was not,
//!   for that window (the lead's ruling of 2026-12-06).
//! - Seed 23415: a share's folder removed on the device, the person's own
//!   folder made at its place, and Hearth deletes a file of the share:
//!   its node keeps only its base, inside the listed share's folder. The
//!   engine keeps the base (R55: a put-back of the folder takes Hearth's
//!   deletion by it); I8's coverage did not look up the base (the lead's
//!   ruling of 2026-12-06).
//! - Seed 23547: the person renames the engine's own folder `.hearthsync`
//!   into the tree. Its marker gone, the root is "unavailable" (3.11):
//!   sync pauses and nothing is deleted anywhere (I6); at the person's
//!   "go on" (R5) the engine writes its folder again, and the moved folder
//!   is the person's, synced as ordinary files. (The simulator's and the
//!   model's I4 took the moved marker for content never whole: their
//!   fault, by the lead's ruling of 2026-12-06.)
//! - Seed 23863: the web deletes a folder of 51 files, the device asks
//!   (3.11), Hearth is restored from its backup with the folder in it,
//!   and the person answers "go on". The engine, paused, had not read
//!   Hearth since the question, carried the answer out on its old
//!   picture and removed the 51 files from the device. A restore makes
//!   the mount resync as after a lost database, and any approval, count
//!   or question of the guard for it is void then (R22 part 2, the lead's
//!   ruling of 2026-12-06); Hearth is read again before an answer is
//!   carried out.
//! - Seed 23768: a download's exchange was made and the process died
//!   before it was recorded; the person then removed the downloaded file.
//!   At the start the swap was a place not as expected, and the file the
//!   exchange took out stayed under its temporary name, tried again every
//!   few minutes for ever (I7). It goes back at its free name now, and
//!   the node is planned again from what is there. And whatever keeps a
//!   window's place not as expected, the window ends after
//!   `WINDOW_TRIES` tries (the lead's ruling on R24 (b)). Only what the
//!   operation took aside is kept then: a download's own bytes under its
//!   temporary name, before its exchange, are given up with the download
//!   (E29's `Aborting`); a file a standing exchange replaced is kept
//!   beside as a recorded conflict copy with its own pictures, never put
//!   back under the identity the node's picture names, which the scan
//!   read as a rename (I9; review 20, M1).
//! - Seed 24062: Hearth's `n2.hearthtmp/n3.hearthtmp` was listed
//!   `engine_name` beside its folder `n2.hearthtmp`, already listed so.
//!   What is below an engine-named folder is covered by that folder's one
//!   listing (R14, R21; the lead's ruling).
//! - Seed 23595: a folder the person made was renamed to `.htaccess`
//!   before its making went out; the making of the old name was sent,
//!   refused `e2ee_required`, and the folder listed for that. A folder
//!   moved or renamed since the plan is planned again at the first try
//!   too: the name's refusal wins, and nothing is sent (the lead's ruling).
//!
//! Every world here has the witness of the store's durability on its disk
//! and Hearth (`setup`, `new_store`): the witness fails a run whose call
//! goes ahead of a batch it depends on.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::env::Clock;
use crate::ids::{MountId, NodeId};
use crate::names::LocalPath;
use crate::store::{Store, Write};
use crate::testkit::Fault;
use crate::testkit::{FakeRemote, Settled, Watched, run_to_idle};
use crate::tree::{OpKind, OpState, ProblemKind};

/// Seeds 23805 (an upload with a session) and 23589 (a small file's
/// replace): the write of an edited file was refused once for a moment
/// (503) and waits for its next try; meanwhile a download is between two
/// of its ranges, its last range's rows not yet durable. Hearth is
/// restored, the write's next try is refused 412 `epoch`, and the resync
/// clears the download's temporary file: it must make those rows durable
/// first. Before the fix the witness failed the run at the disk's
/// `remove_temp` on the download's temporary file. Each size of the
/// edited file is tried (`small_file_max` is 8: up to it a replace, above
/// it a session), and the restore is put at each such moment in turn; the
/// scene must be met at least once for each.
#[test]
fn fresh_23805_a_resync_from_a_transfer_step_clears_another_downloads_temp_after_its_rows() {
    for (edit, first) in [
        (&b"c19"[..], "replace_content"),
        (&[b'y'; 40][..], "upload_start"),
    ] {
        let mut met = 0;
        for k in 0..12 {
            let mut cfg = World::config(VolumeRules::LINUX);
            cfg.range_size = 4;
            cfg.small_file_max = 8;
            let mut w = World::new(23_805 + k, VolumeRules::LINUX);
            let store = new_store(&mut w);
            w.remote.client_write(&["f3.txt"], b"c1");
            w.remote.client_write(&["d1", "f7.txt"], b"c5");
            let mut e = Engine::new(store, cfg).expect("valid settings");
            settle(&mut w, &mut e);
            w.remote.faults.push_back(Fault::RefuseRequest(
                first.into(),
                503,
                "unavailable".into(),
            ));
            w.remote.client_write(&["d1", "f7.txt"], &[b'x'; 64]);
            w.fs.write(&["f3.txt"], edit);
            e.notify(Event::FolderChanged(LocalPath::root()));
            e.notify(Event::RemoteHint);
            // The moments the scene needs: the write refused and waiting,
            // the download between two ranges with its last range's rows
            // pending. The restore lands at the k-th of them, and the
            // clock moves past the write's wait, so that its next try
            // comes before the download's next range.
            let mut seen = 0;
            let mut fired = false;
            for _ in 0..BOUND {
                let ops = e.store().ops().expect("readable");
                let downloading = ops
                    .iter()
                    .any(|o| o.kind == OpKind::Download && o.state == OpState::Transferring);
                let write_waits = ops
                    .iter()
                    .any(|o| matches!(o.kind, OpKind::Upload | OpKind::UploadNew));
                if downloading
                    && write_waits
                    && w.remote.faults.is_empty()
                    && e.store().unsynced_batches() > 0
                    && w.remote.log.last().is_some_and(|r| r == "read")
                {
                    if seen == k {
                        w.remote.new_epoch("e2");
                        let later = w.clock.now_ns() + 3_600_000_000_000;
                        w.clock.set(later);
                        fired = true;
                        break;
                    }
                    seen += 1;
                }
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("no store failure");
                }
            }
            if !fired {
                continue;
            }
            met += 1;
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"c1", edit, &[b'x'; 64]]);
        }
        assert!(met > 0, "the scene was never met for {first}");
    }
}

/// Seeds 24188 and 23408: a new instance (the same files, the same mount
/// ids) is confirmed, and the process dies before the new instance's first
/// mounts answer. The store is E49's window: no mount row, every node under
/// its mount's id. It is consistent, and the start over it converges and
/// loses nothing. Before the ruling the check named every node: "its
/// mount home is not in the store".
#[test]
fn fresh_24188_a_crash_between_a_confirmed_new_instance_and_its_mounts_answer() {
    let (mut w, e) = synced(
        24_188,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.write(&["local-only.txt"], b"mine");
    let mut rebuilt = FakeRemote::new();
    rebuilt.client_write(&["a.txt"], b"a");
    rebuilt.client_write(&["d", "b.txt"], b"b");
    w.remote = Watched::new(rebuilt);
    w.remote.instance = "instance-2".into();
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        matches!(r, Settled::Paused(PauseReason::InstanceChanged { .. })),
        "{r:?}"
    );
    e.confirm_new_instance().expect("no store failure");
    // The crash: the next start finds what is durable (the confirm is).
    let store = e.into_store();
    assert!(store.mounts().expect("readable").is_empty(), "E49's window");
    let c = check_consistency(&store).expect("readable");
    assert!(c.is_empty(), "I11 in E49's window: {c:#?}");
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"a", b"b", b"mine"]);
}

/// The twin: with mounts in the store, a node under a mount it does not
/// have is still named. Only E49's window, no mount at all, waits.
#[test]
fn fresh_24188_twin_a_node_of_a_mount_not_held_is_named_while_mounts_are_there() {
    let (_, e) = synced(24_189, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let mut store = e.into_store();
    let orphan = store
        .all_nodes()
        .expect("readable")
        .into_iter()
        .find(|n| *n != NodeId(0))
        .expect("a node");
    store
        .apply(vec![Write::PutNode(orphan, MountId("gone".into()))])
        .expect("applied");
    let c = check_consistency(&store).expect("readable");
    assert!(
        c.iter()
            .any(|x| x.contains("its mount gone is not in the store")),
        "{c:#?}"
    );
}

/// The share `Team` synced with `p2` and `p3`.
fn synced_team(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::MACOS);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "p2"], b"p2");
    w.remote.client_write(&["Team", "p3"], b"p3");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Seed 23415: the person removes the share's folder and makes a folder
/// of their own at its place; Hearth deletes `Team/p3`; in every order the
/// engine hears of it. Both listings stand, `p3`'s node keeps its base
/// alone, inside the listed share's folder, and I8 holds. Before the
/// ruling I8 named it: "not converged: local false, remote false, base
/// true".
#[test]
fn fresh_23415_a_file_hearth_deletes_in_a_removed_shares_folder_is_covered_by_its_listing() {
    for order in 0..3u8 {
        let (mut w, mut e) = synced_team(23_415 + u64::from(order));
        match order {
            0 => {
                w.remote.client_delete(&["Team", "p3"]);
                w.fs.remove(&["Team"]);
                w.fs.mkdir_all(&["Team"]);
            }
            1 => {
                w.fs.remove(&["Team"]);
                w.fs.mkdir_all(&["Team"]);
                e.notify(Event::FolderChanged(LocalPath::root()));
                settle(&mut w, &mut e);
                w.remote.client_delete(&["Team", "p3"]);
            }
            _ => {
                w.fs.remove(&["Team"]);
                w.fs.mkdir_all(&["Team"]);
                w.remote.client_delete(&["Team", "p3"]);
                e.notify(Event::RemoteHint);
                settle(&mut w, &mut e);
            }
        }
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let obs = e.observe().expect("observable");
        let listed: Vec<_> = obs
            .problems
            .iter()
            .map(|p| (p.kind, p.path.clone()))
            .collect();
        assert_eq!(
            listed,
            vec![
                (ProblemKind::MountRootMissing, "Team".to_owned()),
                (ProblemKind::MountPlaceTaken, "Team".to_owned()),
            ],
            "order {order}"
        );
        assert!(
            obs.nodes
                .iter()
                .any(|n| n.local.is_none() && n.remote.is_none() && n.synced.is_some()),
            "order {order}: the base of p3 is kept (R55)"
        );
        let v = guarantees::i8_converged(&obs);
        assert!(v.is_empty(), "order {order}: I8: {v:#?}");
        assert!(
            w.remote.read_path(&["Team", "p2"]).is_some(),
            "order {order}"
        );
        assert_nothing_lost(&w, &[b"p2"]);
    }
}

/// The twin: a node with its base alone whose base is in no listed folder
/// is not converged, and I8 says so, a listing elsewhere notwithstanding.
#[test]
fn fresh_23415_twin_a_base_alone_outside_any_listed_folder_fails_i8() {
    let (mut w, mut e) = synced(
        23_418,
        VolumeRules::LINUX,
        &[(&["d", "f.txt"], b"f"), (&["e", "g.txt"], b"g")],
    );
    w.fs.denied.push(LocalPath::from_strs(&["e"]));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["e"])));
    settle(&mut w, &mut e);
    let mut obs = e.observe().expect("observable");
    assert!(
        !obs.problems.is_empty(),
        "a listing elsewhere: {:?}",
        obs.problems
    );
    let f = obs
        .nodes
        .iter_mut()
        .find(|n| {
            n.local
                .as_ref()
                .is_some_and(|l| l.name.as_str() == Some("f.txt"))
        })
        .expect("f.txt");
    f.local = None;
    f.remote = None;
    let node = f.node;
    let v = guarantees::i8_converged(&obs);
    assert!(
        v.iter()
            .any(|x| x.detail.starts_with(&format!("{node} not converged"))),
        "{v:#?}"
    );
}

/// Seed 23547: `.hearthsync` renamed to `d8/d10`. The engine pauses with
/// the root unavailable and sends no write, also when told of changes
/// again; at the person's "go on" its folder is written again, the moved
/// folder's files go up as the person's (its marker among them), nothing
/// is lost, and the engine comes to rest with no request but the wait.
#[test]
fn fresh_23547_the_engines_folder_moved_into_the_tree_pauses_then_is_the_persons() {
    let (mut w, mut e) = synced(
        23_547,
        VolumeRules::MACOS,
        &[(&["d1", "f7.txt"], b"c5"), (&["d8", "x"], b"x")],
    );
    w.fs.rename(&[".hearthsync"], &["d8", "d10"]);
    let moved_marker =
        w.fs.read_file(&["d8", "d10", "root"])
            .expect("the marker moved");
    let from = w.remote.log.len();
    for _ in 0..2 {
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d8"])));
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
    }
    assert!(
        !w.remote.log[from..].iter().any(|r| r.starts_with("delete")
            || r.starts_with("upload")
            || r == "create_file"
            || r == "make_folder"
            || r == "move"),
        "nothing is sent while the root is unavailable: {:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.fs.read_file(&["d1", "f7.txt"]).as_deref(),
        Some(&b"c5"[..])
    );
    e.confirm_replaced_root(&mut w.env())
        .expect("no store failure");
    settle(&mut w, &mut e);
    assert!(
        w.fs.exists(&[".hearthsync", "root"]),
        "the engine's folder is written again"
    );
    assert_eq!(
        w.remote.read_path(&["d8", "d10", "root"]).as_deref(),
        Some(&moved_marker[..]),
        "the moved folder is the person's: its file goes up"
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"c5", b"x", &moved_marker]);
    let at_rest = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(
        w.remote.log[at_rest..].iter().all(|r| r == "wait"),
        "no loop: {:?}",
        &w.remote.log[at_rest..]
    );
}

/// Seed 23863: a hundred and ten files of `big` removed on the web; the device asks;
/// Hearth is restored with them (their entries back, new epochs); the
/// person answers "go on". Nothing is removed from the device: Hearth is
/// read again before the answer is carried out, the restore resyncs the
/// mount, and the answer has nothing left to approve. Before, the files
/// were removed from the device on the old picture, Hearth holding them.
#[test]
fn fresh_23863_an_answer_given_after_a_restore_removes_nothing() {
    let (mut w, mut e) = setup(23_863, VolumeRules::LINUX);
    for i in 0..110 {
        w.remote.client_write(
            &["big", &format!("b{i:03}.txt")],
            format!("b{i}").as_bytes(),
        );
    }
    for i in 0..20 {
        w.remote
            .client_write(&["d", &format!("o{i:02}.txt")], format!("o{i}").as_bytes());
    }
    settle(&mut w, &mut e);
    let big = w.remote.id_at(&["big"]).expect("on Hearth");
    w.remote.client_delete(&["big"]);
    e.notify(Event::RemoteHint);
    let v =
        super::e54_e61::run_to_question(&mut w, &mut e).expect("110 files removed: the question");
    w.remote.client_restore(&big);
    w.remote.new_epoch("restored");
    let from = w.remote.log.len();
    e.approve_mass_change(v.token);
    // Never fewer than the hundred and thirty on the device, at any step: brought back
    // afterwards, the files were still removed in between (as before).
    let mut idle = 0;
    for _ in 0..BOUND {
        if step_or_wake(&mut w, &mut e) == StepOutcome::Worked {
            idle = 0;
        } else {
            idle += 1;
            if idle > 3 {
                break;
            }
            e.wait_remote(&mut w.env(), 0).expect("no store failure");
        }
        assert_eq!(
            w.fs.user_files().len(),
            130,
            "nothing removed from the device"
        );
    }
    settle(&mut w, &mut e);
    assert_eq!(w.remote.files().len(), 130, "{:?}", &w.remote.log[from..]);
    assert_converged(&w, &e);
}

/// Seed 23768: `n1.md` synced with c1; Hearth's edit c9 is downloaded; the
/// process dies at each write of the store from the download's verified
/// file on, and the scenes where the exchange was made and not recorded
/// are kept; the person then removes `n1.md`, and the engine starts
/// again. It comes to rest with Hearth's content at the name, c1 nowhere
/// lost and nothing under a temporary name. Before, it never came to rest.
#[test]
fn fresh_23768_a_swap_whose_download_the_person_removed_after_a_crash_ends() {
    let mut met = 0;
    for cut in 0..40 {
        let (mut w, mut e) = synced(23_768, VolumeRules::LINUX, &[(&["n1.md"], b"c1")]);
        w.remote.client_write(&["n1.md"], b"c9 from the web");
        e.notify(Event::RemoteHint);
        for _ in 0..BOUND {
            let verified = e
                .store()
                .ops()
                .expect("readable")
                .iter()
                .any(|o| o.kind == OpKind::Download && o.state == OpState::Verified);
            if verified {
                break;
            }
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("no store failure");
            }
        }
        e.store_mut().fail_writes_after(Some(cut));
        let mut died = false;
        for _ in 0..50 {
            if e.step(&mut w.env()).is_err() {
                died = true;
                break;
            }
        }
        if !died {
            break;
        }
        let mut store = e.into_store();
        store.fail_writes_after(None);
        // The scene: the exchange made, not recorded.
        let op = store
            .ops()
            .expect("readable")
            .into_iter()
            .find(|o| o.kind == OpKind::Download);
        let swapped_unrecorded = op.as_ref().is_some_and(|o| {
            o.state == OpState::Swapping
                && store
                    .transfer(o.id)
                    .expect("readable")
                    .and_then(|t| t.new_file_id)
                    .is_some_and(|f| w.fs.file_id_at(&["n1.md"]) == Some(f.id))
        });
        if !swapped_unrecorded {
            continue;
        }
        met += 1;
        w.fs.remove(&["n1.md"]);
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["n1.md"]).as_deref(),
            Some(&b"c9 from the web"[..]),
            "cut {cut}"
        );
        assert!(e.store().ops().expect("readable").is_empty(), "cut {cut}");
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"c1", b"c9 from the web"]);
    }
    assert!(met > 0, "the scene was never met");
}

/// The lead's ruling on R24 (b), with seed 23768: a download's check of
/// the file it replaced is refused at every try (the disk refuses the
/// removal of the temporary file, a wait for a change). After
/// `WINDOW_TRIES` tries the replaced file goes back beside the download
/// as a conflict copy, the window closes, both contents are kept, and
/// other work runs again: Hearth's next edit of another file comes down.
/// Before, the window was tried again every few minutes for ever and
/// nothing else ran.
#[test]
fn fresh_23768_a_window_whose_check_is_refused_for_good_ends_after_its_tries() {
    let (mut w, mut e) = synced(
        23_769,
        VolumeRules::LINUX,
        &[(&["n1.md"], b"c1"), (&["other.txt"], b"o1")],
    );
    w.remote.client_write(&["n1.md"], b"c9 from the web");
    e.notify(Event::RemoteHint);
    to_verified(&mut w, &mut e);
    // From the swap on, every removal of the temporary file is refused.
    let mut steps = 0;
    let mut held = 0;
    while !e.store().ops().expect("readable").is_empty() {
        steps += 1;
        assert!(steps < 200, "the window never ends");
        w.fs.fail_call = Some(("remove_temp", crate::fs::FsError::PermissionDenied));
        let _ = step_or_wake(&mut w, &mut e);
        if e.store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.state == OpState::Swapped && o.attempt > 0)
        {
            held += 1;
        }
    }
    w.fs.fail_call = None;
    assert!(held > 0, "the window was held by a refused check");
    let copies = conflict_copies(&w);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies.values().all(|v| v == b"c1"), "{copies:?}");
    assert_eq!(
        w.fs.read_file(&["n1.md"]).as_deref(),
        Some(&b"c9 from the web"[..])
    );
    w.remote.client_write(&["other.txt"], b"o2");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["other.txt"]).as_deref(), Some(&b"o2"[..]));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"c1", b"c9 from the web", b"o2"]);
}

/// Runs the engine until a download's bytes are whole and verified, the
/// step before its exchange (R24's window opens at the next).
fn to_verified(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..BOUND {
        if e.store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::Download && o.state == OpState::Verified)
        {
            return;
        }
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("no store failure");
        }
    }
    panic!("no download was verified");
}

/// The conflict copies on the disk as I9 judges them: each named copy
/// against the node `n1.md` it lost to. The disk is read, not the
/// engine's record, so a copy the engine made without recording it is
/// judged as well.
fn i9_on_disk(w: &World, e: &Engine<MemStore>) -> Vec<crate::guarantees::Violation> {
    let obs = e.observe().expect("observable");
    let node_at = |name: &str| {
        let at = LocalPath::from_strs(&[name]);
        obs.nodes
            .iter()
            .find(|n| n.local_path.as_ref() == Some(&at))
            .map(|n| n.node)
    };
    let winner = node_at("n1.md").expect("n1.md synced");
    let rows: Vec<crate::tree::ConflictRow> = conflict_copies(w)
        .into_iter()
        .zip(1..)
        .map(|((name, bytes), id)| crate::tree::ConflictRow {
            id: crate::ids::ConflictId(id),
            node: winner,
            copy: node_at(&name).expect("the copy synced"),
            hash: Some(Hash::of(&bytes)),
            name,
            at_ns: 0,
        })
        .collect();
    guarantees::i9_conflict_copies(&obs, &rows)
}

/// Review 20, M1, with the reviewer's scene: Hearth's edit of `n1.md` is
/// verified, then the web deletes a folder of sixty files and the person
/// is asked (3.11); every removal of a temporary file is refused. The
/// download's exchange is made and the take-away of the replaced `c1` is
/// refused at every try. After `WINDOW_TRIES` tries `c1` went back beside
/// `n1.md` by name alone, under the file identity the node's local
/// picture still named: the scan took it for a rename of `n1.md`, sent
/// it, and Hearth's `c9` came down into the copy; the next window made a
/// second copy. Two copies of Hearth's current content (I9). Now the copy
/// is kept with its own pictures: one copy, of `c1`. (The approved
/// removals' own put-backs still bring the question back: review 20, N1.)
#[test]
fn fresh_23768_a_window_ended_beside_a_download_makes_one_copy_of_the_replaced_file() {
    let (mut w, mut e) = setup(26_006, VolumeRules::LINUX);
    for i in 0..60 {
        w.remote.client_write(
            &["big", &format!("b{i:02}.txt")],
            format!("b{i}").as_bytes(),
        );
    }
    for i in 0..20 {
        w.remote
            .client_write(&["d", &format!("o{i:02}.txt")], format!("o{i}").as_bytes());
    }
    w.remote.client_write(&["n1.md"], b"c1");
    settle(&mut w, &mut e);
    w.remote.client_write(&["n1.md"], b"c9 from the web");
    e.notify(Event::RemoteHint);
    to_verified(&mut w, &mut e);
    w.remote.client_delete(&["big"]);
    e.notify(Event::RemoteHint);
    let mut asked = 0;
    for _ in 0..2000 {
        w.fs.fail_call = Some(("remove_temp", crate::fs::FsError::PermissionDenied));
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Paused(PauseReason::MassChange(v)) => {
                asked += 1;
                assert!(asked < 5, "asked over and over");
                e.approve_mass_change(v.token);
            }
            StepOutcome::Idle { wake_at } => {
                if let Some(t) = wake_at
                    && t > w.clock.now_ns()
                {
                    w.clock.set(t);
                }
                e.wait_remote(&mut w.env(), 0).expect("no store failure");
                if asked > 0 && e.store().ops().expect("readable").is_empty() {
                    break;
                }
            }
            _ => {}
        }
        assert_nothing_lost(&w, &[b"c1", b"c9 from the web"]);
    }
    w.fs.fail_call = None;
    settle(&mut w, &mut e);
    let v = i9_on_disk(&w, &e);
    assert!(v.is_empty(), "I9: {v:#?}");
    let copies = conflict_copies(&w);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies.values().all(|v| v == b"c1"), "{copies:?}");
    assert_eq!(
        w.fs.read_file(&["n1.md"]).as_deref(),
        Some(&b"c9 from the web"[..])
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"c1", b"c9 from the web"]);
}

/// Review 20, M1, the case the review names: a download's exchange is
/// refused (the disk denies it) and so is every removal of its temporary
/// file, which holds the download's own bytes. After `WINDOW_TRIES` tries
/// those bytes were "put back" beside `n1.md` as a conflict copy of
/// Hearth's current content, a new one each cycle (I9). The download is
/// given up instead, as E29 gives one up (`Aborting`, its temp named in
/// the journal): no copy, the window closes, and once the disk allows it
/// all converges with Hearth's content in place.
#[test]
fn fresh_23768_a_downloads_own_bytes_in_the_window_make_no_conflict_copy() {
    let (mut w, mut e) = synced(23_770, VolumeRules::LINUX, &[(&["n1.md"], b"c1")]);
    w.remote.client_write(&["n1.md"], b"c9 from the web");
    e.notify(Event::RemoteHint);
    to_verified(&mut w, &mut e);
    w.fs.refuse_calls = vec![
        ("exchange", crate::fs::FsError::PermissionDenied),
        ("remove_temp", crate::fs::FsError::PermissionDenied),
    ];
    let mut aborted = false;
    for _ in 0..400 {
        let _ = step_or_wake(&mut w, &mut e);
        aborted |= e
            .store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::Download && o.state == OpState::Aborting);
        assert_nothing_lost(&w, &[b"c1", b"c9 from the web"]);
    }
    let copies = conflict_copies(&w);
    w.fs.refuse_calls.clear();
    assert!(copies.is_empty(), "{copies:?}");
    assert!(aborted, "the download was never given up");
    settle(&mut w, &mut e);
    let v = i9_on_disk(&w, &e);
    assert!(v.is_empty(), "I9: {v:#?}");
    assert!(conflict_copies(&w).is_empty());
    assert_eq!(
        w.fs.read_file(&["n1.md"]).as_deref(),
        Some(&b"c9 from the web"[..])
    );
    assert_converged(&w, &e);
}

/// Seed 24062: Hearth holds `n2.hearthtmp`, with `n3.hearthtmp` and a file
/// in it. Only the folder is listed; nothing of it comes down.
#[test]
fn fresh_24062_what_is_below_an_engine_named_folder_is_covered_by_its_listing() {
    let (mut w, mut e) = setup(24_062, VolumeRules::MACOS);
    w.remote.client_mkdir(&["n2.hearthtmp"]);
    w.remote.client_mkdir(&["n2.hearthtmp", "n3.hearthtmp"]);
    w.remote.client_write(&["n2.hearthtmp", "f.txt"], b"f");
    settle(&mut w, &mut e);
    let obs = e.observe().expect("observable");
    let listed: Vec<_> = obs.problems.iter().map(|p| p.path.clone()).collect();
    assert_eq!(
        listed,
        vec!["n2.hearthtmp".to_owned()],
        "{:?}",
        obs.problems
    );
    assert!(!w.fs.exists(&["n2.hearthtmp"]));
    let v = guarantees::i10_problems_listed(&obs);
    assert!(v.is_empty(), "I10: {v:#?}");
}

/// Seed 23595: under the encryption policy the person makes `d11`, and
/// renames it to `.htaccess` once its making is journaled. The making is
/// never sent; the folder is listed for its name.
#[test]
fn fresh_23595_a_folder_renamed_to_a_refused_name_before_its_making_is_listed_for_the_name() {
    let (mut w, mut e) = setup(23_595, VolumeRules::LINUX);
    w.remote.e2ee_required = true;
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["d11"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    for _ in 0..BOUND {
        if e.store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::MkdirRemote)
        {
            break;
        }
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("no store failure");
        }
    }
    let from = w.remote.log.len();
    w.fs.rename(&["d11"], &[".htaccess"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(
        !w.remote.log[from..].iter().any(|r| r == "make_folder"),
        "{:?}",
        &w.remote.log[from..]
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
        vec![(ProblemKind::NameRefused, ".htaccess".to_owned())]
    );
}

/// Seed 23595 whole: the making of `d11` is refused for the encryption
/// policy and listed so; then the person renames it to `.htaccess`. The
/// name's refusal wins: it is listed `name_refused`, and nothing is sent.
#[test]
fn fresh_23595_a_folder_listed_for_the_policy_then_renamed_to_a_refused_name() {
    let (mut w, mut e) = setup(23_596, VolumeRules::LINUX);
    w.remote.e2ee_required = true;
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["d11"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let listed = |e: &Engine<MemStore>| -> Vec<(ProblemKind, String)> {
        e.observe()
            .expect("observable")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect()
    };
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "d11".to_owned())]
    );
    let from = w.remote.log.len();
    w.fs.rename(&["d11"], &[".htaccess"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(
        !w.remote.log[from..].iter().any(|r| r == "make_folder"),
        "{:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::NameRefused, ".htaccess".to_owned())]
    );
}
