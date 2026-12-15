//! E92 (the simulator's seed 91527): a folder the person replaced with a
//! file, whose delete Hearth refuses.
//!
//! `d1/f3.txt` is synced. The person removes the folder `d1` and makes a
//! file of that name. The folder's delete is refused by Hearth (423, a
//! lock): the folder stays on Hearth, and the person's file steps aside
//! as a conflict copy and goes up. What Hearth still holds in the folder
//! is then not on the device. It must be covered by a reason that is
//! true (the folder's lock), never listed as a fault of the engine's
//! (`stuck`), and when the lock ends the two sides become equal.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

#[test]
fn e92_a_file_below_a_retyped_folder_whose_delete_is_refused_is_not_listed_stuck() {
    let (mut w, mut e) = synced(91_527, VolumeRules::LINUX, &[(&["d1", "f3.txt"], b"c1")]);
    w.remote.lock(&["d1"]);
    w.fs.remove(&["d1"]);
    w.fs.write(&["d1"], b"c19");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let now = listed(&e);
    assert!(
        !now.iter().any(|(k, _)| *k == ProblemKind::Stuck),
        "listed as a fault of the engine's: {now:?}\nthe device: {:?}\nHearth: {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>()
    );
    assert_nothing_lost(&w, &[b"c1", b"c19"]);
    // The lock ends: the slow retry brings the two sides together.
    w.remote.unlock(&["d1"]);
    w.clock.advance(2 * 3_600_000_000_000);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.clock.advance(2 * 3_600_000_000_000);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
