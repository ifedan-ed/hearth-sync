//! Taken into the branch from review 16 (origin/review-core22, docs/reviews/2026-12-06-core-fixes-16-r56.rs), its F1.
//! Review core-fixes-16 (rc22) scenes for R55 and R56 at c11e9a4.
//!
//! (1) The trash decision as a whole matrix: every mount kind, every
//! `versions`/`trash` pair, a replace, a removal Hearth reports `trashed`
//! or `deleted` (the web's delete and a delete behind Hearth's back). The
//! computer's trash holds the old content exactly when the mount is an
//! outside storage (`external`, `remote`) and, for a replace, keeps no
//! versions, or for a removal keeps no trash.
//!
//! (2) and (5) An edit the device had and Hearth never received meets a
//! Hearth replace, a delete, a move, a share leaving and the person's
//! "stop syncing" of the folder, on Hearth's own storage and on an
//! outside storage with nothing kept, with a stop (power cut) at every
//! disk call and with the state database lost at every disk call: the
//! edit is never lost, and never only in the computer's trash (I2).

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::fs::FsError;

const KINDS: &[&str] = &["home", "share", "team", "library", "external", "remote"];

/// A world with mount `M` of `kind` (or home itself) with the flags
/// given, `f.txt` synced in it as `old`. Returns the path of `f.txt`.
fn world(
    seed: u64,
    kind: &str,
    versions: bool,
    trash: bool,
) -> (World, Engine<MemStore>, Vec<&'static str>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    let at: Vec<&'static str> = if kind == "home" {
        w.remote.home_mut().versions = versions;
        w.remote.home_mut().trash = trash;
        vec!["f.txt"]
    } else {
        w.remote.add_mount("m:1", kind, "m:1", "M", "ada");
        w.remote.mount_mut("m:1").versions = versions;
        w.remote.mount_mut("m:1").trash = trash;
        vec!["M", "f.txt"]
    };
    w.remote.client_write(&at, b"old");
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&at).as_deref(), Some(&b"old"[..]), "{kind}");
    (w, e, at)
}

fn trash_holds(w: &World, bytes: &[u8]) -> usize {
    w.fs.trash.iter().filter(|t| t.bytes == bytes).count()
}

fn on_device(w: &World, bytes: &[u8]) -> bool {
    let h = Hash::of(bytes);
    w.fs.files().iter().any(|f| f.hash == h)
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Replace,
    WebDelete,
    BackendDelete,
}

