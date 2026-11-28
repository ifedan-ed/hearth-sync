//! Surviving failure (I11, I12): a crash between any two steps, a store
//! write failing at any point, a deleted database. After each, a new
//! engine on what survived must converge without losing or duplicating
//! anything.

use super::*;
use crate::config::Config;
use crate::engine::StepOutcome;
use crate::store::Store;

/// Settings that make even small test files go through upload sessions
/// and ranged downloads, so their resumable states are crossed too.
fn small_pieces() -> Config {
    let mut c = World::config(VolumeRules::LINUX);
    c.small_file_max = 8;
    c.chunk_size = 4;
    c.range_size = 4;
    c
}

/// A change on both sides worth a few dozen steps.
fn scenario(w: &mut World) {
    w.remote.limits.chunk_min = 1;
    w.remote
        .client_write(&["r", "one.txt"], b"remote one, long enough");
    w.remote.client_write(&["r", "two.txt"], b"r2");
    w.fs.write(&["l", "big.txt"], b"a local file in several chunks");
    w.fs.write(&["l", "s.txt"], b"ls");
}

fn engine_on(store: MemStore) -> Engine<MemStore> {
    Engine::new(store, small_pieces()).expect("valid settings")
}

/// How many steps the scenario takes without faults.
fn reference_steps(seed: u64) -> usize {
    let mut w = World::new(seed, VolumeRules::LINUX);
    scenario(&mut w);
    let mut e = engine_on(MemStore::new());
    let mut n = 0;
    loop {
        n += 1;
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            _ => return n,
        }
        assert!(n < BOUND, "a loop");
    }
}

#[test]
fn a_crash_between_any_two_steps_recovers_and_converges() {
    let total = reference_steps(90);
    assert!(
        total > 20,
        "the scenario crosses many durable points: {total}"
    );
    for k in 0..total {
        let mut w = World::new(90, VolumeRules::LINUX);
        scenario(&mut w);
        let mut e = engine_on(MemStore::new());
        for _ in 0..k {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        // The crash: everything in memory is gone; the store stays.
        let store = e.into_store();
        let c = check_consistency(&store).expect("ok");
        assert!(c.is_empty(), "I11 after a crash at step {k}: {c:#?}");
        let mut e = engine_on(store);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(
            w.remote.files().len(),
            4,
            "crash at step {k}: {:?}",
            w.remote.files().keys()
        );
        assert!(conflict_copies(&w).is_empty(), "crash at step {k}");
        assert_nothing_lost(
            &w,
            &[
                b"remote one, long enough",
                b"r2",
                b"a local file in several chunks",
                b"ls",
            ],
        );
    }
}

#[test]
fn a_store_write_failing_at_any_point_recovers_and_converges() {
    for fail_at in 0..60 {
        let mut w = World::new(91, VolumeRules::LINUX);
        scenario(&mut w);
        let mut e = engine_on(MemStore::new());
        e.store_mut().fail_writes_after(Some(fail_at));
        let mut failed = false;
        for _ in 0..BOUND {
            match e.step(&mut w.env()) {
                Err(_) => {
                    failed = true;
                    break;
                }
                Ok(StepOutcome::Worked) => {}
                Ok(_) => break,
            }
        }
        let mut store = e.into_store();
        store.fail_writes_after(None);
        let c = check_consistency(&store).expect("ok");
        assert!(
            c.is_empty(),
            "I11 after a store failure at write {fail_at}: {c:#?}"
        );
        let mut e = engine_on(store);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(
            w.remote.files().len(),
            4,
            "failure at write {fail_at} (failed: {failed})"
        );
        assert!(conflict_copies(&w).is_empty());
    }
}

#[test]
fn a_deleted_database_loses_nothing_and_moves_no_equal_bytes() {
    let (mut w, e) = synced(
        92,
        VolumeRules::LINUX,
        &[(&["same.txt"], b"same"), (&["d", "edited.txt"], b"v1")],
    );
    drop(e);
    // While the database was gone: an edit on each side of different files.
    w.fs.write(&["d", "edited.txt"], b"v2 local");
    w.remote.client_write(&["only-remote.txt"], b"r");
    w.fs.write(&["only-local.txt"], b"l");
    let before = w.remote.log.len();
    let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // I12: equal files are adopted without transfer; the differing one
    // becomes a conflict copy; nothing is lost.
    let log = w.remote.busy_requests_since(before);
    assert!(
        !log.iter().any(|r| r == "replace_content"),
        "no blind overwrite: {log:?}"
    );
    assert_nothing_lost(&w, &[b"same", b"v1", b"v2 local", b"r", b"l"]);
    assert_eq!(conflict_copies(&w).len(), 1);
}

#[test]
fn the_same_seed_gives_the_same_run() {
    let run = |seed: u64| {
        let mut w = World::new(seed, VolumeRules::LINUX);
        scenario(&mut w);
        let mut e = engine_on(MemStore::new());
        settle(&mut w, &mut e);
        (
            w.remote.log.clone(),
            crate::store::conformance::dump(e.store()),
            w.fs.user_files(),
        )
    };
    assert_eq!(run(93), run(93), "I13");
}

/// Hearth swaps the names of two synced files, which is a circle of waits
/// on the disk: one of them steps to its parking name first (R15). The
/// world and engine are returned with the swap told, not yet synced.
fn a_swap_on_hearth(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[
            (&["d", "x.txt"], b"content x"),
            (&["d", "y.txt"], b"content y"),
        ],
    );
    w.remote.client_move(&["d", "x.txt"], &["d", "t.txt"]);
    w.remote.client_move(&["d", "y.txt"], &["d", "x.txt"]);
    w.remote.client_move(&["d", "t.txt"], &["d", "y.txt"]);
    e.notify(crate::engine::Event::RemoteHint);
    (w, e)
}

