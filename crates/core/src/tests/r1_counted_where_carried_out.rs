//! The lead's ruling of 2026-12-05 on the R1 property's case e2: a counted
//! change belongs to the mount the file is in when the change is carried
//! out. One not yet begun whose item Hearth moved into another mount
//! leaves its count and is counted afresh there (the property's
//! regression `regression_r1_a_counted_change_moves_to_the_mount_it_is_carried_out_in`);
//! one begun finishes in the count it was counted in (point 5), and that
//! count takes the reading of its quiet day when it is carried out
//! (`Engine::carried_out_for_a_count`), found by the item's mark, not by
//! the mount the node is in by then.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::ids::MountId;
use crate::names::LocalPath;
use crate::store::Store;
use crate::tree::{OpKind, OpState, Side};

const HOUR: i64 = 3_600_000_000_000;

fn count_of(e: &Engine<MemStore>, mount: &str) -> Option<crate::tree::MassCountRow> {
    e.store()
        .mass_counts()
        .expect("readable")
        .into_iter()
        .find(|r| r.mount == MountId(mount.into()) && r.side == Side::Remote)
}

/// `d/big.bin` of home, edited on the device; its upload over Hearth's
/// file (counted in home's count) has begun when Hearth moves `d` into
/// the share. Ten hours later the upload is carried out: home's count,
/// which holds it, reads its quiet day from then.
#[test]
fn r1_a_begun_change_carried_out_after_a_move_stamps_the_count_it_was_counted_in() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 8;
    cfg.chunk_size = 4;
    let mut w = World::new(15_018, VolumeRules::LINUX);
    let store = new_store(&mut w);
    w.remote.client_write(&["d", "big.bin"], &[b'x'; 64]);
    w.remote.add_mount("team:1", "share", "s:1", "Team", "ada");
    let mut e = Engine::new(store, cfg).expect("valid settings");
    settle(&mut w, &mut e);
    w.fs.write(&["d", "big.bin"], &[b'y'; 64]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut begun = false;
    for _ in 0..200 {
        begun = e
            .store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::Upload && o.state == OpState::Transferring);
        if begun {
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(begun, "the upload began");
    let before = count_of(&e, "home")
        .and_then(|r| r.quiet)
        .expect("counted in home's count, with a reading");
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    w.clock.advance(10 * HOUR);
    // Whether the engine heard the move while the upload still waited.
    let mut heard = false;
    for _ in 0..400 {
        let ops = e.store().ops().expect("readable");
        let Some(up) = ops.iter().find(|o| o.kind == OpKind::Upload) else {
            break;
        };
        heard |= e
            .store()
            .node(up.node)
            .expect("readable")
            .is_some_and(|r| r.mount == MountId("team:1".into()));
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert_eq!(
        w.remote.read_path(&["Team", "d", "big.bin"]).as_deref(),
        Some(&[b'y'; 64][..]),
        "the upload was carried out at the file's new place"
    );
    assert!(
        heard,
        "the move was heard before the upload was carried out"
    );
    // The quiet time home's count has run since its last reading: from
    // the upload carried out, a few steps, not the ten hours since it was
    // counted.
    let after = count_of(&e, "home")
        .and_then(|r| r.quiet)
        .expect("home's count stands");
    let quiet = after.read_again(&w.clock).quiet_ns;
    assert!(
        quiet < 3_600_000_000_000,
        "home's count took no reading when its change was carried out: {before:?} then {after:?}; counts {:?}",
        e.store().mass_counts()
    );
}