#[test]
fn rc22_trash_decision_matrix() {
    let mut seed = 22_000;
    let mut bad = Vec::new();
    for kind in KINDS {
        for versions in [false, true] {
            for trash in [false, true] {
                for ch in [Change::Replace, Change::WebDelete, Change::BackendDelete] {
                    seed += 1;
                    let (mut w, mut e, at) = world(seed, kind, versions, trash);
                    match ch {
                        Change::Replace => w.remote.client_write(&at, b"new"),
                        Change::WebDelete => w.remote.client_delete(&at),
                        Change::BackendDelete => w.remote.backend_delete(&at),
                    }
                    e.notify(Event::RemoteHint);
                    settle(&mut w, &mut e);
                    assert_converged(&w, &e);
                    let outside = matches!(*kind, "external" | "remote");
                    let want = match ch {
                        Change::Replace => outside && !versions,
                        _ => outside && !trash,
                    };
                    let got = trash_holds(&w, b"old");
                    let still = on_device(&w, b"old");
                    let line = format!(
                        "{kind} versions={versions} trash={trash} {ch:?}: trash={got} on_device={still} want_trash={want}"
                    );
                    println!("{line}");
                    if got != usize::from(want) || still || w.fs.trash.len() != usize::from(want) {
                        bad.push(line);
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[derive(Clone, Copy, Debug)]
enum Meet {
    Replace,
    Delete,
    Move,
    ShareLeaves,
    StopSyncing,
}

/// Sets the scene: `f.txt` synced as `old`, then edited on the device as
/// `mine` (seen by the engine when `scanned`, else unscanned), then Hearth's
/// change.
fn scene(
    seed: u64,
    kind: &str,
    flags: bool,
    meet: Meet,
    scanned: bool,
) -> (World, Engine<MemStore>) {
    let (mut w, mut e, at) = world(seed, kind, flags, flags);
    w.fs.write(&at, b"mine");
    if scanned {
        let folder: Vec<&str> = at[..at.len() - 1].to_vec();
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(
            &folder,
        )));
        // One step: the scan sees it; nothing is sent yet.
        let _ = e.step(&mut w.env());
    }
    match meet {
        Meet::Replace => w.remote.client_write(&at, b"theirs"),
        Meet::Delete => w.remote.client_delete(&at),
        Meet::Move => {
            let mut to = at.clone();
            *to.last_mut().unwrap() = "g.txt";
            w.remote.client_write(&at, b"theirs");
            w.remote.client_move(&at, &to);
        }
        Meet::ShareLeaves => {
            if kind != "home" {
                w.remote.client_write(&at, b"theirs");
                w.remote.mount_mut("m:1").listed = false;
            }
        }
        Meet::StopSyncing => {}
    }
    e.notify(Event::RemoteHint);
    (w, e)
}

fn unselect_if(meet: Meet, kind: &str, e: &mut Engine<MemStore>) {
    if matches!(meet, Meet::StopSyncing) {
        assert_ne!(kind, "home");
        let n = e
            .observe()
            .expect("ok")
            .nodes
            .iter()
            .find(|n| n.local_path.as_ref().is_some_and(|p| p.display() == "M"))
            .map(|n| n.node);
        if let Some(n) = n {
            e.unselect(n).expect("ok");
        }
    }
}

/// The edit `mine` survives on the device or on Hearth, never only in the
/// computer's trash (I2).
fn mine_kept(w: &World) -> bool {
    on_device(w, b"mine") || w.remote.all_hashes().contains(&Hash::of(b"mine"))
}

fn cases() -> Vec<(&'static str, bool, Meet, bool)> {
    let mut v = Vec::new();
    for kind in ["home", "share", "library", "external", "remote"] {
        for flags in [false, true] {
            for meet in [
                Meet::Replace,
                Meet::Delete,
                Meet::Move,
                Meet::ShareLeaves,
                Meet::StopSyncing,
            ] {
                if kind == "home" && matches!(meet, Meet::ShareLeaves | Meet::StopSyncing) {
                    continue;
                }
                for seen in [false, true] {
                    v.push((kind, flags, meet, seen));
                }
            }
        }
    }
    v
}

#[test]
fn rc22_unsent_edit_survives_every_hearth_change() {
    let mut bad = Vec::new();
    for (i, (kind, flags, meet, seen)) in cases().into_iter().enumerate() {
        let (mut w, mut e) = scene(22_100 + i as u64, kind, flags, meet, seen);
        unselect_if(meet, kind, &mut e);
        settle(&mut w, &mut e);
        if !mine_kept(&w) {
            bad.push(format!(
                "{kind} flags={flags} {meet:?} seen={seen}: {:?} trash={:?}",
                w.fs.user_files(),
                w.fs.trash.len()
            ));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Each case with a stop at every disk call (the engine's memory and the
/// disk's unflushed changes gone), then once with the store kept and once
/// with the state database lost.
fn crash_every_call(lose_db: bool) {
    let mut bad = Vec::new();
    let mut runs = 0usize;
    for (i, (kind, flags, meet, seen)) in cases().into_iter().enumerate() {
        let seed = 22_300 + i as u64;
        let (mut w, mut e) = scene(seed, kind, flags, meet, seen);
        unselect_if(meet, kind, &mut e);
        let from = w.fs.calls.len();
        settle(&mut w, &mut e);
        let total = w.fs.calls.len() - from;
        for k in 0..total {
            let (mut w, mut e) = scene(seed, kind, flags, meet, seen);
            unselect_if(meet, kind, &mut e);
            let at = w.fs.calls.len() + k;
            w.fs.fail_at = Some((at, FsError::Io("the device stopped here".into())));
            let mut steps = 0;
            while w.fs.fail_at.is_some() {
                steps += 1;
                if steps > BOUND {
                    break;
                }
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            w.fs.fail_at = None;
            let store = if lose_db {
                drop(e);
                new_store(&mut w)
            } else {
                e.into_store()
            };
            w.fs.power_cut();
            let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
            let settled =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| settle(&mut w, &mut e)));
            runs += 1;
            if settled.is_err() {
                bad.push(format!("{kind} flags={flags} {meet:?} seen={seen} stop at call {k}/{total}: settle panicked"));
            }
            if !mine_kept(&w) {
                bad.push(format!(
                    "{kind} flags={flags} {meet:?} seen={seen} stop at call {k}/{total}: {:?} trash={}",
                    w.fs.user_files(),
                    w.fs.trash.len()
                ));
            }
        }
    }
    println!("rc22 crash runs (lose_db={lose_db}): {runs}");
    assert!(bad.is_empty(), "{} losses: {bad:#?}", bad.len());
}

#[test]
fn rc22_unsent_edit_survives_a_stop_at_every_call() {
    crash_every_call(false);
}

#[test]
fn rc22_unsent_edit_survives_a_lost_database_at_every_call() {
    crash_every_call(true);
}

/// The E85 shape on an outside storage: `Ext` (external, no versions, no
/// trash) holds `f.txt` synced as `old`; the far side replaces it and the
/// web moves it into home before the device hears either. Where the old
/// content ends up is printed: Hearth keeps it nowhere (no versions on
/// `Ext`), so only the computer's trash could.
#[test]
fn rc22_outside_replace_then_moved_home_reports_where_the_old_content_went() {
    for (i, by_id) in [true, false].into_iter().enumerate() {
        let (mut w, mut e, at) = world(22_900 + i as u64, "external", false, false);
        w.remote.client_write(&at, b"new");
        if by_id {
            w.remote.client_move(&at, &["f.txt"]);
        } else {
            w.remote.client_write(&["f.txt"], b"new");
            w.remote.client_delete(&at);
        }
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        println!(
            "rc22 E85-outside by_id={by_id}: old in trash={} on device={} on hearth={}",
            trash_holds(&w, b"old"),
            on_device(&w, b"old"),
            w.remote.all_hashes().contains(&Hash::of(b"old"))
        );
    }
}