/// Whether the disk holds anything under one of the engine's moving names.
fn anything_parked(w: &World) -> bool {
    w.fs.files().iter().any(|f| {
        f.path
            .0
            .iter()
            .any(|n| n.as_str().is_some_and(crate::names::is_moving_name))
    })
}

/// A crash between the rename to a parking name and its record (the
/// store's write fails, as at a power cut of the database): the item is on
/// the disk under the parking name while its node still says its old
/// place. The start's read ties the name to the kept operation, the
/// operation records it, and the swap completes: nothing is taken for
/// deleted, nothing stays under the engine's name.
#[test]
fn a_crash_between_parking_and_its_record_completes_the_move() {
    let (mut w, mut e) = a_swap_on_hearth(7301);
    let mut parked = false;
    for _ in 0..BOUND {
        let to_park = e.store().ops().expect("ok").into_iter().any(|o| {
            o.kind == crate::tree::OpKind::MoveLocal
                && o.target_name
                    .as_deref()
                    .is_some_and(crate::names::is_moving_name)
        });
        if to_park {
            e.store_mut().fail_writes_after(Some(0));
            assert!(e.step(&mut w.env()).is_err(), "the record fails");
            parked = true;
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(parked, "the swap was met as a circle on the disk");
    assert!(anything_parked(&w), "the rename was made before the crash");
    let mut store = e.into_store();
    store.fail_writes_after(None);
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!anything_parked(&w));
    assert_eq!(w.fs.read_file(&["d", "x.txt"]), Some(b"content y".to_vec()));
    assert_eq!(w.fs.read_file(&["d", "y.txt"]), Some(b"content x".to_vec()));
    assert!(
        !w.remote.log.iter().any(|r| r.starts_with("delete")),
        "nothing deleted on Hearth"
    );
}

/// A crash after the parking name was recorded: the start's full scan
/// reads the folder, finds the item under the name its node holds, and
/// the next pass takes it on to Hearth's place.
#[test]
fn a_crash_while_an_item_is_parked_completes_the_move() {
    let (mut w, mut e) = a_swap_on_hearth(7302);
    let mut parked = false;
    for _ in 0..BOUND {
        step_or_wake(&mut w, &mut e);
        if anything_parked(&w)
            && e.store().ops().expect("ok").iter().all(|o| {
                o.target_name
                    .as_deref()
                    .is_none_or(|n| !crate::names::is_moving_name(n))
            })
        {
            parked = true;
            break;
        }
    }
    assert!(parked, "an item was parked and recorded");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!anything_parked(&w));
    assert_eq!(w.fs.read_file(&["d", "x.txt"]), Some(b"content y".to_vec()));
    assert!(
        !w.remote.log.iter().any(|r| r.starts_with("delete")),
        "nothing deleted on Hearth"
    );
}

