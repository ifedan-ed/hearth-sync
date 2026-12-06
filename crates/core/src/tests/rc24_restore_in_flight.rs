//! A restore of Hearth (a new epoch, R22 part 2, R27) heard while an
//! operation is part way through on the disk: the review's scene for
//! mutant `R17-restore-ignore-inflight` (`drop_held_of_mount` keeps the
//! hash of a node whose operation has begun on the disk). I1: no saved
//! bytes are lost, whatever the stop.
//!
//! - `MidSwap`: a download on the home mount at `Swapping` when Hearth is
//!   restored (the exchange made, its flush failed), with an edit that
//!   landed in the old file as it was exchanged (it must come back as a
//!   conflict copy). The engine hears nothing from Hearth between a swap
//!   and its check (R24 (b): `Engine::run` and `remote_wait` wait for the
//!   window), so the restore is taken in once the check is done, or,
//!   after a stop, once the start has finished it.
//! - `DownloadTrashing`, `DownloadRestoring`, `DeleteTrashing`,
//!   `DeleteRestoring`: on an outside storage (no versions, no trash), the
//!   states of `begun_on_disk` outside the window, where the restore is
//!   heard while the operation waits for its next try: the replaced or
//!   removed file is under the operation's temporary name.
//!
//! Without the exception (the mutant), the replace's node is read while
//! the download stands at its name and the old file waits to go back:
//! Hearth's content on the outside storage was lost (I1), and the
//! removal scenes looped (I7).
//!
//! Each scene runs to rest as is, then with a failed disk call at every
//! call from the restore on (the engine goes on), with a stop there (a
//! power cut and a start from the store), and with a lost database there.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::fs::FsError;
use crate::store::Store;
use crate::tree::{OpKind, OpState, ProblemKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    MidSwap,
    DownloadTrashing,
    DownloadRestoring,
    DeleteTrashing,
    DeleteRestoring,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    /// The call fails and the engine goes on.
    GoesOn,
    /// The device stops at the call: a power cut, a start from the store.
    Stop,
    /// The device stops at the call and the state database is lost.
    LostDatabase,
}

/// The engine's own files under the sync root but its marker.
fn engine_files(w: &World) -> Vec<String> {
    w.fs.files()
        .into_iter()
        .map(|f| f.path.display())
        .filter(|p| p.starts_with(".hearthsync/") && p != ".hearthsync/root")
        .collect()
}

fn op_state(e: &Engine<MemStore>, kind: OpKind) -> Option<OpState> {
    e.store()
        .ops()
        .expect("readable")
        .into_iter()
        .find(|o| o.kind == kind)
        .map(|o| o.state)
}

/// Steps until the first operation of `kind` is in `state`.
fn step_until(w: &mut World, e: &mut Engine<MemStore>, kind: OpKind, state: OpState) {
    for _ in 0..BOUND {
        if op_state(e, kind) == Some(state) {
            return;
        }
        if step_or_wake(w, e) != StepOutcome::Worked {
            let _ = e.wait_remote(&mut w.env(), 0);
        }
    }
    panic!("no {kind:?} reached {state:?}: {:#?}", e.store().ops());
}

