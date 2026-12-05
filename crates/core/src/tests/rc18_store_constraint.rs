//! The twelfth review's F3 (docs/reviews/2026-12-05-core-fixes-12.md on
//! the review's branch): two cases of its wide circle search (97501 and
//! 104824) in which a step failed for good on the store's promise that a
//! node is never removed while it has children ("n7 removed while it has
//! children"), every step after meeting the same plan (I7). Both: a
//! folder `q` deep in home is moved by the person and by Hearth to the
//! same new place in the share, and Hearth removes a folder `q` was in.
//! Written out as scenes of their own (the search is the circles
//! family's, `tests::props`).

use super::*;
use crate::engine::Event;

/// The folders of the scenes: `a/p/q`, `b/r` and `c` in home, `Team/s`
/// in the share `Team`; a file in each; synced.
fn folders(seed: u64) -> (World, Engine<MemStore>, Vec<Vec<u8>>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    let mut saved = Vec::new();
    for (i, p) in [
        &["a"][..],
        &["a", "p"],
        &["a", "p", "q"],
        &["b"],
        &["b", "r"],
        &["c"],
        &["Team", "s"],
    ]
    .iter()
    .enumerate()
    {
        let mut f = p.to_vec();
        f.push("f.txt");
        let body = format!("initial {i}").into_bytes();
        w.remote.client_write(&f, &body);
        saved.push(body);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e, saved)
}

/// Runs to rest after both sides changed: no step fails on the store, both
/// sides end the same, nothing is listed, and the files of the folders
/// neither side removed (`kept`, by their first contents) are on both.
fn both_settle(mut w: World, mut e: Engine<MemStore>, kept: &[usize]) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    match run_to_idle(&mut e, &mut w, BOUND) {
        Ok(Settled::Idle { .. }) => {}
        other => panic!(
            "did not settle: {other:?}\n{:#?}",
            e.observe().map(|o| o.problems)
        ),
    }
    assert_converged(&w, &e);
    assert_empty(&e.observe().expect("ok").problems);
    let held: BTreeSet<Vec<u8>> = w.remote.files().into_values().collect();
    for i in kept {
        assert!(
            held.contains(format!("initial {i}").as_bytes()),
            "the file of folder {i} is gone: {:?}",
            w.remote.files().keys().collect::<Vec<_>>()
        );
    }
}

/// Case 97501 (seed 681109): the person moves `a/p/q` into `Team/s` (as
/// `m2`), `b/r` into `c` (as `m4`) and `a/p` into that (`c/m4/m1`);
/// Hearth moves `a/p/q` into `a` (as `m2`), removes `a/p`, and moves `a/m2`
/// into `Team/s` (as `m2`).
#[test]
fn rc18_f3_a_folder_moved_alike_on_both_sides_out_of_one_hearth_removed() {
    let (mut w, e, _) = folders(681_109);
    w.fs.rename(&["a", "p", "q"], &["Team", "s", "m2"]);
    w.fs.rename(&["b", "r"], &["c", "m4"]);
    w.fs.rename(&["a", "p"], &["c", "m4", "m1"]);
    w.remote.client_move(&["a", "p", "q"], &["a", "m2"]);
    w.remote.client_delete(&["a", "p"]);
    w.remote.client_move(&["a", "m2"], &["Team", "s", "m2"]);
    both_settle(w, e, &[0, 2, 3, 4, 5, 6]);
}

/// Case 104824 (seed 33299): the person moves `a/p/q` into `b` (as `m2`),
/// `Team/s` into `a/p` (as `m6`), and `b/m2` into `Team` (as `m2`);
/// Hearth moves `a/p/q` into `b/r` (as `m2`), removes `a`, and moves
/// `b/r/m2` into `Team` (as `m2`).
#[test]
fn rc18_f3_a_folder_moved_alike_on_both_sides_and_its_first_home_removed() {
    let (mut w, e, _) = folders(33_299);
    w.fs.rename(&["a", "p", "q"], &["b", "m2"]);
    w.fs.rename(&["Team", "s"], &["a", "p", "m6"]);
    w.fs.rename(&["b", "m2"], &["Team", "m2"]);
    w.remote.client_move(&["a", "p", "q"], &["b", "r", "m2"]);
    w.remote.client_delete(&["a"]);
    w.remote.client_move(&["b", "r", "m2"], &["Team", "m2"]);
    both_settle(w, e, &[2, 3, 4, 5]);
}

/// The thirteenth review's F4 (f3-no-dirty): case 97501, and the person
/// has also removed the file in the folder both sides moved
/// (`Team/s/m2/f.txt`). The merge moves that file's base under the merged
/// folder; the file is planned again from there, and its removal goes to
/// Hearth: both sides end without it, nothing listed.
#[test]
fn rc18_f3_a_child_removed_on_the_device_under_the_merged_folder_is_planned_again() {
    let (mut w, e, _) = folders(681_109);
    w.fs.rename(&["a", "p", "q"], &["Team", "s", "m2"]);
    w.fs.rename(&["b", "r"], &["c", "m4"]);
    w.fs.rename(&["a", "p"], &["c", "m4", "m1"]);
    w.fs.remove(&["Team", "s", "m2", "f.txt"]);
    w.remote.client_move(&["a", "p", "q"], &["a", "m2"]);
    w.remote.client_delete(&["a", "p"]);
    w.remote.client_move(&["a", "m2"], &["Team", "s", "m2"]);
    both_settle(w, e, &[0, 3, 4, 5, 6]);
}
