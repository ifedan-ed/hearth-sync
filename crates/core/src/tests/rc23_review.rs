//! Taken into the branch from the seventeenth review (review-core23, `.work/rc23_review.rs`).
//! The seventeenth review's adversarial scenes (c11e9a4..caa2fee).
//!
//! - `rc23_lock_*`: a lock that outlives the end Hearth named for it
//!   (an administrator's lock, or a clock that differs): R46 grants one
//!   more try at the end, not a try at every step after it (I7).
//! - `rc23_mkdir_*`: the folder twin of seed 23187: a folder creation
//!   planned, and Hearth's folder of the same name heard before it is
//!   sent: adopted, not sent (3.5).
//! - `rc23_upload_new_heard_different_*`: the same with a file of other
//!   content: never adopted, both kept (I1).
//! - `rc23_restore_*`: R27 after a restore with an unsent edit, with a
//!   stop and with a lost database at every disk call (I1/I2).
//! - `rc23_refused_delete_*`: seed 23103's shape in a share that allows
//!   neither deleting nor creating.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::fs::FsError;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn count(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

/// Steps with the clock following the engine's timers until `horizon_ns`
/// of simulated time has passed or the step bound is reached.
fn run_for(w: &mut World, e: &mut Engine<MemStore>, horizon_ns: i64) -> usize {
    let end = w.clock.now_ns() + horizon_ns;
    let mut steps = 0;
    while w.clock.now_ns() < end && steps < BOUND {
        steps += 1;
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            StepOutcome::Idle { wake_at: Some(t) } if t > w.clock.now_ns() => {
                w.clock.set(t.min(end));
            }
            _ => {
                let _ = e.wait_remote(&mut w.env(), 0);
                w.clock.advance(1_000_000_000);
            }
        }
    }
    steps
}

/// A lock whose named end is `end_s` seconds from now (negative: already
/// past, as a device clock ahead of Hearth's sees it) and that lasts
/// three hours beyond. The edit may be tried at the first sending, once
/// at the end, and at the slow timer's period (an hour): about six tries
/// in three hours. More is a retry at every step (I7).
fn lock_outlives_until(end_s: i64, restart: bool) {
    let (mut w, mut e) = synced(23_201, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let until_us = w.clock.now_ns() / 1_000 + end_s * 1_000_000;
    w.remote.lock_until(&["a.txt"], until_us);
    w.fs.write(&["a.txt"], b"edited");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    for _ in 0..BOUND {
        if listed(&e).iter().any(|(k, _)| *k == ProblemKind::Locked) {
            break;
        }
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(listed(&e).iter().any(|(k, _)| *k == ProblemKind::Locked));
    if restart {
        let cfg = e.config().clone();
        e = Engine::new(e.into_store(), cfg).expect("valid");
    }
    let steps = run_for(&mut w, &mut e, 3 * 3_600_000_000_000);
    let tries = count(&w, from, "replace_content");
    println!("rc23 lock end {end_s}s restart={restart}: {tries} tries in {steps} steps");
    assert!(
        tries <= 8 && steps < BOUND,
        "end {end_s}s restart={restart}: {tries} tries of the locked edit in {steps} steps"
    );
    w.remote.unlock(&["a.txt"]);
    w.clock.advance(3_600_000_000_000);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"edited"]);
}

#[test]
fn rc23_lock_named_end_ten_seconds_on_lasting_hours() {
    lock_outlives_until(10, false);
}

#[test]
fn rc23_lock_named_end_already_past() {
    lock_outlives_until(-60, false);
}

#[test]
fn rc23_lock_named_end_already_past_across_a_stop() {
    lock_outlives_until(-60, true);
}