/// An outside storage `Ext` (kind `external`, no versions, no trash):
/// the one place the computer's trash keeps what leaves (R56).
fn outside(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("ext:1", "external", "ext:1", "Ext", "Maintainer");
    w.remote.mount_mut("ext:1").trash = false;
    w.remote.mount_mut("ext:1").versions = false;
    for (p, b) in files {
        let mut at = vec!["Ext"];
        at.extend_from_slice(p);
        w.remote.client_write(&at, b);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

fn io(why: &str) -> FsError {
    FsError::Io(why.into())
}

/// The world at the moment Hearth is restored, the operation of the scene
/// in its state, and the contents I1 holds the run to.
fn scene(s: Scene) -> (World, Engine<MemStore>, Vec<&'static [u8]>) {
    let (mut w, mut e, saved): (_, _, Vec<&'static [u8]>) = match s {
        Scene::MidSwap => {
            let (mut w, mut e) = synced(
                24_201,
                VolumeRules::LINUX,
                &[(&["d", "f.txt"], b"c2"), (&["d", "g.txt"], b"g")],
            );
            w.remote.client_write(&["d", "f.txt"], b"theirs");
            e.notify(Event::RemoteHint);
            step_until(&mut w, &mut e, OpKind::Download, OpState::Verified);
            // A program saves into the old file as it is exchanged, and
            // the flush of the exchange fails: the journal says
            // `Swapping`, the replaced file is under the temporary name,
            // and the operation waits for its next try in R24's window.
            w.fs.edit_after_call = Some(("exchange", b"mine".to_vec()));
            w.fs.fail_call = Some(("sync_dir", io("the disk is busy")));
            step_until(&mut w, &mut e, OpKind::Download, OpState::Swapping);
            assert!(w.fs.fail_call.is_none(), "the flush failed");
            assert!(w.fs.edit_after_call.is_none(), "the edit landed");
            (w, e, vec![b"c2", b"theirs", b"g", b"mine"])
        }
        Scene::DownloadTrashing | Scene::DownloadRestoring => {
            let (mut w, mut e) = outside(24_202, &[(&["a.txt"], b"old"), (&["b.txt"], b"b")]);
            w.remote.client_write(&["Ext", "a.txt"], b"new");
            w.fs.fail_call = Some(("move_to_system_trash", io("the trash is busy")));
            e.notify(Event::RemoteHint);
            step_until(&mut w, &mut e, OpKind::Download, OpState::Trashing);
            if s == Scene::DownloadRestoring {
                // The trash refuses; the swap back fails once.
                w.fs.no_trash = Some("this volume has no trash".into());
                w.fs.fail_call = Some(("exchange", io("the disk is busy")));
                step_until(&mut w, &mut e, OpKind::Download, OpState::Restoring);
            }
            (w, e, vec![b"old", b"new", b"b"])
        }
        Scene::DeleteTrashing | Scene::DeleteRestoring => {
            let (mut w, mut e) = outside(24_203, &[(&["a.txt"], b"old"), (&["b.txt"], b"b")]);
            w.remote.client_delete(&["Ext", "a.txt"]);
            w.fs.fail_call = Some(("move_to_system_trash", io("the trash is busy")));
            e.notify(Event::RemoteHint);
            step_until(&mut w, &mut e, OpKind::DeleteLocal, OpState::Trashing);
            if s == Scene::DeleteRestoring {
                // The trash refuses; the way back to the name fails once.
                w.fs.no_trash = Some("this volume has no trash".into());
                w.fs.fail_call = Some(("rename_noreplace", io("the disk is busy")));
                step_until(&mut w, &mut e, OpKind::DeleteLocal, OpState::Restoring);
            }
            (w, e, vec![b"old", b"b"])
        }
    };
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    (w, e, saved)
}

/// Runs until idle; a pause for the root (a failed read of its marker)
/// ends when the host resumes, as it does once the root answers again.
fn to_rest(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..8 {
        match crate::testkit::run_to_idle(e, w, BOUND).expect("no store failure") {
            crate::testkit::Settled::Idle { .. } => return,
            crate::testkit::Settled::Paused(crate::engine::PauseReason::RootUnavailable) => {
                e.resume();
            }
            other => panic!("did not settle: {other:?}"),
        }
    }
    panic!("paused again and again");
}

/// Runs to rest, lets any `no_trash` listing go by the person's Remove
/// and the volume's trash back, and checks the end.
fn finish(w: &mut World, e: &mut Engine<MemStore>, saved: &[&[u8]], lost_db: bool) {
    to_rest(w, e);
    w.fs.no_trash = None;
    w.fs.fail_call = None;
    let no_trash: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .filter(|p| p.kind == ProblemKind::NoTrash)
        .filter_map(|p| p.node)
        .collect();
    for n in no_trash {
        e.remove_without_trash(n).expect("ok");
    }
    w.clock.advance(3_600_000_000_000);
    to_rest(w, e);
    let problems = e.observe().expect("observable").problems;
    assert_nothing_lost(w, saved);
    if lost_db
        && problems
            .iter()
            .any(|p| p.kind == ProblemKind::MountPlaceTaken && p.path == "Ext")
    {
        // A lost database with the outside storage's folder no longer
        // equal to Hearth's: the folder is the person's, kept and listed
        // (Q1), and nothing in it is matched with Hearth. Nothing is lost
        // and no temporary file is left behind.
        let tmp: Vec<String> = engine_files(w)
            .into_iter()
            .filter(|p| !p.starts_with(".hearthsync/recovered/"))
            .collect();
        assert!(tmp.is_empty(), "engine files left: {tmp:?}");
        return;
    }
    assert!(
        w.fs.user_files() == w.remote.files(),
        "disk and Hearth differ:\n disk {:?}\n hearth {:?}\n listed {problems:#?}",
        w.fs.user_files(),
        w.remote.files()
    );
    assert_converged(w, e);
    assert_nothing_lost(w, saved);
    let left: Vec<String> = engine_files(w)
        .into_iter()
        // After a lost database, a temp file of an operation nobody knows
        // any more is kept in `recovered/` (R17, R24 (e)).
        .filter(|p| !(lost_db && p.starts_with(".hearthsync/recovered/")))
        .collect();
    assert!(left.is_empty(), "engine files left: {left:?}");
}

/// The scene as is, then with `after` at every disk call from the
/// restore on.
fn every_call(s: Scene, after: After) {
    let (mut w, mut e, saved) = scene(s);
    let from = w.fs.calls.len();
    finish(&mut w, &mut e, &saved, false);
    let total = w.fs.calls.len() - from;
    let mut bad = Vec::new();
    for k in 0..total {
        let (mut w, mut e, saved) = scene(s);
        let at = w.fs.calls.len() + k;
        w.fs.fail_at = Some((at, io("the device stopped here")));
        let mut steps = 0;
        while w.fs.fail_at.is_some() && steps < BOUND {
            steps += 1;
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                let _ = e.wait_remote(&mut w.env(), 0);
            }
        }
        w.fs.fail_at = None;
        let mut e = match after {
            After::GoesOn => e,
            After::Stop | After::LostDatabase => {
                let store = if after == After::LostDatabase {
                    drop(e);
                    new_store(&mut w)
                } else {
                    e.into_store()
                };
                w.fs.power_cut();
                Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok")
            }
        };
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            finish(&mut w, &mut e, &saved, after == After::LostDatabase);
        }));
        if let Err(p) = ended {
            let why = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_default();
            bad.push(format!("{s:?} {after:?} at {k}/{total}: {why}"));
        }
    }
    println!("rc24 restore in flight, {s:?} {after:?}: {total} calls");
    assert!(bad.is_empty(), "{bad:#?}");
}

