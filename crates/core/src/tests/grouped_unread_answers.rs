//! Regression tests of the review of fast-first-sync
//! (docs/reviews/2026-12-10-fast-first-sync.md), finding B1: an answer
//! the group left unread after Hearth did the write left the upload at
//! `Planned` with `attempt` 0, so nothing settled it as the device's own
//! write (E84, 8.5) when the file changed or went before its next step.
//! The scenes are the reviewer's; the fix is `record_unread_writes`
//! (engine/exec/group.rs).
//!
//! How the scene is made: a new file comes down to `Verified`; its
//! landing is refused once as "in use" (so it waits for its retry at
//! `Verified`); the device's files are written and planned; the clock is
//! put past the download's retry, so that the next step takes the
//! landing and the uploads together; in that step the folder flush of the
//! landing is refused. The landing stays at `Swapping` (R24's window),
//! `group_passes` stops at it, and the uploads after it in id order are
//! not read although Hearth did them.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock as _;
use crate::fs::FsError;
use crate::remote::BatchLimits;
use crate::store::Store;
use crate::tree::{OpKind, OpRow, OpState};

fn offer_batches(w: &mut World, files: usize) {
    w.remote.limits.batch = Some(BatchLimits {
        files_max: files,
        bytes_max: 1 << 20,
    });
}

/// Steps once; on idle asks Hearth's feed, as `run_to_idle` does.
fn step_wait(w: &mut World, e: &mut Engine<MemStore>) {
    if let StepOutcome::Idle { .. } = step_or_wake(w, e) {
        e.wait_remote(&mut w.env(), 0).expect("wait");
    }
}

fn ops_of(e: &Engine<MemStore>) -> Vec<OpRow> {
    e.store().ops().expect("ops")
}

/// Brings Hearth's new file `a.txt` down to `Verified` and has its
/// landing refused once as in use, so that it waits at `Verified` for
/// its retry.
fn hold_a_landing(w: &mut World, e: &mut Engine<MemStore>) {
    w.remote
        .client_write_new_files(&[(vec!["a.txt".to_owned()], b"new from the web".to_vec())]);
    for _ in 0..BOUND {
        let verified = ops_of(e)
            .iter()
            .any(|o| o.kind == OpKind::Download && o.state == OpState::Verified);
        if verified {
            w.fs.fail_call = Some(("rename_noreplace", FsError::InUse));
            let _ = e.step(&mut w.env()).expect("no store failure");
            w.fs.fail_call = None;
            let held = ops_of(e).iter().any(|o| {
                o.kind == OpKind::Download
                    && o.state == OpState::Verified
                    && o.next_try_ns.is_some()
            });
            assert!(held, "the landing was not held: {:?}", ops_of(e));
            return;
        }
        step_wait(w, e);
    }
    panic!("the download never came to Verified");
}