/// The folder twin of 23187: folders made on the device (one empty, one
/// with a file); after `k` steps another device makes the same folders on
/// Hearth. Once the feed brought them, no `make_folder` of them may be
/// sent; both sides agree, nothing is listed and nothing is lost.
fn mkdir_heard_before_sent(seed: u64, k: usize) -> usize {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    w.fs.mkdir_all(&["a", "e0"]);
    w.fs.mkdir_all(&["a", "e1"]);
    w.fs.write(&["a", "e1", "in.txt"], b"inside");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a", "e1"])));
    for _ in 0..k {
        let _ = step_or_wake(&mut w, &mut e);
    }
    let from = w.remote.log.len();
    for d in ["e0", "e1"] {
        if w.remote.id_at(&["a", d]).is_none() {
            w.remote.client_mkdir(&["a", d]);
        }
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(
        !w.fs.user_files().keys().any(|p| p.contains(" (conflict ")),
        "k={k}: {:?}",
        w.fs.user_files()
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"inside", b"f"]);
    let after = &w.remote.log[from..];
    let sent = after
        .iter()
        .position(|r| r == "changes")
        .map_or(0, |heard| {
            after[heard..]
                .iter()
                .filter(|r| *r == "make_folder")
                .count()
        });
    if sent > 0 {
        println!("rc23 mkdir k={k}: {sent} make_folder after the feed brought them: {after:?}");
    }
    sent
}

/// Converges at every k, with nothing listed or lost.
#[test]
fn rc23_mkdir_heard_before_sent_converges() {
    for k in 0..40 {
        mkdir_heard_before_sent(23_202, k);
    }
}

/// No `make_folder` once the feed brought Hearth's equal folders (3.5,
/// the twin of 23187's file rule).
#[test]
fn rc23_mkdir_heard_before_sent_is_adopted() {
    let sent: Vec<(usize, usize)> = (0..40)
        .map(|k| (k, mkdir_heard_before_sent(23_202, k)))
        .filter(|(_, n)| *n > 0)
        .collect();
    assert!(
        sent.is_empty(),
        "(k, make_folder sent after hearing): {sent:?}"
    );
}

/// A file made on the device and, after `k` steps, a file of the same
/// name and other content on Hearth: never adopted; both contents kept.
fn upload_new_heard_different(seed: u64, k: usize) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    w.fs.write(&["a", "n.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    for _ in 0..k {
        let _ = step_or_wake(&mut w, &mut e);
    }
    if w.remote.read_path(&["a", "n.txt"]).is_none() {
        w.remote.client_write(&["a", "n.txt"], b"theirs");
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    if w.remote.files().values().any(|v| v == b"theirs") {
        assert_nothing_lost(&w, &[b"mine", b"theirs"]);
    } else {
        assert_nothing_lost(&w, &[b"mine"]);
    }
}

#[test]
fn rc23_upload_new_heard_different_is_never_adopted() {
    for k in 0..40 {
        upload_new_heard_different(23_203, k);
    }
}

/// `d/f.txt` synced "c2" and `d/g.txt` synced "g"; an edit "mine" of
/// `f.txt` the engine has not read; Hearth restored (a new epoch).
fn restore_scene(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["d", "f.txt"], b"c2"), (&["d", "g.txt"], b"g")],
    );
    w.fs.write(&["d", "f.txt"], b"mine");
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    (w, e)
}

fn mine_kept(w: &World) -> bool {
    let h = Hash::of(b"mine");
    w.fs.files().iter().any(|f| f.hash == h) || w.remote.all_hashes().contains(&h)
}

fn restore_crash_every_call(lose_db: bool) {
    let (mut w, mut e) = restore_scene(23_204);
    let from = w.fs.calls.len();
    settle(&mut w, &mut e);
    assert!(mine_kept(&w));
    let total = w.fs.calls.len() - from;
    let mut bad = Vec::new();
    for k in 0..total {
        let (mut w, mut e) = restore_scene(23_204);
        let at = w.fs.calls.len() + k;
        w.fs.fail_at = Some((at, FsError::Io("the device stopped here".into())));
        let mut steps = 0;
        while w.fs.fail_at.is_some() && steps < BOUND {
            steps += 1;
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
        let settled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
        }));
        if settled.is_err() {
            bad.push(format!("stop at {k}/{total}: did not settle or converge"));
        }
        if !mine_kept(&w) {
            bad.push(format!(
                "stop at {k}/{total}: the edit lost: {:?}",
                w.fs.user_files()
            ));
        }
    }
    println!("rc23 restore crash runs (lose_db={lose_db}): {total}");
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn rc23_restore_unsent_edit_survives_a_stop_at_every_call() {
    restore_crash_every_call(false);
}

#[test]
fn rc23_restore_unsent_edit_survives_a_lost_database_at_every_call() {
    restore_crash_every_call(true);
}