/// What a crash and a lost database leave under the engine's moving names
/// (a parked folder, a two-step rename's middle name) is the person's,
/// with nothing left to name it: it goes to `.hearthsync/recovered/`,
/// listed `recovered`, and nothing stays hidden under the engine's name.
#[test]
fn an_item_under_a_moving_name_after_a_lost_database_goes_to_recovered() {
    let (mut w, e) = synced(7303, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    drop(e);
    w.fs.write(&["d", ".7.moving.hearthtmp", "f.txt"], b"parked work");
    w.fs.write(&["d", ".op3.hearthtmp"], b"renamed work");
    let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(!anything_parked(&w), "{:?}", w.fs.user_files());
    assert!(!w.fs.exists(&["d", ".7.moving.hearthtmp"]));
    let obs = e.observe().expect("ok");
    let mut kept: Vec<Vec<u8>> = obs
        .recovered
        .iter()
        .map(|r| {
            assert!(r.path.display().starts_with(".hearthsync/recovered/"));
            let parts: Vec<String> = r
                .path
                .0
                .iter()
                .map(crate::names::LocalName::display)
                .collect();
            let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
            w.fs.read_file(&refs).expect("there")
        })
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        vec![b"parked work".to_vec(), b"renamed work".to_vec()]
    );
    assert_eq!(
        obs.problems
            .iter()
            .filter(|p| p.kind == crate::tree::ProblemKind::Recovered)
            .count(),
        2
    );
    assert_converged(&w, &e);
}

/// Review note 26: a download's bytes so far are flushed only at its end,
/// so a power cut may lose some of those its progress counts. For a file
/// whose hash Hearth does not know there is no check to find that: after
/// a restart its transfer starts again from its first byte, and what
/// becomes visible is Hearth's content, never the bytes a power cut left.
#[test]
fn note_26_an_unchecked_download_cut_by_power_starts_again_from_zero() {
    let mut w = World::new(2601, VolumeRules::LINUX);
    w.remote.client_write(&["f.txt"], b"twelve bytes");
    w.remote.client_set_hash(&["f.txt"], false, false);
    let mut e = engine_on(MemStore::new());
    let mut reads = 0;
    while reads < 2 {
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
        reads = w.remote.log.iter().filter(|r| *r == "read").count();
    }
    let ops = e.store().ops().expect("ok");
    let op = ops
        .iter()
        .find(|o| o.kind == crate::tree::OpKind::Download)
        .expect("a download");
    let temp = crate::fs::layout::temp_for(op.id).display();
    let parts: Vec<&str> = temp.split('/').collect();
    let written = w.fs.read_file(&parts).expect("the temp file");
    assert_eq!(written, b"twelve b", "two ranges written");
    // The power cut: the page cache never reached the disk.
    w.fs.write(&parts, &vec![0u8; written.len()]);
    let mut e = engine_on(e.into_store());
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["f.txt"]).as_deref(),
        Some(&b"twelve bytes"[..])
    );
    assert_converged(&w, &e);
}