/// After the device's files were written: steps without moving the
/// clock until the uploads are planned, then puts the clock past the
/// held landing's retry and takes one step with folder flushes refused.
/// Returns the indexes of `sent` whose upload Hearth did while the
/// engine still holds the upload at `Planned`, `attempt` 0.
fn step_landing_with_uploads(
    w: &mut World,
    e: &mut Engine<MemStore>,
    names: &[String],
    sent: &[Vec<u8>],
) -> Vec<usize> {
    for _ in 0..BOUND {
        let ops = ops_of(e);
        if ops
            .iter()
            .any(|o| matches!(o.kind, OpKind::Upload | OpKind::UploadNew))
        {
            let retry = ops
                .iter()
                .filter(|o| o.kind == OpKind::Download)
                .filter_map(|o| o.next_try_ns)
                .max()
                .expect("the landing waits for its retry");
            if retry > w.clock.now_ns() {
                w.clock.set(retry + 1);
            }
            w.fs.refuse_calls
                .push(("sync_dir", FsError::Io("the disk refuses a flush".into())));
            let _ = e.step(&mut w.env()).expect("no store failure");
            w.fs.refuse_calls.clear();
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    let ops = ops_of(e);
    eprintln!(
        "after the step: {:?}",
        ops.iter()
            .map(|o| format!("{}:{:?}/{:?}/a{}", o.id.0, o.kind, o.state, o.attempt))
            .collect::<Vec<_>>()
    );
    let remote = w.remote.files();
    (0..names.len())
        .filter(|i| {
            remote.get(&names[*i]) == Some(&sent[*i])
                && ops.iter().any(|o| {
                    matches!(o.kind, OpKind::Upload | OpKind::UploadNew)
                        && o.state == OpState::Planned
                        && o.expect_hash == Some(Hash::of(&sent[*i]))
                })
        })
        .collect()
}

/// B1, an edit: the device's edit went up in a batch and Hearth wrote it;
/// the group's step ended at a landing's refused flush before the answer
/// was read. The person edits the file again. Expected: Hearth ends with
/// the last edit and no conflict copy (what Hearth held was this
/// device's own write, 8.5).
#[test]
fn b1_an_unread_answer_then_an_edit_makes_no_conflict_copy() {
    let names: Vec<String> = (0..6).map(|i| format!("z{i}.txt")).collect();
    let start: Vec<(&[&str], &[u8])> = Vec::new();
    let (mut w, mut e) = synced(41, VolumeRules::LINUX, &start);
    for (i, n) in names.iter().enumerate() {
        w.remote
            .client_write(&[n.as_str()], format!("old {i}").as_bytes());
    }
    offer_batches(&mut w, 16);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    hold_a_landing(&mut w, &mut e);
    let mine: Vec<Vec<u8>> = (0..6).map(|i| format!("mine {i}").into_bytes()).collect();
    for (n, b) in names.iter().zip(&mine) {
        w.fs.write(&[n.as_str()], b);
    }
    e.notify(Event::WatcherOverflow);
    let dropped = step_landing_with_uploads(&mut w, &mut e, &names, &mine);
    assert!(!dropped.is_empty(), "no answer was dropped");
    let later: Vec<Vec<u8>> = (0..6).map(|i| format!("later {i}").into_bytes()).collect();
    for i in &dropped {
        w.fs.write(&[names[*i].as_str()], &later[*i]);
    }
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let remote = w.remote.files();
    eprintln!(
        "conflict copies: {:?}",
        conflict_copies(&w).keys().collect::<Vec<_>>()
    );
    for i in &dropped {
        eprintln!(
            "{}: hearth {:?}",
            names[*i],
            remote
                .get(&names[*i])
                .map(|b| String::from_utf8_lossy(b).into_owned())
        );
    }
    assert_empty(&conflict_copies(&w));
    for i in &dropped {
        assert_eq!(remote.get(&names[*i]), Some(&later[*i]), "{}", names[*i]);
    }
    assert_converged(&w, &e);
}

/// B1, a removal: a new file of the device went up in a batch and Hearth
/// made it; its answer was left unread as above. The person removes the
/// file. Expected: it does not come back (E84's own words, exec.rs: "a
/// file the person removed meanwhile would come back as somebody else's
/// new file").
#[test]
fn b1_an_unread_creation_then_a_removal_does_not_come_back() {
    let start: Vec<(&[&str], &[u8])> = Vec::new();
    let (mut w, mut e) = synced(42, VolumeRules::LINUX, &start);
    offer_batches(&mut w, 16);
    hold_a_landing(&mut w, &mut e);
    let names: Vec<String> = (0..6).map(|i| format!("m{i}.txt")).collect();
    let mine: Vec<Vec<u8>> = (0..6).map(|i| format!("my new {i}").into_bytes()).collect();
    for (n, b) in names.iter().zip(&mine) {
        w.fs.write(&[n.as_str()], b);
    }
    e.notify(Event::WatcherOverflow);
    let dropped = step_landing_with_uploads(&mut w, &mut e, &names, &mine);
    assert!(!dropped.is_empty(), "no answer was dropped");
    for i in &dropped {
        w.fs.remove(&[names[*i].as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let local = w.fs.user_files();
    for i in &dropped {
        eprintln!(
            "{}: on the disk {}, on Hearth {}",
            names[*i],
            local.contains_key(&names[*i]),
            w.remote.files().contains_key(&names[*i])
        );
    }
    for i in &dropped {
        assert!(!local.contains_key(&names[*i]), "{} came back", names[*i]);
    }
    assert_converged(&w, &e);
}