/// Seed 23103's shape in a share that allows reading only: the delete is
/// refused and the file comes back; the new file at its name cannot go
/// up, and is kept on the device; nothing loops.
#[test]
fn rc23_refused_delete_in_a_read_only_share_keeps_the_new_file() {
    for rules in [VolumeRules::WINDOWS, VolumeRules::LINUX, VolumeRules::MACOS] {
        let (mut w, mut e) = setup(23_205, rules);
        w.remote
            .add_mount("share:1", "share", "home:9", "Club", "ada");
        w.remote.mount_mut("share:1").perms = 1;
        w.remote.mount_mut("share:1").versions = false;
        w.remote.client_write(&["Club", "f6.txt"], b"c3");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.fs.remove(&["Club", "f6.txt"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
        let _ = step_or_wake(&mut w, &mut e);
        w.fs.write(&["Club", "f6.txt"], b"c6");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
        let steps = run_for(&mut w, &mut e, 3 * 3_600_000_000_000);
        assert!(steps < BOUND, "{rules:?}: looped: {:#?}", listed(&e));
        assert_eq!(
            w.remote.read_path(&["Club", "f6.txt"]).as_deref(),
            Some(&b"c3"[..])
        );
        assert_nothing_lost(&w, &[b"c3", b"c6"]);
        let h6 = Hash::of(b"c6");
        assert!(
            w.fs.files().iter().any(|f| f.hash == h6),
            "{rules:?}: the new file is kept on the device: {:?} {:?}",
            w.fs.user_files(),
            listed(&e)
        );
        println!(
            "rc23 refused delete read-only {rules:?}: {:?} {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
    }
}

/// The plainest form: a lock whose named end has passed and that still
/// stands. The engine must come to rest (listed `locked`), not send the
/// edit again at every step.
#[test]
fn rc23_lock_past_its_named_end_comes_to_rest() {
    let (mut w, mut e) = synced(23_206, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let until_us = w.clock.now_ns() / 1_000 - 60_000_000;
    w.remote.lock_until(&["a.txt"], until_us);
    w.fs.write(&["a.txt"], b"edited");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    let r = crate::testkit::run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    let tries = count(&w, from, "replace_content");
    println!("rc23 lock past end: {r:?}, {tries} tries");
    assert!(
        matches!(r, crate::testkit::Settled::Idle { .. }),
        "did not come to rest: {r:?}, {tries} tries of the locked edit"
    );
    assert!(listed(&e).iter().any(|(k, _)| *k == ProblemKind::Locked));
}

/// A creation whose first sending Hearth answered 503 (a transient
/// failure: tried again with backoff), and Hearth's equal item heard
/// before that next try. `folder` picks a folder (`make_folder`) or a
/// file (`create_file`). Returns how many of that request went after the
/// feed brought Hearth's item.
fn heard_after_a_transient_failure(seed: u64, folder: bool) -> usize {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    let req = if folder { "make_folder" } else { "create_file" };
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            req.into(),
            503,
            "unavailable".into(),
        ));
    if folder {
        w.fs.mkdir_all(&["a", "e0"]);
    } else {
        w.fs.write(&["a", "n.txt"], b"made");
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    for _ in 0..BOUND {
        if w.remote.log.iter().any(|r| r == req) {
            break;
        }
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(
        w.remote.log.iter().any(|r| r == req),
        "{req} sent and refused 503"
    );
    let from = w.remote.log.len();
    if folder {
        w.remote.client_mkdir(&["a", "e0"]);
    } else {
        w.remote.client_write(&["a", "n.txt"], b"made");
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.user_files().keys().any(|p| p.contains(" (conflict ")));
    let after = &w.remote.log[from..];
    let sent = after
        .iter()
        .position(|r| r == "changes")
        .map_or(0, |heard| {
            after[heard..].iter().filter(|r| *r == req).count()
        });
    println!("rc23 heard after a 503, folder={folder}: {sent} {req} after hearing: {after:?}");
    sent
}

#[test]
fn rc23_retried_mkdir_heard_before_its_next_try_is_adopted() {
    assert_eq!(heard_after_a_transient_failure(23_207, true), 0);
}

#[test]
fn rc23_retried_upload_new_heard_before_its_next_try_is_adopted() {
    assert_eq!(heard_after_a_transient_failure(23_208, false), 0);
}
