//! The ninth review's n16 (docs/reviews/2026-12-05-core-fixes-9.md on the
//! review's branch): the mass-change guard's error path. A read of the
//! guard's marks that fails is no answer: the pass stops with the store's
//! error and the guard's state stays as it was. Taken for "no mark", a
//! count whose item waits in the journal would read as not waiting, end
//! by its quiet day, and let the next changes through with no question
//! (R1; docs/core-design.md, "The guards around a pass", point 6). The
//! kit's store fails those reads on demand
//! (`MemStore::fail_counted_item_reads`).

use super::*;
use crate::engine::{EngineError, Event, StepOutcome};
use crate::names::LocalPath;
use crate::store::{Store, StoreError};
use crate::testkit::Fault;
use crate::tree::{OpKind, OpState, Side};

const HOUR: i64 = 3_600_000_000_000;

/// `big.bin` synced (64 bytes, sent in chunks of 4), edited on the device;
/// its upload over Hearth's file has started its session (begun, point 5)
/// when Hearth stops answering. Returns the world and the engine there.
fn an_overwrite_begun_then_hearth_unreached(seed: u64) -> (World, Engine<MemStore>) {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 8;
    cfg.chunk_size = 4;
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    w.remote.client_write(&["big.bin"], &[b'x'; 64]);
    let mut e = Engine::new(store, cfg).expect("valid settings");
    settle(&mut w, &mut e);
    w.fs.write(&["big.bin"], &[b'y'; 64]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    for _ in 0..200 {
        let begun = e
            .store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::Upload && o.state == OpState::Transferring);
        if begun {
            for _ in 0..100_000 {
                w.remote.faults.push_back(Fault::LostBefore);
            }
            return (w, e);
        }
        if e.step(&mut w.env()).expect("no store failure") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    panic!("the upload never began: {:#?}", e.store().ops());
}

/// The count of Hearth's side, if any.
fn remote_count(e: &Engine<MemStore>) -> Option<crate::tree::MassCountRow> {
    e.store()
        .mass_counts()
        .expect("readable")
        .into_iter()
        .find(|r| r.side == Side::Remote)
}

/// n16: a day and more after the overwrite was counted, its upload still
/// waits in the journal (begun, Hearth not reached), so its count may not
/// end (point 6). The store then fails every read of the guard's marks:
/// the engine stops with that error, and the count is still there. The
/// mutant that read a failed read as "not waiting" ended the count (its
/// one operation has begun, so nothing else read a mark before the end
/// was written).
#[test]
fn rc15_n16_a_failed_read_of_the_marks_never_ends_a_count_whose_item_waits() {
    let (mut w, mut e) = an_overwrite_begun_then_hearth_unreached(15_016);
    assert!(remote_count(&e).is_some(), "the overwrite is counted");
    // A day and an hour of the machine's time, Hearth still not reached:
    // the count stays, its item waiting.
    w.clock.advance(25 * HOUR);
    for _ in 0..20 {
        if e.step(&mut w.env()).expect("no store failure") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(remote_count(&e).is_some(), "a count whose item waits stays");
    e.store_mut().fail_counted_item_reads(true);
    let mut failed = None;
    for _ in 0..20 {
        // Each step meets the guard's reads: at the slow timer's reading
        // of the quiet periods and at a pass's start.
        w.clock.advance(HOUR);
        e.notify(Event::FolderChanged(LocalPath::root()));
        if let Err(err) = e.step(&mut w.env()) {
            failed = Some(err);
            break;
        }
    }
    let failed = failed.expect("a failed read of the marks stops the engine");
    assert!(
        matches!(failed, EngineError::Store(StoreError::Injected)),
        "{failed:?}"
    );
    assert!(
        remote_count(&e).is_some(),
        "a failed read ended a count whose item waits in the journal"
    );
    e.store_mut().fail_counted_item_reads(false);
    assert!(
        e.store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::Upload),
        "the overwrite still waits"
    );
}

/// n16, the line's side (`mass_line`): sixty of eighty files removed on the
/// device, over both lines, while every read of the guard's marks fails.
/// The pass that would count them stops with the store's error: nothing is
/// journaled and nothing goes on Hearth; with the reads back, the device
/// asks before the first removal.
#[test]
fn rc15_n16_a_failed_read_of_the_marks_stops_the_pass_that_counts() {
    let (mut w, mut e, names) = super::e54_e61::many_in_d(15_017, 80);
    for nm in &names[..60] {
        w.fs.remove(&["d", nm.as_str()]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.store_mut().fail_counted_item_reads(true);
    let mut failed = None;
    for _ in 0..50 {
        match e.step(&mut w.env()) {
            Err(err) => {
                failed = Some(err);
                break;
            }
            Ok(StepOutcome::Worked) => {}
            // A removal is planned once it is confirmed missing (its
            // timer): the clock goes to the engine's next timer.
            Ok(StepOutcome::Idle { wake_at }) => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                if let Some(t) = wake_at {
                    use crate::env::Clock;
                    if t > w.clock.now_ns() {
                        w.clock.set(t);
                    }
                }
            }
            Ok(StepOutcome::Paused(p)) => panic!("paused before the read: {p:?}"),
        }
    }
    let failed = failed.expect("a failed read of the marks stops the pass");
    assert!(
        matches!(failed, EngineError::Store(StoreError::Injected)),
        "{failed:?}"
    );
    let removals = e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .filter(|o| o.kind == OpKind::DeleteRemote)
        .count();
    assert_eq!(removals, 0, "nothing journaled past a failed read");
    assert_eq!(w.remote.files().len(), 80, "nothing removed on Hearth");
    e.store_mut().fail_counted_item_reads(false);
    match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
        Settled::Paused(crate::engine::PauseReason::MassChange(_)) => {}
        other => panic!("sixty of eighty ask: {other:?}"),
    }
    assert_eq!(w.remote.files().len(), 80, "asked before the first removal");
}