macro_rules! scenes {
    ($($name:ident: $scene:expr, $after:expr;)*) => {$(
        #[test]
        fn $name() {
            every_call($scene, $after);
        }
    )*};
}

scenes! {
    rc24_restore_mid_swap_failed_call: Scene::MidSwap, After::GoesOn;
    rc24_restore_mid_swap_stop_at_every_call: Scene::MidSwap, After::Stop;
    rc24_restore_mid_swap_lost_database_at_every_call: Scene::MidSwap, After::LostDatabase;
    rc24_restore_download_trashing_failed_call: Scene::DownloadTrashing, After::GoesOn;
    rc24_restore_download_trashing_stop_at_every_call: Scene::DownloadTrashing, After::Stop;
    rc24_restore_download_trashing_lost_database_at_every_call: Scene::DownloadTrashing, After::LostDatabase;
    rc24_restore_download_restoring_failed_call: Scene::DownloadRestoring, After::GoesOn;
    rc24_restore_download_restoring_stop_at_every_call: Scene::DownloadRestoring, After::Stop;
    rc24_restore_download_restoring_lost_database_at_every_call: Scene::DownloadRestoring, After::LostDatabase;
    rc24_restore_delete_trashing_failed_call: Scene::DeleteTrashing, After::GoesOn;
    rc24_restore_delete_trashing_stop_at_every_call: Scene::DeleteTrashing, After::Stop;
    rc24_restore_delete_trashing_lost_database_at_every_call: Scene::DeleteTrashing, After::LostDatabase;
    rc24_restore_delete_restoring_failed_call: Scene::DeleteRestoring, After::GoesOn;
    rc24_restore_delete_restoring_stop_at_every_call: Scene::DeleteRestoring, After::Stop;
    rc24_restore_delete_restoring_lost_database_at_every_call: Scene::DeleteRestoring, After::LostDatabase;
}

/// Mutant `R17-unexpl-drop-keeps`: a 404 the feed has not yet explained,
/// then a restore heard at the very feed read that was to judge it. The
/// mount is resynced without its base (`drop_held_of_mount`), and the 404,
/// a fact about Hearth's past, goes with it. Kept, it is judged by the
/// first feed read after the listing: the listing brought the entry back
/// unchanged, so the 404 looked unexplained and the mount was resynced a
/// second time (rule 9 applied to a past the device no longer holds).
#[test]
fn rc24_a_404_heard_before_a_restore_is_not_judged_after_it() {
    let (mut w, mut e) = synced(
        24_204,
        VolumeRules::LINUX,
        &[(&["x.txt"], b"x"), (&["k.txt"], b"k")],
    );
    // Hearth answers the move 404 though the entry is there.
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "move".into(),
            404,
            "not_found".into(),
        ));
    w.fs.rename(&["x.txt"], &["y.txt"]);
    e.notify(Event::WatcherOverflow);
    let from = w.remote.log.len();
    for _ in 0..BOUND {
        if w.remote.log[from..].iter().any(|r| r == "move") {
            break;
        }
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            let _ = e.wait_remote(&mut w.env(), 0);
        }
    }
    assert!(w.remote.faults.is_empty(), "the move was answered 404");
    // Restored before the feed is read again.
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    to_rest(&mut w, &mut e);
    let after: Vec<&String> = w.remote.log[from..].iter().collect();
    // The restore's listing, then the feed from its cursor: no listing
    // after that.
    let listed = after
        .iter()
        .position(|r| *r == "tree")
        .expect("the restore's listing");
    let fed = listed
        + after[listed..]
            .iter()
            .position(|r| *r == "changes")
            .expect("the feed after the listing");
    assert!(
        !after[fed..].iter().any(|r| *r == "tree"),
        "the mount was listed again: {after:?}"
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"x", b"k"]);
}
